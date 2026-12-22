//! `orcher release` — check a release against a task queue's open runs,
//! promote it, and say how open runs move to it.
//!
//! A run binds to the release (worker version id) that first activated it.
//! Before new code takes over a queue, `orcher release check` asks the new
//! release's workers to replay each open run bound to another release,
//! without running anything, and reports a verdict per run: replays,
//! diverged (where and why), failed, or ended. `orcher release promote` then
//! makes the release the queue's current one, so new runs bind to it. It
//! refuses while the latest check is missing, unfinished or unsafe, unless
//! forced.
//!
//! Open runs on older releases then move by the queue's move policy
//! (`orcher release policy`): under `checked`, the default, a run moves at
//! its next activation if the current release's code replays its history,
//! and stays on its own release for good if not; under `pinned` none move;
//! under `manual`, `orcher release move` moves the runs a finished check
//! found replay.

use std::time::{Duration, Instant};

use crate::error::{CliError, Result};
use crate::render;
use crate::utils::GlobalConfig;
use clap::{Args, Subcommand};
use console::style;
use orcher_proto::{GetMovePolicyResponse, MovePolicy, ReleaseCheck, ReleaseRunVerdict};
use serde_json::json;

/// Release management command
#[derive(Args)]
pub struct ReleaseCommand {
    #[command(subcommand)]
    pub action: ReleaseCommands,
}

#[derive(Subcommand)]
pub enum ReleaseCommands {
    /// Check whether a release can take over a queue's open runs
    #[command(after_help = "\
Workers of the release must be running, with an SDK that answers verify
activations. They replay each open run bound to another release without
running anything, and the engine keeps one verdict per run.

EXAMPLES:
  orcher release check v2 -Q orders              Check every open run, wait for the verdicts
  orcher release check v2 -Q orders --sample 50  Check 50 runs picked at random
  orcher release check v2 -Q orders --no-wait    Start the check and return

Exits non-zero when a run diverges or fails, or the check does not finish
in time.")]
    Check {
        /// The release (worker version id) to check
        version: String,

        /// Task queue whose open runs are checked
        #[arg(short = 'Q', long = "queue")]
        queue: String,

        /// Check this many runs, picked at random, instead of all of them
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        sample: Option<u32>,

        /// Start the check and return without waiting for the verdicts
        #[arg(long)]
        no_wait: bool,

        /// How long to wait for the verdicts, in seconds
        #[arg(long, default_value = "600")]
        timeout: u64,
    },

    /// Show the latest check of a release
    #[command(aliases = ["status", "show"])]
    Report {
        /// The release (worker version id)
        version: String,

        /// Task queue the release was checked on
        #[arg(short = 'Q', long = "queue")]
        queue: String,
    },

    /// Make a release the one new runs on a queue bind to
    #[command(after_help = "\
Open runs bound to another release then move as the queue's move policy
says (see orcher release policy): by default, each at its next activation
if this release's code replays it. Promotion is refused while the
release's latest check is missing, unfinished, or found a run that diverges
or fails; --force promotes anyway.

EXAMPLES:
  orcher release check v2 -Q orders && orcher release promote v2 -Q orders")]
    Promote {
        /// The release (worker version id) to promote
        version: String,

        /// Task queue to promote it on
        #[arg(short = 'Q', long = "queue")]
        queue: String,

        /// Promote even without a safe, finished check
        #[arg(short = 'f', long)]
        force: bool,
    },

    /// Show the release new runs on a queue bind to
    Current {
        /// Task queue
        #[arg(short = 'Q', long = "queue")]
        queue: String,

        /// Clear it, so any release may take new work
        #[arg(long)]
        clear: bool,
    },

