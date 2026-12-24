//! Charles Schwab connection CLI commands.
//!
//! Implements `specs/049-charles-schwab-data-source/contracts/config-and-cli.md`.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};

use clap::{Args, Subcommand};
use serde::Serialize;

use obolargus_server::market_data_provider::schwab_oauth::{
    ConnectionStart, ProviderConnectionStatus, SchwabConnectionService, SchwabOAuthConfig,
    build_authorize_url, random_state,
};

use crate::CliError;

/// Arguments for the `schwab` command group.
#[derive(Debug, Args, Clone)]
pub struct SchwabArgs {
    /// Nested command.
    #[command(subcommand)]
    pub command: SchwabCommand,
}

/// Charles Schwab connection operations.
#[derive(Debug, Subcommand, Clone)]
pub enum SchwabCommand {
    /// Show the safe connection state and expiry timestamps.
    Status(StatusArgs),
    /// Start browser authorization and paste the final redirect URL.
    Connect(ConnectArgs),
    /// Clear the stored authorization grant (does not touch market data).
    Disconnect,
}

/// Options for `schwab status`.
#[derive(Debug, Args, Clone, Default)]
pub struct StatusArgs {
    /// Emit machine-readable JSON.
    #[arg(long, default_value_t = false)]
    pub json: bool,
}

/// Options for `schwab connect`.
#[derive(Debug, Args, Clone, Default)]
pub struct ConnectArgs {
    /// Final redirect URL pasted from the browser (if omitted, read from stdin).
    #[arg(long = "redirect-url", value_name = "URL")]
    pub redirect_url: Option<String>,
}

#[derive(Debug, Serialize)]
struct StatusOutput<'a> {
    provider: &'a str,
    configured: bool,
    credentials_present: bool,
    state: &'static str,
    access_token_expires_at: Option<chrono::DateTime<chrono::Utc>>,
    refresh_token_expires_at: Option<chrono::DateTime<chrono::Utc>>,
    message: Option<&'a str>,
}

fn state_label(
    state: obolargus_core::market_data::provider::SourceConnectionState,
) -> &'static str {
    use obolargus_core::market_data::provider::SourceConnectionState::*;
    match state {
        NotConnected => "not_connected",
        Connected => "connected",
        ReconnectRequired => "reconnect_required",
    }
}

fn print_status(status: &ProviderConnectionStatus, json_output: bool) -> Result<(), CliError> {
    if json_output {
        let output = StatusOutput {
            provider: &status.provider,
            configured: status.configured,
            credentials_present: status.credentials_present,
            state: state_label(status.state),
            access_token_expires_at: status.access_token_expires_at,
            refresh_token_expires_at: status.refresh_token_expires_at,
            message: status.message.as_deref(),
        };
        let rendered = serde_json::to_string_pretty(&output).map_err(|e| {
            CliError::infrastructure(format!("could not encode Charles Schwab status: {e}"))
        })?;
        println!("{rendered}");
    } else {
        println!("Charles Schwab: {}", state_label(status.state));
        if let Some(expiry) = status.access_token_expires_at {
            println!("Access token expires: {expiry}");
        }
        if let Some(expiry) = status.refresh_token_expires_at {
            println!("Refresh token expires: {expiry}");
        }
        if let Some(message) = &status.message {
            println!("{message}");
        }
    }
    Ok(())
}

fn read_redirect_url(provided: Option<String>) -> Result<String, CliError> {
    if let Some(url) = provided {
        return Ok(url);
    }
    print!("Paste the final redirect URL: ");
    std::io::stdout()
        .flush()
        .map_err(|e| CliError::infrastructure(format!("stdout: {e}")))?;
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| CliError::infrastructure(format!("stdin: {e}")))?;
    let trimmed = line.trim().to_string();
    if trimmed.is_empty() {
        return Err(CliError::usage(
            "no redirect URL provided; paste the final browser URL".to_string(),
        ));
    }
    Ok(trimmed)
}

fn config_from_env() -> Result<SchwabOAuthConfig, CliError> {
    SchwabOAuthConfig::from_env()
        .map_err(|e| CliError::infrastructure(format!("Charles Schwab config: {e}")))
}

/// Runs a `schwab` subcommand with configuration loaded from the environment.
pub async fn run(args: &SchwabArgs) -> Result<(), CliError> {
    let config = config_from_env()?;
    run_with_config(args, config, None).await
}

/// Runs a `schwab` subcommand with explicit configuration/input (tests).
pub async fn run_with_config(
    args: &SchwabArgs,
    config: SchwabOAuthConfig,
    redirect_override: Option<String>,
) -> Result<(), CliError> {
    let service = SchwabConnectionService::new(config.clone())
        .map_err(|e| CliError::infrastructure(format!("Charles Schwab connection service: {e}")))?;
    match &args.command {
        SchwabCommand::Status(options) => {
            let status = service.status();
            print_status(&status, options.json)
        }
        SchwabCommand::Disconnect => {
            let status = service
                .disconnect()
                .map_err(|e| CliError::infrastructure(format!("Charles Schwab disconnect: {e}")))?;
            print_status(&status, true)
        }
        SchwabCommand::Connect(options) => {
            let state = random_state();
            let authorize_url = build_authorize_url(&config, &state)
                .map_err(|e| CliError::infrastructure(format!("authorize URL: {e}")))?;
            println!("Open this URL in a browser, approve the app, then paste the final URL:");
            println!("{authorize_url}");
            let pasted = read_redirect_url(options.redirect_url.clone().or(redirect_override))?;
            let status = service
                .complete_local(&state, &pasted)
                .await
                .map_err(|e| CliError::infrastructure(format!("Charles Schwab connect: {e}")))?;
            print_status(&status, true)
        }
    }
}

/// Exposes the authorize URL builder for tests/docs.
pub fn authorize_start_for_test(config: &SchwabOAuthConfig) -> Result<(String, String), CliError> {
    let state = random_state();
    let url = build_authorize_url(config, &state)
        .map_err(|e| CliError::infrastructure(format!("authorize URL: {e}")))?;
    Ok((state, url))
}

/// Exposes safe status conversion for tests.
pub fn status_state_label(
    state: obolargus_core::market_data::provider::SourceConnectionState,
) -> &'static str {
    state_label(state)
}

/// Silences unused import when only struct fields use ConnectionStart.
#[allow(dead_code)]
fn _start_type_anchor(_: ConnectionStart) {}
