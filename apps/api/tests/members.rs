//! Changing members: roles, deactivation, reactivation, the role hierarchy,
//! the last-owner rule and isolation between workspaces.
#![allow(clippy::unwrap_used)]

mod common;

use axum::Router;
use axum::http::StatusCode;
use common::*;
use serde_json::{Value, json};
use sqlx::PgPool;

async fn membership_id(t: &Ctx, cookie: &str, email: &str) -> String {
    let members = get("/api/v1/members").cookie(cookie).send(&t.app).await;
    members.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["email"] == email)
        .unwrap()["membership_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn set_role(app: &Router, cookie: &str, id: &str, role: &str) -> Resp {
    patch(&format!("/api/v1/members/{id}"), json!({ "role": role }))
        .cookie(cookie)
        .send(app)
        .await
}

async fn act(app: &Router, cookie: &str, id: &str, action: &str) -> Resp {
    post(&format!("/api/v1/members/{id}/{action}"), json!({}))
        .cookie(cookie)
        .send(app)
        .await
}

async fn audit_actions(t: &Ctx, owner: &str) -> Vec<Value> {
    get("/api/v1/audit-events")
        .cookie(owner)
        .send(&t.app)
        .await
        .body["data"]
        .as_array()
        .unwrap()
        .clone()
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn an_owner_changes_a_role_and_it_is_audited(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let agent = t.member(&owner, "agent@duka.co.ke", "agent").await;
    let id = membership_id(&t, &owner, "agent@duka.co.ke").await;

    let resp = set_role(&t.app, &owner, &id, "supervisor").await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    assert_eq!(resp.body["data"]["role"], "supervisor");

    // Takes effect on the member's next request.
    let me = get("/api/v1/auth/me").cookie(&agent).send(&t.app).await;
    assert_eq!(me.body["data"]["active_workspace"]["role"], "supervisor");

    let events = audit_actions(&t, &owner).await;
    assert_eq!(events[0]["action"], "member.role_changed");
    assert_eq!(events[0]["resource_id"], id.as_str());
    assert_eq!(events[0]["metadata"]["from"], "agent");
    assert_eq!(events[0]["metadata"]["to"], "supervisor");

    // Asking for the role it already has changes and records nothing.
    let again = set_role(&t.app, &owner, &id, "supervisor").await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(audit_actions(&t, &owner).await.len(), events.len());
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn administrators_cannot_touch_owners_or_make_owners(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let admin = t.member(&owner, "admin@duka.co.ke", "admin").await;
    t.member(&owner, "agent@duka.co.ke", "agent").await;
    let owner_id = membership_id(&t, &owner, "owner@duka.co.ke").await;
    let agent_id = membership_id(&t, &owner, "agent@duka.co.ke").await;

    assert_eq!(
        set_role(&t.app, &admin, &agent_id, "analyst").await.status,
        StatusCode::OK
    );
    for resp in [
        set_role(&t.app, &admin, &agent_id, "owner").await,
        set_role(&t.app, &admin, &owner_id, "agent").await,
        act(&t.app, &admin, &owner_id, "deactivate").await,
    ] {
        assert_eq!(resp.status, StatusCode::FORBIDDEN, "{}", resp.body);
        assert_eq!(resp.body["code"], "forbidden");
    }
    let me = get("/api/v1/auth/me").cookie(&owner).send(&t.app).await;
    assert_eq!(me.body["data"]["active_workspace"]["role"], "owner");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn other_roles_cannot_manage_members(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    t.member(&owner, "agent@duka.co.ke", "agent").await;
    let agent_id = membership_id(&t, &owner, "agent@duka.co.ke").await;
    for role in ["supervisor", "agent", "analyst", "billing_manager"] {
        let cookie = t
            .member(&owner, &format!("x-{role}@duka.co.ke"), role)
            .await;
        let resp = set_role(&t.app, &cookie, &agent_id, "analyst").await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN, "{role}");
        let resp = act(&t.app, &cookie, &agent_id, "deactivate").await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN, "{role}");
    }
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn nobody_changes_their_own_membership(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let own_id = membership_id(&t, &owner, "owner@duka.co.ke").await;
    for resp in [
        set_role(&t.app, &owner, &own_id, "admin").await,
        act(&t.app, &owner, &own_id, "deactivate").await,
    ] {
        assert_eq!(resp.status, StatusCode::FORBIDDEN);
        assert_eq!(resp.body["code"], "cannot_change_self");
    }
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn two_owners_demoting_each_other_at_once_leave_one_owner(pool: PgPool) {
    let t = Ctx::new(pool.clone());
    let a = t.verified_owner("a@duka.co.ke", "Duka").await;
    let b = t.member(&a, "b@duka.co.ke", "owner").await;
    let a_id = membership_id(&t, &a, "a@duka.co.ke").await;
    let b_id = membership_id(&t, &a, "b@duka.co.ke").await;

    let (ra, rb) = tokio::join!(
        set_role(&t.app, &a, &b_id, "agent"),
        set_role(&t.app, &b, &a_id, "agent"),
    );
    let mut statuses = [ra.status, rb.status];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::FORBIDDEN],
        "{} / {}",
        ra.body,
        rb.body
    );

    let owners: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM memberships WHERE role = 'owner' AND status = 'active'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(owners, 1);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn a_deactivated_member_loses_access_until_reactivated(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let staff = t.member(&owner, "staff@duka.co.ke", "agent").await;
    let id = membership_id(&t, &owner, "staff@duka.co.ke").await;
    let workspace_id = get("/api/v1/auth/me")
        .cookie(&owner)
        .send(&t.app)
        .await
        .body["data"]["active_workspace"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let resp = act(&t.app, &owner, &id, "deactivate").await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
    assert_eq!(resp.body["data"]["active"], false);

    // Still logged in, but no longer in the workspace.
    let me = get("/api/v1/auth/me").cookie(&staff).send(&t.app).await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["data"]["active_workspace"], Value::Null);
    assert_eq!(me.body["data"]["workspaces"], json!([]));
    let resp = get("/api/v1/members").cookie(&staff).send(&t.app).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    let resp = post(
        "/api/v1/session/workspace",
        json!({ "workspace_id": workspace_id }),
    )
    .cookie(&staff)
    .send(&t.app)
    .await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);

    let members = get("/api/v1/members").cookie(&owner).send(&t.app).await;
    assert!(
        members.body["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["active"] == false)
    );

    let resp = act(&t.app, &owner, &id, "reactivate").await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.body["data"]["role"], "agent");
    let resp = post(
        "/api/v1/session/workspace",
        json!({ "workspace_id": workspace_id }),
    )
    .cookie(&staff)
    .send(&t.app)
    .await;
    assert_eq!(resp.status, StatusCode::OK);

    let events = audit_actions(&t, &owner).await;
    assert_eq!(events[0]["action"], "member.reactivated");
    assert_eq!(events[1]["action"], "member.deactivated");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn members_of_another_workspace_are_not_found(pool: PgPool) {
    let t = Ctx::new(pool);
    let duka = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let other = t.verified_owner("owner@other.co.ke", "Other").await;
    t.member(&duka, "staff@duka.co.ke", "agent").await;
    let id = membership_id(&t, &duka, "staff@duka.co.ke").await;

    for resp in [
        set_role(&t.app, &other, &id, "admin").await,
        act(&t.app, &other, &id, "deactivate").await,
        act(&t.app, &other, &id, "reactivate").await,
    ] {
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "{}", resp.body);
    }
    let members = get("/api/v1/members").cookie(&duka).send(&t.app).await;
    let staff = members.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["email"] == "staff@duka.co.ke")
        .unwrap()
        .clone();
    assert_eq!(
        (staff["role"].clone(), staff["active"].clone()),
        (json!("agent"), json!(true))
    );

    let unknown = "01900000-0000-7000-8000-000000000000";
    assert_eq!(
        set_role(&t.app, &duka, unknown, "admin").await.status,
        StatusCode::NOT_FOUND
    );
}
