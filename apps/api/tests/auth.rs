//! Sign-up, login, sessions, CSRF and tenant isolation, end to end against
//! a real PostgreSQL database (ADR-0001).
#![allow(clippy::unwrap_used)]

mod common;

use axum::http::{StatusCode, header};
use common::*;
use connectdesk_application::auth::AuthSettings;
use serde_json::{Value, json};
use sqlx::PgPool;

fn field_names(body: &Value) -> Vec<String> {
    let mut names: Vec<String> = body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["field"].as_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

// ----------------------------------------------------------------- sign-up

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn signup_creates_owner_workspace_and_logs_in(pool: PgPool) {
    let app = app(pool);
    let (cookie, resp) = signup(&app, "wanjiru@duka.co.ke", "Duka Ltd").await;

    let set_cookie = resp.set_cookie().unwrap();
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Lax"), "{set_cookie}");
    assert!(set_cookie.contains("Path=/"), "{set_cookie}");
    assert!(
        !set_cookie.contains("Secure"),
        "http origin: no Secure flag"
    );

    let data = &resp.body["data"];
    assert_eq!(data["user"]["email"], "wanjiru@duka.co.ke");
    assert_eq!(data["user"]["email_verified"], false);
    assert_eq!(data["active_workspace"]["name"], "Duka Ltd");
    assert_eq!(data["active_workspace"]["role"], "owner");
    assert_eq!(resp.body["meta"], json!({}));

    let me = get("/api/v1/auth/me").cookie(&cookie).send(&app).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["data"], resp.body["data"]);

    let ws = get("/api/v1/workspace").cookie(&cookie).send(&app).await;
    assert_eq!(ws.status, StatusCode::OK);
    assert_eq!(ws.body["data"]["name"], "Duka Ltd");
    assert_eq!(ws.body["data"]["time_zone"], "Africa/Nairobi");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn passwords_and_session_tokens_are_never_stored_in_plain_text(pool: PgPool) {
    let app = app(pool.clone());
    let (cookie, _) = signup(&app, "a@duka.co.ke", "A").await;

    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "{hash}"
    );
    assert!(!hash.contains(PASSWORD));

    let token = cookie.trim_start_matches("cd_session=");
    let stored_raw: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sessions WHERE token_hash = $1)")
            .bind(token.as_bytes())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!stored_raw, "the raw token must not be stored");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn signup_reports_every_invalid_field_at_once(pool: PgPool) {
    let app = app(pool);
    let resp = post(
        "/api/v1/auth/signup",
        json!({ "display_name": " ", "email": "nope", "password": "short", "workspace_name": "" }),
    )
    .send(&app)
    .await;

    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        resp.headers.get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
    assert_eq!(resp.body["code"], "validation_failed");
    assert_eq!(
        field_names(&resp.body),
        ["display_name", "email", "password", "workspace_name"]
    );
    assert!(resp.set_cookie().is_none());
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn signup_with_a_registered_email_is_a_conflict(pool: PgPool) {
    let app = app(pool.clone());
    signup(&app, "owner@duka.co.ke", "First").await;

    let resp = post(
        "/api/v1/auth/signup",
        json!({
            "display_name": "Someone",
            "email": "OWNER@Duka.co.ke",
            "password": PASSWORD,
            "workspace_name": "Second",
        }),
    )
    .send(&app)
    .await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
    assert_eq!(resp.body["code"], "email_taken");

    // The failed sign-up left nothing behind (single transaction).
    let workspaces: i64 = sqlx::query_scalar("SELECT count(*) FROM workspaces")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(workspaces, 1);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn malformed_json_is_a_problem_response(pool: PgPool) {
    let app = app(pool);
    let resp = post("/api/v1/auth/login", json!(null))
        .raw_body("{not json")
        .send(&app)
        .await;
    assert_eq!(resp.status, StatusCode::BAD_REQUEST);
    assert_eq!(resp.body["code"], "invalid_body");
}

// ------------------------------------------------------------------- login

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn login_works_and_failures_do_not_reveal_whether_the_email_exists(pool: PgPool) {
    let app = app(pool);
    signup(&app, "owner@duka.co.ke", "Duka").await;

    let ok = login(&app, "Owner@Duka.co.ke", PASSWORD).await;
    assert_eq!(ok.status, StatusCode::OK);
    assert!(ok.session_cookie().is_some());
    assert_eq!(ok.body["data"]["active_workspace"]["name"], "Duka");

    let wrong_password = login(&app, "owner@duka.co.ke", "not the right password").await;
    let unknown_email = login(&app, "nobody@duka.co.ke", PASSWORD).await;
    assert_eq!(wrong_password.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_password.body, unknown_email.body);
    assert_eq!(wrong_password.body["code"], "invalid_credentials");
    assert!(wrong_password.set_cookie().is_none());
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn too_many_failures_lock_the_email_even_for_the_right_password(pool: PgPool) {
    let settings = AuthSettings {
        lockout_threshold: 3,
        ..AuthSettings::default()
    };
    let app = app_with(pool.clone(), settings);
    signup(&app, "owner@duka.co.ke", "Duka").await;

    for _ in 0..3 {
        let r = login(&app, "owner@duka.co.ke", "wrong password!!").await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }
    let locked = login(&app, "owner@duka.co.ke", PASSWORD).await;
    assert_eq!(locked.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        locked.body["code"], "invalid_credentials",
        "looks like any failure"
    );

    // Once the failures fall outside the window, the right password works.
    sqlx::query("UPDATE login_failures SET attempted_at = now() - interval '1 hour'")
        .execute(&pool)
        .await
        .unwrap();
    let ok = login(&app, "owner@duka.co.ke", PASSWORD).await;
    assert_eq!(ok.status, StatusCode::OK);
}

// ---------------------------------------------------------------- sessions

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn requests_without_a_valid_session_are_unauthenticated(pool: PgPool) {
    let app = app(pool);
    let well_formed_but_unknown = format!("cd_session={}", "A".repeat(43));
    for cookie in [
        None,
        Some("cd_session=garbage"),
        Some(well_formed_but_unknown.as_str()),
    ] {
        let mut call = get("/api/v1/auth/me");
        if let Some(c) = cookie {
            call = call.cookie(c);
        }
        let resp = call.send(&app).await;
        assert_eq!(resp.status, StatusCode::UNAUTHORIZED, "{cookie:?}");
        assert_eq!(resp.body["code"], "unauthenticated");
    }
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn logout_ends_the_session_and_clears_the_cookie(pool: PgPool) {
    let app = app(pool);
    let (cookie, _) = signup(&app, "a@duka.co.ke", "A").await;

    let out = post("/api/v1/auth/logout", json!({}))
        .cookie(&cookie)
        .send(&app)
        .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert!(out.set_cookie().unwrap().contains("Max-Age=0"));

    let me = get("/api/v1/auth/me").cookie(&cookie).send(&app).await;
    assert_eq!(me.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn logging_in_again_ends_the_previous_session(pool: PgPool) {
    let app = app(pool);
    let (old_cookie, _) = signup(&app, "a@duka.co.ke", "A").await;

    let again = post(
        "/api/v1/auth/login",
        json!({ "email": "a@duka.co.ke", "password": PASSWORD }),
    )
    .cookie(&old_cookie)
    .send(&app)
    .await;
    assert_eq!(again.status, StatusCode::OK);

    let old = get("/api/v1/auth/me").cookie(&old_cookie).send(&app).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    let new_cookie = again.session_cookie().unwrap();
    let new = get("/api/v1/auth/me").cookie(&new_cookie).send(&app).await;
    assert_eq!(new.status, StatusCode::OK);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn idle_and_expired_sessions_stop_working(pool: PgPool) {
    let app = app(pool.clone());
    let (idle, _) = signup(&app, "idle@duka.co.ke", "A").await;
    let (expired, _) = signup(&app, "expired@duka.co.ke", "B").await;

    sqlx::query(
        "UPDATE sessions SET last_seen_at = now() - interval '8 days'
         WHERE user_id = (SELECT id FROM users WHERE email = 'idle@duka.co.ke')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE sessions SET expires_at = now() - interval '1 second'
         WHERE user_id = (SELECT id FROM users WHERE email = 'expired@duka.co.ke')",
    )
    .execute(&pool)
    .await
    .unwrap();

    for cookie in [&idle, &expired] {
        let resp = get("/api/v1/auth/me").cookie(cookie).send(&app).await;
        assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    }
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn active_sessions_refresh_last_seen(pool: PgPool) {
    let app = app(pool.clone());
    let (cookie, _) = signup(&app, "a@duka.co.ke", "A").await;
    sqlx::query("UPDATE sessions SET last_seen_at = now() - interval '6 days'")
        .execute(&pool)
        .await
        .unwrap();

    let resp = get("/api/v1/auth/me").cookie(&cookie).send(&app).await;
    assert_eq!(resp.status, StatusCode::OK);
    let fresh: bool =
        sqlx::query_scalar("SELECT last_seen_at > now() - interval '1 minute' FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(fresh, "using a session pushes its idle deadline forward");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn cleanup_removes_dead_sessions_only(pool: PgPool) {
    let app = app(pool.clone());
    let (live, _) = signup(&app, "live@duka.co.ke", "A").await;
    signup(&app, "dead@duka.co.ke", "B").await;
    sqlx::query(
        "UPDATE sessions SET expires_at = now() - interval '1 second'
         WHERE user_id = (SELECT id FROM users WHERE email = 'dead@duka.co.ke')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let auth = connectdesk_application::auth::AuthService::new(
        pool.clone(),
        AuthSettings::default(),
        connectdesk_infrastructure::mail::Mailer::Capture(Default::default()),
        connectdesk_application::emails::AppLinks::new(ORIGIN),
    );
    let (sessions, _) = auth.cleanup().await.unwrap();
    assert_eq!(sessions, 1);
    let resp = get("/api/v1/auth/me").cookie(&live).send(&app).await;
    assert_eq!(resp.status, StatusCode::OK);
}

// -------------------------------------------------------------------- CSRF

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn state_changing_requests_from_other_origins_are_refused(pool: PgPool) {
    let app = app(pool);
    signup(&app, "owner@duka.co.ke", "Duka").await;
    let body = json!({ "email": "owner@duka.co.ke", "password": PASSWORD });

    for origin in [
        None,
        Some("https://evil.example"),
        Some("http://localhost:3000.evil.example"),
    ] {
        let resp = post("/api/v1/auth/login", body.clone())
            .origin(origin)
            .send(&app)
            .await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN, "{origin:?}");
        assert_eq!(resp.body["code"], "foreign_origin");
    }

    // Reads are allowed without an Origin header.
    let resp = get("/api/v1/openapi.json").send(&app).await;
    assert_eq!(resp.status, StatusCode::OK);
}

// -------------------------------------------------------- tenant isolation

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn a_user_cannot_switch_into_another_tenants_workspace(pool: PgPool) {
    let app = app(pool);
    let (alice, a) = signup(&app, "alice@a.co.ke", "Alice Ltd").await;
    let (_bob, b) = signup(&app, "bob@b.co.ke", "Bob Ltd").await;
    let bobs_workspace = b.body["data"]["active_workspace"]["id"].clone();

    let resp = post(
        "/api/v1/session/workspace",
        json!({ "workspace_id": bobs_workspace }),
    )
    .cookie(&alice)
    .send(&app)
    .await;
    assert_eq!(
        resp.status,
        StatusCode::NOT_FOUND,
        "not 403: existence is not revealed"
    );

    // Alice still only sees her own workspace.
    let ws = get("/api/v1/workspace").cookie(&alice).send(&app).await;
    assert_eq!(
        ws.body["data"]["id"],
        a.body["data"]["active_workspace"]["id"]
    );
    let me = get("/api/v1/auth/me").cookie(&alice).send(&app).await;
    let workspaces = me.body["data"]["workspaces"].as_array().unwrap();
    assert_eq!(workspaces.len(), 1);
    assert_eq!(workspaces[0]["name"], "Alice Ltd");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn a_tampered_session_workspace_is_rejected(pool: PgPool) {
    // Even if a session row somehow points at another tenant, the membership
    // check on every request refuses it.
    let app = app(pool.clone());
    let (alice, _) = signup(&app, "alice@a.co.ke", "Alice Ltd").await;
    let (_bob, b) = signup(&app, "bob@b.co.ke", "Bob Ltd").await;
    let bobs_workspace: uuid::Uuid = b.body["data"]["active_workspace"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    sqlx::query(
        "UPDATE sessions SET active_tenant_id = $1
         WHERE user_id = (SELECT id FROM users WHERE email = 'alice@a.co.ke')",
    )
    .bind(bobs_workspace)
    .execute(&pool)
    .await
    .unwrap();

    let resp = get("/api/v1/workspace").cookie(&alice).send(&app).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert_eq!(resp.body["code"], "no_active_workspace");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn members_can_switch_between_their_workspaces_until_deactivated(pool: PgPool) {
    let app = app(pool.clone());
    let (alice, _) = signup(&app, "alice@a.co.ke", "Alice Ltd").await;
    let (_bob, b) = signup(&app, "bob@b.co.ke", "Bob Ltd").await;
    let bobs_workspace = b.body["data"]["active_workspace"]["id"].clone();

    // Bob's workspace adds Alice as an agent (invitations come next).
    sqlx::query(
        "INSERT INTO memberships (id, tenant_id, user_id, role)
         SELECT uuidv7(), $1::text::uuid, id, 'agent' FROM users WHERE email = 'alice@a.co.ke'",
    )
    .bind(bobs_workspace.as_str().unwrap())
    .execute(&pool)
    .await
    .unwrap();

    let switched = post(
        "/api/v1/session/workspace",
        json!({ "workspace_id": bobs_workspace }),
    )
    .cookie(&alice)
    .send(&app)
    .await;
    assert_eq!(switched.status, StatusCode::OK);
    assert_eq!(switched.body["data"]["active_workspace"]["role"], "agent");
    assert_eq!(
        switched.body["data"]["workspaces"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let ws = get("/api/v1/workspace").cookie(&alice).send(&app).await;
    assert_eq!(ws.body["data"]["name"], "Bob Ltd");

    // Deactivation takes effect on the very next request.
    sqlx::query(
        "UPDATE memberships SET status = 'deactivated'
         WHERE tenant_id = $1::text::uuid AND role = 'agent'",
    )
    .bind(bobs_workspace.as_str().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let ws = get("/api/v1/workspace").cookie(&alice).send(&app).await;
    assert_eq!(ws.status, StatusCode::FORBIDDEN);
    assert_eq!(ws.body["code"], "no_active_workspace");
}
