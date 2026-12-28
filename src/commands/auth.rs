//! Implementation of the 'auth' command for managing authentication

use crate::client::auth::{AuthManager, LoginRequest};
use crate::client::device_flow::{DeviceFlowAuthenticator, DeviceTokenResponse};
use crate::config::{AuthConfig, AuthType, Config, Context};
use crate::error::{CliError, Result};

use crate::types::AuthCommands;
use crate::utils::GlobalConfig;
use dialoguer::{Input, Password};
use indicatif::{ProgressBar, ProgressStyle};
use std::time::Duration;
use url::Url;

pub async fn execute(action: AuthCommands, global_config: &GlobalConfig) -> Result<()> {
    match action {
        AuthCommands::Login {
            server,
            token: _,
            password,
            device,
            provider,
            username,
        } => {
            let method = if device {
                LoginMethod::Device
            } else if password || username.is_some() {
                LoginMethod::Password
            } else {
                LoginMethod::Token
            };
            login(
                server.as_deref(),
                method,
                provider.as_deref(),
                username.as_deref(),
                global_config,
            )
            .await
        }
        AuthCommands::Logout => logout(global_config).await,
        AuthCommands::Status => status(global_config).await,
    }
}

/// How to log in. An API key (`Token`) is checked by the engine itself;
/// the other two need a gateway that serves login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoginMethod {
    Token,
    Password,
    Device,
}

/// Perform login authentication
async fn login(
    server: Option<&str>,
    method: LoginMethod,
    provider: Option<&str>,
    username: Option<&str>,
    global_config: &GlobalConfig,
) -> Result<()> {
    let config = load_or_create_config()?;
    let named = named_context(global_config, &config)?;
    let server_url = login_url(server, method, &config, named)?;
    if !global_config.quiet {
        println!("Logging in to {}", server_url);
    }

    match method {
        LoginMethod::Device => {
            let provider = provider.unwrap_or("github");
            login_with_device_flow(&server_url, provider, global_config).await
        }
        LoginMethod::Token => login_with_token(&server_url, global_config).await,
        LoginMethod::Password => login_with_credentials(&server_url, username, global_config).await,
    }
}

/// The context `--context` (or `ORCHER_CONTEXT`) names, which must exist;
/// `None` for the current one.
fn named_context<'a>(global_config: &'a GlobalConfig, config: &Config) -> Result<Option<&'a str>> {
    match global_config.context.as_deref() {
        Some(name) if !config.contexts.contains_key(name) => Err(CliError::Config {
            message: format!(
                "No context named '{name}'. List them with `orcher config get-contexts`."
            ),
            source: None,
        }),
        named => Ok(named),
    }
}

/// The context a command acts on: the one named with `--context`, else the
/// current one.
fn context_name(global_config: &GlobalConfig, config: &Config) -> Result<String> {
    Ok(named_context(global_config, config)?
        .map(str::to_string)
        .unwrap_or_else(|| config.current_context.clone()))
}

/// Where to log in: `--server`, else the context named with `--context`, else
/// the current context. An API key is
/// checked against the context's engine (`server`); password and device
/// login go to its gateway (`api`), or to its server when that is a remote
/// (`https://`) one, never to a local gRPC port. With none of these there is
/// no default address to fall back on, so it says what to pass.
fn login_url(
    server: Option<&str>,
    method: LoginMethod,
    config: &Config,
    named: Option<&str>,
) -> Result<Url> {
    let context_name = named.unwrap_or(&config.current_context);
    let current = config.contexts.get(context_name);
    let from_context = current.and_then(|c| match method {
        LoginMethod::Token => Some(c.server.clone()),
        LoginMethod::Password | LoginMethod::Device => c
            .api
            .clone()
            .or_else(|| Some(c.server.clone()).filter(|s| s.starts_with("https://"))),
    });
    let chosen = server
        .map(str::to_string)
        .or(from_context)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| CliError::Config {
            message: match method {
                LoginMethod::Token => format!(
                    "No server to log in to: the current context '{}' does not exist. \
                     Pass --server <engine address>, or choose a context with \
                     `orcher config use-context <name>`.",
                    context_name
                ),
                LoginMethod::Password | LoginMethod::Device => format!(
                    "No server to log in to: the context '{}' has no gateway. \
                     Pass --server <gateway address>.",
                    context_name
                ),
            },
            source: None,
        })?;
    let chosen = crate::client::plaintext::with_scheme(&chosen);
    // Whatever is sent there next is a credential.
    crate::client::plaintext::check_credential_transport(&chosen)?;
    Url::parse(&chosen).map_err(|e| CliError::Config {
        message: format!("Invalid server URL '{}': {}", chosen, e),
        source: Some(Box::new(e)),
    })
}

