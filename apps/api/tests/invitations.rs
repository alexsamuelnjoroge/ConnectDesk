//! Invitations and members, end to end through the router, including
//! cross-tenant isolation.
#![allow(clippy::unwrap_used)]

mod common;

use axum::Router;
use axum::http::StatusCode;
use common::*;
use connectdesk_application::auth::AuthSettings;
use connectdesk_infrastructure::mail::{CaptureMailer, OutgoingEmail};
use serde_json::{Value, json};
use sqlx::PgPool;

struct Ctx {
    app: Router,
    mail: CaptureMailer,
    pool: PgPool,
}

impl Ctx {
    fn new(pool: PgPool) -> Self {
        let (app, mail) = app_with_mail(pool.clone(), AuthSettings::default());
        Self { app, mail, pool }
    }

    /// Signs up an owner of a new workspace and verifies their email.
    async fn verified_owner(&self, email: &str, workspace: &str) -> String {
        let (cookie, _) = signup(&self.app, email, workspace).await;
        let token = token_in(&self.last_mail_to(email));
        let resp = post("/api/v1/auth/verify-email", json!({ "token": token }))
            .send(&self.app)
            .await;
        assert_eq!(resp.status, StatusCode::NO_CONTENT);
        cookie
    }

    fn last_mail_to(&self, to: &str) -> OutgoingEmail {
        self.mail
            .sent()
            .into_iter()
            .rev()
            .find(|m| m.to == to)
            .unwrap()
    }

    async fn invite(&self, cookie: &str, email: &str, role: &str) -> Resp {
        post(
            "/api/v1/invitations",
            json!({ "email": email, "role": role }),
        )
        .cookie(cookie)
        .send(&self.app)
        .await
    }

    /// Invites and returns the token from the emailed link.
    async fn invite_ok(&self, cookie: &str, email: &str, role: &str) -> String {
        let resp = self.invite(cookie, email, role).await;
        assert_eq!(resp.status, StatusCode::CREATED, "{}", resp.body);
        token_in(&self.last_mail_to(email))
    }

    async fn preview(&self, token: &str) -> Resp {
        post("/api/v1/invitations/preview", json!({ "token": token }))
            .send(&self.app)
            .await
    }

    async fn accept_new(&self, token: &str, name: &str) -> Resp {
        post(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": name, "password": PASSWORD }),
        )
        .send(&self.app)
        .await
    }

    async fn accept_as(&self, cookie: &str, token: &str) -> Resp {
        post("/api/v1/invitations/accept", json!({ "token": token }))
            .cookie(cookie)
            .send(&self.app)
            .await
    }

    async fn list(&self, cookie: &str) -> Resp {
        get("/api/v1/invitations")
            .cookie(cookie)
            .send(&self.app)
            .await
    }

    /// A new member with `role` in the owner's workspace; returns their cookie.
    async fn member(&self, owner: &str, email: &str, role: &str) -> String {
        let token = self.invite_ok(owner, email, role).await;
        let resp = self.accept_new(&token, "Staff Member").await;
        assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
        resp.session_cookie().unwrap()
    }
}

fn active_role(me: &Value) -> &Value {
    &me["data"]["active_workspace"]["role"]
}

