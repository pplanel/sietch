//! The Dashboard service, driven through the HTTP transport's router: the page is served without
//! the bearer token, and nothing beside it is.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
    routing::get,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sietch_auth::{Auth, InMemoryAuth};
use sietch_daemon::{DashboardService, HttpService as _};
use sietch_state::{Expected, Key, State};
use sietch_transport::{Http, HttpRoutes};
use tower::ServiceExt as _;

async fn get_with(
    state: State,
    auth: impl Auth + 'static,
    token: Option<&str>,
    uri: &str,
) -> anyhow::Result<Response> {
    let http = Http::new(SocketAddr::from(([127, 0, 0, 1], 0)), Arc::new(auth));
    let other = axum::Router::new().route("/health", get(|| async { "up" }));
    let mut request = Request::get(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let request = request.body(Body::empty())?;
    let _other = http.routes().mount(HttpRoutes::protected(other))?;
    Ok(serve(&http, DashboardService::new(state).routes())?
        .oneshot(request)
        .await?)
}

async fn get_path(uri: &str) -> anyhow::Result<Response> {
    get_with(State::start(), InMemoryAuth::refusing_all(), None, uri).await
}

#[tokio::test]
async fn the_page_is_served_without_a_token_and_locked_to_its_own_origin() -> anyhow::Result<()> {
    let response = get_path("/dashboard").await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .is_some_and(|kind| kind.starts_with("text/html"))
    );
    let policy = response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|policy| policy.to_str().ok())
        .map(str::to_owned);
    assert!(policy.is_some_and(|policy| policy.contains("connect-src 'self'")));
    let bytes = response.into_body().collect().await?.to_bytes();
    assert!(String::from_utf8(bytes.to_vec())?.contains("<title>sietch</title>"));
    Ok(())
}

#[tokio::test]
async fn the_state_is_shown_serialized_to_a_caller_the_daemon_accepts() -> anyhow::Result<()> {
    let state = State::start();
    state
        .put(
            &Key::parse("session/1")?,
            &json!({"objective": "x"}),
            Expected::Absent,
        )
        .await?;
    let response = get_with(state, InMemoryAuth::accepting_all(), Some("any"), "/state").await?;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await?.to_bytes();
    let shown: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(shown["entries"][0]["key"], "session/1");
    assert_eq!(shown["entries"][0]["value"], json!({"objective": "x"}));
    assert_eq!(shown["entries"][0]["version"], shown["last"]);
    Ok(())
}

#[tokio::test]
async fn the_api_beside_the_page_still_asks_for_the_token() -> anyhow::Result<()> {
    for uri in ["/health", "/dashboard-old", "/state"] {
        let response = get_path(uri).await?;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
    Ok(())
}

/// `routes` mounted on `http`, served by the router returned; they stay mounted while it lives.
fn serve(http: &Http, routes: HttpRoutes) -> anyhow::Result<axum::Router> {
    let mounted = Arc::new(http.routes().mount(routes)?);
    Ok(http.dispatcher().layer(axum::Extension(mounted)))
}
