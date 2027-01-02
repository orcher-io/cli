//! The command tree: global options and every command, shared by the binary
//! and by `orcher completion`, which generates completions from it.

use crate::commands;
use crate::types::*;
use clap::{Parser, Subcommand};

/// ORCHER CLI - Workflow orchestration made simple
#[derive(Parser)]
#[command(name = "orcher")]
#[command(version = env!("CARGO_PKG_VERSION"))]
#[command(about = "Command-line interface for ORCHER workflow orchestration platform")]
#[command(
    long_about = "Start, inspect and control ORCHER workflows on a local engine or a \
    self-hosted one."
)]
#[command(after_help = "\
EXAMPLES:
  orcher dev start                       Run a local engine in Docker
  orcher workflow list                   List recent workflow executions
  orcher workflow list -o json | jq .    Machine-readable output for scripting
  orcher workflow get <workflow-id>      Inspect a single workflow
  orcher logs <workflow-id> --follow     Stream a workflow's logs
  orcher workflow cancel <workflow-id>   Cancel a running workflow
  orcher namespace list                  List namespaces

Run 'orcher <command> --help' for command-specific examples.")]
pub struct Cli {
    /// Global configuration file path
    #[arg(long, global = true, env = "ORCHER_CONFIG")]
    pub config: Option<String>,

    /// Specify the context to use
    #[arg(long, global = true, env = "ORCHER_CONTEXT")]
    pub context: Option<String>,

    /// Specify the namespace
    #[arg(short, long, global = true, env = "ORCHER_NAMESPACE")]
    pub namespace: Option<String>,

    /// Output format (table, json, yaml, name)
    #[arg(short, long, global = true, default_value = "table")]
    pub output: String,

    /// Enable verbose logging
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Enable quiet mode (suppress non-essential output)
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Disable colored output
    #[arg(long, global = true)]
    pub no_color: bool,

    /// No longer used: the engine does not use Redis
    #[arg(long, global = true, env = "ORCHER_REDIS_URL", hide = true)]
    pub redis_url: Option<String>,

    /// Server URL (gRPC endpoint) - overrides context config. Also read from
    /// ORCHER_SERVER, deprecated
    #[arg(long, global = true, env = "ORCHER_SERVER_URL")]
    pub server: Option<String>,

    /// REST API URL (the engine's HTTP port) - overrides context config
    #[arg(long, global = true, env = "ORCHER_API_URL")]
    pub api_url: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Create new projects, workflows, or tasks
    #[command(aliases = ["n"])]
    New {
        #[command(subcommand)]
        resource: NewCommands,
    },

    /// Manage workflow executions
    #[command(aliases = ["wf"])]
    Workflow(commands::workflow::WorkflowCommand),

    /// Manage namespaces (admin)
    #[command(aliases = ["ns"])]
    Namespace(commands::namespace::NamespaceCommand),

    /// Issue, list and revoke the engine's API keys
    #[command(name = "api-key", aliases = ["api-keys", "key", "keys"])]
    ApiKey(commands::api_key::ApiKeyCommand),

    /// Perform bulk operations on matching workflows
    Batch(commands::batch::BatchCommand),

    /// Run the engine locally in Docker, and check any engine's health
    Server(commands::server::ServerCommand),

    /// View and manage task queues
    #[command(aliases = ["q"])]
    Queue(commands::queue::QueueCommand),

    /// Check a release against a queue's open runs, and promote it
    #[command(aliases = ["rel"])]
    Release(commands::release::ReleaseCommand),

    /// Show logs for workflows or tasks
    Logs {
        /// Resource type and name (e.g., workflow/my-workflow)
        resource: String,

        /// Follow log output
        #[arg(short = 'f', long = "follow")]
        follow: bool,

        /// Show logs since time/duration
        #[arg(long)]
        since: Option<String>,

        /// Number of lines to show from end
        #[arg(long, default_value = "100")]
        tail: i32,

        /// Show event journal (workflow execution history)
        #[arg(long, conflicts_with = "tasks")]
        journal: bool,

        /// Show task execution details
        #[arg(long, conflicts_with = "journal")]
        tasks: bool,
    },

    /// Check a project builds, or run its workflows end to end
    Test {
        /// Project directory to test
        #[arg(default_value = ".")]
        workflow: String,

        /// Only check that the project builds; run nothing
        #[arg(long)]
        dry_run: bool,

        /// Namespace to test in
        #[arg(short = 'e', long = "env")]
        environment: Option<String>,

        /// Watch for file changes and re-test
        #[arg(short = 'w', long = "watch")]
        watch: bool,
    },

