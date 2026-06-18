//! Action-verb surface on `\\.\pipe\wylde-images`.
//!
//! Six `images.*` actions wrapping the ComfyUI proxy (`comfy`) and the
//! library I/O (`library`). Same registration shape as `wylde-ollama`'s
//! `service::install`. The library dir comes from `config` (env-driven).

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};
use wylde_shared::ipc::{register_action_with_meta, unregister_action, Reply};

use crate::comfy::{self, ProxyError};
use crate::config::Config;
use crate::library;

const ALL_ACTIONS: [&str; 6] = [
    "images.generate",
    "images.library.list",
    "images.library.get",
    "images.library.delete",
    "images.models.list",
    "images.loras.list",
];

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Register every `images.*` action. Idempotent.
pub fn install() {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }

    register_action_with_meta(
        "images.generate",
        |payload: Value| async move { handle_generate(payload).await },
        "Proxy a generate request to the ComfyUI image-gen service \
         (POST /generate). Payload is forwarded verbatim. Reply: upstream body.",
        "wylde_images::service",
    );
    register_action_with_meta(
        "images.library.list",
        |_payload: Value| async move { handle_list().await },
        "List saved images newest-first. Reply: {images:[{id, filename, \
         size_bytes, created_at, metadata}]}.",
        "wylde_images::service",
    );
    register_action_with_meta(
        "images.library.get",
        |payload: Value| async move { handle_get(payload).await },
        "One image inline. Payload: {id}. Reply: {id, filename, mime, \
         data_b64, metadata}; 404 not_found.",
        "wylde_images::service",
    );
    register_action_with_meta(
        "images.library.delete",
        |payload: Value| async move { handle_delete(payload).await },
        "Delete every file matching <id>.*. Payload: {id}. Reply: \
         {deleted:[...]}; 404 not_found when nothing matched.",
        "wylde_images::service",
    );
    register_action_with_meta(
        "images.models.list",
        |_payload: Value| async move { handle_models().await },
        "ComfyUI GET /list_models passthrough.",
        "wylde_images::service",
    );
    register_action_with_meta(
        "images.loras.list",
        |_payload: Value| async move { handle_loras().await },
        "ComfyUI GET /list_loras passthrough.",
        "wylde_images::service",
    );

    tracing::info!("wylde-images: registered {} actions", ALL_ACTIONS.len());
}

/// No background workers; symmetric with the broker/ollama API.
pub fn stop() {}

/// Test-only: clear the registry + install flag.
pub fn reset_for_tests() {
    for n in ALL_ACTIONS {
        unregister_action(n);
    }
    INSTALLED.store(false, Ordering::SeqCst);
}

fn proxy_err_to_reply(e: ProxyError) -> Reply {
    Reply::err_msg(e.code, e.message)
}

/// Pull an image id from `{id}` (preferred) or `{img_id}` (gateway path
/// param name) out of a pipe payload.
fn payload_id(payload: &Value) -> Option<String> {
    payload
        .get("id")
        .or_else(|| payload.get("img_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

async fn handle_generate(payload: Value) -> Reply {
    let body = if payload.is_null() { None } else { Some(payload) };
    match comfy::generate(body).await {
        Ok(v) => Reply::ok(v),
        Err(e) => proxy_err_to_reply(e),
    }
}

async fn handle_list() -> Reply {
    let dir = &Config::get().library_dir;
    Reply::ok(json!({ "images": library::list(dir) }))
}

async fn handle_get(payload: Value) -> Reply {
    let Some(id) = payload_id(&payload) else {
        return Reply::err_msg("bad_request", "payload must include a non-empty `id`");
    };
    let dir = &Config::get().library_dir;
    match library::get(dir, &id) {
        Some(v) => Reply::ok(v),
        None => Reply::err_msg("not_found", "image not in library"),
    }
}

async fn handle_delete(payload: Value) -> Reply {
    let Some(id) = payload_id(&payload) else {
        return Reply::err_msg("bad_request", "payload must include a non-empty `id`");
    };
    let dir = &Config::get().library_dir;
    let removed = library::delete(dir, &id);
    if removed.is_empty() {
        Reply::err_msg("not_found", "image not in library")
    } else {
        Reply::ok(json!({ "deleted": removed }))
    }
}

async fn handle_models() -> Reply {
    match comfy::list_models().await {
        Ok(v) => Reply::ok(v),
        Err(e) => proxy_err_to_reply(e),
    }
}

async fn handle_loras() -> Reply {
    match comfy::list_loras().await {
        Ok(v) => Reply::ok(v),
        Err(e) => proxy_err_to_reply(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::{Mutex as AsyncMutex, MutexGuard};
    use wylde_shared::ipc::{dispatch_action, list_actions};

    async fn registry_guard() -> MutexGuard<'static, ()> {
        static LOCK: AsyncMutex<()> = AsyncMutex::const_new(());
        LOCK.lock().await
    }

    #[tokio::test]
    async fn install_registers_all_six_actions() {
        let _g = registry_guard().await;
        reset_for_tests();
        install();
        let actions = list_actions();
        for n in ALL_ACTIONS {
            assert!(actions.contains(&n.to_string()), "missing {n}");
        }
        reset_for_tests();
    }

    #[tokio::test]
    async fn install_is_idempotent() {
        let _g = registry_guard().await;
        reset_for_tests();
        install();
        install();
        reset_for_tests();
    }

    #[tokio::test]
    async fn get_without_id_is_bad_request() {
        let _g = registry_guard().await;
        reset_for_tests();
        install();
        let reply = dispatch_action(json!({
            "action": "images.library.get",
            "payload": {},
        }))
        .await;
        assert!(!reply.ok);
        assert_eq!(reply.error.unwrap().code, "bad_request");
        reset_for_tests();
    }

    #[tokio::test]
    async fn unknown_subaction_returns_no_action() {
        let _g = registry_guard().await;
        reset_for_tests();
        install();
        let reply = dispatch_action(json!({
            "action": "images.bogus",
            "payload": null,
        }))
        .await;
        assert!(!reply.ok);
        assert_eq!(reply.error.unwrap().code, "no_action");
        reset_for_tests();
    }
}
