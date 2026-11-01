//! The HTTP transport's mounted routes, driven through its dispatcher: routes mounted while it
//! serves are reached by the next request, unmounted ones no longer are, and only the public ones
//! answer a caller without a token.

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
use sietch_transport::{Http, HttpRoutes, MountError};
use tokio::sync::oneshot;
use tower::ServiceExt;

const TOKEN: &str = "tok-7f3a";

fn http() -> Http {
    Http::new(
        SocketAddr::from(([127, 0, 0, 1], 0)),
        Arc::new(TokenAuth::new(SecretString::from(TOKEN))),
    )
}

fn answering(path: &str, text: &'static str) -> Router {
    Router::new().route(path, get(move || async move { text }))
}

async fn call(router: &Router, path: &str, token: Option<&str>) -> anyhow::Result<Response> {
    let mut request = Request::get(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    Ok(router.clone().oneshot(request.body(Body::empty())?).await?)
}

async fn body(response: Response) -> anyhow::Result<String> {
    let bytes = response.into_body().collect().await?.to_bytes();
    Ok(String::from_utf8(bytes.to_vec())?)
}

#[tokio::test]
async fn routes_mounted_while_serving_are_reached_by_the_next_request() -> anyhow::Result<()> {
    let http = http();
    let served = http.dispatcher();
    assert_eq!(
        call(&served, "/ping", Some(TOKEN)).await?.status(),
        StatusCode::NOT_FOUND
    );

    let _mounted = http
        .routes()
        .mount(HttpRoutes::protected(answering("/ping", "pong")))?;

    let response = call(&served, "/ping", Some(TOKEN)).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body(response).await?, "pong");
    Ok(())
}

#[tokio::test]
async fn a_protected_route_refuses_a_caller_without_a_token() -> anyhow::Result<()> {
    let http = http();
    let _mounted = http
        .routes()
        .mount(HttpRoutes::protected(answering("/ping", "pong")))?;
    let served = http.dispatcher();

    for token in [None, Some("nope")] {
        let response = call(&served, "/ping", token).await?;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(
            response.headers().get(header::WWW_AUTHENTICATE),
            Some(&"Bearer".parse()?)
        );
        assert_eq!(body(response).await?, r#"{"error":"unauthenticated"}"#);
    }
    // A header that is not a bearer token gets the same refusal.
    let request = Request::get("/ping")
        .header(header::AUTHORIZATION, "Basic Zm9vOmJhcg==")
        .body(Body::empty())?;
    let response = served.clone().oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(body(response).await?, r#"{"error":"unauthenticated"}"#);
    Ok(())
}

#[tokio::test]
async fn a_public_route_answers_a_caller_without_a_token() -> anyhow::Result<()> {
    let http = http();
    let _mounted = http.routes().mount(
        HttpRoutes::protected(answering("/ping", "pong")).with_public(answering("/docs", "docs")),
    )?;
    let served = http.dispatcher();

    let response = call(&served, "/docs", None).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body(response).await?, "docs");
    assert_eq!(
        call(&served, "/ping", None).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}

#[tokio::test]
async fn a_path_no_route_answers_does_not_tell_a_caller_without_a_token() -> anyhow::Result<()> {
    let http = http();
    let _mounted = http
        .routes()
        .mount(HttpRoutes::protected(answering("/ping", "pong")))?;
    let served = http.dispatcher();

    assert_eq!(
        call(&served, "/nothing", None).await?.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&served, "/nothing", Some(TOKEN)).await?.status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[tokio::test]
async fn unmounted_routes_are_no_longer_reached() -> anyhow::Result<()> {
    let http = http();
    let served = http.dispatcher();
    let mounted = http
        .routes()
        .mount(HttpRoutes::public(answering("/docs", "docs")))?;
    let _other = http
        .routes()
        .mount(HttpRoutes::protected(answering("/ping", "pong")))?;

    drop(mounted);

    assert_eq!(
        call(&served, "/docs", Some(TOKEN)).await?.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&served, "/ping", Some(TOKEN)).await?.status(),
        StatusCode::OK
    );
    Ok(())
}

#[tokio::test]
async fn routes_that_overlap_mounted_ones_are_refused_and_nothing_changes() -> anyhow::Result<()> {
    let http = http();
    let served = http.dispatcher();
    let _first = http
        .routes()
        .mount(HttpRoutes::protected(answering("/ping", "first")))?;

    let refused = http.routes().mount(HttpRoutes::protected(
        answering("/ping", "second").merge(answering("/other", "other")),
    ));

    assert!(matches!(refused, Err(MountError::Overlaps(_))));
    assert_eq!(
        body(call(&served, "/ping", Some(TOKEN)).await?).await?,
        "first"
    );
    assert_eq!(
        call(&served, "/other", Some(TOKEN)).await?.status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}

#[tokio::test]
async fn a_request_under_way_outlives_the_unmounting_of_its_routes() -> anyhow::Result<()> {
    let http = http();
    let served = http.dispatcher();
    let (arrived, has_arrived) = oneshot::channel::<()>();
    let (release, released) = oneshot::channel::<()>();
    let waiting = Arc::new(std::sync::Mutex::new(Some((arrived, released))));
    let slow = Router::new().route(
        "/slow",
        get(move || {
            let channels = waiting.lock().ok().and_then(|mut slot| slot.take());
            async move {
                if let Some((arrived, released)) = channels {
                    let _ = arrived.send(());
                    let _ = released.await;
                }
                "done"
            }
        }),
    );
    let mounted = http.routes().mount(HttpRoutes::protected(slow))?;
    let under_way = tokio::spawn({
        let served = served.clone();
        async move { call(&served, "/slow", Some(TOKEN)).await }
    });
    has_arrived.await?;

    drop(mounted);
    let _ = release.send(());

    let response = under_way.await??;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body(response).await?, "done");
    assert_eq!(
        call(&served, "/slow", Some(TOKEN)).await?.status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}