/// Login with device flow (OAuth 2.0 Device Authorization Grant)
async fn login_with_device_flow(
    server_url: &Url,
    provider: &str,
    global_config: &GlobalConfig,
) -> Result<()> {
    println!("🔐 Authenticating with {} using device flow...\n", provider);

    let authenticator = DeviceFlowAuthenticator::new(server_url.clone());

    // Request device code
    let device_response = authenticator
        .request_device_code(provider)
        .await
        .map_err(|e| CliError::Auth {
            message: format!("Failed to initiate device flow: {}", e),
            error_code: None,
        })?;

    let device_code = device_response.device_code.clone();

    // Display instructions to user
    println!("📋 Please visit the following URL in your browser:");
    println!("   {}\n", device_response.verification_uri);
    println!("🔢 Enter this code:");
    println!("   {}\n", device_response.user_code);

    // Open browser automatically if possible
    if let Some(complete_uri) = &device_response.verification_uri_complete {
        if open::that(complete_uri).is_ok() {
            println!("✓ Browser opened automatically\n");
        }
    }

    println!("⏱  Code expires in {} seconds", device_response.expires_in);
    println!("⏳ Waiting for authorization...\n");

    // Poll for authorization with progress bar
    let spinner = ProgressBar::new_spinner();
    spinner.set_style(
        ProgressStyle::default_spinner()
            .template("{spinner:.green} {msg}")
            .unwrap()
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]),
    );
    spinner.set_message("Waiting for authorization...");
    spinner.enable_steady_tick(Duration::from_millis(100));

    let mut interval = device_response.interval.max(5) as u64;
    let mut attempts = 0;
    const MAX_ATTEMPTS: usize = 120;

    loop {
        if attempts >= MAX_ATTEMPTS {
            spinner.finish_with_message("❌ Timeout waiting for authorization");
            return Err(CliError::Timeout {
                operation: "device authorization".to_string(),
                duration: Duration::from_secs(interval * MAX_ATTEMPTS as u64),
            });
        }

        attempts += 1;

        // Wait before polling (except first attempt)
        if attempts > 1 {
            tokio::time::sleep(Duration::from_secs(interval)).await;
        }

        match authenticator.poll_once(provider, &device_code).await {
            Ok(DeviceTokenResponse::Success {
                access_token,
                refresh_token,
                user,
                ..
            }) => {
                spinner.finish_with_message("✓ Authorization successful!");
                println!("\n✓ Logged in as: {}", user.email);
                if let Some(name) = &user.name {
                    println!("  Name: {}", name);
                }
                println!("  Provider: {}", user.oauth_provider);

                // Save tokens to secure storage and update configuration
                save_device_tokens_to_config(
                    &access_token,
                    &refresh_token,
                    &user.email,
                    server_url,
                    global_config.context.as_deref(),
                )?;

                return Ok(());
            }
            Ok(DeviceTokenResponse::Pending { .. }) => {
                // Continue polling
                continue;
            }
            Ok(DeviceTokenResponse::SlowDown {
                interval: new_interval,
            }) => {
                interval = new_interval.max(interval as i32) as u64;
                spinner.set_message(format!("Slowing down polling to {} seconds...", interval));
                continue;
            }
            Ok(DeviceTokenResponse::Denied) => {
                spinner.finish_with_message("❌ Authorization denied");
                return Err(CliError::Auth {
                    message: "Authorization was denied by the user".to_string(),
                    error_code: Some("access_denied".to_string()),
                });
            }
            Ok(DeviceTokenResponse::Expired) => {
                spinner.finish_with_message("❌ Code expired");
                return Err(CliError::Auth {
                    message: "Device code has expired. Please try again.".to_string(),
                    error_code: Some("expired_token".to_string()),
                });
            }
            Err(e) => {
                spinner.finish_with_message("❌ Error during polling");
                return Err(e);
            }
        }
    }
}

