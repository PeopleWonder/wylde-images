//! wylde-images service entry point.
//!
//! Four-phase startup, same shape as `wylde-ollama`/`wylde-vram-broker`:
//! configure_logging → ManifestWriter::write → start_heartbeat →
//! (register actions + spawn the loopback UI) → ipc::serve, then
//! `mark_stopped` on shutdown.

use std::time::Duration;

use anyhow::Result;
use serde_json::json;
use tracing::Level;
use wylde_shared::ipc;
use wylde_shared::logging::configure_logging;
use wylde_shared::manifest::ManifestWriter;

use wylde_images::config::Config;

const SERVICE_NAME: &str = "wylde-images";

#[tokio::main]
async fn main() -> Result<()> {
    // PHASE 1 — logging.
    configure_logging(Some(SERVICE_NAME), Level::INFO);
    tracing::info!("wylde-images: starting (rust impl)");

    let cfg = Config::get();

    // PHASE 2 — manifest (identity; runtime doc at
    // data/manifests/wylde-images.json). Pipe-only liveness, port=None.
    let manifest = ManifestWriter::write(
        SERVICE_NAME,
        None,
        "standard",
        "Image generation (ComfyUI proxy) + on-disk gallery library.",
        json!({
            "wylde_images": {
                "actions": [
                    "images.generate",
                    "images.library.list",
                    "images.library.get",
                    "images.library.delete",
                    "images.models.list",
                    "images.loras.list",
                ],
                "comfy_url": cfg.comfy_url.clone(),
                "ui_url": format!("http://127.0.0.1:{}", cfg.ui_port),
                "library_dir": cfg.library_dir.display().to_string(),
            },
        }),
        Some("rust:wylde-images"),
    )?;

    // PHASE 3 — heartbeat.
    let _heartbeat = manifest.start_heartbeat(Duration::from_secs(60));

    // Register the action surface (must precede serve so the contract
    // write at serve() sees them).
    wylde_images::install();

    // Spawn the loopback gallery UI server alongside the pipe. A bind
    // failure (e.g. port in use) is non-fatal — the action surface and
    // the daemon's pipe liveness do not depend on the UI being up.
    let ui_port = cfg.ui_port;
    tokio::spawn(async move {
        if let Err(e) = wylde_images::http::run(ui_port).await {
            tracing::warn!("wylde-images: gallery UI server exited: {e}");
        }
    });

    tracing::info!(
        "wylde-images: actions registered; opening pipe at \\\\.\\pipe\\wylde-images"
    );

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

    wylde_images::stop();
    if let Err(e) = manifest.mark_stopped() {
        tracing::warn!("wylde-images: mark_stopped failed: {e}");
    }
    Ok(())
}
