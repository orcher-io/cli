#!/usr/bin/env bash
# Drives every command of the CLI against a real engine, started by the CLI
# itself with `orcher dev start`, and a Python worker from tests/e2e.
#
#   tests/e2e/run.sh <path to the orcher binary> <python with orcher-sdk installed>
#
# Every check asserts an exit status and parses the output (with jq where it
# is JSON), and the script exits non-zero when any check failed. It needs
# Docker and jq, and ports 50051 and 8080 free, or others named in
# E2E_GRPC_PORT and E2E_HTTP_PORT. It removes the engine and its data when it
# ends.
#
# `orcher new` is checked for the languages in E2E_LANGUAGES (default: python
# typescript rust), each needing its toolchain: python3, Node.js 22 and npm,
# or cargo. E2E_PYTHON3 names the Python that makes the project's virtual
# environment (default: python3).

set -uo pipefail

ORCHER=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
PYTHON=$2
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=$(mktemp -d)
WORKER_PID=
FAILED=0
PASSED=0
GRPC_PORT=${E2E_GRPC_PORT:-50051}
HTTP_PORT=${E2E_HTTP_PORT:-8080}

# The engine release `orcher dev start` runs by default, from the source.
ENGINE_VERSION=$(sed -n 's/^pub const DEFAULT_ENGINE_VERSION: &str = "\(.*\)";/\1/p' "$HERE/../../src/local_engine.rs")
[ -n "$ENGINE_VERSION" ] || { echo "cannot read DEFAULT_ENGINE_VERSION" >&2; exit 2; }

export NO_COLOR=1
export ORCHER_SERVER_URL=http://localhost:$GRPC_PORT
# A config file of its own, so the run neither reads nor changes yours.
export ORCHER_CONFIG=$WORK/config.yaml

cleanup() {
  [ -n "$WORKER_PID" ] && kill "$WORKER_PID" 2>/dev/null
  if [ "$FAILED" -ne 0 ]; then
    echo "::group::engine log"
    "$ORCHER" dev logs --tail 200 2>&1 || true
    echo "::endgroup::"
    echo "::group::worker log"
    cat "$WORK/worker.log" 2>/dev/null || true
    echo "::endgroup::"
  fi
  "$ORCHER" dev stop --delete-data -q >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT

pass() { PASSED=$((PASSED + 1)); echo "ok    $1"; }
fail() {
  FAILED=$((FAILED + 1))
  echo "FAIL  $1"
  echo "      exit: $STATUS"
  sed 's/^/      stdout: /' "$WORK/out"
  sed 's/^/      stderr: /' "$WORK/err"
}

# run <args...>: runs orcher, keeping its exit status, stdout and stderr.
run() {
  "$ORCHER" "$@" >"$WORK/out" 2>"$WORK/err" </dev/null
  STATUS=$?
}

# check <name> <expected exit status> <jq or grep test> -- <orcher args...>
#   A test starting with "jq:" is a jq expression that must hold for stdout;
#   "err:" is a string stderr must contain; "out:" one stdout must contain;
#   "-" checks the exit status only.
check() {
  local name=$1 want=$2 test=$3
  shift 4
  run "$@"
  if [ "$STATUS" -ne "$want" ]; then
    fail "$name (wanted exit $want)"
    return
  fi
  case $test in
    -) ;;
    jq:*)
      if ! jq -e "${test#jq:}" "$WORK/out" >/dev/null 2>&1; then
        fail "$name (jq: ${test#jq:})"
        return
      fi
      ;;
    err:*)
      if ! grep -qF -- "${test#err:}" "$WORK/err"; then
        fail "$name (stderr lacks: ${test#err:})"
        return
      fi
      ;;
    out:*)
      if ! grep -qF -- "${test#out:}" "$WORK/out"; then
        fail "$name (stdout lacks: ${test#out:})"
        return
      fi
      ;;
    *)
      fail "$name (the test '$test' is not one this script knows)"
      return
      ;;
  esac
  pass "$name"
}

# wait_for <name> <seconds> <jq test> -- <orcher args...>: retries until it holds.
wait_for() {
  local name=$1 seconds=$2 test=$3
  shift 4
  local deadline=$((SECONDS + seconds))
  while :; do
    run "$@"
    if [ "$STATUS" -eq 0 ] && jq -e "$test" "$WORK/out" >/dev/null 2>&1; then
      pass "$name"
      return
    fi
    if [ "$SECONDS" -ge "$deadline" ]; then
      fail "$name (not within ${seconds}s: $test)"
      return
    fi
    sleep 1
  done
}