/// Login with a token: an access token, or an engine API key. It is checked
/// by making an authenticated call to the engine at `server_url`, then
/// stored for the context.
async fn login_with_token(server_url: &Url, global_config: &GlobalConfig) -> Result<()> {
    use std::io::IsTerminal;
    let token: String = if std::io::stdin().is_terminal() {
        Password::new()
            .with_prompt("Token or API key")
            .interact()
            .map_err(|e| CliError::Config {
                message: format!("Failed to read token: {}", e),
                source: Some(Box::new(e)),
            })?
    } else {
        // Piped in, as in `echo "$KEY" | orcher auth login --token`.
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        line.trim().to_string()
    };
    if token.is_empty() {
        return Err(CliError::invalid_input("No token given"));
    }

    // An authenticated call shows the token is accepted.
    let mut client = crate::client::grpc_client::OrcherGrpcClient::connect_with_token(
        server_url.as_str(),
        &token,
    )
    .await
    .map_err(unreachable_engine)?;
    client
        .list_namespaces(1, 0)
        .await
        .map_err(|e| CliError::Auth {
            message: format!("The server did not accept the token: {}", e),
            error_code: None,
        })?;

    let context_name = save_token_to_config(&token, server_url, global_config.context.as_deref())?;
    if !global_config.quiet {
        println!("✓ Logged in; using context '{}'", context_name);
    }
    Ok(())
}

/// The engine to log in to did not answer, most often because none runs at
/// the context's default address: say how to name another one.
fn unreachable_engine(e: CliError) -> CliError {
    match e {
        CliError::Network { message, source } => CliError::Network {
            message: format!(
                "{message}. Is an engine running there? \
                 Pass --server <engine address> to log in to another one."
            ),
            source,
        },
        other => other,
    }
}

/// Login with username and password
async fn login_with_credentials(
    server_url: &Url,
    username: Option<&str>,
    global_config: &GlobalConfig,
) -> Result<()> {
    let username = if let Some(user) = username {
        user.to_string()
    } else {
        Input::new()
            .with_prompt("Username")
            .interact_text()
            .map_err(|e| CliError::Config {
                message: format!("Failed to read username: {}", e),
                source: Some(Box::new(e)),
            })?
    };

    let password = Password::new()
        .with_prompt("Password")
        .interact()
        .map_err(|e| CliError::Config {
            message: format!("Failed to read password: {}", e),
            source: Some(Box::new(e)),
        })?;

    let auth_manager = AuthManager::new();
    let login_request = LoginRequest {
        username: username.clone(),
        password,
        scopes: vec!["read".to_string(), "write".to_string()],
    };

    match auth_manager.login(server_url, login_request).await {
        Ok(token_auth) => {
            println!("✓ Login successful for user: {}", username);

            // Save authentication to configuration
            save_credentials_to_config(&token_auth, server_url, global_config.context.as_deref())?;
            Ok(())
        }
        Err(e) => Err(CliError::Auth {
            message: format!("Login failed: {}", e),
            error_code: None,
        }),
    }
}

