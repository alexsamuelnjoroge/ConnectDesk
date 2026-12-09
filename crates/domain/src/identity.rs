//! Identity types: emails, passwords, names and workspace roles.
//! Rules come from ADR-0001.

use std::fmt;
use std::str::FromStr;

use serde::Serialize;

use crate::validation::FieldError;

/// A syntactically plausible email address, trimmed. Case is preserved;
/// the database compares emails case-insensitively (citext).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email(String);

impl Email {
    pub const MAX_LEN: usize = 254;

    pub fn parse(field: &'static str, raw: &str) -> Result<Self, FieldError> {
        let value = raw.trim();
        let invalid = || FieldError::new(field, "must be a valid email address");
        if value.is_empty() || value.len() > Self::MAX_LEN || value.chars().any(char::is_whitespace)
        {
            return Err(invalid());
        }
        let (local, domain) = value.split_once('@').ok_or_else(invalid)?;
        if local.is_empty()
            || domain.contains('@')
            || !domain.contains('.')
            || domain.starts_with('.')
            || domain.ends_with('.')
        {
            return Err(invalid());
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A password that satisfies the policy. Has no `Display`, and `Debug`
/// prints a placeholder, so the value cannot end up in logs.
pub struct Password(String);

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

impl Password {
    pub const MIN_CHARS: usize = 12;
    pub const MAX_CHARS: usize = 128;

    /// NIST SP 800-63B style: length limits only, no composition rules.
    /// The password may not equal the account's email.
    pub fn parse(
        field: &'static str,
        raw: &str,
        email: Option<&Email>,
    ) -> Result<Self, FieldError> {
        let chars = raw.chars().count();
        if chars < Self::MIN_CHARS {
            return Err(FieldError::new(
                field,
                format!("must be at least {} characters", Self::MIN_CHARS),
            ));
        }
        if chars > Self::MAX_CHARS {
            return Err(FieldError::new(
                field,
                format!("must be at most {} characters", Self::MAX_CHARS),
            ));
        }
        if email.is_some_and(|e| e.as_str().eq_ignore_ascii_case(raw.trim())) {
            return Err(FieldError::new(field, "must not be your email address"));
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// A trimmed, non-empty name of at most 100 characters
/// (display names and workspace names).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name(String);

impl Name {
    pub const MAX_CHARS: usize = 100;

    pub fn parse(field: &'static str, raw: &str) -> Result<Self, FieldError> {
        let value = raw.trim();
        if value.is_empty() {
            return Err(FieldError::new(field, "must not be empty"));
        }
        if value.chars().count() > Self::MAX_CHARS {
            return Err(FieldError::new(
                field,
                format!("must be at most {} characters", Self::MAX_CHARS),
            ));
        }
        if value.chars().any(char::is_control) {
            return Err(FieldError::new(
                field,
                "must not contain control characters",
            ));
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A member's role within one workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Admin,
    Supervisor,
    Agent,
    Analyst,
    BillingManager,
}

impl Role {
    pub const ALL: [Role; 6] = [
        Role::Owner,
        Role::Admin,
        Role::Supervisor,
        Role::Agent,
        Role::Analyst,
        Role::BillingManager,
    ];

    /// The value stored in the database and sent over the API.
    pub const fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::Supervisor => "supervisor",
            Role::Agent => "agent",
            Role::Analyst => "analyst",
            Role::BillingManager => "billing_manager",
        }
    }

    /// Human-readable name, for emails and the UI.
    pub const fn label(self) -> &'static str {
        match self {
            Role::Owner => "Owner",
            Role::Admin => "Administrator",
            Role::Supervisor => "Supervisor",
            Role::Agent => "Agent",
            Role::Analyst => "Analyst",
            Role::BillingManager => "Billing Manager",
        }
    }

    /// Whether this role may invite people and manage invitations.
    pub const fn can_invite(self) -> bool {
        matches!(self, Role::Owner | Role::Admin)
    }

    /// Whether this role may give `target` to someone: owners may give
    /// any role, administrators any role except owner.
    pub const fn can_grant(self, target: Role) -> bool {
        match self {
            Role::Owner => true,
            Role::Admin => !matches!(target, Role::Owner),
            _ => false,
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown role {0:?}")]
pub struct UnknownRole(pub String);

impl FromStr for Role {
    type Err = UnknownRole;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Role::ALL
            .into_iter()
            .find(|r| r.as_str() == s)
            .ok_or_else(|| UnknownRole(s.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_owners_and_admins_grant_roles_and_only_owners_grant_owner() {
        for target in Role::ALL {
            assert!(Role::Owner.can_grant(target));
            assert_eq!(Role::Admin.can_grant(target), target != Role::Owner);
            for other in [
                Role::Supervisor,
                Role::Agent,
                Role::Analyst,
                Role::BillingManager,
            ] {
                assert!(!other.can_grant(target));
                assert!(!other.can_invite());
            }
        }
        assert!(Role::Owner.can_invite() && Role::Admin.can_invite());
    }

    #[test]
    fn email_accepts_and_trims_plausible_addresses() {
        let e = Email::parse("email", "  Wanjiru@Duka.co.ke ").unwrap();
        assert_eq!(e.as_str(), "Wanjiru@Duka.co.ke");
    }

    #[test]
    fn email_rejects_malformed_addresses() {
        for bad in [
            "",
            "plain",
            "@duka.co.ke",
            "a@b",
            "a@@b.com",
            "a b@c.com",
            "a@.com",
            "a@c.",
        ] {
            assert!(
                Email::parse("email", bad).is_err(),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn password_length_limits() {
        assert!(Password::parse("password", "short", None).is_err());
        assert!(Password::parse("password", "exactly12chr", None).is_ok());
        assert!(Password::parse("password", &"x".repeat(129), None).is_err());
        // Counted in characters, not bytes: 12 Swahili/emoji characters are fine.
        assert!(Password::parse("password", "🦁🦁🦁🦁🦁🦁🦁🦁🦁🦁🦁🦁", None).is_ok());
    }

    #[test]
    fn password_may_not_be_the_email() {
        let email = Email::parse("email", "owner@duka.co.ke").unwrap();
        let err = Password::parse("password", "OWNER@duka.co.ke", Some(&email)).unwrap_err();
        assert_eq!(err.field, "password");
    }

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(
            Name::parse("name", "  Duka Ltd ").unwrap().as_str(),
            "Duka Ltd"
        );
        assert!(Name::parse("name", "   ").is_err());
        assert!(Name::parse("name", &"a".repeat(101)).is_err());
        assert!(Name::parse("name", "bad\u{0}name").is_err());
    }

    #[test]
    fn roles_round_trip_through_strings() {
        for role in Role::ALL {
            assert_eq!(role.as_str().parse::<Role>().unwrap(), role);
        }
        assert!("superuser".parse::<Role>().is_err());
    }
}
