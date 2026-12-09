//! The audit log: what gets recorded, who may read it, pagination and
//! isolation between workspaces.
#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashSet;

use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};
use sqlx::PgPool;

async fn events(t: &Ctx, cookie: &str, query: &str) -> Resp {
    get(&format!("/api/v1/audit-events{query}"))
        .cookie(cookie)
        .send(&t.app)
        .await
}

fn actions(page: &Value) -> Vec<String> {
    page["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn workspace_and_invitation_changes_are_recorded(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;

    let resp = post(
        "/api/v1/invitations",
        json!({ "email": "staff@duka.co.ke", "role": "agent" }),
    )
    .cookie(&owner)
    .client_ip("203.0.113.7")
    .send(&t.app)
    .await;
    assert_eq!(resp.status, StatusCode::CREATED);
    let revoked = resp.body["data"]["id"].as_str().unwrap().to_owned();
    delete(&format!("/api/v1/invitations/{revoked}"))
        .cookie(&owner)
        .send(&t.app)
        .await;
    let token = t.invite_ok(&owner, "staff@duka.co.ke", "supervisor").await;
    t.accept_new(&token, "Staff").await;

    let page = events(&t, &owner, "").await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(
        actions(&page.body),
        [
            "invitation.accepted",
            "invitation.created",
            "invitation.revoked",
            "invitation.created",
            "workspace.created",
        ],
        "newest first"
    );

    let data = &page.body["data"];
    // Accepting is done by the invitee, not the owner.
    assert_eq!(data[0]["actor"]["email"], "staff@duka.co.ke");
    assert_eq!(data[0]["metadata"]["new_account"], true);
    assert_eq!(data[0]["metadata"]["role"], "supervisor");
    let first_invite = &data[3];
    assert_eq!(first_invite["actor"]["display_name"], "Test Owner");
    assert_eq!(first_invite["resource_type"], "invitation");
    assert_eq!(first_invite["resource_id"], revoked.as_str());
    assert_eq!(
        first_invite["metadata"],
        json!({ "email": "staff@duka.co.ke", "role": "agent" })
    );
    assert_eq!(first_invite["ip"], "203.0.113.7");
    assert_eq!(data[4]["metadata"]["name"], "Duka");
    assert_eq!(page.body["meta"]["next_cursor"], Value::Null);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn pages_follow_the_cursor_without_gaps_or_repeats(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    for i in 0..4 {
        t.invite_ok(&owner, &format!("staff{i}@duka.co.ke"), "agent")
            .await;
    }
    // 5 events: workspace.created + 4 invitations.

    let mut seen = Vec::new();
    let mut query = "?limit=2".to_owned();
    let mut pages = 0;
    loop {
        let page = events(&t, &owner, &query).await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        pages += 1;
        for e in page.body["data"].as_array().unwrap() {
            seen.push(e["id"].as_str().unwrap().to_owned());
        }
        match page.body["meta"]["next_cursor"].as_str() {
            Some(cursor) => query = format!("?limit=2&cursor={cursor}"),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    assert_eq!(seen.len(), 5);
    assert_eq!(seen.iter().collect::<HashSet<_>>().len(), 5);
    let mut sorted = seen.clone();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(seen, sorted, "ids descend: newest first");

    // Default page size covers them all.
    let all = events(&t, &owner, "").await;
    assert_eq!(all.body["data"].as_array().unwrap().len(), 5);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn bad_paging_parameters_are_rejected(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    for (query, status, code) in [
        (
            "?limit=0",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
        ),
        (
            "?limit=101",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
        ),
        (
            "?cursor=nope",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
        ),
        ("?limit=ten", StatusCode::BAD_REQUEST, "invalid_query"),
    ] {
        let resp = events(&t, &owner, query).await;
        assert_eq!(resp.status, status, "{query}");
        assert_eq!(resp.body["code"], code, "{query}");
    }
    assert_eq!(
        events(&t, &owner, "?limit=100").await.status,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn only_owners_and_admins_read_the_log(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let admin = t.member(&owner, "admin@duka.co.ke", "admin").await;
    for role in ["supervisor", "agent", "analyst", "billing_manager"] {
        let cookie = t.member(&owner, &format!("{role}@duka.co.ke"), role).await;
        let resp = events(&t, &cookie, "").await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN, "{role}");
        assert_eq!(resp.body["code"], "forbidden");
    }
    assert_eq!(events(&t, &admin, "").await.status, StatusCode::OK);
    assert_eq!(
        get("/api/v1/audit-events").send(&t.app).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn each_workspace_sees_only_its_own_events(pool: PgPool) {
    let t = Ctx::new(pool);
    let duka = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let other = t.verified_owner("owner@other.co.ke", "Other").await;
    t.invite_ok(&duka, "staff@duka.co.ke", "agent").await;

    let page = events(&t, &other, "?limit=100").await;
    assert_eq!(actions(&page.body), ["workspace.created"]);
    assert_eq!(page.body["data"][0]["metadata"]["name"], "Other");

    // A cursor from Duka's log reveals nothing of Duka in Other's.
    let duka_page = events(&t, &duka, "?limit=1").await;
    let cursor = duka_page.body["meta"]["next_cursor"].as_str().unwrap();
    let page = events(&t, &other, &format!("?cursor={cursor}")).await;
    for e in page.body["data"].as_array().unwrap() {
        assert_ne!(e["metadata"]["name"], "Duka");
        assert_ne!(e["action"], "invitation.created");
    }
}