echo "== basics"
check "version matches Cargo.toml" 0 "out:orcher $(sed -n 's/^version = "\(.*\)"/\1/p' "$HERE/../../Cargo.toml" | head -1)" -- --version
check "bash completion" 0 "out:_orcher()" -- completion bash -q
check "zsh completion" 0 "out:#compdef orcher" -- completion zsh -q
check "completion covers the real commands" 0 "out:namespace" -- completion bash -q
check "unknown subcommand is a usage error" 2 - -- workflow frobnicate
check "unreachable engine names the address" 1 "err:Cannot reach the ORCHER orchestrator at http://localhost:1" -- --server localhost:1 workflow list

echo "== dev"
check "status before start" 0 "out:not running" -- dev status
DEV_PORTS=(--port "$GRPC_PORT" --http-port "$HTTP_PORT")
check "start" 0 - -- dev start "${DEV_PORTS[@]}"
check "status is ready" 0 'jq:.engine.state == "ready" and .engine.grpcPort == '"$GRPC_PORT"' and .engine.version == "'"$ENGINE_VERSION"'" and .postgres.state == "ready"' -- dev status -o json
check "start again is a no-op" 0 - -- dev start -q "${DEV_PORTS[@]}"
check "start on other ports while running is refused" 1 "err:already running" -- dev start --port $((GRPC_PORT + 10)) --http-port $((HTTP_PORT + 10))
check "engine log" 0 "out:INFO" -- dev logs --tail 20
if curl -fsS "http://localhost:$HTTP_PORT/health/ready" >/dev/null; then pass "health/ready answers"; else STATUS=$?; : >"$WORK/out"; : >"$WORK/err"; fail "health/ready answers"; fi
# The dashboard: engines from 0.7.0 serve it on the HTTP port, earlier ones none.
if [ "$(printf '%s\n0.7.0\n' "$ENGINE_VERSION" | sort -V | head -1)" = "0.7.0" ]; then
  check "status names the dashboard" 0 'jq:.engine.dashboard == "http://localhost:'"$HTTP_PORT"'"' -- dev status -o json
  check "the status table shows the dashboard" 0 "out:Dashboard" -- dev status
else
  check "no dashboard before engine 0.7.0" 0 'jq:.engine.dashboard == null' -- dev status -o json
fi
check "the dashboard setting is part of which engine is running" 1 "err:with the dashboard on" -- dev start "${DEV_PORTS[@]}" --no-ui

echo "== server"
check "server status: engine healthy, no gateway configured" 0 'jq:.services.orchestrator.overall_healthy and .services.orchestrator.grpc.healthy and .services.orchestrator.http.healthy and (.services.gateway.configured | not) and .all_healthy' -- server status -o json
check "server status as a table" 0 "out:All services healthy" -- server status
check "server version names the engine release" 0 'jq:.engine == "'"$ENGINE_VERSION"'" and .orchestrator.running' -- server version -o json
check "server status of an unreachable engine" 0 'jq:(.all_healthy | not)' -- server status -o json --grpc-addr http://localhost:1 --orchestrator-http http://localhost:1

echo "== namespaces"
check "list has default" 0 'jq:any(.[]; .name == "default")' -- namespace list -o json
check "create" 0 'jq:.name == "cli-e2e" and .retention_period_days == 3 and .data.team == "cli"' -- namespace create cli-e2e --description "made by the e2e test" --retention-days 3 --data team=cli -o json
check "get" 0 'jq:.name == "cli-e2e" and .description == "made by the e2e test"' -- namespace get cli-e2e -o json
check "describe is get" 0 'jq:.name == "cli-e2e"' -- namespace describe cli-e2e -o json
check "update" 0 'jq:.description == "updated"' -- namespace update cli-e2e --description updated -o json
check "list as a table" 0 "out:cli-e2e" -- namespace list
check "deprecate" 0 'jq:.status == "deprecated"' -- namespace deprecate cli-e2e --force -o json
check "delete needs --force without a terminal" 1 "err:--force" -- namespace delete cli-e2e
check "delete" 0 - -- namespace delete cli-e2e --force
check "the default namespace is protected" 1 "err:default" -- namespace delete default
check "get a missing namespace fails" 1 - -- namespace get no-such-namespace

echo "== worker"
"$PYTHON" "$HERE/worker.py" >"$WORK/worker.log" 2>&1 &
WORKER_PID=$!