    /// Run a workflow on the orchestrator
    #[command(after_help = "\
EXAMPLES:
  orcher run my-workflow                         Run a registered workflow
  orcher run my-workflow -p key=value            Pass a parameter
  orcher run my-workflow -e staging -p n=5       Namespace + parameters")]
    Run {
        /// Workflow file or name
        workflow: String,

        /// Namespace to run in
        #[arg(short = 'e', long = "env")]
        environment: Option<String>,

        /// Parameters to pass to workflow
        #[arg(short = 'p', long = "param")]
        params: Vec<String>,
    },

    /// Manage CLI configuration
    Config {
        #[command(subcommand)]
        action: ConfigCommands,
    },

    /// Log in to an engine that requires an API key
    Auth {
        #[command(subcommand)]
        action: AuthCommands,
    },

    /// Show status of resources
    Status {
        /// Resource type (optional)
        resource_type: Option<String>,

        /// Show all resources
        #[arg(short = 'A', long = "all")]
        all: bool,
    },

    /// Run a local engine in Docker: the quick local loop
    #[command(name = "dev")]
    Development {
        #[command(subcommand)]
        action: DevCommands,
    },

    /// Generate shell completion scripts
    Completion {
        /// Shell to generate completions for (bash, zsh, fish, powershell, elvish)
        shell: Option<String>,
    },
}

/// The address in `ORCHER_SERVER`, the name read before, when neither
/// `ORCHER_SERVER_URL` nor `--server` gives one. `main` copies it into
/// `ORCHER_SERVER_URL` before the arguments are parsed, so every `--server`
/// of every command (the global one, `auth login`'s, `config set-context`'s)
/// honours the old name as it did.
pub fn deprecated_server_env(
    args: &[String],
    env: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let set = |name: &str| env(name).filter(|s| !s.trim().is_empty());
    let flag = args
        .iter()
        .any(|a| a == "--server" || a.starts_with("--server="));
    if flag || set(crate::constants::SERVER_URL_ENV).is_some() {
        return None;
    }
    set(crate::constants::DEPRECATED_SERVER_URL_ENV)
}

