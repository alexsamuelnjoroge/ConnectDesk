//! Helpers shared by the API integration tests.
#![allow(dead_code, clippy::unwrap_used)]

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use connectdesk_api::{AppState, WebSettings, router};
use connectdesk_application::auth::AuthSettings;
use connectdesk_infrastructure::mail::{CaptureMailer, Mailer, OutgoingEmail};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

/// Origin the test app accepts (matches `WebSettings::local()`).
pub const ORIGIN: &str = "http://localhost:3000";
pub const PASSWORD: &str = "a long enough password";

pub fn app(pool: PgPool) -> Router {
    app_with(pool, AuthSettings::default())
}

pub fn app_with(pool: PgPool, settings: AuthSettings) -> Router {
    app_with_mail(pool, settings).0
}

/// The app plus the emails it sends.
pub fn app_with_mail(pool: PgPool, settings: AuthSettings) -> (Router, CaptureMailer) {
    let capture = CaptureMailer::default();
    let state = AppState::new(
        pool,
        settings,
        WebSettings::local(),
        Mailer::Capture(capture.clone()),
    );
    (router(state), capture)
}

/// The token from the `#token=` link in an email.
pub fn token_in(email: &OutgoingEmail) -> String {
    let start = email.text.find("#token=").unwrap() + "#token=".len();
    email.text[start..]
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned()
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Resp {
    /// `cd_session=<token>` from `Set-Cookie`, ready to send back.
    pub fn session_cookie(&self) -> Option<String> {
        self.set_cookie()
            .and_then(|c| c.split(';').next().map(str::to_owned))
            .filter(|c| c.starts_with("cd_session=") && c.len() > "cd_session=".len())
    }

    pub fn set_cookie(&self) -> Option<&str> {
        self.headers
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
    }
}

pub struct Call<'a> {
    method: Method,
    uri: &'a str,
    cookie: Option<&'a str>,
    origin: Option<&'a str>,
    body: Option<String>,
    peer: Option<std::net::SocketAddr>,
    forwarded_for: Option<&'a str>,
}

pub fn get(uri: &str) -> Call<'_> {
    Call {
        method: Method::GET,
        uri,
        cookie: None,
        origin: None,
        body: None,
        peer: None,
        forwarded_for: None,
    }
}

/// A same-origin PATCH with a JSON body.
pub fn patch<'a>(uri: &'a str, body: Value) -> Call<'a> {
    Call {
        method: Method::PATCH,
        uri,
        cookie: None,
        origin: Some(ORIGIN),
        body: Some(body.to_string()),
        peer: None,
        forwarded_for: None,
    }
}

/// A same-origin DELETE.
pub fn delete(uri: &str) -> Call<'_> {
    Call {
        method: Method::DELETE,
        uri,
        cookie: None,
        origin: Some(ORIGIN),
        body: None,
        peer: None,
        forwarded_for: None,
    }
}

/// A same-origin POST with a JSON body.
pub fn post<'a>(uri: &'a str, body: Value) -> Call<'a> {
    Call {
        method: Method::POST,
        uri,
        cookie: None,
        origin: Some(ORIGIN),
        body: Some(body.to_string()),
        peer: None,
        forwarded_for: None,
    }
}

impl<'a> Call<'a> {
    pub fn cookie(mut self, cookie: &'a str) -> Self {
        self.cookie = Some(cookie);
        self
    }

    pub fn origin(mut self, origin: Option<&'a str>) -> Self {
        self.origin = origin;
        self
    }

    /// Sets the client address, as `axum::serve` does (rate limits key on it).
    pub fn client_ip(mut self, ip: &str) -> Self {
        self.peer = Some(std::net::SocketAddr::new(ip.parse().unwrap(), 40000));
        self
    }

    /// Sets `X-Forwarded-For`, as a proxy in front of the API would.
    pub fn forwarded_for(mut self, value: &'a str) -> Self {
        self.forwarded_for = Some(value);
        self
    }

    pub fn raw_body(mut self, body: &str) -> Self {
        self.body = Some(body.to_owned());
        self
    }