echo "== start, result and run"
check "start --wait prints the result" 0 'jq:.greeting == "hello, Ada"' -- workflow start hello --task-queue cli-e2e --id hello-1 --input '"Ada"' --wait --timeout 60s
check "start prints ids as json" 0 'jq:.workflowId == "hello-2" and (.executionId | length) > 0' -- workflow start hello --task-queue cli-e2e --id hello-2 --input '"Grace"' -o json
check "result waits for it" 0 'jq:.status == "COMPLETED" and .result.greeting == "hello, Grace"' -- workflow result hello-2 -o json --timeout 60
echo '"Linus"' >"$WORK/input.json"
check "input from a file" 0 'jq:.greeting == "hello, Linus"' -- workflow start hello --task-queue cli-e2e --id hello-3 --input-file "$WORK/input.json" --wait
check "invalid input is refused" 1 "err:--input is not valid JSON" -- workflow start hello --task-queue cli-e2e --input '{oops'
check "-o name prints the id" 0 "out:hello-4" -- workflow start hello --task-queue cli-e2e --id hello-4 --input '"Ken"' -o name
check "a failed workflow exits 1 with its error" 1 "err:this workflow always fails" -- workflow start broken --task-queue cli-e2e --id broken-1 --wait --timeout 60
check "result of a missing workflow fails" 1 "err:not found" -- workflow result no-such-workflow --timeout 5
check "run passes key=value parameters and waits" 0 'out:"times": 2' -- run greet_params@cli-e2e -p name=Ada -p times=2
check "run of a failing workflow exits 1" 1 "out:FAILED" -- run broken@cli-e2e

echo "== inspect"
check "get" 0 'jq:.workflowId == "hello-1" and .status == "COMPLETED" and .result.greeting == "hello, Ada"' -- workflow get hello-1 -o json
check "describe --full by workflow id" 0 'jq:.taskQueue == "cli-e2e" and .namespace == "default"' -- workflow describe hello-1 --full -o json
check "describe as a table" 0 "out:hello, Ada" -- workflow describe hello-1
check "describe a missing workflow fails" 1 "err:not found" -- workflow describe no-such-workflow
check "list" 0 'jq:[.[] | .workflowId] | contains(["hello-1", "hello-2", "broken-1"])' -- workflow list -o json
check "list by status" 0 'jq:length > 0 and all(.[]; .status == "FAILED")' -- workflow list --status failed -o json
check "list by type" 0 'jq:length >= 4 and all(.[]; .type == "hello")' -- workflow list --type hello -o json
check "list by query" 0 'jq:length > 0 and all(.[]; .type == "broken")' -- workflow list --query "type = 'broken'" -o json
check "list rejects an unknown status" 1 "err:Unknown status" -- workflow list --status sleepy
check "list as a table" 0 "out:hello-1" -- workflow list
check "list output can be piped" 0 - -- workflow list -o name
check "history" 0 'jq:(.[0].type == "WORKFLOW_EXECUTION_STARTED") and (.[-1].type == "WORKFLOW_EXECUTION_COMPLETED") and any(.[]; .type == "TASK_COMPLETED")' -- workflow history hello-1 -o json
check "history as a table names entry types" 0 "out:TASK_COMPLETED" -- workflow history hello-1
check "tasks" 0 'jq:length == 1 and .[0].type == "greet" and .[0].attempt >= 1' -- workflow tasks hello-1 -o json
check "logs of a workflow" 0 "out:execution started" -- logs workflow/hello-1
check "logs by bare id" 0 "out:execution started" -- logs hello-1
check "logs --journal" 0 "out:Task completed" -- logs hello-1 --journal
check "logs --tasks" 0 'jq:.[0].type == "greet"' -- logs hello-1 --tasks -o json
check "logs --follow of a finished workflow returns" 0 "out:execution started" -- logs hello-1 --follow
check "start a workflow on a queue nobody polls" 0 - -- workflow start hello --task-queue cli-e2e-idle --id idle-1 --input '"nobody"'
check "queue list keeps to its queue" 0 'jq:length == 7 and all(.[]; .taskQueue == "cli-e2e") and all(.[]; .workflowId != "idle-1")' -- queue list --queue cli-e2e --limit 100 -o json
check "queue list of the idle queue" 0 'jq:length == 1 and .[0].workflowId == "idle-1"' -- queue list --queue cli-e2e-idle -o json
check "queue list of an unknown queue" 0 'jq:length == 0' -- queue list --queue no-such-queue -o json
check "queue list across queues" 0 "out:cli-e2e-idle" -- queue list
check "queue stats counts by status" 0 'jq:.total == 7 and .completed == 5 and .failed == 2 and .complete' -- queue stats cli-e2e -o json
check "queue stats by type" 0 'jq:.total >= 1 and .failed == .total' -- queue stats cli-e2e --type broken -o json
check "queue stats of the idle queue" 0 'jq:.total == 1 and .completed == 0' -- queue stats cli-e2e-idle -o json
check "queue stats as a table" 0 "out:Queue Statistics: cli-e2e" -- queue stats cli-e2e
check "status dashboard" 0 "out:Orchestrator (gRPC):  ● Connected" -- status
check "status of workflow types" 0 'jq:any(.[]; .type == "hello" and .executions >= 4)' -- status workflows -o json

