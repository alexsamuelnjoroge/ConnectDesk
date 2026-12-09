//! Password hashing (Argon2id) and opaque random tokens.
//!
//! Everything here is CPU-bound and synchronous. Callers on the async
//! runtime must use `tokio::task::spawn_blocking` for password functions.

use std::sync::LazyLock;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum SecurityError {
    #[error("password hashing failed: {0}")]
    Hash(String),
    #[error("stored password hash is malformed: {0}")]
    MalformedHash(String),
    #[error("operating system random number generator failed: {0}")]
    Random(String),
}

/// OWASP baseline for Argon2id: 19 MiB memory, 2 iterations, 1 lane.
fn argon2() -> Result<Argon2<'static>, SecurityError> {
    let params =
        Params::new(19 * 1024, 2, 1, None).map_err(|e| SecurityError::Hash(e.to_string()))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Hashes a password into a PHC string (`$argon2id$v=19$m=19456,t=2,p=1$...`).
pub fn hash_password(password: &str) -> Result<String, SecurityError> {
    let hash: PasswordHash = argon2()?
        .hash_password(password.as_bytes())
        .map_err(|e| SecurityError::Hash(e.to_string()))?;
    Ok(hash.to_string())
}

/// Result of checking a password against a stored hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verification {
    pub valid: bool,
    /// The stored hash uses older parameters; re-hash on successful login.
    pub needs_rehash: bool,
}

/// Checks `password` against a stored PHC string, in constant time with
/// respect to the password.
pub fn verify_password(password: &str, stored: &str) -> Result<Verification, SecurityError> {
    let parsed =
        PasswordHash::new(stored).map_err(|e| SecurityError::MalformedHash(e.to_string()))?;
    let hasher = argon2()?;
    let valid = hasher.verify_password(password.as_bytes(), &parsed).is_ok();
    // Compare only the cost settings: a parsed hash also records its output
    // length, which the configured params leave implicit.
    let wanted = hasher.params();
    let stored_costs = Params::try_from(&parsed)
        .ok()
        .map(|p| (p.m_cost(), p.t_cost(), p.p_cost()));
    let needs_rehash = parsed.algorithm.as_str() != "argon2id"
        || stored_costs != Some((wanted.m_cost(), wanted.t_cost(), wanted.p_cost()));
    Ok(Verification {
        valid,
        needs_rehash,
    })
}

/// A real Argon2id hash of a random password, computed once. Verifying
/// against it when an account does not exist makes "unknown email" take
/// as long as "wrong password", so timing does not reveal which emails
/// are registered.
static DUMMY_HASH: LazyLock<Option<String>> = LazyLock::new(|| {
    let token = OpaqueToken::generate().ok()?;
    hash_password(&token.secret).ok()
});

/// Spends the same effort as a real verification, then fails.
pub fn verify_password_dummy(password: &str) {
    if let Some(hash) = DUMMY_HASH.as_deref() {
        let _ = verify_password(password, hash);
    }
}

/// Length of the random part of a token, in bytes (256 bits).
const TOKEN_BYTES: usize = 32;

/// A random bearer token (session cookie, invitation link, reset link).
/// The `secret` goes to the user exactly once; only `hash` is stored.
pub struct OpaqueToken {
    pub secret: String,
    pub hash: [u8; 32],
}

impl OpaqueToken {
    pub fn generate() -> Result<Self, SecurityError> {
        let mut bytes = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes).map_err(|e| SecurityError::Random(e.to_string()))?;
        let secret = URL_SAFE_NO_PAD.encode(bytes);
        let hash = sha256(secret.as_bytes());
        Ok(Self { secret, hash })
    }
}

/// Hashes a token presented by a client so it can be looked up. Returns
/// `None` for values that cannot be one of our tokens, so obvious garbage
/// never reaches the database.
pub fn hash_presented_token(presented: &str) -> Option<[u8; 32]> {
    let decoded = URL_SAFE_NO_PAD.decode(presented).ok()?;
    (decoded.len() == TOKEN_BYTES).then(|| sha256(presented.as_bytes()))
}

fn sha256(input: &[u8]) -> [u8; 32] {
    Sha256::digest(input).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_with_argon2id_owasp_params_and_verifies() {
        let hash = hash_password("correct horse battery").unwrap();
        assert!(
            hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
            "{hash}"
        );
        let ok = verify_password("correct horse battery", &hash).unwrap();
        assert_eq!(
            ok,
            Verification {
                valid: true,
                needs_rehash: false
            }
        );
        assert!(!verify_password("wrong password!", &hash).unwrap().valid);
    }

    #[test]
    fn same_password_hashes_differently_each_time() {
        assert_ne!(
            hash_password("same password").unwrap(),
            hash_password("same password").unwrap()
        );
    }

    #[test]
    fn flags_hashes_with_weaker_params_for_rehash() {
        let weak = Argon2::new(
            Algorithm::Argon2id,
            Version::V0x13,
            Params::new(8 * 1024, 1, 1, None).unwrap(),
        );
        let hash: PasswordHash = weak.hash_password(b"legacy password").unwrap();
        let v = verify_password("legacy password", &hash.to_string()).unwrap();
        assert!(v.valid && v.needs_rehash);
    }

    #[test]
    fn malformed_stored_hash_is_an_error_not_a_match() {
        assert!(verify_password("anything", "not-a-phc-string").is_err());
    }

    #[test]
    fn tokens_are_unique_and_hash_to_their_stored_value() {
        let a = OpaqueToken::generate().unwrap();
        let b = OpaqueToken::generate().unwrap();
        assert_ne!(a.secret, b.secret);
        assert_eq!(a.secret.len(), 43); // 32 bytes, base64url without padding
        assert_eq!(hash_presented_token(&a.secret), Some(a.hash));
    }

    #[test]
    fn garbage_tokens_are_rejected_before_lookup() {
        assert_eq!(hash_presented_token(""), None);
        assert_eq!(hash_presented_token("not base64 !!"), None);
        assert_eq!(hash_presented_token("c2hvcnQ"), None); // valid base64, wrong length
    }
}
