//! Per-IP rate limits, through the real router.
#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use axum::Router;
use axum::http::{StatusCode, header};
use common::*;
use connectdesk_api::rate_limit::{Limit, RateLimits};
use connectdesk_api::{AppState, WebSettings, router};
use connectdesk_application::auth::AuthSettings;
use connectdesk_infrastructure::mail::Mailer;
use serde_json::json;
use sqlx::PgPool;

/// Two requests per client per policy, then one more per minute.
fn tight(pool: PgPool) -> Router {
    let two = Limit::new(2, Duration::from_secs(120));
    let state = AppState::new(
        pool,
        AuthSettings::default(),
        WebSettings::local(),
        Mailer::Capture(Default::default()),
    )
    .with_rate_limits(RateLimits {
        login: two,
        signup: two,
        email_request: two,
        invite: two,
        token_redeem: two,
    });
    router(state)
}

async fn login_from(app: &Router, ip: &str) -> Resp {
    post(
        "/api/v1/auth/login",
        json!({ "email": "owner@duka.co.ke", "password": PASSWORD }),
    )
    .client_ip(ip)
    .send(app)
    .await
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn too_many_logins_from_one_address_get_429(pool: PgPool) {
    let app = tight(pool);
    signup(&app, "owner@duka.co.ke", "Duka").await;

    for _ in 0..2 {
        assert_eq!(login_from(&app, "203.0.113.7").await.status, StatusCode::OK);
    }
    let limited = login_from(&app, "203.0.113.7").await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.body["code"], "rate_limited");
    let retry: u64 = limited.headers[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=60).contains(&retry), "{retry}");

    // Another client is unaffected, and so are other endpoints.
    assert_eq!(login_from(&app, "203.0.113.8").await.status, StatusCode::OK);
    let reset = post(
        "/api/v1/auth/password-reset",
        json!({ "email": "owner@duka.co.ke" }),
    )
    .client_ip("203.0.113.7")
    .send(&app)
    .await;
    assert_eq!(reset.status, StatusCode::ACCEPTED);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn token_endpoints_share_one_budget(pool: PgPool) {
    let app = tight(pool);
    let call = |uri: &'static str| post(uri, json!({ "token": "guess" })).client_ip("2001:db8::1");
    assert_eq!(
        call("/api/v1/auth/verify-email").send(&app).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call("/api/v1/invitations/preview").send(&app).await.status,
        StatusCode::BAD_REQUEST
    );
    // Same /64, so the same client.
    let third = post("/api/v1/invitations/accept", json!({ "token": "guess" }))
        .client_ip("2001:db8::ffff")
        .send(&app)
        .await;
    assert_eq!(third.status, StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn reading_endpoints_are_not_limited(pool: PgPool) {
    let app = tight(pool);
    let (cookie, _) = signup(&app, "owner@duka.co.ke", "Duka").await;
    for _ in 0..5 {
        let me = get("/api/v1/auth/me")
            .cookie(&cookie)
            .client_ip("203.0.113.7")
            .send(&app)
            .await;
        assert_eq!(me.status, StatusCode::OK);
    }
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn clients_behind_the_trusted_web_proxy_are_told_apart(pool: PgPool) {
    let app = tight(pool);
    signup(&app, "owner@duka.co.ke", "Duka").await;
    // The Next.js server on this machine forwards for two browsers.
    let via_proxy = |client: &'static str| {
        post(
            "/api/v1/auth/login",
            json!({ "email": "owner@duka.co.ke", "password": PASSWORD }),
        )
        .client_ip("127.0.0.1")
        .forwarded_for(client)
    };
    for _ in 0..2 {
        assert_eq!(
            via_proxy("198.51.100.1").send(&app).await.status,
            StatusCode::OK
        );
    }
    assert_eq!(
        via_proxy("198.51.100.1").send(&app).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        via_proxy("198.51.100.2").send(&app).await.status,
        StatusCode::OK
    );

    // An untrusted caller can't dodge the limit by claiming to forward.
    let mut statuses = Vec::new();
    for claimed in ["192.0.2.1", "192.0.2.2", "192.0.2.3"] {
        let resp = post(
            "/api/v1/auth/login",
            json!({ "email": "owner@duka.co.ke", "password": PASSWORD }),
        )
        .client_ip("203.0.113.50")
        .forwarded_for(claimed)
        .send(&app)
        .await;
        statuses.push(resp.status);
    }
    assert_eq!(
        statuses,
        [
            StatusCode::OK,
            StatusCode::OK,
            StatusCode::TOO_MANY_REQUESTS
        ]
    );
}