echo "== events"
check "start a workflow that waits for an event" 0 - -- workflow start approval --task-queue cli-e2e --id approval-1
wait_for "it is waiting" 30 '.status == "RUNNING"' -- workflow get approval-1 -o json
"$ORCHER" logs approval-1 --follow >"$WORK/follow.out" 2>&1 &
FOLLOW_PID=$!
check "send the event" 0 "out:Event 'approve' sent" -- workflow event approval-1 approve --payload '{"by": "ci"}'
check "event with invalid json is refused" 1 "err:Invalid JSON payload" -- workflow event approval-1 approve --payload '{oops'
check "the workflow returns the payload" 0 'jq:.approved.by == "ci"' -- workflow result approval-1 --timeout 60
FOLLOW_STATUS=0
for _ in $(seq 1 30); do kill -0 "$FOLLOW_PID" 2>/dev/null || break; sleep 1; done
if kill -0 "$FOLLOW_PID" 2>/dev/null; then
  kill "$FOLLOW_PID"; STATUS=124; cp "$WORK/follow.out" "$WORK/out"; : >"$WORK/err"
  fail "logs --follow ends when the workflow does"
else
  wait "$FOLLOW_PID"; FOLLOW_STATUS=$?
  if [ "$FOLLOW_STATUS" -eq 0 ] && grep -q "completed" "$WORK/follow.out"; then
    pass "logs --follow ends when the workflow does"
  else
    STATUS=$FOLLOW_STATUS; cp "$WORK/follow.out" "$WORK/out"; : >"$WORK/err"
    fail "logs --follow ends when the workflow does"
  fi
fi

echo "== cancel and terminate"
check "start a sleeper" 0 - -- workflow start sleeper --task-queue cli-e2e --id sleeper-1
wait_for "it is sleeping" 30 '.status == "RUNNING" and .pendingTimers == 1' -- workflow get sleeper-1 --full -o json
check "result times out" 1 "err:did not finish within 2s" -- workflow result sleeper-1 --timeout 2
check "cancel needs --force without a terminal" 1 "err:--force" -- workflow cancel sleeper-1
check "cancel" 0 "out:cancellation requested" -- workflow cancel sleeper-1 --yes --reason "e2e"
check "result of a canceled workflow exits 1" 1 "err:ended CANCELED" -- workflow result sleeper-1 --timeout 30
check "get shows it canceled" 0 'jq:.status == "CANCELED"' -- workflow get sleeper-1 -o json
check "start another sleeper" 0 - -- workflow start sleeper --task-queue cli-e2e --id sleeper-2
wait_for "it is sleeping" 30 '.status == "RUNNING"' -- workflow get sleeper-2 -o json
check "terminate" 0 "out:terminated" -- workflow terminate sleeper-2 --force
check "result of a terminated workflow exits 1" 1 "err:ended TERMINATED" -- workflow result sleeper-2 --timeout 30
check "cancel a missing workflow fails" 1 - -- workflow cancel no-such-workflow --yes

