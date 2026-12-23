//! Keeps credentials off unencrypted connections.
//!
//! An address without a scheme means TLS, unless it is this machine's own.
//! A credential goes over `http://` only to this machine, or anywhere when
//! `ORCHER_ALLOW_PLAINTEXT_CREDENTIALS` says the network is trusted, such as
//! an engine without TLS inside a cluster.

use crate::constants::ALLOW_PLAINTEXT_CREDENTIALS_ENV;
use crate::error::{CliError, Result};
use url::{Host, Url};

/// `address` with a scheme: its own, else `http://` for this machine and
/// `https://` for any other.
pub fn with_scheme(address: &str) -> String {
    let address = address.trim();
    if has_scheme(address) {
        return address.to_string();
    }
    let plaintext = format!("http://{address}");
    if is_loopback(&plaintext) {
        plaintext
    } else {
        format!("https://{address}")
    }
}

/// Refuses to send a credential to `address` when others on the network
/// could read it.
pub fn check_credential_transport(address: &str) -> Result<()> {
    let address = with_scheme(address);
    let encrypted = address
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    if encrypted || is_loopback(&address) || plaintext_allowed() {
        return Ok(());
    }
    Err(CliError::Auth {
        message: format!(
            "Not sending your credentials to {address}: the connection is not encrypted. \
             Use an https:// address, or set {ALLOW_PLAINTEXT_CREDENTIALS_ENV}=true if you \
             trust every network in between."
        ),
        error_code: None,
    })
}

/// What to add to a failed connection's message when TLS may be the reason.
pub fn tls_hint(address: &str) -> &'static str {
    if with_scheme(address).starts_with("https://") {
        ". If the server does not use TLS, give its address with http://"
    } else {
        ""
    }
}

fn has_scheme(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn is_loopback(address: &str) -> bool {
    match Url::parse(address).ok().as_ref().and_then(Url::host) {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn plaintext_allowed() -> bool {
    std::env::var(ALLOW_PLAINTEXT_CREDENTIALS_ENV)
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_without_a_scheme_is_encrypted_unless_it_is_this_machine() {
        for (given, expected) in [
            ("localhost:50051", "http://localhost:50051"),
            ("127.0.0.1:50051", "http://127.0.0.1:50051"),
            ("[::1]:50051", "http://[::1]:50051"),
            ("engine.example:50051", "https://engine.example:50051"),
            ("10.0.0.8:50051", "https://10.0.0.8:50051"),
            // Only looks like this machine.
            ("localhost.example:50051", "https://localhost.example:50051"),
            ("localhost@evil.example", "https://localhost@evil.example"),
            ("http://engine.example:50051", "http://engine.example:50051"),
            ("  api.orcher.io:443 ", "https://api.orcher.io:443"),
        ] {
            assert_eq!(with_scheme(given), expected, "{given}");
        }
    }

    #[test]
    fn credentials_go_unencrypted_only_to_this_machine() {
        let _env = crate::client::CREDENTIAL_ENV.blocking_lock();
        std::env::remove_var(ALLOW_PLAINTEXT_CREDENTIALS_ENV);
        for safe in [
            "https://engine.example",
            "HTTPS://engine.example",
            "engine.example:50051",
            "http://localhost:50051",
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
        ] {
            assert!(check_credential_transport(safe).is_ok(), "{safe}");
        }
        for exposed in [
            "http://engine.example:50051",
            "HTTP://engine.example:50051",
            "http://10.0.0.8:8080",
            "http://localhost.example",
            "http://localhost@evil.example",
        ] {
            let refused = check_credential_transport(exposed).unwrap_err().to_string();
            assert!(
                refused.contains(ALLOW_PLAINTEXT_CREDENTIALS_ENV),
                "{refused}"
            );
        }

        std::env::set_var(ALLOW_PLAINTEXT_CREDENTIALS_ENV, "true");
        let allowed = check_credential_transport("http://engine.example:50051");
        std::env::remove_var(ALLOW_PLAINTEXT_CREDENTIALS_ENV);
        assert!(allowed.is_ok());
    }
}
