//! Email wording and links. Plain text for now.
//!
//! Tokens go in the URL fragment (`#token=...`): browsers never send the
//! fragment to servers, so tokens stay out of access logs and `Referer`
//! headers.

use connectdesk_infrastructure::mail::OutgoingEmail;

/// Builds links into the web app.
#[derive(Debug, Clone)]
pub struct AppLinks {
    origin: String,
}

impl AppLinks {
    /// `origin` is the web app's origin, e.g. `https://app.example.com`.
    pub fn new(origin: impl Into<String>) -> Self {
        Self {
            origin: origin.into().trim_end_matches('/').to_owned(),
        }
    }

    pub fn verify_email(&self, token: &str) -> String {
        format!("{}/verify-email#token={token}", self.origin)
    }

    pub fn reset_password(&self, token: &str) -> String {
        format!("{}/reset-password#token={token}", self.origin)
    }

    pub fn forgot_password(&self) -> String {
        format!("{}/forgot-password", self.origin)
    }

    pub fn accept_invitation(&self, token: &str) -> String {
        format!("{}/invitations/accept#token={token}", self.origin)
    }
}

fn email(to: &str, to_name: Option<&str>, subject: String, text: String) -> OutgoingEmail {
    OutgoingEmail {
        to: to.to_owned(),
        to_name: to_name.map(str::to_owned),
        subject,
        text,
    }
}

pub fn verify_email(to: &str, name: &str, link: &str) -> OutgoingEmail {
    email(
        to,
        Some(name),
        "Confirm your email for ConnectDesk".into(),
        format!(
            "Hi {name},\n\n\
             Please confirm your email address:\n\n\
             {link}\n\n\
             The link expires in 48 hours. If you didn't create a ConnectDesk account, \
             you can ignore this email.\n\n\
             ConnectDesk\n"
        ),
    )
}

pub fn reset_password(to: &str, name: &str, link: &str) -> OutgoingEmail {
    email(
        to,
        Some(name),
        "Reset your ConnectDesk password".into(),
        format!(
            "Hi {name},\n\n\
             Someone asked to reset the password for your ConnectDesk account. \
             To choose a new password, open:\n\n\
             {link}\n\n\
             The link expires in 1 hour and works once. If you didn't ask for this, \
             ignore this email: your password stays the same.\n\n\
             ConnectDesk\n"
        ),
    )
}

pub fn password_changed(to: &str, name: &str, forgot_link: &str) -> OutgoingEmail {
    email(
        to,
        Some(name),
        "Your ConnectDesk password was changed".into(),
        format!(
            "Hi {name},\n\n\
             The password for your ConnectDesk account was just changed, and you were \
             signed out everywhere.\n\n\
             If this wasn't you, reset your password straight away:\n\n\
             {forgot_link}\n\n\
             ConnectDesk\n"
        ),
    )
}

pub fn invitation(
    to: &str,
    inviter: &str,
    workspace: &str,
    role_label: &str,
    link: &str,
) -> OutgoingEmail {
    email(
        to,
        None,
        format!("{inviter} invited you to {workspace} on ConnectDesk"),
        format!(
            "Hello,\n\n\
             {inviter} invited you to join {workspace} on ConnectDesk as {role_label}.\n\n\
             To accept, open:\n\n\
             {link}\n\n\
             The invitation expires in 7 days. If you weren't expecting it, you can \
             ignore this email.\n\n\
             ConnectDesk\n"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_put_tokens_in_the_fragment() {
        let links = AppLinks::new("https://app.example.com/");
        assert_eq!(
            links.reset_password("abc"),
            "https://app.example.com/reset-password#token=abc"
        );
        assert_eq!(
            links.accept_invitation("x"),
            "https://app.example.com/invitations/accept#token=x"
        );
    }
}