echo "== new projects"
# run_in <dir> <name> <command...>: a command other than orcher, checked for
# exit 0, with its output kept for a failure report.
run_in() {
  local dir=$1 name=$2
  shift 2
  (cd "$dir" && "$@") >"$WORK/out" 2>"$WORK/err"
  STATUS=$?
  if [ "$STATUS" -eq 0 ]; then pass "$name"; else fail "$name"; fi
}
for lang in ${E2E_LANGUAGES:-python typescript rust}; do
  app="e2e-$lang"
  proj="$WORK/$app"
  check "new $lang project" 0 "out:$app" -- new "$lang" "$app" --dir "$WORK"
  case $lang in
    python)
      run_in "$proj" "$lang: install" "${E2E_PYTHON3:-python3}" -m venv .venv
      run_in "$proj" "$lang: install the SDK" .venv/bin/pip install --quiet -r requirements.txt
      register() { perl -pi -e 's/^(import workflows .*)$/$1\nimport ship_order  # noqa: F401/' worker.py; }
      worker_cmd=(.venv/bin/python worker.py)
      ;;
    typescript)
      run_in "$proj" "$lang: install" npm install --silent
      register() { perl -pi -e "s#^(import './workflows';)\$#\$1\nimport './shipOrder';#" src/worker.ts && npm run -s build; }
      worker_cmd=(node dist/worker.js)
      ;;
    rust)
      run_in "$proj" "$lang: build" cargo build --quiet
      register() { perl -pi -e 's/^(mod workflows;)$/$1\nmod ship_order;/' src/main.rs && cargo build --quiet; }
      worker_cmd=(./target/debug/"$app" worker)
      ;;
  esac
  (cd "$proj" && "$ORCHER" test --dry-run) >"$WORK/out" 2>"$WORK/err"; STATUS=$?
  if [ "$STATUS" -eq 0 ] && grep -q "The project builds" "$WORK/out"; then pass "$lang: orcher test --dry-run"; else fail "$lang: orcher test --dry-run"; fi
  (cd "$proj" && "$ORCHER" test) >"$WORK/out" 2>"$WORK/err"; STATUS=$?
  if [ "$STATUS" -eq 0 ] && grep -q "ran end to end" "$WORK/out" && grep -q "Hello, test!" "$WORK/out" "$WORK/err"; then pass "$lang: orcher test runs hello end to end"; else fail "$lang: orcher test runs hello end to end"; fi
  (cd "$proj" && "$ORCHER" new workflow ship-order -q) >"$WORK/out" 2>"$WORK/err"; STATUS=$?
  if [ "$STATUS" -eq 0 ]; then pass "$lang: new workflow"; else fail "$lang: new workflow"; fi
  run_in "$proj" "$lang: register it with the worker" register
  (cd "$proj" && exec "${worker_cmd[@]}") >"$WORK/$lang-worker.log" 2>&1 &
  LANG_WORKER=$!
  check "$lang: the new workflow runs" 0 "out:ship-order handled box-$lang" -- workflow start ship-order --task-queue "$app" --input "\"box-$lang\"" --wait --timeout 90s
  kill "$LANG_WORKER" 2>/dev/null; wait "$LANG_WORKER" 2>/dev/null
done
check "a project needs a valid name" 1 "err:lowercase letter" -- new python 9lives --dir "$WORK"
check "test outside a project says so" 1 "err:No Python, TypeScript or Rust project" -- test "$WORK"

echo "== restart keeps data"
kill "$WORKER_PID" 2>/dev/null; WORKER_PID=
check "server restart" 0 - -- server restart -q
check "workflows survived the restart" 0 'jq:.status == "COMPLETED" and .result.greeting == "hello, Ada"' -- workflow get hello-1 -o json
check "server stop" 0 "out:data is kept" -- server stop
check "status after stop" 0 "out:not running" -- dev status
check "commands fail with the engine down" 1 "err:orcher server start" -- workflow list
check "server start" 0 - -- server start -q --grpc-port "$GRPC_PORT" --http-port "$HTTP_PORT" --log-level debug
check "it runs at the asked log level" 0 "out:DEBUG" -- dev logs --tail 200
check "workflows survived stop and start" 0 'jq:.status == "COMPLETED"' -- workflow get hello-2 -o json
check "stop and delete the data" 0 "out:data deleted" -- dev stop --delete-data
if docker volume inspect orcher-dev-postgres >/dev/null 2>&1; then STATUS=0; : >"$WORK/out"; : >"$WORK/err"; fail "the data volume is gone"; else pass "the data volume is gone"; fi

echo "== an engine that requires an API key"
KEY=orch_e2e_secret
check "start the engine with authentication on" 0 - -- server start -q --grpc-port "$GRPC_PORT" --http-port "$HTTP_PORT" --engine-config "$HERE/auth-engine.toml"
if docker exec orcher-dev-postgres psql -U orcher -d orcher -v ON_ERROR_STOP=1 -q -c "
    INSERT INTO users (email, password_hash) VALUES ('cli-e2e@example.com', 'not-a-login');
    INSERT INTO api_keys (user_id, name, key_prefix, key_hash)
    SELECT id, 'cli-e2e', 'orch_e2e', encode(sha256('$KEY'::bytea), 'hex')
    FROM users WHERE email = 'cli-e2e@example.com';" >"$WORK/out" 2>"$WORK/err"; then
  pass "seed an API key"
