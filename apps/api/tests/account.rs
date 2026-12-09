//! Email verification and password reset, end to end through the router.
#![allow(clippy::unwrap_used)]

mod common;

use axum::Router;
use axum::http::{StatusCode, header};
use common::*;
use connectdesk_application::auth::AuthSettings;
use connectdesk_infrastructure::mail::CaptureMailer;
use serde_json::json;
use sqlx::PgPool;

const NEW_PASSWORD: &str = "a brand new passphrase";

fn setup(pool: PgPool) -> (Router, CaptureMailer) {
    app_with_mail(pool, AuthSettings::default())
}

/// Moves every token's issue time back, as if the resend interval passed.
async fn age_tokens(pool: &PgPool) {
    sqlx::query("UPDATE user_tokens SET created_at = created_at - interval '2 minutes'")
        .execute(pool)
        .await
        .unwrap();
}

async fn request_reset(app: &Router, email: &str) -> StatusCode {
    post("/api/v1/auth/password-reset", json!({ "email": email }))
        .send(app)
        .await
        .status
}

async fn confirm_reset(app: &Router, token: &str, password: &str) -> Resp {
    post(
        "/api/v1/auth/password-reset/confirm",
        json!({ "token": token, "new_password": password }),
    )
    .send(app)
    .await
}

// ------------------------------------------------------- email verification

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn signup_emails_a_link_that_verifies_once(pool: PgPool) {
    let (app, mail) = setup(pool);
    let (cookie, resp) = signup(&app, "owner@duka.co.ke", "Duka").await;
    assert_eq!(resp.body["data"]["user"]["email_verified"], false);

    let sent = mail.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to, "owner@duka.co.ke");
    assert!(
        sent[0]
            .text
            .contains("http://localhost:3000/verify-email#token=")
    );
    let token = token_in(&sent[0]);

    let verify = || post("/api/v1/auth/verify-email", json!({ "token": token }));
    assert_eq!(verify().send(&app).await.status, StatusCode::NO_CONTENT);

    let me = get("/api/v1/auth/me").cookie(&cookie).send(&app).await;
    assert_eq!(me.body["data"]["user"]["email_verified"], true);

    let again = verify().send(&app).await;
    assert_eq!(again.status, StatusCode::BAD_REQUEST);
    assert_eq!(again.body["code"], "invalid_token");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn malformed_and_expired_verification_tokens_are_rejected(pool: PgPool) {
    let (app, mail) = setup(pool.clone());
    signup(&app, "owner@duka.co.ke", "Duka").await;

    for token in ["", "not-a-token", &"A".repeat(43)] {
        let resp = post("/api/v1/auth/verify-email", json!({ "token": token }))
            .send(&app)
            .await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST, "{token}");
        assert_eq!(resp.body["code"], "invalid_token");
    }

    sqlx::query("UPDATE user_tokens SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let token = token_in(&mail.sent()[0]);
    let resp = post("/api/v1/auth/verify-email", json!({ "token": token }))
        .send(&app)
        .await;
    assert_eq!(resp.body["code"], "invalid_token");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn resending_verification_is_throttled(pool: PgPool) {
    let (app, mail) = setup(pool.clone());
    let (cookie, _) = signup(&app, "owner@duka.co.ke", "Duka").await;
    let resend = || post("/api/v1/auth/verify-email/resend", json!({}));

    // The sign-up email went out moments ago.
    let resp = resend().cookie(&cookie).send(&app).await;
    assert_eq!(resp.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.body["code"], "rate_limited");
    assert!(resp.headers.contains_key(header::RETRY_AFTER));
    assert_eq!(mail.sent().len(), 1);

    age_tokens(&pool).await;
    let resp = resend().cookie(&cookie).send(&app).await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT);
    assert_eq!(mail.sent().len(), 2);

    // Both links work until one is used; using one retires the other.
    let newest = token_in(&mail.sent()[1]);
    let resp = post("/api/v1/auth/verify-email", json!({ "token": newest }))
        .send(&app)
        .await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT);
    let older = token_in(&mail.sent()[0]);
    let resp = post("/api/v1/auth/verify-email", json!({ "token": older }))
        .send(&app)
        .await;
    assert_eq!(resp.body["code"], "invalid_token");

    // Already verified: nothing more to send.
    age_tokens(&pool).await;
    let resp = resend().cookie(&cookie).send(&app).await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT);
    assert_eq!(mail.sent().len(), 2);

    let resp = resend().send(&app).await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
}

