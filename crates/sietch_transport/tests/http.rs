//! The HTTP transport, driven through its router: what a service hands it is served only to an
//! authenticated caller, except the paths declared public.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
    routing::get,
};
use http_body_util::BodyExt;
use secrecy::SecretString;
use sietch_auth::TokenAuth;
use sietch_transport::Http;
use tower::ServiceExt;

const TOKEN: &str = "tok-7f3a";

fn http() -> Http {
    Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(TokenAuth::new(SecretString::from(TOKEN))),
    )
}

fn service() -> Router {
    Router::new().route("/ping", get(|| async { "pong" }))
}

async fn get_ping(authorization: Option<&str>) -> anyhow::Result<Response> {
    let mut request = Request::get("/ping");
    if let Some(authorization) = authorization {
        request = request.header(header::AUTHORIZATION, authorization);
    }
    Ok(http()
        .router(vec![service()])
        .oneshot(request.body(Body::empty())?)
        .await?)
}

async fn body(response: Response) -> anyhow::Result<String> {
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok(String::from_utf8(bytes.to_vec())?)
}

#[tokio::test]
async fn an_authenticated_caller_reaches_the_service() -> anyhow::Result<()> {
    let response = get_ping(Some(&format!("Bearer {TOKEN}"))).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body(response).await?, "pong");
    Ok(())
}

#[tokio::test]
async fn a_caller_without_a_token_is_refused_before_the_service() -> anyhow::Result<()> {
    let response = get_ping(None).await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers().get(header::WWW_AUTHENTICATE),
        Some(&"Bearer".parse()?)
    );
    assert_eq!(body(response).await?, r#"{"error":"unauthenticated"}"#);
    Ok(())
}

#[tokio::test]
async fn a_wrong_token_gets_the_same_refusal() -> anyhow::Result<()> {
    let wrong = get_ping(Some("Bearer nope")).await?;
    let malformed = get_ping(Some("Basic Zm9vOmJhcg==")).await?;
    for response in [wrong, malformed] {
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body(response).await?, r#"{"error":"unauthenticated"}"#);
    }
    Ok(())
}

#[tokio::test]
async fn the_endpoints_of_several_services_are_served_together() -> anyhow::Result<()> {
    let other = Router::new().route("/other", get(|| async { "other" }));
    let router = http().router(vec![service(), other]);
    for (path, expected) in [("/ping", "pong"), ("/other", "other")] {
        let request = Request::get(path)
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .body(Body::empty())?;
        let response = router.clone().oneshot(request).await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body(response).await?, expected);
    }
    Ok(())
}

/// A router with `/docs` public, beside paths that look like it and one that is nothing like it.
fn router_with_public_docs() -> Router {
    let ok = || async { "ok" };
    let service = Router::new()
        .route("/docs", get(ok))
        .route("/docs/ui.css", get(ok))
        .route("/docs-old", get(ok))
        .route("/docsx", get(ok))
        .route("/ping", get(ok));
    http().public("/docs").router(vec![service])
}

async fn status(router: &Router, path: &str) -> anyhow::Result<StatusCode> {
    let request = Request::get(path).body(Body::empty())?;
    Ok(router.clone().oneshot(request).await?.status())
}

#[tokio::test]
async fn a_public_path_and_what_is_under_it_are_served_without_a_token() -> anyhow::Result<()> {
    let router = router_with_public_docs();
    for path in ["/docs", "/docs/ui.css"] {
        assert_eq!(status(&router, path).await?, StatusCode::OK, "{path}");
    }
    Ok(())
}

#[tokio::test]
async fn a_path_that_only_starts_like_a_public_one_is_still_refused() -> anyhow::Result<()> {
    let router = router_with_public_docs();
    for path in ["/docs-old", "/docsx", "/ping"] {
        assert_eq!(
            status(&router, path).await?,
            StatusCode::UNAUTHORIZED,
            "{path}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn climbing_out_of_a_public_path_does_not_reach_a_protected_one() -> anyhow::Result<()> {
    let router = router_with_public_docs();
    // The dots are not resolved, so the path is no route at all: it passes the gate as public and
    // finds nothing, instead of reaching `/ping` without a token.
    assert_eq!(
        status(&router, "/docs/../ping").await?,
        StatusCode::NOT_FOUND
    );
    Ok(())
}