    /// Show or set how open runs move to a queue's current release
    #[command(after_help = "\
POLICIES:
  checked  A run moves at its next activation if the current release's code
           replays its history; one that does not stays on its own release
           for good (the default)
  pinned   Runs finish on the release that started them
  manual   Only orcher release move moves runs

A workflow type's policy, set with --type, overrides its queue's.

EXAMPLES:
  orcher release policy -Q orders                          Show the policies
  orcher release policy -Q orders pinned                   Pin the queue's runs
  orcher release policy -Q orders --type refund checked    Let refunds move
  orcher release policy -Q orders --type refund --clear    Refunds follow the queue")]
    Policy {
        /// Task queue
        #[arg(short = 'Q', long = "queue")]
        queue: String,

        /// A workflow type, to set its own policy instead of the queue's
        #[arg(short = 't', long = "type")]
        workflow_type: Option<String>,

        /// The policy to set; omit to show the policies
        #[arg(value_enum, conflicts_with = "clear")]
        policy: Option<MovePolicyArg>,

        /// Clear the workflow type's policy, so its queue's applies
        #[arg(long, requires = "workflow_type")]
        clear: bool,
    },

    /// Move open runs to a release now, as a finished check allows
    #[command(after_help = "\
Moves every open run on the queue that the release's latest check found
replays, if its history has not grown since: those are proven to move. A
run that grew is left for its next activation, or for a new check. Meant
for the manual policy, to move runs in waves.

EXAMPLES:
  orcher release check v2 -Q orders && orcher release move v2 -Q orders")]
    Move {
        /// The release (worker version id) to move runs to
        version: String,

        /// Task queue whose runs move
        #[arg(short = 'Q', long = "queue")]
        queue: String,
    },
}

/// A move policy, as it is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum MovePolicyArg {
    /// Move a run whose history the current release's code replays
    Checked,
    /// Finish every run on the release that started it
    Pinned,
    /// Move runs only with orcher release move
    Manual,
}

impl From<MovePolicyArg> for MovePolicy {
    fn from(policy: MovePolicyArg) -> Self {
        match policy {
            MovePolicyArg::Checked => MovePolicy::Checked,
            MovePolicyArg::Pinned => MovePolicy::Pinned,
            MovePolicyArg::Manual => MovePolicy::Manual,
        }
    }
}

/// Execute a release command
pub async fn execute(cmd: ReleaseCommand, global_config: &GlobalConfig) -> Result<()> {
    match cmd.action {
        ReleaseCommands::Check {
            version,
            queue,
            sample,
            no_wait,
            timeout,
        } => {
            check(
                &version,
                &queue,
                sample,
                (!no_wait).then(|| Duration::from_secs(timeout)),
                global_config,
            )
            .await
        }
        ReleaseCommands::Report { version, queue } => report(&version, &queue, global_config).await,
        ReleaseCommands::Promote {
            version,
            queue,
            force,
        } => promote(&version, &queue, force, global_config).await,
        ReleaseCommands::Current { queue, clear } => current(&queue, clear, global_config).await,
        ReleaseCommands::Policy {
            queue,
            workflow_type,
            policy,
            clear,
        } => {
            let set = match (policy, clear) {
                (Some(policy), _) => Some(policy.into()),
                (None, true) => Some(MovePolicy::Unspecified),
                (None, false) => None,
            };
            move_policy(&queue, workflow_type.as_deref(), set, global_config).await
        }
        ReleaseCommands::Move { version, queue } => {
            move_runs(&version, &queue, global_config).await
        }
    }
}

async fn move_policy(
    queue: &str,
    workflow_type: Option<&str>,
    set: Option<MovePolicy>,
    global_config: &GlobalConfig,
) -> Result<()> {
    let mut client = crate::client::connection::connect_grpc(global_config).await?;
    let policies = match set {
        Some(policy) => client.set_move_policy(queue, workflow_type, policy).await?,
        None => client.get_move_policy(queue).await?,
    };
    if global_config.is_structured_output() {
        return print_structured(&policies_json(queue, &policies), global_config);
    }
    if !global_config.quiet {
        print!("{}", render_policies(queue, &policies));
    }
    Ok(())
}

