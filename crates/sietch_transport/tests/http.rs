//! The HTTP transport, driven through its router: what a service hands it is served only to an
//! authenticated caller.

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
