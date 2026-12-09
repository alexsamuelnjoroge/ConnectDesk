use std::net::SocketAddr;
use std::time::Duration;

use anyhow::Context;
use connectdesk_api::{AppState, WebSettings};
use connectdesk_application::auth::{AuthService, AuthSettings};
use connectdesk_infrastructure::mail::{Mailer, SmtpSecurity, SmtpSettings};
use connectdesk_shared::config::{ApiConfig, SmtpConfig, SmtpSecurityMode};
use tracing_subscriber::EnvFilter;

/// Deletes dead sessions and old login-failure records at startup and then
/// hourly. Moves to the job queue in Sprint 4 (ADR-0001 decision 4).
fn mailer(config: &ApiConfig) -> anyhow::Result<Mailer> {
    let SmtpConfig {
        host,
        port,
        security,
        username,
        password,
        from,
    } = config.smtp.clone();
    if security == SmtpSecurityMode::None && config.cookie_secure() {
        tracing::warn!("SMTP_SECURITY=none with an https APP_ORIGIN: email is sent unencrypted");
    }
    let security = match security {
        SmtpSecurityMode::None => SmtpSecurity::None,
        SmtpSecurityMode::StartTls => SmtpSecurity::StartTls,
        SmtpSecurityMode::Tls => SmtpSecurity::Tls,
    };
    Mailer::smtp(SmtpSettings {
        host,
        port,
        security,
        username,
        password,
        from,
    })
    .context("invalid SMTP settings")
}

fn spawn_auth_cleanup(auth: AuthService) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            match auth.cleanup().await {
                Ok((sessions, failures)) => {
                    tracing::info!(sessions, failures, "auth cleanup: removed stale rows");
                }
                Err(e) => tracing::warn!(error = %e, "auth cleanup failed"),
            }
        }
    });
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Local development convenience; real deployments set env vars directly.
    // A missing .env file is fine.
    let _ = dotenvy::dotenv();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = ApiConfig::from_env()?;
    let db = connectdesk_infrastructure::db::connect(
        &config.database_url,
        config.database_max_connections,
    )
    .await
    .context("failed to connect to PostgreSQL (is it running? see infra/docker)")?;
    let web = WebSettings {
        cookie_secure: config.cookie_secure(),
        app_origin: config.app_origin.clone(),
        trusted_proxies: config.trusted_proxies.clone(),
    };
    let state = AppState::new(db, AuthSettings::default(), web, mailer(&config)?);
    spawn_auth_cleanup(state.auth.clone());

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, app_origin = %config.app_origin, "ConnectDesk API listening");

    let app = connectdesk_api::router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("server error")?;

    tracing::info!("ConnectDesk API stopped");
    Ok(())
}

/// Resolves on Ctrl+C (and SIGTERM on Unix), so in-flight requests can finish.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "failed to listen for Ctrl+C");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(e) => {
                tracing::error!(error = %e, "failed to listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