async fn move_runs(version: &str, queue: &str, global_config: &GlobalConfig) -> Result<()> {
    let mut client = crate::client::connection::connect_grpc(global_config).await?;
    let moved = client
        .move_runs(queue, version)
        .await
        .map_err(|e| match e {
            CliError::Api { status, .. } if status == tonic::Code::FailedPrecondition as u16 => {
                CliError::validation(
                    format!(
                        "no finished check of {version} on {queue} to move runs by: run orcher \
                     release check {version} -Q {queue}"
                    ),
                    Vec::new(),
                )
            }
            other => other,
        })?;
    if global_config.is_structured_output() {
        return print_structured(
            &json!({
                "taskQueue": queue,
                "versionId": version,
                "moved": moved.moved,
                "changedSinceCheck": moved.changed_since_check,
            }),
            global_config,
        );
    }
    println!(
        "{} {} run{} to {} on {}",
        style("Moved").green().bold(),
        moved.moved,
        if moved.moved == 1 { "" } else { "s" },
        style(version).bold(),
        style(queue).bold(),
    );
    if moved.changed_since_check > 0 {
        println!(
            "  {} {} run(s) the check found replay have grown since: check again to move them",
            style("Note:").yellow(),
            moved.changed_since_check,
        );
    }
    Ok(())
}

fn policy_name(policy: MovePolicy) -> &'static str {
    match policy {
        MovePolicy::Unspecified | MovePolicy::Checked => "checked",
        MovePolicy::Pinned => "pinned",
        MovePolicy::Manual => "manual",
    }
}

/// The workflow types that override the queue's policy, by name.
fn overrides(policies: &GetMovePolicyResponse) -> Vec<(&str, MovePolicy)> {
    let mut types: Vec<_> = policies
        .workflow_types
        .iter()
        .map(|(name, policy)| {
            (
                name.as_str(),
                MovePolicy::try_from(*policy).unwrap_or_default(),
            )
        })
        .collect();
    types.sort_by_key(|(name, _)| *name);
    types
}

/// The policies, for `-o json|yaml`.
fn policies_json(queue: &str, policies: &GetMovePolicyResponse) -> serde_json::Value {
    json!({
        "taskQueue": queue,
        "policy": policy_name(policies.policy()),
        "workflowTypes": overrides(policies)
            .into_iter()
            .map(|(name, policy)| (name.to_string(), json!(policy_name(policy))))
            .collect::<serde_json::Map<_, _>>(),
    })
}

/// The policies as a person reads them.
fn render_policies(queue: &str, policies: &GetMovePolicyResponse) -> String {
    let mut out = format!(
        "Queue {}: {}\n",
        style(queue).bold(),
        style(policy_name(policies.policy())).bold()
    );
    for (name, policy) in overrides(policies) {
        out.push_str(&format!("  {name}: {}\n", policy_name(policy)));
    }
    out
}

/// How often a waiting check reads the verdicts again.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