// ----------------------------------------------------------- password reset

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn reset_requests_do_not_reveal_which_emails_exist(pool: PgPool) {
    let (app, mail) = setup(pool);
    signup(&app, "owner@duka.co.ke", "Duka").await;
    let before = mail.sent().len();

    assert_eq!(
        request_reset(&app, "nobody@duka.co.ke").await,
        StatusCode::ACCEPTED
    );
    assert_eq!(mail.sent().len(), before);

    assert_eq!(
        request_reset(&app, "OWNER@duka.co.ke").await,
        StatusCode::ACCEPTED
    );
    let sent = mail.sent();
    assert_eq!(sent.len(), before + 1);
    assert_eq!(sent[before].to, "owner@duka.co.ke");
    assert!(sent[before].text.contains("/reset-password#token="));

    // A second request straight away is accepted but sends nothing.
    assert_eq!(
        request_reset(&app, "owner@duka.co.ke").await,
        StatusCode::ACCEPTED
    );
    assert_eq!(mail.sent().len(), before + 1);

    let resp = post("/api/v1/auth/password-reset", json!({ "email": "nope" }))
        .send(&app)
        .await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn reset_changes_password_and_ends_every_session(pool: PgPool) {
    let (app, mail) = setup(pool);
    let (first, _) = signup(&app, "owner@duka.co.ke", "Duka").await;
    let second = login(&app, "owner@duka.co.ke", PASSWORD)
        .await
        .session_cookie()
        .unwrap();

    request_reset(&app, "owner@duka.co.ke").await;
    let token = token_in(mail.sent().last().unwrap());
    let resp = confirm_reset(&app, &token, NEW_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT, "{}", resp.body);
    assert!(resp.set_cookie().unwrap().contains("Max-Age=0"));

    for cookie in [&first, &second] {
        let me = get("/api/v1/auth/me").cookie(cookie).send(&app).await;
        assert_eq!(me.status, StatusCode::UNAUTHORIZED);
    }
    let old = login(&app, "owner@duka.co.ke", PASSWORD).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new = login(&app, "owner@duka.co.ke", NEW_PASSWORD).await;
    assert_eq!(new.status, StatusCode::OK);
    // Opening the emailed link proved ownership of the address.
    assert_eq!(new.body["data"]["user"]["email_verified"], true);

    let notice = mail.sent().last().unwrap().clone();
    assert!(notice.subject.contains("password was changed"));

    let reuse = confirm_reset(&app, &token, "yet another passphrase").await;
    assert_eq!(reuse.status, StatusCode::BAD_REQUEST);
    assert_eq!(reuse.body["code"], "invalid_token");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn a_rejected_new_password_leaves_the_link_usable(pool: PgPool) {
    let (app, mail) = setup(pool);
    signup(&app, "owner@duka.co.ke", "Duka").await;
    request_reset(&app, "owner@duka.co.ke").await;
    let token = token_in(mail.sent().last().unwrap());

    for weak in ["short", "owner@duka.co.ke"] {
        let resp = confirm_reset(&app, &token, weak).await;
        assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY, "{weak}");
        assert_eq!(resp.body["errors"][0]["field"], "new_password");
    }
    let resp = confirm_reset(&app, &token, NEW_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn only_the_newest_reset_link_works(pool: PgPool) {
    let (app, mail) = setup(pool.clone());
    signup(&app, "owner@duka.co.ke", "Duka").await;
    request_reset(&app, "owner@duka.co.ke").await;
    let old = token_in(mail.sent().last().unwrap());
    age_tokens(&pool).await;
    request_reset(&app, "owner@duka.co.ke").await;
    let new = token_in(mail.sent().last().unwrap());
    assert_ne!(old, new);

    let resp = confirm_reset(&app, &old, NEW_PASSWORD).await;
    assert_eq!(resp.body["code"], "invalid_token");
    let resp = confirm_reset(&app, &new, NEW_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn expired_reset_links_are_rejected(pool: PgPool) {
    let (app, mail) = setup(pool.clone());
    signup(&app, "owner@duka.co.ke", "Duka").await;
    request_reset(&app, "owner@duka.co.ke").await;
    let token = token_in(mail.sent().last().unwrap());
    sqlx::query("UPDATE user_tokens SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();

    let resp = confirm_reset(&app, &token, NEW_PASSWORD).await;
    assert_eq!(resp.body["code"], "invalid_token");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn reset_lifts_a_login_lockout(pool: PgPool) {
    let (app, mail) = setup(pool);
    signup(&app, "owner@duka.co.ke", "Duka").await;
    for _ in 0..10 {
        login(&app, "owner@duka.co.ke", "wrong password!!").await;
    }
    let locked = login(&app, "owner@duka.co.ke", PASSWORD).await;
    assert_eq!(locked.status, StatusCode::UNAUTHORIZED);

    request_reset(&app, "owner@duka.co.ke").await;
    let token = token_in(mail.sent().last().unwrap());
    confirm_reset(&app, &token, NEW_PASSWORD).await;
    let resp = login(&app, "owner@duka.co.ke", NEW_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::OK);
}
