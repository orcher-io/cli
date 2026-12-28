//! Credentials where the machine has no keychain: a server, a container, CI.
//!
//! In a file of its own, because the keychain is looked up once per process.
#![cfg(target_os = "linux")]

use orcher_cli::secure_storage::SecureStorage;
use std::os::unix::fs::PermissionsExt;

#[test]
fn credentials_go_to_the_file_when_there_is_no_keychain() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("ORCHER_CONFIG", dir.path().join("config.yaml"));
    std::env::remove_var("ORCHER_CREDENTIAL_STORE");
    std::env::set_var(
        "DBUS_SESSION_BUS_ADDRESS",
        format!("unix:path={}", dir.path().join("no-bus").display()),
    );

    let storage = SecureStorage::new("cloud").unwrap();
    storage.store_token("access-1").unwrap();
    assert_eq!(storage.get_token().unwrap().as_deref(), Some("access-1"));

    let file = dir.path().join("credentials");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "only the owner may read credentials");

    storage.delete_token().unwrap();
    assert_eq!(storage.get_token().unwrap(), None);
}