async fn check(
    version: &str,
    queue: &str,
    sample: Option<u32>,
    wait: Option<Duration>,
    global_config: &GlobalConfig,
) -> Result<()> {
    let mut client = crate::client::connection::connect_grpc(global_config).await?;
    let started = client.start_release_check(queue, version, sample).await?;
    let human = !global_config.is_structured_output() && !global_config.quiet;
    if human {
        println!(
            "{} release {} against {} open run{} on queue {}",
            style("Checking").cyan().bold(),
            style(version).bold(),
            started.runs,
            if started.runs == 1 { "" } else { "s" },
            style(queue).bold(),
        );
    }
    let Some(wait) = wait else {
        if human {
            println!("Read the verdicts with: orcher release report {version} -Q {queue}");
        }
        if global_config.is_structured_output() {
            print_structured(
                &json!({ "checkId": started.check_id, "runs": started.runs }),
                global_config,
            )?;
        }
        return Ok(());
    };

    let deadline = Instant::now() + wait;
    let mut last_judged = None;
    let check = loop {
        let check = client
            .get_release_check(queue, version)
            .await?
            .ok_or_else(|| CliError::internal("the check just started is not there"))?;
        if check.complete || Instant::now() >= deadline {
            break check;
        }
        let total = check.runs.len();
        let judged = total - pending(&check) as usize;
        if human && last_judged != Some(judged) {
            println!("  {judged}/{total} judged");
            last_judged = Some(judged);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    show(&check, global_config)?;
    if !check.complete {
        return Err(CliError::Timeout {
            operation: format!(
                "release check of {version}: {} run(s) not judged. Are workers of {version} \
                 running on {queue}, with an SDK that answers verify activations? \
                 Follow it with: orcher release report {version} -Q {queue}",
                pending(&check)
            ),
            duration: wait,
        });
    }
    if !check.safe {
        return Err(unsafe_error(version, &check));
    }
    Ok(())
}

async fn report(version: &str, queue: &str, global_config: &GlobalConfig) -> Result<()> {
    let mut client = crate::client::connection::connect_grpc(global_config).await?;
    let check = client
        .get_release_check(queue, version)
        .await?
        .ok_or_else(|| never_checked(version, queue))?;
    show(&check, global_config)
}

async fn promote(
    version: &str,
    queue: &str,
    force: bool,
    global_config: &GlobalConfig,
) -> Result<()> {
    let mut client = crate::client::connection::connect_grpc(global_config).await?;
    let check = client.get_release_check(queue, version).await?;
    let blockers = promotion_blockers(version, queue, check.as_ref());
    if !blockers.is_empty() {
        if !force {
            return Err(CliError::validation(
                format!(
                    "not promoting {version} on {queue}: {} (--force promotes anyway)",
                    blockers.join("; ")
                ),
                blockers,
            ));
        }
        for blocker in &blockers {
            eprintln!("{} {blocker}", style("Warning:").yellow().bold());
        }
    }
    let current = client.set_current_release(queue, Some(version)).await?;
    if global_config.is_structured_output() {
        return print_structured(
            &json!({ "taskQueue": queue, "currentVersionId": current }),
            global_config,
        );
    }
    println!(
        "{} {} is the current release on {}: new runs bind to it",
        style("Promoted").green().bold(),
        style(version).bold(),
        style(queue).bold(),
    );
    if let Some(check) = &check {
        for line in old_branch_notes(check) {
            println!("{line}");
        }
    }
    Ok(())
}

async fn current(queue: &str, clear: bool, global_config: &GlobalConfig) -> Result<()> {
    let mut client = crate::client::connection::connect_grpc(global_config).await?;
    let current = if clear {
        client.set_current_release(queue, None).await?
    } else {
        client.get_current_release(queue).await?
    };
    if global_config.is_structured_output() {
        return print_structured(
            &json!({ "taskQueue": queue, "currentVersionId": current }),
            global_config,
        );
    }
    match current {
        Some(version) => println!("{version}"),
        None if global_config.quiet => {}
        None => println!(
            "{}",
            style("No current release: any release may take new work").dim()
        ),
    }
    Ok(())
}

/// Why `version` should not be promoted on `queue` yet, given its latest
/// check; empty when nothing stands in the way.
fn promotion_blockers(version: &str, queue: &str, check: Option<&ReleaseCheck>) -> Vec<String> {
    let Some(check) = check else {
        return vec![format!(
            "{version} was never checked on {queue}: run orcher release check {version} -Q {queue}"
        )];
    };
    let mut blockers = Vec::new();
    if !check.complete {
        blockers.push(format!(
            "the latest check has {} run(s) not judged yet",
            pending(check)
        ));
    }
    let counts = check.counts.unwrap_or_default();
    if counts.diverged > 0 {
        blockers.push(format!(
            "{} run(s) diverge on {version}: they cannot move to it",
            counts.diverged
        ));
    }
    if counts.failed > 0 {
        blockers.push(format!(
            "{} run(s) could not be judged on {version}",
            counts.failed
        ));
    }
    blockers
}

/// What promoting means for the patches some runs still take the old branch
/// of: that code must stay until those runs finish.
fn old_branch_notes(check: &ReleaseCheck) -> Vec<String> {
    check
        .old_branches
        .iter()
        .map(|patch| {
            format!(
                "  {} {} run(s) take the old branch of patch {}: keep it until they finish",
                style("Note:").yellow(),
                patch.runs,
                style(&patch.patch_id).bold(),
            )
        })
        .collect()
}

fn pending(check: &ReleaseCheck) -> u32 {
    check.counts.as_ref().map_or(0, |counts| counts.pending)
}

fn never_checked(version: &str, queue: &str) -> CliError {
    CliError::NotFound {
        resource_type: "release check".to_string(),
        name: format!(
            "{version} on {queue} (start one with: orcher release check {version} -Q {queue})"
        ),
        namespace: None,
    }
}

fn unsafe_error(version: &str, check: &ReleaseCheck) -> CliError {
    let counts = check.counts.unwrap_or_default();
    CliError::validation(
        format!(
            "{version} cannot take over every open run: {} diverged, {} failed",
            counts.diverged, counts.failed
        ),
        Vec::new(),
    )
}

fn print_structured(value: &serde_json::Value, global_config: &GlobalConfig) -> Result<()> {
    if let Some(rendered) = render::structured(&global_config.output_format, value) {
        println!("{}", rendered?);
    }
    Ok(())
}

fn verdict_name(verdict: ReleaseRunVerdict) -> &'static str {
    match verdict {
        ReleaseRunVerdict::Unspecified => "pending",
        ReleaseRunVerdict::Replays => "replays",
        ReleaseRunVerdict::Diverged => "diverged",
        ReleaseRunVerdict::Failed => "failed",
        ReleaseRunVerdict::Ended => "ended",
    }
}

/// The check, for `-o json|yaml`.
fn check_json(check: &ReleaseCheck) -> serde_json::Value {
    let counts = check.counts.unwrap_or_default();
    let divergence = |d: Option<&orcher_proto::ReplayDiverged>| {
        d.map(|d| {
            json!({
                "kind": d.kind,
                "stepId": d.step_id,
                "entryId": d.entry_id,
                "description": d.description,
                "expected": d.expected,
                "actual": d.actual,
            })
        })
    };
    json!({
        "checkId": check.check_id,
        "namespace": check.namespace,
        "taskQueue": check.task_queue,
        "versionId": check.version_id,
        "createdAt": check.created_at.as_ref().map(|t| t.seconds),
        "complete": check.complete,
        "safe": check.safe,
        "counts": {
            "replays": counts.replays,
            "diverged": counts.diverged,
            "failed": counts.failed,
            "ended": counts.ended,
            "pending": counts.pending,
        },
        "divergences": check.divergences.iter().map(|group| json!({
            "workflowType": group.workflow_type,
            "divergence": divergence(group.divergence.as_ref()),
            "runs": group.runs,
            "exampleExecutionIds": group.example_execution_ids,
        })).collect::<Vec<_>>(),
        "oldBranches": check.old_branches.iter().map(|patch| json!({
            "patchId": patch.patch_id,
            "runs": patch.runs,
        })).collect::<Vec<_>>(),
        "runs": check.runs.iter().map(|run| json!({
            "executionId": run.execution_id,
            "workflowId": run.workflow_id,
            "workflowType": run.workflow_type,
            "boundVersionId": run.bound_version_id,
            "verdict": verdict_name(run.verdict()),
            "oldBranchPatches": run.old_branch_patches,
            "divergence": divergence(run.divergence.as_ref()),
            "failure": (!run.failure.is_empty()).then_some(&run.failure),
        })).collect::<Vec<_>>(),
    })
}

fn show(check: &ReleaseCheck, global_config: &GlobalConfig) -> Result<()> {
    if global_config.is_structured_output() {
        return print_structured(&check_json(check), global_config);
    }
    print!("{}", render_check(check));
    Ok(())
}

/// The check as a person reads it.
fn render_check(check: &ReleaseCheck) -> String {
    let mut out = String::new();
    let counts = check.counts.unwrap_or_default();
    out.push_str(&format!(
        "\nRelease {} on queue {} (check {}, started {})\n\n",
        style(&check.version_id).bold(),
        style(&check.task_queue).bold(),
        render::short_id(&check.check_id),
        render::relative_time(check.created_at.as_ref().map(|t| t.seconds)),
    ));
    out.push_str(&format!(
        "  {} replay   {} diverged   {} failed   {} ended   {} pending\n",
        style(counts.replays).green().bold(),
        style(counts.diverged).red().bold(),
        style(counts.failed).red().bold(),
        style(counts.ended).dim(),
        style(counts.pending).yellow(),
    ));

    if !check.divergences.is_empty() {
        out.push_str(&format!("\n{}\n", style("Diverged").red().bold()));
        let rows = check
            .divergences
            .iter()
            .map(|group| {
                let d = group.divergence.clone().unwrap_or_default();
                vec![
                    group.workflow_type.clone(),
                    group.runs.to_string(),
                    render::or_dash(&d.kind),
                    render::or_dash(&d.step_id),
                    render::or_dash(&d.expected),
                    render::or_dash(&d.actual),
                ]
            })
            .collect();
        out.push_str(&render::table(
            &["TYPE", "RUNS", "KIND", "STEP", "EXPECTED", "ACTUAL"],
            rows,
        ));
        out.push('\n');
        for group in &check.divergences {
            let d = group.divergence.clone().unwrap_or_default();
            out.push_str(&format!(
                "\n  {} at {}: {}\n    e.g. {}\n",
                style(&group.workflow_type).bold(),
                render::or_dash(&d.step_id),
                render::or_dash(&d.description),
                group.example_execution_ids.join(", ")
            ));
        }
    }

    let failed: Vec<_> = check
        .runs
        .iter()
        .filter(|run| run.verdict() == ReleaseRunVerdict::Failed)
        .collect();
    if !failed.is_empty() {
        out.push_str(&format!(
            "\n{}\n",
            style("Could not be judged").red().bold()
        ));
        for run in failed {
            out.push_str(&format!(
                "  {} ({}): {}\n",
                run.execution_id,
                run.workflow_type,
                render::or_dash(&run.failure)
            ));
        }
    }

    if !check.old_branches.is_empty() {
        out.push_str(&format!("\n{}\n", style("Old branches still taken").bold()));
        let rows = check
            .old_branches
            .iter()
            .map(|patch| vec![patch.patch_id.clone(), patch.runs.to_string()])
            .collect();
        out.push_str(&render::table(&["PATCH", "RUNS"], rows));
        out.push('\n');
    }

    let verdict = if !check.complete {
        style("not finished: some runs are not judged yet".to_string()).yellow()
    } else if check.safe {
        style(format!(
            "safe: every open run replays on {}",
            check.version_id
        ))
        .green()
    } else {
        style(format!(
            "not safe: some runs cannot move to {}",
            check.version_id
        ))
        .red()
    };
    out.push_str(&format!(
        "\n{} {}\n",
        style("Result:").bold(),
        verdict.bold()
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use orcher_proto::{
        DivergenceGroup, OldBranchUse, ReleaseCheckCounts, ReleaseCheckRun, ReplayDiverged,
    };

    fn check(counts: ReleaseCheckCounts) -> ReleaseCheck {
        let complete = counts.pending == 0;
        let safe = complete && counts.diverged == 0 && counts.failed == 0;
        ReleaseCheck {
            check_id: "0f8fad5b-d9cb-469f-a165-70867728950e".into(),
            task_queue: "orders".into(),
            version_id: "v2".into(),
            complete,
            safe,
            counts: Some(counts),
            ..Default::default()
        }
    }

    #[test]
    fn move_policies_show_the_queue_and_its_overrides() {
        let policies = GetMovePolicyResponse {
            policy: MovePolicy::Pinned as i32,
            workflow_types: [
                ("refund".to_string(), MovePolicy::Checked as i32),
                ("audit".to_string(), MovePolicy::Manual as i32),
            ]
            .into_iter()
            .collect(),
        };
        let json = policies_json("orders", &policies);
        assert_eq!(json["policy"], "pinned");
        assert_eq!(json["workflowTypes"]["refund"], "checked");
        assert_eq!(json["workflowTypes"]["audit"], "manual");

        console::set_colors_enabled(false);
        let text = render_policies("orders", &policies);
        assert_eq!(
            text,
            "Queue orders: pinned\n  audit: manual\n  refund: checked\n"
        );
    }

    #[test]
    fn a_policy_is_typed_by_name() {
        use clap::Parser;
        #[derive(Parser)]
        struct Cli {
            #[command(subcommand)]
            action: ReleaseCommands,
        }
        let parsed = Cli::try_parse_from([
            "release", "policy", "-Q", "orders", "--type", "refund", "manual",
        ])
        .unwrap();
        match parsed.action {
            ReleaseCommands::Policy {
                queue,
                workflow_type,
                policy,
                clear,
            } => {
                assert_eq!(queue, "orders");
                assert_eq!(workflow_type.as_deref(), Some("refund"));
                assert_eq!(policy, Some(MovePolicyArg::Manual));
                assert!(!clear);
            }
            _ => panic!("not a policy command"),
        }
        assert!(
            Cli::try_parse_from(["release", "policy", "-Q", "orders", "--clear"]).is_err(),
            "only a workflow type's policy is cleared"
        );
        assert!(Cli::try_parse_from([
            "release", "policy", "-Q", "orders", "pinned", "--type", "x", "--clear"
        ])
        .is_err());
    }

    #[test]
    fn a_release_never_checked_is_not_promoted() {
        let blockers = promotion_blockers("v2", "orders", None);
        assert_eq!(blockers.len(), 1);
        assert!(blockers[0].contains("orcher release check v2 -Q orders"));
    }

    #[test]
    fn a_safe_finished_check_lets_a_release_be_promoted() {
        let check = check(ReleaseCheckCounts {
            replays: 3,
            ended: 1,
            ..Default::default()
        });
        assert!(promotion_blockers("v2", "orders", Some(&check)).is_empty());
    }

    #[test]
    fn an_unfinished_or_unsafe_check_blocks_promotion() {
        let check = check(ReleaseCheckCounts {
            replays: 1,
            diverged: 2,
            failed: 1,
            pending: 4,
            ..Default::default()
        });
        let blockers = promotion_blockers("v2", "orders", Some(&check));
        assert_eq!(blockers.len(), 3, "{blockers:?}");
        assert!(blockers[0].contains("4 run(s) not judged"));
        assert!(blockers[1].contains("2 run(s) diverge"));
        assert!(blockers[2].contains("1 run(s) could not be judged"));
    }

    #[test]
    fn the_report_shows_where_runs_diverge_and_the_old_branches_taken() {
        console::set_colors_enabled(false);
        let mut check = check(ReleaseCheckCounts {
            replays: 5,
            diverged: 2,
            ..Default::default()
        });
        check.divergences = vec![DivergenceGroup {
            workflow_type: "order".into(),
            divergence: Some(ReplayDiverged {
                kind: "task type".into(),
                step_id: "3".into(),
                entry_id: 7,
                description: "the code schedules a different task".into(),
                expected: "charge".into(),
                actual: "reserve".into(),
            }),
            runs: 2,
            example_execution_ids: vec!["run-a".into(), "run-b".into()],
        }];
        check.old_branches = vec![OldBranchUse {
            patch_id: "new-pricing".into(),
            runs: 4,
        }];
        let text = render_check(&check);
        assert!(text.contains("5 replay   2 diverged"), "{text}");
        assert!(text.contains("charge"));
        assert!(text.contains("reserve"));
        assert!(text.contains("order at 3: the code schedules a different task"));
        assert!(text.contains("e.g. run-a, run-b"));
        assert!(text.contains("new-pricing"));
        assert!(text.contains("not safe"));
    }

    #[test]
    fn the_report_names_runs_that_could_not_be_judged() {
        console::set_colors_enabled(false);
        let mut check = check(ReleaseCheckCounts {
            failed: 1,
            ..Default::default()
        });
        check.runs = vec![ReleaseCheckRun {
            execution_id: "run-c".into(),
            workflow_type: "order".into(),
            verdict: ReleaseRunVerdict::Failed as i32,
            failure: "workflow type order is not registered".into(),
            ..Default::default()
        }];
        let text = render_check(&check);
        assert!(text.contains("run-c (order): workflow type order is not registered"));
        let json = check_json(&check);
        assert_eq!(json["runs"][0]["verdict"], "failed");
        assert_eq!(json["safe"], false);
    }
}
