//! `ORCHER_SERVER`, the old name of `ORCHER_SERVER_URL`, still reaches
//! every command that takes `--server`, run as a user runs them.

use std::process::{Command, Stdio};

/// Runs the CLI with a context at one address and only `ORCHER_SERVER`
/// naming another.
fn orcher(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_orcher"))
        .args(args)
        .env("ORCHER_CONFIG", dir.join("config.yaml"))
        .env("ORCHER_SERVER", "http://localhost:59992")
        .env_remove("ORCHER_SERVER_URL")
        .env_remove("ORCHER_API_URL")
        .env("ORCHER_CREDENTIAL_STORE", "file")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn with_a_context_elsewhere() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_orcher"))
        .args([
            "config",
            "set-context",
            "default",
            "--server",
            "http://localhost:59991",
        ])
        .env("ORCHER_CONFIG", dir.path().join("config.yaml"))
        .env_remove("ORCHER_SERVER")
        .env_remove("ORCHER_SERVER_URL")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    dir
}

#[test]
fn auth_login_goes_to_the_server_orcher_server_names() {
    let dir = with_a_context_elsewhere();
    let out = orcher(dir.path(), &["auth", "login", "--token"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stdout.contains("Logging in to http://localhost:59992"),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stderr.contains("ORCHER_SERVER is deprecated"), "{stderr}");
}

#[test]
fn set_context_saves_the_server_orcher_server_names() {
    let dir = with_a_context_elsewhere();
    let out = orcher(
        dir.path(),
        &["config", "set-context", "other", "--namespace", "x"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let config = std::fs::read_to_string(dir.path().join("config.yaml")).unwrap();
    assert!(config.contains("http://localhost:59992"), "{config}");
}
