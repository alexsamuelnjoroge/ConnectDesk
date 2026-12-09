//! Guards for ADR-0002 §7 that cover every endpoint, including future ones.
//!
//! Every operation in the OpenAPI document must appear in `ROUTES` with the
//! access it needs. A new endpoint fails `every_route_is_classified` until it
//! is added here, and a workspace-scoped one must name the test that proves
//! another workspace can't reach its data.
#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeSet;

use axum::http::StatusCode;
use common::*;
use connectdesk_api::ApiDoc;
use serde_json::json;
use sqlx::PgPool;
use utoipa::OpenApi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    /// No session needed (health, sign-up, login, emailed links).
    Public,
    /// A session, no workspace (the user's own account).
    LoggedIn,
    /// A session with an active membership: data of one workspace. Names
    /// the cross-tenant test as `file::function`.
    Workspace(&'static str),
}

use Access::*;

const ROUTES: &[(&str, &str, Access)] = &[
    ("GET", "/health", Public),
    ("GET", "/health/ready", Public),
    ("POST", "/api/v1/auth/signup", Public),
    ("POST", "/api/v1/auth/login", Public),
    ("POST", "/api/v1/auth/logout", Public),
    ("POST", "/api/v1/auth/verify-email", Public),
    ("POST", "/api/v1/auth/password-reset", Public),
    ("POST", "/api/v1/auth/password-reset/confirm", Public),
    ("POST", "/api/v1/invitations/preview", Public),
    // Public: a new person accepts without an account (existing accounts
    // must be logged in; tested in invitations.rs).
    ("POST", "/api/v1/invitations/accept", Public),
    ("GET", "/api/v1/auth/me", LoggedIn),
    ("POST", "/api/v1/auth/verify-email/resend", LoggedIn),
    (
        "POST",
        "/api/v1/session/workspace",
        Workspace("auth::a_user_cannot_switch_into_another_tenants_workspace"),
    ),
    (
        "GET",
        "/api/v1/workspace",
        Workspace("auth::a_tampered_session_workspace_is_rejected"),
    ),
    (
        "GET",
        "/api/v1/invitations",
        Workspace("invitations::workspaces_cannot_see_or_touch_each_others_invitations"),
    ),
    (
        "POST",
        "/api/v1/invitations",
        Workspace("invitations::workspaces_cannot_see_or_touch_each_others_invitations"),
    ),
    (
        "DELETE",
        "/api/v1/invitations/{id}",
        Workspace("invitations::workspaces_cannot_see_or_touch_each_others_invitations"),
    ),
    (
        "GET",
        "/api/v1/members",
        Workspace("invitations::workspaces_cannot_see_or_touch_each_others_invitations"),
    ),
    (
        "PATCH",
        "/api/v1/members/{id}",
        Workspace("members::members_of_another_workspace_are_not_found"),
    ),
    (
        "POST",
        "/api/v1/members/{id}/deactivate",
        Workspace("members::members_of_another_workspace_are_not_found"),
    ),
    (
        "POST",
        "/api/v1/members/{id}/reactivate",
        Workspace("members::members_of_another_workspace_are_not_found"),
    ),
    (
        "GET",
        "/api/v1/audit-events",
        Workspace("audit::each_workspace_sees_only_its_own_events"),
    ),
];

/// Every (method, path) the OpenAPI document declares.
fn documented_operations() -> BTreeSet<(String, String)> {
    let doc = ApiDoc::openapi();
    let mut ops = BTreeSet::new();
    for (path, item) in &doc.paths.paths {
        for (method, op) in [
            ("GET", &item.get),
            ("POST", &item.post),
            ("PUT", &item.put),
            ("PATCH", &item.patch),
            ("DELETE", &item.delete),
        ] {
            if op.is_some() {
                ops.insert((method.to_owned(), path.clone()));
            }
        }
    }
    ops
}

#[test]
fn every_route_is_classified() {
    let classified: BTreeSet<_> = ROUTES
        .iter()
        .map(|(m, p, _)| ((*m).to_owned(), (*p).to_owned()))
        .collect();
    let documented = documented_operations();
    let unclassified: Vec<_> = documented.difference(&classified).collect();
    let stale: Vec<_> = classified.difference(&documented).collect();
    assert!(
        unclassified.is_empty(),
        "classify these in tests/isolation.rs ROUTES (and, if they touch workspace data, \
         write a cross-tenant test): {unclassified:?}"
    );
    assert!(stale.is_empty(), "no longer in the API: {stale:?}");
}

#[test]
fn named_isolation_tests_exist() {
    let sources = [
        ("auth", include_str!("auth.rs")),
        ("invitations", include_str!("invitations.rs")),
        ("members", include_str!("members.rs")),
        ("audit", include_str!("audit.rs")),
    ];
    for (_, _, access) in ROUTES {
        let Workspace(test) = access else { continue };
        let (file, name) = test.split_once("::").unwrap();
        let (_, source) = sources
            .iter()
            .find(|(f, _)| *f == file)
            .unwrap_or_else(|| panic!("add tests/{file}.rs to `sources`"));
        assert!(
            source.contains(&format!("async fn {name}(")),
            "{test} not found"
        );
    }
}

/// Without a session, everything but the public routes answers 401, before
/// looking at the body or the id.
#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn non_public_routes_refuse_anonymous_calls(pool: PgPool) {
    let app = app(pool);
    let some_id = "01900000-0000-7000-8000-000000000000";
    for (method, path, access) in ROUTES {
        if *access == Public {
            continue;
        }
        let uri = path.replace("{id}", some_id);
        let call = match *method {
            "GET" => get(&uri),
            "DELETE" => delete(&uri),
            "PATCH" => patch(&uri, json!({})),
            "POST" => post(&uri, json!({})),
            other => panic!("add {other} to this test"),
        };
        let resp = call.send(&app).await;
        assert_eq!(
            resp.status,
            StatusCode::UNAUTHORIZED,
            "{method} {path}: {}",
            resp.body
        );
    }
}