/// Logout and clear stored authentication
async fn logout(global_config: &GlobalConfig) -> Result<()> {
    let mut config = load_or_create_config()?;

    // The context named with --context, else the current one
    let current_context_name = &context_name(global_config, &config)?;
    if let Some(context) = config.contexts.get_mut(current_context_name) {
        // Clear authentication information
        context.auth = AuthConfig {
            auth_type: AuthType::None,
            token_ref: None,
            apikey_ref: None,
            username: None,
        };

        config.save()?;
    } else {
        return Err(CliError::NoCurrentContext);
    }

    // Say so only once the credentials are deleted.
    let storage = crate::secure_storage::SecureStorage::new(current_context_name)?;
    if let Err(e) = storage.delete_all() {
        eprintln!(
            "Not logged out from context '{}': its key is still stored. Unlock the keychain, \
             then run `orcher auth logout` again.",
            current_context_name
        );
        return Err(e);
    }
    println!("✓ Logged out from context '{}'", current_context_name);

    Ok(())
}

/// Display current authentication status
async fn status(global_config: &GlobalConfig) -> Result<()> {
    let mut config = load_or_create_config()?;
    // Report on the context named with --context, else the current one. Only
    // read here, never saved, so the current context stays as it is.
    config.current_context = context_name(global_config, &config)?;

    let current_context = config
        .contexts
        .get(&config.current_context)
        .ok_or_else(|| CliError::NoCurrentContext)?;

    println!("Authentication Status");
    println!("=====================\n");

    println!("Current context: {}", config.current_context);
    println!("Server: {}", current_context.server);
    println!();

    // Check environment variable (highest priority)
    let env_token = std::env::var("ORCHER_TOKEN").ok();

    if env_token.is_some() {
        println!("Environment:");
        println!("  ORCHER_TOKEN: [set] (takes priority)");
        println!();
    }

    // Check secure storage
    let has_stored_token =
        if let Ok(storage) = crate::secure_storage::SecureStorage::new(&config.current_context) {
            let has_token = storage.get_token().ok().flatten().is_some();
            if has_token {
                println!(
                    "Secure Storage: Token stored for context '{}'",
                    config.current_context
                );
                println!();
            }
            has_token
        } else {
            false
        };

    println!("Context Configuration:");
    match &current_context.auth.auth_type {
        AuthType::None => {
            println!("  Type: None (not logged in)");
        }
        AuthType::Token => {
            println!("  Type: Token");
            if let Some(token_ref) = &current_context.auth.token_ref {
                println!("  Token reference: {}", token_ref);
            }
        }
        AuthType::ApiKey => {
            // API keys are for services only, show note
            println!("  Type: API Key (note: API keys are for services, use 'orcher auth login' for CLI)");
        }
        AuthType::Basic => {
            println!("  Type: Basic");
            if let Some(username) = &current_context.auth.username {
                println!("  Username: {}", username);
            }
        }
    }

    // Determine effective authentication
    println!();
    let effective_auth = if env_token.is_some() {
        "ORCHER_TOKEN environment variable"
    } else if has_stored_token {
        "Token from secure storage"
    } else {
        "None"
    };
    println!("Effective authentication: {}", effective_auth);

    // Try to get user info from server if authenticated
    if env_token.is_some() || has_stored_token {
        match get_user_info_from_server(current_context).await {
            Ok(user_info) => {
                println!("User: {}", user_info);
            }
            Err(e) => {
                println!("Note: Could not retrieve user information: {}", e);
            }
        }
    }

    Ok(())
}

/// Save device flow tokens to configuration and secure storage
fn save_device_tokens_to_config(
    access_token: &str,
    refresh_token: &str,
    username: &str,
    server_url: &Url,
    named: Option<&str>,
) -> Result<()> {
    let mut config = load_or_create_config()?;

    // Find or create context for this server
    let context_name = login_context(&mut config, server_url, named)?;

    if let Some(context) = config.contexts.get_mut(&context_name) {
        context.auth = AuthConfig {
            auth_type: AuthType::Token,
            token_ref: Some(context_name.clone()),
            apikey_ref: None,
            username: Some(username.to_string()),
        };
    }

    config.save()?;

    // Store tokens securely in keychain
    let storage = crate::secure_storage::SecureStorage::new(&context_name)?;
    storage.store_token(access_token)?;
    storage.store_refresh_token(refresh_token)?;

    Ok(())
}

