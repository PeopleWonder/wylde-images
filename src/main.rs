//! wylde-images service entry point (Phase 0 scaffold).
//!
//! Four-phase startup, same shape as `wylde-ollama`/`wylde-vram-broker`:
//! configure_logging → ManifestWriter::write → start_heartbeat →
//! ipc::serve, then `mark_stopped` on shutdown. Phase 0 registers no
//! actions and serves no UI yet — it boots a clean, empty pipe so the
//! lifecycle daemon can already discover, spawn, heartbeat and stop it.

use std::time::Duration;

use anyhow::Result;
use serde_json::json;
use tracing::Level;
use wylde_shared::ipc;
use wylde_shared::logging::configure_logging;
use wylde_shared::manifest::ManifestWriter;

const SERVICE_NAME: &str = "wylde-images";

#[tokio::main]
async fn main() -> Result<()> {
    // PHASE 1 — logging.
    configure_logging(Some(SERVICE_NAME), Level::INFO);
    tracing::info!("wylde-images: starting (phase-0 scaffold)");

    // PHASE 2 — manifest (declares identity; runtime doc at
    // data/manifests/wylde-images.json). Pipe-only liveness, so port=None.
    let manifest = ManifestWriter::write(
        SERVICE_NAME,
        None,
        "standard",
        "Image generation (ComfyUI proxy) + on-disk gallery library.",
        json!({ "wylde_images": { "actions": [] } }),
        Some("rust:wylde-images"),
    )?;

    // PHASE 3 — heartbeat.
    let _heartbeat = manifest.start_heartbeat(Duration::from_secs(60));

    tracing::info!("wylde-images: opening pipe at \\\\.\\pipe\\wylde-images");

    // PHASE 4 — serve until Ctrl-C / SIGTERM.
    let serve_fut = ipc::serve(SERVICE_NAME, None);
    tokio::select! {
        result = serve_fut => {
            if let Err(e) = result {
                tracing::error!("wylde-images: serve() exited with error: {e}");
            }
        }
        _ = tokio::signal::ctrl_c() => {
            tracing::info!("wylde-images: ctrl-c received, shutting down");
        }
    }

    if let Err(e) = manifest.mark_stopped() {
        tracing::warn!("wylde-images: mark_stopped failed: {e}");
    }
    Ok(())
}
