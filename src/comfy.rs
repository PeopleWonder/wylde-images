//! ComfyUI (image-gen) HTTP proxy.
//!
//! Ported from the gateway route's `forward_one_shot` +
//! `proxy_core::http_call`. ComfyUI is external and user-managed — this
//! is only the proxy. On a 2xx the upstream JSON body is returned; on a
//! transport error / non-2xx a canonical `ProxyError` is produced, which
//! the action + UI surfaces shape into their own envelopes.

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::Client;
use serde_json::Value;

use crate::config::Config;

/// A failed proxy call: HTTP-ish status + canonical code/message (+ any
/// upstream error details).
#[derive(Debug, Clone)]
pub struct ProxyError {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
}

#[derive(Clone, Copy, Debug)]
pub enum Method {
    Get,
    Post,
}

impl Method {
    fn into_reqwest(self) -> reqwest::Method {
        match self {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
        }
    }
}

/// Process-wide reqwest client, built lazily. Localhost daemon: no proxy,
/// no redirects, warm keepalive — same options as the gateway's.
fn client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .tcp_keepalive(Duration::from_secs(30))
            .build()
            .expect("reqwest::Client::build cannot fail with these options")
    })
}

/// `POST /generate` — proxy a generate request to ComfyUI.
pub async fn generate(body: Option<Value>) -> Result<Value, ProxyError> {
    let cfg = Config::get();
    call(
        &format!("{}/generate", cfg.comfy_url),
        Method::Post,
        body,
        cfg.generate_timeout,
    )
    .await
}

/// `GET /list_models`.
pub async fn list_models() -> Result<Value, ProxyError> {
    let cfg = Config::get();
    call(
        &format!("{}/list_models", cfg.comfy_url),
        Method::Get,
        None,
        cfg.http_timeout,
    )
    .await
}

/// `GET /list_loras`.
pub async fn list_loras() -> Result<Value, ProxyError> {
    let cfg = Config::get();
    call(
        &format!("{}/list_loras", cfg.comfy_url),
        Method::Get,
        None,
        cfg.http_timeout,
    )
    .await
}

/// One-shot JSON HTTP call. 2xx → body; else a `ProxyError`. Categorizes
/// connect/timeout/transport the way `proxy_core::http_call` does so a
/// refused connection is `transport` (502), not a misleading 504.
async fn call(
    url: &str,
    method: Method,
    body: Option<Value>,
    timeout: Duration,
) -> Result<Value, ProxyError> {
    let mut req = client().request(method.into_reqwest(), url).timeout(timeout);
    if let Some(b) = body {
        req = req.json(&b);
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) if e.is_connect() || e.is_request() => {
            return Err(ProxyError {
                status: 502,
                code: "transport".into(),
                message: format!("{url}: {e}"),
                details: None,
            });
        }
        Err(e) if e.is_timeout() => {
            return Err(ProxyError {
                status: 504,
                code: "timeout".into(),
                message: format!("{url} did not respond within {}s", timeout.as_secs_f64()),
                details: None,
            });
        }
        Err(e) => {
            return Err(ProxyError {
                status: 502,
                code: "transport".into(),
                message: format!("{url}: {e}"),
                details: None,
            });
        }
    };

    let upstream_status = resp.status();
    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            return Err(ProxyError {
                status: 502,
                code: "transport".into(),
                message: format!("{url}: read body: {e}"),
                details: None,
            });
        }
    };

    let body_value: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };

    if upstream_status.is_success() {
        return Ok(body_value);
    }

    // Non-2xx → `http_<status>` (gateway parity).
    let code = format!("http_{}", upstream_status.as_u16());
    let message = match &body_value {
        Value::Object(map) => map
            .get("error")
            .and_then(Value::as_str)
            .or_else(|| map.get("message").and_then(Value::as_str))
            .map(str::to_owned)
            .unwrap_or_else(|| truncate(&body_value.to_string(), 300)),
        Value::String(s) => truncate(s, 300),
        _ => upstream_status
            .canonical_reason()
            .unwrap_or("upstream error")
            .to_owned(),
    };
    let details = match &body_value {
        Value::Object(_) => Some(body_value.clone()),
        _ => None,
    };
    Err(ProxyError {
        status: upstream_status.as_u16(),
        code,
        message,
        details,
    })
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_owned()
    } else {
        let mut end = max;
        while !s.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        s[..end].to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closed_port_is_transport_502() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let url = format!("http://{addr}/generate");
        let err = call(&url, Method::Get, None, Duration::from_secs(5))
            .await
            .expect_err("closed port must error");
        assert_eq!(err.status, 502);
        assert_eq!(err.code, "transport");
    }

    #[tokio::test]
    async fn non_2xx_becomes_http_code() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let body = br#"{"error":"boom"}"#;
                let resp = format!(
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(body).await;
                let _ = sock.shutdown().await;
            }
        });
        let url = format!("http://{addr}/generate");
        let err = call(&url, Method::Post, Some(serde_json::json!({})), Duration::from_secs(2))
            .await
            .expect_err("500 must error");
        assert_eq!(err.status, 500);
        assert_eq!(err.code, "http_500");
        assert_eq!(err.message, "boom");
        handle.await.ok();
    }

    #[tokio::test]
    async fn success_returns_body() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let body = br#"{"models":["a","b"]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.write_all(body).await;
                let _ = sock.shutdown().await;
            }
        });
        let url = format!("http://{addr}/list_models");
        let v = call(&url, Method::Get, None, Duration::from_secs(2))
            .await
            .expect("200 ok");
        assert_eq!(v["models"][0], "a");
        handle.await.ok();
    }
}
