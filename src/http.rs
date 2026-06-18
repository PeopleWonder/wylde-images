//! Loopback gallery UI server — the iframe target.
//!
//! Binds `127.0.0.1:<ui_port>` ONLY (loopback is the auth boundary, the
//! same posture the gateway route enforced via `require_local`). Serves
//! the static gallery plus a small JSON/bytes API the gallery's JS calls.
//! It shares `comfy` + `library` with the action-verb surface, so the two
//! can never drift.

use axum::body::Body;
use axum::extract::{Json, Path};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};

use crate::comfy::{self, ProxyError};
use crate::config::Config;
use crate::library;

/// The gallery single-page app, embedded at build time.
const GALLERY_HTML: &str = include_str!("../ui/index.html");

/// Build the loopback router and serve it forever on `127.0.0.1:port`.
pub async fn run(port: u16) -> anyhow::Result<()> {
    let app = router();
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("wylde-images: gallery UI on http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

pub fn router() -> Router {
    Router::new()
        .route("/", get(gallery))
        .route("/api/library", get(api_library))
        .route("/media/:id", get(media))
        .route("/api/library/:id", axum::routing::delete(api_delete))
        .route("/api/generate", post(api_generate))
        .route("/api/models", get(api_models))
        .route("/api/loras", get(api_loras))
}

async fn gallery() -> Html<&'static str> {
    Html(GALLERY_HTML)
}

async fn api_library() -> Response {
    let dir = &Config::get().library_dir;
    Json(json!({ "images": library::list(dir) })).into_response()
}

/// Raw image bytes for `<img src="/media/:id">`.
async fn media(Path(id): Path<String>) -> Response {
    let dir = &Config::get().library_dir;
    match library::raw(dir, &id) {
        Some((mime, bytes)) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-cache".to_owned()),
            ],
            Body::from(bytes),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn api_delete(Path(id): Path<String>) -> Response {
    let dir = &Config::get().library_dir;
    let removed = library::delete(dir, &id);
    if removed.is_empty() {
        err(StatusCode::NOT_FOUND, "not_found", "image not in library")
    } else {
        Json(json!({ "ok": true, "deleted": removed })).into_response()
    }
}

async fn api_generate(body: Option<Json<Value>>) -> Response {
    let payload = body.map(|Json(v)| v);
    match comfy::generate(payload).await {
        Ok(v) => Json(json!({ "ok": true, "data": v })).into_response(),
        Err(e) => proxy_err(e),
    }
}

async fn api_models() -> Response {
    match comfy::list_models().await {
        Ok(v) => Json(json!({ "ok": true, "data": v })).into_response(),
        Err(e) => proxy_err(e),
    }
}

async fn api_loras() -> Response {
    match comfy::list_loras().await {
        Ok(v) => Json(json!({ "ok": true, "data": v })).into_response(),
        Err(e) => proxy_err(e),
    }
}

fn err(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": message } })),
    )
        .into_response()
}

fn proxy_err(e: ProxyError) -> Response {
    let status = StatusCode::from_u16(e.status).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut env = json!({ "ok": false, "error": { "code": e.code, "message": e.message } });
    if let Some(d) = e.details {
        env["error"]["details"] = d;
    }
    (status, Json(env)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn gallery_serves_html() {
        let app = router();
        let resp = app
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        let s = String::from_utf8_lossy(&body);
        assert!(s.contains("wylde-images"));
    }

    #[tokio::test]
    async fn library_endpoint_returns_images_array() {
        let app = router();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/library")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert!(v["images"].is_array());
    }

    #[tokio::test]
    async fn missing_media_is_404() {
        let app = router();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/media/definitely-absent")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }
}