    pub async fn send(self, app: &Router) -> Resp {
        let mut req = Request::builder().method(self.method).uri(self.uri);
        if let Some(cookie) = self.cookie {
            req = req.header(header::COOKIE, cookie);
        }
        if let Some(origin) = self.origin {
            req = req.header(header::ORIGIN, origin);
        }
        if let Some(value) = self.forwarded_for {
            req = req.header("x-forwarded-for", value);
        }
        if let Some(peer) = self.peer {
            req = req.extension(axum::extract::ConnectInfo(peer));
        }
        let req = match self.body {
            Some(body) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body)),
            None => req.body(Body::empty()),
        }
        .unwrap();

        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        Resp {
            status,
            headers,
            body,
        }
    }
}

/// Signs up a new owner and returns their session cookie and response.
pub async fn signup(app: &Router, email: &str, workspace: &str) -> (String, Resp) {
    let resp = post(
        "/api/v1/auth/signup",
        json!({
            "display_name": "Test Owner",
            "email": email,
            "password": PASSWORD,
            "workspace_name": workspace,
        }),
    )
    .send(app)
    .await;
    assert_eq!(resp.status, StatusCode::CREATED, "{}", resp.body);
    (resp.session_cookie().unwrap(), resp)
}

pub async fn login(app: &Router, email: &str, password: &str) -> Resp {
    post(
        "/api/v1/auth/login",
        json!({ "email": email, "password": password }),
    )
    .send(app)
    .await
}

/// An app with captured email, plus helpers for workspaces and members.
pub struct Ctx {
    pub app: Router,
    pub mail: CaptureMailer,
    pub pool: PgPool,
}

impl Ctx {
    pub fn new(pool: PgPool) -> Self {
        let (app, mail) = app_with_mail(pool.clone(), AuthSettings::default());
        Self { app, mail, pool }
    }

    /// Signs up an owner of a new workspace and verifies their email.
    pub async fn verified_owner(&self, email: &str, workspace: &str) -> String {
        let (cookie, _) = signup(&self.app, email, workspace).await;
        let token = token_in(&self.last_mail_to(email));
        let resp = post("/api/v1/auth/verify-email", json!({ "token": token }))
            .send(&self.app)
            .await;
        assert_eq!(resp.status, StatusCode::NO_CONTENT);
        cookie
    }

    pub fn last_mail_to(&self, to: &str) -> OutgoingEmail {
        self.mail
            .sent()
            .into_iter()
            .rev()
            .find(|m| m.to == to)
            .unwrap()
    }

    pub async fn invite(&self, cookie: &str, email: &str, role: &str) -> Resp {
        post(
            "/api/v1/invitations",
            json!({ "email": email, "role": role }),
        )
        .cookie(cookie)
        .send(&self.app)
        .await
    }

    /// Invites and returns the token from the emailed link.
    pub async fn invite_ok(&self, cookie: &str, email: &str, role: &str) -> String {
        let resp = self.invite(cookie, email, role).await;
        assert_eq!(resp.status, StatusCode::CREATED, "{}", resp.body);
        token_in(&self.last_mail_to(email))
    }

    pub async fn preview(&self, token: &str) -> Resp {
        post("/api/v1/invitations/preview", json!({ "token": token }))
            .send(&self.app)
            .await
    }

    pub async fn accept_new(&self, token: &str, name: &str) -> Resp {
        post(
            "/api/v1/invitations/accept",
            json!({ "token": token, "display_name": name, "password": PASSWORD }),
        )
        .send(&self.app)
        .await
    }

    pub async fn accept_as(&self, cookie: &str, token: &str) -> Resp {
        post("/api/v1/invitations/accept", json!({ "token": token }))
            .cookie(cookie)
            .send(&self.app)
            .await
    }

    pub async fn list(&self, cookie: &str) -> Resp {
        get("/api/v1/invitations")
            .cookie(cookie)
            .send(&self.app)
            .await
    }

    /// A new member with `role` in the owner's workspace; returns their cookie.
    pub async fn member(&self, owner: &str, email: &str, role: &str) -> String {
        let token = self.invite_ok(owner, email, role).await;
        let resp = self.accept_new(&token, "Staff Member").await;
        assert_eq!(resp.status, StatusCode::OK, "{}", resp.body);
        resp.session_cookie().unwrap()
    }
}
