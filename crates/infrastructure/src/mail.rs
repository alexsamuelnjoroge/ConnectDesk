//! Outgoing email: SMTP in real use (Mailpit locally), or an in-memory
//! capture for tests. Sprint 4 moves sending behind the outbox/job queue.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("invalid address {0:?}: {1}")]
    Address(String, String),
    #[error("could not build message: {0}")]
    Build(String),
    #[error("SMTP delivery failed: {0}")]
    Smtp(String),
}

/// A plain-text email.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingEmail {
    pub to: String,
    pub to_name: Option<String>,
    pub subject: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpSecurity {
    /// Plain SMTP. Only for local development (Mailpit).
    None,
    /// Upgrade to TLS with STARTTLS (usually port 587).
    StartTls,
    /// Implicit TLS (usually port 465).
    Tls,
}

pub struct SmtpSettings {
    pub host: String,
    pub port: u16,
    pub security: SmtpSecurity,
    pub username: Option<String>,
    pub password: Option<String>,
    /// e.g. `ConnectDesk <no-reply@example.com>`
    pub from: String,
}

#[derive(Clone)]
pub enum Mailer {
    Smtp(Arc<SmtpMailer>),
    Capture(CaptureMailer),
}

impl Mailer {
    pub fn smtp(settings: SmtpSettings) -> Result<Self, MailError> {
        Ok(Mailer::Smtp(Arc::new(SmtpMailer::new(settings)?)))
    }

    pub async fn send(&self, email: OutgoingEmail) -> Result<(), MailError> {
        match self {
            Mailer::Smtp(smtp) => smtp.send(email).await,
            Mailer::Capture(capture) => {
                capture.record(email);
                Ok(())
            }
        }
    }

    /// Sends without making the caller wait: SMTP delivery runs in a
    /// background task and failures are logged. Responses then take the
    /// same time whether or not an email goes out (no account enumeration
    /// by timing). Must be called inside a Tokio runtime.
    pub fn dispatch(&self, email: OutgoingEmail) {
        match self {
            Mailer::Smtp(smtp) => {
                let smtp = Arc::clone(smtp);
                tokio::spawn(async move {
                    let subject = email.subject.clone();
                    if let Err(e) = smtp.send(email).await {
                        tracing::error!(error = %e, %subject, "email delivery failed");
                    }
                });
            }
            Mailer::Capture(capture) => capture.record(email),
        }
    }
}

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpMailer {
    fn new(s: SmtpSettings) -> Result<Self, MailError> {
        let smtp_err = |e: lettre::transport::smtp::Error| MailError::Smtp(e.to_string());
        let mut builder = match s.security {
            SmtpSecurity::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&s.host),
            SmtpSecurity::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&s.host).map_err(smtp_err)?
            }
            SmtpSecurity::Tls => {
                AsyncSmtpTransport::<Tokio1Executor>::relay(&s.host).map_err(smtp_err)?
            }
        }
        .port(s.port)
        .timeout(Some(Duration::from_secs(10)));
        if let (Some(user), Some(pass)) = (s.username, s.password) {
            builder = builder.credentials(Credentials::new(user, pass));
        }
        let from = s.from.parse().map_err(|e: lettre::address::AddressError| {
            MailError::Address(s.from.clone(), e.to_string())
        })?;
        Ok(Self {
            transport: builder.build(),
            from,
        })
    }

    async fn send(&self, email: OutgoingEmail) -> Result<(), MailError> {
        let address = email
            .to
            .parse()
            .map_err(|e: lettre::address::AddressError| {
                MailError::Address(email.to.clone(), e.to_string())
            })?;
        let message = Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(email.to_name, address))
            .subject(email.subject)
            .header(ContentType::TEXT_PLAIN)
            .body(email.text)
            .map_err(|e| MailError::Build(e.to_string()))?;
        self.transport
            .send(message)
            .await
            .map(|_| ())
            .map_err(|e| MailError::Smtp(e.to_string()))
    }
}

/// Records emails instead of sending them (tests).
#[derive(Clone, Default)]
pub struct CaptureMailer {
    sent: Arc<Mutex<Vec<OutgoingEmail>>>,
}

impl CaptureMailer {
    fn record(&self, email: OutgoingEmail) {
        if let Ok(mut sent) = self.sent.lock() {
            sent.push(email);
        }
    }

    /// Every email recorded so far, oldest first.
    pub fn sent(&self) -> Vec<OutgoingEmail> {
        self.sent.lock().map(|s| s.clone()).unwrap_or_default()
    }
}