/// Save token authentication to configuration and secure storage
fn save_token_to_config(token: &str, server_url: &Url, named: Option<&str>) -> Result<String> {
    let mut config = load_or_create_config()?;

    // Find or create context for this server
    let context_name = login_context(&mut config, server_url, named)?;

    if let Some(context) = config.contexts.get_mut(&context_name) {
        context.auth = AuthConfig {
            auth_type: AuthType::Token,
            token_ref: Some(context_name.clone()),
            apikey_ref: None,
            username: None,
        };
    }

    config.save()?;

    // Store token securely in keychain
    let storage = crate::secure_storage::SecureStorage::new(&context_name)?;
    storage.store_token(token)?;

    Ok(context_name)
}

/// Save credentials to configuration and secure storage
fn save_credentials_to_config(
    token_auth: &crate::client::auth::TokenAuth,
    server_url: &Url,
    named: Option<&str>,
) -> Result<()> {
    let mut config = load_or_create_config()?;

    // Find or create context for this server
    let context_name = login_context(&mut config, server_url, named)?;

    if let Some(context) = config.contexts.get_mut(&context_name) {
        context.auth = AuthConfig {
            auth_type: AuthType::Token,
            token_ref: Some(context_name.clone()),
            apikey_ref: None,
            username: None,
        };
    }

    config.save()?;

    // Store tokens securely in keychain
    let storage = crate::secure_storage::SecureStorage::new(&context_name)?;
    storage.store_token(&token_auth.access_token)?;
    if let Some(ref refresh_token) = token_auth.refresh_token {
        storage.store_refresh_token(refresh_token)?;
    }

    Ok(())
}

/// The context a login is saved to: the one named with `--context`, left as
/// it is and not made current, else the server's own
/// ([`find_or_create_context_for_server`]).
fn login_context(config: &mut Config, server_url: &Url, named: Option<&str>) -> Result<String> {
    match named {
        Some(name) if config.contexts.contains_key(name) => Ok(name.to_string()),
        Some(name) => Err(CliError::Config {
            message: format!(
                "No context named '{name}'. List them with `orcher config get-contexts`."
            ),
            source: None,
        }),
        None => find_or_create_context_for_server(config, server_url),
    }
}

/// Find the context for a server, or create one, and make it current: a
/// login is to the server that commands should go to next. The context for
/// ORCHER Cloud is named `cloud`.
fn find_or_create_context_for_server(config: &mut Config, server_url: &Url) -> Result<String> {
    let normalized_url = server_url.as_str().trim_end_matches('/');

    let existing = config.contexts.iter().find(|(_, context)| {
        context.server.trim_end_matches('/') == normalized_url
            || context
                .api
                .as_deref()
                .is_some_and(|api| api.trim_end_matches('/') == normalized_url)
    });
    let context_name = match existing {
        Some((name, _)) => name.clone(),
        None => {
            let name = if normalized_url == crate::constants::cloud_url() {
                "cloud".to_string()
            } else {
                format!("auto-{}", server_url.host_str().unwrap_or("unknown"))
            };
            // One address serves both the gateway and the engine, as ORCHER
            // Cloud does; `config set-context` can split them.
            let context = Context {
                server: normalized_url.to_string(),
                api: Some(normalized_url.to_string()),
                auth: AuthConfig {
                    auth_type: AuthType::None,
                    token_ref: None,
                    apikey_ref: None,
                    username: None,
                },
                tls: None,
                timeout: None,
                namespace: None,
            };
            config.contexts.insert(name.clone(), context);
            name
        }
    };
    config.current_context = context_name.clone();
    Ok(context_name)
}

/// Get user information from server
async fn get_user_info_from_server(context: &Context) -> Result<String> {
    // Check if username is cached in config
    if let Some(username) = &context.auth.username {
        return Ok(username.clone());
    }

    // Try to get token from secure storage
    if let Some(token_ref) = &context.auth.token_ref {
        let storage = crate::secure_storage::SecureStorage::new(token_ref)?;
        if let Some(token) = storage.get_token()? {
            return fetch_user_info_from_api(context, &token).await;
        }
    }

    Ok("Unknown user".to_string())
}