/// Says that `ORCHER_SERVER` is deprecated, on stderr.
pub fn warn_deprecated_server_env() {
    eprintln!(
        "{}",
        console::style(
            "warning: ORCHER_SERVER is deprecated and will stop being read: set ORCHER_SERVER_URL instead"
        )
        .yellow()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(vars: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn orcher_server_is_read_when_nothing_newer_is_set() {
        assert_eq!(
            deprecated_server_env(&[], env(&[("ORCHER_SERVER", "http://old:1")])),
            Some("http://old:1".to_string())
        );
        assert_eq!(deprecated_server_env(&[], env(&[])), None);
    }

    #[test]
    fn orcher_server_url_and_the_flag_win_over_orcher_server() {
        let both = env(&[
            ("ORCHER_SERVER", "http://old:1"),
            ("ORCHER_SERVER_URL", "http://new:2"),
        ]);
        assert_eq!(deprecated_server_env(&[], both), None);
        let old = env(&[("ORCHER_SERVER", "http://old:1")]);
        for flag in [
            &["--server", "http://flag:3"][..],
            &["--server=http://flag:3"][..],
        ] {
            let args: Vec<String> = flag.iter().map(|s| s.to_string()).collect();
            assert_eq!(deprecated_server_env(&args, &old), None);
        }
    }
    use clap::CommandFactory;

    /// `namespace create` sends a retention period only when one is given,
    /// so the engine's own period applies otherwise; `update -r 0` returns a
    /// namespace to the engine's period.
    #[test]
    fn the_command_tree_is_valid() {
        Cli::command().debug_assert();
    }

    /// Help does not name ORCHER Cloud, which is not available; it lists
    /// `auth`, whose API-key login works against any engine.
    #[test]
    fn help_offers_auth_but_not_cloud() {
        let help = Cli::command().render_long_help().to_string();
        assert!(!help.to_lowercase().contains("cloud"), "{help}");
        assert!(
            help.lines().any(|l| l.trim_start().starts_with("auth ")),
            "{help}"
        );
    }

    /// `auth login` offers an API key only: password and device login need
    /// a hosted gateway, so they are hidden, though they still parse.
    #[test]
    fn auth_login_help_offers_only_the_token() {
        let mut cmd = Cli::command();
        let login = cmd
            .find_subcommand_mut("auth")
            .and_then(|a| a.find_subcommand_mut("login"))
            .unwrap();
        let help = login.render_long_help().to_string();
        assert!(help.contains("--token"), "{help}");
        assert!(help.contains("--server"), "{help}");
        for hidden in ["--password", "--device", "--provider", "--username"] {
            assert!(!help.contains(hidden), "{hidden} in {help}");
        }
        assert!(!help.to_lowercase().contains("cloud"), "{help}");

        for args in [
            &["orcher", "auth", "login"][..],
            &["orcher", "auth", "login", "--token"],
            &["orcher", "auth", "login", "--password", "-u", "ada"],
            &[
                "orcher",
                "auth",
                "login",
                "--device",
                "--provider",
                "github",
            ],
        ] {
            let parsed = Cli::try_parse_from(args).unwrap();
            assert!(matches!(parsed.command, Commands::Auth { .. }));
        }
        assert!(Cli::try_parse_from(["orcher", "auth", "login", "--token", "--device"]).is_err());
    }

    /// A subcommand flag sharing an id with a global one parses as the wrong
    /// type and panics once the global is set: `server start --config` did.
    #[test]
    fn global_flags_and_subcommand_flags_do_not_collide() {
        let parsed = Cli::try_parse_from([
            "orcher",
            "--config",
            "/tmp/cli.yaml",
            "server",
            "start",
            "--engine-config",
            "/tmp/engine.toml",
        ]);
        assert!(parsed.is_ok());

        // `new workflow` once had an `output` field, which took the global
        // --output's value ("table") as the file to write.
        let parsed = Cli::try_parse_from(["orcher", "new", "workflow", "ship-order"]).unwrap();
        match parsed.command {
            Commands::New {
                resource: NewCommands::Workflow { file, .. },
            } => assert_eq!(file, None),
            _ => panic!("parsed as another command"),
        }
    }

    /// `workflow start` sends an id reuse policy only when one is given,
    /// so the engine's default applies otherwise, and only with an --id.
    #[test]
    fn workflow_start_sends_an_id_reuse_policy_only_when_given() {
        use commands::workflow::{IdReuse, WorkflowCommands};

        let reuse = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
            Commands::Workflow(wf) => match wf.action {
                WorkflowCommands::Start { id_reuse, .. } => id_reuse,
                _ => panic!("parsed as another workflow command"),
            },
            _ => panic!("parsed as another command"),
        };
        assert_eq!(
            reuse(&["orcher", "workflow", "start", "order", "--id", "order-42"]),
            None
        );
        assert_eq!(
            reuse(&[
                "orcher",
                "workflow",
                "start",
                "order",
                "--id",
                "order-42",
                "--id-reuse",
                "allow-duplicate-failed-only",
            ]),
            Some(IdReuse::AllowDuplicateFailedOnly)
        );
        assert_eq!(
            IdReuse::AllowDuplicateFailedOnly.to_proto(),
            orcher_proto::orcher::v1::WorkflowIdReusePolicy::AllowDuplicateFailedOnly
        );
        assert!(Cli::try_parse_from([
            "orcher",
            "workflow",
            "start",
            "order",
            "--id-reuse",
            "allow-duplicate",
        ])
        .is_err());
    }

    /// `namespace create` sends a retention period only when one is given,
    /// so the engine's own period applies otherwise; `update -r 0` returns a
    /// namespace to the engine's period.
    #[test]
    fn namespace_retention_days_is_sent_only_when_given() {
        use commands::namespace::NamespaceCommands;

        let retention = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
            Commands::Namespace(ns) => match ns.action {
                NamespaceCommands::Create { retention_days, .. }
                | NamespaceCommands::Update { retention_days, .. } => retention_days,
                _ => panic!("parsed as another namespace command"),
            },
            _ => panic!("parsed as another command"),
        };
        assert_eq!(
            retention(&["orcher", "namespace", "create", "orders"]),
            None
        );
        assert_eq!(
            retention(&["orcher", "namespace", "create", "orders", "-r", "30"]),
            Some(30)
        );
        assert_eq!(
            retention(&["orcher", "namespace", "update", "orders", "-r", "0"]),
            Some(0)
        );
        assert!(
            Cli::try_parse_from(["orcher", "namespace", "create", "orders", "-r", "0"]).is_err()
        );
        assert!(
            Cli::try_parse_from(["orcher", "namespace", "update", "orders", "-r", "-1"]).is_err()
        );
    }

    /// `batch start --namespace` is the global flag, so a batch without it
    /// takes the context's namespace like every other command, not `default`.
    #[test]
    fn batch_namespace_is_the_global_flag() {
        let parsed = Cli::try_parse_from([
            "orcher",
            "batch",
            "start",
            "--operation",
            "cancel",
            "--namespace",
            "shop",
        ])
        .unwrap();
        assert_eq!(parsed.namespace.as_deref(), Some("shop"));
        let parsed =
            Cli::try_parse_from(["orcher", "batch", "start", "--operation", "cancel"]).unwrap();
        assert_eq!(parsed.namespace, None);
    }

    /// A query can't be narrowed by --type or --status, which it would drop.
    #[test]
    fn a_query_refuses_type_and_status() {
        for extra in [["--type", "orders"], ["--status", "failed"]] {
            let mut args = vec!["orcher", "workflow", "list", "--query", "status = 'failed'"];
            args.extend(extra);
            assert!(Cli::try_parse_from(args).is_err(), "{extra:?}");
        }
        assert!(Cli::try_parse_from(["orcher", "workflow", "list", "--type", "orders"]).is_ok());
    }
}