// ------------------------------------------------------------ happy paths

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn a_new_person_accepts_with_a_name_and_password(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;

    let resp = t.invite(&owner, "Otieno@Duka.co.ke", "agent").await;
    assert_eq!(resp.status, StatusCode::CREATED, "{}", resp.body);
    assert_eq!(resp.body["data"]["email"], "Otieno@Duka.co.ke");
    assert_eq!(resp.body["data"]["role"], "agent");
    assert_eq!(resp.body["data"]["invited_by_name"], "Test Owner");

    let email = t.last_mail_to("Otieno@Duka.co.ke");
    assert!(email.subject.contains("Duka"));
    assert!(email.text.contains("as Agent"));
    assert!(email.text.contains("/invitations/accept#token="));
    let token = token_in(&email);

    let list = t.list(&owner).await;
    assert_eq!(list.body["data"].as_array().unwrap().len(), 1);

    let preview = t.preview(&token).await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.body["data"]["workspace_name"], "Duka");
    assert_eq!(preview.body["data"]["role"], "agent");
    assert_eq!(preview.body["data"]["account_exists"], false);

    let missing = post("/api/v1/invitations/accept", json!({ "token": token }))
        .send(&t.app)
        .await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    let fields: Vec<_> = missing.body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, ["display_name", "password"]);

    let joined = t.accept_new(&token, "Otieno").await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let cookie = joined.session_cookie().unwrap();
    assert_eq!(active_role(&joined.body), "agent");
    assert_eq!(joined.body["data"]["active_workspace"]["name"], "Duka");
    assert_eq!(joined.body["data"]["user"]["email_verified"], true);

    let me = get("/api/v1/auth/me").cookie(&cookie).send(&t.app).await;
    assert_eq!(me.status, StatusCode::OK);

    // Single use, and no longer listed.
    assert_eq!(
        t.accept_new(&token, "Again").await.body["code"],
        "invalid_token"
    );
    assert_eq!(t.list(&owner).await.body["data"], json!([]));

    let members = get("/api/v1/members").cookie(&cookie).send(&t.app).await;
    let names: Vec<_> = members.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["display_name"].clone(), m["role"].clone()))
        .collect();
    assert_eq!(
        names,
        [
            (json!("Otieno"), json!("agent")),
            (json!("Test Owner"), json!("owner"))
        ]
    );
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn an_existing_account_must_be_logged_in_to_accept(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let (invitee, _) = signup(&t.app, "amina@shop.co.ke", "Amina's Shop").await;
    let token = t.invite_ok(&owner, "amina@shop.co.ke", "supervisor").await;

    assert_eq!(t.preview(&token).await.body["data"]["account_exists"], true);

    let anonymous = t.accept_new(&token, "Someone").await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    let wrong = t.accept_as(&owner, &token).await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(wrong.body["code"], "wrong_account");

    let joined = t.accept_as(&invitee, &token).await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    assert!(joined.set_cookie().is_none(), "keeps the existing session");
    assert_eq!(active_role(&joined.body), "supervisor");
    assert_eq!(
        joined.body["data"]["workspaces"].as_array().unwrap().len(),
        2
    );
    // Following the link proved the mailbox.
    assert_eq!(joined.body["data"]["user"]["email_verified"], true);

    let workspace = get("/api/v1/workspace").cookie(&invitee).send(&t.app).await;
    assert_eq!(workspace.body["data"]["name"], "Duka");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn a_deactivated_member_is_reactivated_with_the_new_role(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let staff = t.member(&owner, "staff@duka.co.ke", "agent").await;
    sqlx::query(
        "UPDATE memberships SET status = 'deactivated'
         WHERE user_id = (SELECT id FROM users WHERE email = 'staff@duka.co.ke')",
    )
    .execute(&t.pool)
    .await
    .unwrap();

    let token = t.invite_ok(&owner, "staff@duka.co.ke", "analyst").await;
    let joined = t.accept_as(&staff, &token).await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    assert_eq!(active_role(&joined.body), "analyst");
}

// ------------------------------------------------------------ permissions

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn only_owners_and_admins_invite_and_only_owners_invite_owners(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let admin = t.member(&owner, "admin@duka.co.ke", "admin").await;
    let agent = t.member(&owner, "agent@duka.co.ke", "agent").await;

    for (cookie, role) in [(&agent, "agent"), (&admin, "owner")] {
        let resp = t.invite(cookie, "new@duka.co.ke", role).await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN, "{role}");
        assert_eq!(resp.body["code"], "forbidden");
    }
    assert_eq!(t.list(&agent).await.status, StatusCode::FORBIDDEN);

    assert_eq!(
        t.invite(&admin, "new@duka.co.ke", "admin").await.status,
        StatusCode::CREATED
    );
    let owner_invite = t.invite(&owner, "co-owner@duka.co.ke", "owner").await;
    assert_eq!(owner_invite.status, StatusCode::CREATED);

    // An admin can't revoke an invitation for a role they couldn't grant.
    let id = owner_invite.body["data"]["id"].as_str().unwrap();
    let uri = format!("/api/v1/invitations/{id}");
    let resp = delete(&uri).cookie(&admin).send(&t.app).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);

    // Everyone in the workspace can see who is in it.
    let members = get("/api/v1/members").cookie(&agent).send(&t.app).await;
    assert_eq!(members.body["data"].as_array().unwrap().len(), 3);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn an_unverified_owner_cannot_invite(pool: PgPool) {
    let t = Ctx::new(pool);
    let (owner, _) = signup(&t.app, "owner@duka.co.ke", "Duka").await;
    let resp = t.invite(&owner, "new@duka.co.ke", "agent").await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert_eq!(resp.body["code"], "email_unverified");
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn invite_input_is_validated(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let resp = t.invite(&owner, "not-an-email", "agent").await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    let resp = t.invite(&owner, "new@duka.co.ke", "emperor").await;
    assert_eq!(resp.status, StatusCode::BAD_REQUEST);
    assert_eq!(resp.body["code"], "invalid_body");
    let resp = t.invite(&owner, "OWNER@duka.co.ke", "agent").await;
    assert_eq!(resp.status, StatusCode::CONFLICT);
    assert_eq!(resp.body["code"], "already_member");
}

// ----------------------------------------------------- lifecycle of a link

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn reinviting_replaces_the_previous_link(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let first = t.invite_ok(&owner, "new@duka.co.ke", "agent").await;
    let second = t.invite_ok(&owner, "new@duka.co.ke", "supervisor").await;

    assert_eq!(t.preview(&first).await.body["code"], "invalid_token");
    assert_eq!(t.preview(&second).await.body["data"]["role"], "supervisor");
    assert_eq!(
        t.list(&owner).await.body["data"].as_array().unwrap().len(),
        1
    );
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn revoked_and_expired_links_stop_working(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;

    let token = t.invite_ok(&owner, "revoked@duka.co.ke", "agent").await;
    let id = t.list(&owner).await.body["data"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let uri = format!("/api/v1/invitations/{id}");
    assert_eq!(
        delete(&uri).cookie(&owner).send(&t.app).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        t.accept_new(&token, "X").await.body["code"],
        "invalid_token"
    );
    assert_eq!(
        delete(&uri).cookie(&owner).send(&t.app).await.status,
        StatusCode::NOT_FOUND
    );

    let token = t.invite_ok(&owner, "late@duka.co.ke", "agent").await;
    sqlx::query("UPDATE invitations SET expires_at = now() - interval '1 second'")
        .execute(&t.pool)
        .await
        .unwrap();
    assert_eq!(t.preview(&token).await.body["code"], "invalid_token");
    assert_eq!(
        t.accept_new(&token, "X").await.body["code"],
        "invalid_token"
    );
    // Expired invitations stay listed so admins can invite again.
    assert_eq!(
        t.list(&owner).await.body["data"].as_array().unwrap().len(),
        1
    );
}

// -------------------------------------------------------- tenant isolation

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn workspaces_cannot_see_or_touch_each_others_invitations(pool: PgPool) {
    let t = Ctx::new(pool);
    let duka = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let other = t.verified_owner("owner@other.co.ke", "Other").await;
    t.invite_ok(&duka, "staff@duka.co.ke", "agent").await;
    let id = t.list(&duka).await.body["data"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    assert_eq!(t.list(&other).await.body["data"], json!([]));
    let uri = format!("/api/v1/invitations/{id}");
    let resp = delete(&uri).cookie(&other).send(&t.app).await;
    assert_eq!(resp.status, StatusCode::NOT_FOUND);
    assert_eq!(
        t.list(&duka).await.body["data"].as_array().unwrap().len(),
        1
    );

    let members = get("/api/v1/members").cookie(&other).send(&t.app).await;
    let emails: Vec<_> = members.body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["email"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(emails, ["owner@other.co.ke"]);
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn invitation_endpoints_require_a_session(pool: PgPool) {
    let t = Ctx::new(pool);
    let resp = post(
        "/api/v1/invitations",
        json!({ "email": "a@b.co", "role": "agent" }),
    )
    .send(&t.app)
    .await;
    assert_eq!(resp.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        get("/api/v1/invitations").send(&t.app).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get("/api/v1/members").send(&t.app).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrator = "connectdesk_infrastructure::db::MIGRATOR")]
async fn me_reports_what_the_role_allows(pool: PgPool) {
    let t = Ctx::new(pool);
    let owner = t.verified_owner("owner@duka.co.ke", "Duka").await;
    let agent = t.member(&owner, "agent@duka.co.ke", "agent").await;

    let codes = |me: &Value, key: &str| -> Vec<String> {
        me["data"]["active_workspace"][key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    let me = get("/api/v1/auth/me").cookie(&owner).send(&t.app).await;
    assert!(codes(&me.body, "permissions").contains(&"members.invite".into()));
    assert_eq!(codes(&me.body, "grantable_roles").len(), 6);

    let me = get("/api/v1/auth/me").cookie(&agent).send(&t.app).await;
    let permissions = codes(&me.body, "permissions");
    assert!(permissions.contains(&"messages.send".into()));
    assert!(!permissions.contains(&"members.invite".into()));
    assert!(codes(&me.body, "grantable_roles").is_empty());
}