/// Fetch user information from API
async fn fetch_user_info_from_api(context: &Context, token: &str) -> Result<String> {
    let client = reqwest::Client::new();
    let gateway =
        crate::client::plaintext::with_scheme(context.api.as_deref().unwrap_or(&context.server));
    crate::client::plaintext::check_credential_transport(&gateway)?;
    let url = format!("{}/api/v1/auth/me", gateway.trim_end_matches('/'));

    match client
        .get(&url)
        .header("Authorization", format!("Bearer {}", token))
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
    {
        Ok(response) => {
            if response.status().is_success() {
                if let Ok(user_info) = response.json::<serde_json::Value>().await {
                    if let Some(email) = user_info.get("email").and_then(|e| e.as_str()) {
                        // Cache the email in the context the token is
                        // stored for, which need not be the current one
                        let mut config = load_or_create_config()?;
                        let owner = context
                            .auth
                            .token_ref
                            .clone()
                            .unwrap_or_else(|| config.current_context.clone());
                        if let Some(context_mut) = config.contexts.get_mut(&owner) {
                            context_mut.auth.username = Some(email.to_string());
                            let _ = config.save();
                        }
                        return Ok(email.to_string());
                    }
                }
            }
            Ok("Unknown user".to_string())
        }
        Err(_) => {
            // The gateway did not answer; the user stays unnamed
            Ok("Unknown user".to_string())
        }
    }
}