else
  STATUS=$?; fail "seed an API key"
fi
check "without a key the engine refuses" 1 "err:Missing authorization header" -- workflow list
ORCHER_API_KEY=wrong "$ORCHER" workflow list >"$WORK/out" 2>"$WORK/err" </dev/null; STATUS=$?
if [ "$STATUS" -eq 1 ] && grep -q "invalid API key" "$WORK/err"; then pass "a wrong ORCHER_API_KEY is refused"; else fail "a wrong ORCHER_API_KEY is refused"; fi
export ORCHER_API_KEY=$KEY
check "with ORCHER_API_KEY: list namespaces" 0 "out:default" -- namespace list -o name
"$PYTHON" "$HERE/worker.py" >"$WORK/worker-auth.log" 2>&1 &
WORKER_PID=$!
check "with ORCHER_API_KEY: a worker and a workflow run" 0 'jq:.greeting == "hello, Key"' -- workflow start hello --task-queue cli-e2e --id auth-1 --input '"Key"' --wait --timeout 60s
check "with ORCHER_API_KEY: get" 0 'jq:.status == "COMPLETED"' -- workflow get auth-1 -o json
check "with ORCHER_API_KEY: history" 0 "out:WORKFLOW_EXECUTION_COMPLETED" -- workflow history auth-1
check "with ORCHER_API_KEY: logs --follow" 0 "out:execution started" -- logs auth-1 --follow
check "with ORCHER_API_KEY: run" 0 'out:"times": 3' -- run greet_params@cli-e2e -p name=Key -p times=3
check "with ORCHER_API_KEY: queue stats" 0 'jq:.total == 2' -- queue stats cli-e2e -o json
check "with ORCHER_API_KEY: status" 0 "out:Connected" -- status
unset ORCHER_API_KEY
ORCHER_TOKEN=$KEY "$ORCHER" workflow get auth-1 -o json >"$WORK/out" 2>"$WORK/err" </dev/null; STATUS=$?
if [ "$STATUS" -eq 0 ] && jq -e '.status == "COMPLETED"' "$WORK/out" >/dev/null; then pass "ORCHER_TOKEN is sent the same way"; else fail "ORCHER_TOKEN is sent the same way"; fi
export ORCHER_CREDENTIAL_STORE=file
echo "not-the-key" | "$ORCHER" auth login --token --server "$ORCHER_SERVER_URL" >"$WORK/out" 2>"$WORK/err"; STATUS=$?
if [ "$STATUS" -eq 1 ] && grep -q "did not accept the token" "$WORK/err"; then pass "auth login refuses a wrong token"; else fail "auth login refuses a wrong token"; fi
echo "$KEY" | "$ORCHER" auth login --token --server "$ORCHER_SERVER_URL" >"$WORK/out" 2>"$WORK/err"; STATUS=$?
# The context is the one already pointing at this server (`local` on the
# default port), or a new `auto-localhost`.
CTX=$(sed -n "s/.*Logged in; using context '\(.*\)'.*/\1/p" "$WORK/out")
if [ "$STATUS" -eq 0 ] && [ -n "$CTX" ]; then pass "auth login --token checks and keeps the token"; else fail "auth login --token checks and keeps the token"; fi
if [ "$(stat -c %a "$WORK/credentials" 2>/dev/null || stat -f %Lp "$WORK/credentials")" = 600 ]; then pass "the credentials file is private"; else STATUS=0; : >"$WORK/out"; : >"$WORK/err"; fail "the credentials file is private"; fi
check "the stored login is used" 0 'jq:.status == "COMPLETED"' -- workflow get auth-1 -o json
check "config shows the login's context as current" 0 "out:*  $CTX" -- config get-contexts
check "auth status names the context" 0 "out:Current context: $CTX" -- auth status
check "auth logout" 0 "out:Logged out" -- auth logout
check "after logout the engine refuses" 1 "err:Missing authorization header" -- workflow list
unset ORCHER_CREDENTIAL_STORE
kill "$WORKER_PID" 2>/dev/null; WORKER_PID=
check "stop the authenticated engine" 0 - -- server stop --delete-data

echo
echo "$PASSED passed, $FAILED failed"
[ "$FAILED" -eq 0 ]