/// Load existing configuration or create a default one
fn load_or_create_config() -> Result<Config> {
    match Config::load() {
        Ok(config) => Ok(config),
        Err(_) => {
            let config = Config::default();
            config.save()?;
            Ok(config)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(server: &str, api: Option<&str>) -> Context {
        Context {
            server: server.to_string(),
            api: api.map(str::to_string),
            auth: AuthConfig {
                auth_type: AuthType::None,
                token_ref: None,
                apikey_ref: None,
                username: None,
            },
            tls: None,
            timeout: None,
            namespace: None,
        }
    }

    fn config_with(name: &str, ctx: Context) -> Config {
        let mut config = Config::default();
        config.contexts.insert(name.to_string(), ctx);
        config.current_context = name.to_string();
        config
    }

    /// A password or device login goes to --server, else the context's
    /// gateway, else a remote context server; never to a local gRPC port,
    /// which the earlier version joined login paths onto, and never to a
    /// built-in address: with none of these it says to pass --server.
    #[test]
    fn password_login_goes_to_the_gateway() {
        let pw = LoginMethod::Password;
        let local = config_with("local", context("http://localhost:50051", None));
        let err = login_url(None, pw, &local, None).unwrap_err().to_string();
        assert!(err.contains("--server"), "{err}");
        assert_eq!(
            login_url(Some("https://gw.example.com"), pw, &local, None)
                .unwrap()
                .as_str(),
            "https://gw.example.com/"
        );
        let split = config_with(
            "prod",
            context("https://engine.example.com", Some("https://gw.example.com")),
        );
        assert_eq!(
            login_url(None, pw, &split, None).unwrap().as_str(),
            "https://gw.example.com/"
        );
        let remote = config_with("prod", context("https://engine.example.com", None));
        assert_eq!(
            login_url(None, LoginMethod::Device, &remote, None)
                .unwrap()
                .as_str(),
            "https://engine.example.com/"
        );
    }

    /// An API key is checked by the engine the context's commands go to,
    /// local or remote, not by its gateway.
    #[test]
    fn token_login_goes_to_the_contexts_engine() {
        let tok = LoginMethod::Token;
        let local = config_with("local", context("http://localhost:50051", None));
        assert_eq!(
            login_url(None, tok, &local, None).unwrap().as_str(),
            "http://localhost:50051/"
        );
        let split = config_with(
            "prod",
            context("https://engine.example.com", Some("https://gw.example.com")),
        );
        assert_eq!(
            login_url(None, tok, &split, None).unwrap().as_str(),
            "https://engine.example.com/"
        );
        assert_eq!(
            login_url(Some("https://10.0.0.5:50051"), tok, &split, None)
                .unwrap()
                .as_str(),
            "https://10.0.0.5:50051/"
        );
        // Another machine without TLS would get the key in the clear.
        let _env = crate::client::CREDENTIAL_ENV.blocking_lock();
        let err = login_url(Some("http://10.0.0.5:50051"), tok, &split, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("not encrypted"), "{err}");
    }

    /// An engine that does not answer gets a hint naming --server.
    #[test]
    fn an_unreachable_engine_names_server() {
        let err = unreachable_engine(CliError::network("Failed to connect")).to_string();
        assert!(err.contains("Failed to connect"), "{err}");
        assert!(err.contains("--server"), "{err}");
        let other = unreachable_engine(CliError::invalid_input("x")).to_string();
        assert!(!other.contains("--server"), "{other}");
    }

    /// With no --server and no current context there is no address to try:
    /// it says what to pass instead of resolving a default host.
    #[test]
    fn login_without_a_server_says_what_to_pass() {
        let config = Config {
            current_context: "gone".into(),
            ..Config::default()
        };
        for method in [
            LoginMethod::Token,
            LoginMethod::Password,
            LoginMethod::Device,
        ] {
            let err = login_url(None, method, &config, None)
                .unwrap_err()
                .to_string();
            assert!(err.contains("No server to log in to"), "{err}");
            assert!(err.contains("--server"), "{err}");
            assert!(!err.contains("orcher.io"), "{err}");
        }
    }

    /// Logging in makes the context current, so the next command goes there.
    #[test]
    fn logging_in_switches_to_the_servers_context() {
        let mut config = config_with("local", context("http://localhost:50051", None));
        let cloud: Url = crate::constants::cloud_url().parse().unwrap();
        let name = find_or_create_context_for_server(&mut config, &cloud).unwrap();
        assert_eq!(name, "cloud");
        assert_eq!(config.current_context, "cloud");
        let ctx = &config.contexts["cloud"];
        assert_eq!(
            ctx.api.as_deref(),
            Some(crate::constants::cloud_url().as_str())
        );

        // A second login to the same server reuses the context.
        config.current_context = "local".into();
        let again = find_or_create_context_for_server(&mut config, &cloud).unwrap();
        assert_eq!(again, "cloud");
        assert_eq!(config.contexts.len(), 2);
    }

    /// `--context` picks where to log in and where the login is saved, and
    /// leaves the current context as it is.
    #[test]
    fn a_named_context_is_logged_in_without_becoming_current() {
        let mut config = config_with("local", context("http://localhost:50051", None));
        config.contexts.insert(
            "prod".into(),
            context("https://prod.example.com:50051", None),
        );
        let tok = LoginMethod::Token;
        assert_eq!(
            login_url(None, tok, &config, Some("prod"))
                .unwrap()
                .as_str(),
            "https://prod.example.com:50051/"
        );
        let url: Url = "https://prod.example.com:50051".parse().unwrap();
        assert_eq!(
            login_context(&mut config, &url, Some("prod")).unwrap(),
            "prod"
        );
        assert_eq!(config.current_context, "local");
        assert!(login_context(&mut config, &url, Some("gone")).is_err());
    }

    #[tokio::test]
    async fn the_user_is_read_from_the_gateway() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("GET", "/api/v1/auth/me")
            .match_header("authorization", "Bearer jwt-1")
            .with_header("content-type", "application/json")
            .with_body(r#"{"id":"u1","email":"ada@example.com","roles":[],"mfaEnabled":false}"#)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var(crate::constants::CONFIG_FILE_ENV, dir.path().join("c.yaml"));
        let ctx = context("https://engine.example.com", Some(&server.url()));
        let user = fetch_user_info_from_api(&ctx, "jwt-1").await;
        std::env::remove_var(crate::constants::CONFIG_FILE_ENV);
        assert_eq!(user.unwrap(), "ada@example.com");
        mock.assert_async().await;
    }
}
