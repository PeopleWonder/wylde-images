//! Env-driven configuration, read once and cached.
//!
//! The library directory is **env-driven** (`WYLDE_IMAGES_DATA_DIR`,
//! injected by the lifecycle daemon from Core-owned `service_paths.json`)
//! rather than the gateway route's hardcoded `$WYLDE_ROOT/data/images`.
//! With no daemon (standalone run / tests) it falls back to that old
//! default so behaviour is unchanged.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Config {
    /// ComfyUI / image-gen base URL. `WYLDE_IMAGES_COMFY_URL` (or the
    /// legacy `IMAGE_GEN_URL`). Default `http://127.0.0.1:8014`, matching
    /// the gateway route's `IMAGE_GEN_URL`.
    pub comfy_url: String,
    /// Loopback gallery UI port. `WYLDE_IMAGES_UI_PORT`, default 8015.
    pub ui_port: u16,
    /// Generate proxy timeout. `WYLDE_IMAGES_GENERATE_TIMEOUT_S`, default
    /// 600s — a ComfyUI roundtrip on a slow GPU (gateway parity).
    pub generate_timeout: Duration,
    /// Default proxy timeout for list_models / list_loras. 30s.
    pub http_timeout: Duration,
    /// Where the image library lives. `WYLDE_IMAGES_DATA_DIR`, else the
    /// gateway-era default `$WYLDE_ROOT/data/images`.
    pub library_dir: PathBuf,
}

impl Config {
    fn load() -> Self {
        let comfy_url = std::env::var("WYLDE_IMAGES_COMFY_URL")
            .or_else(|_| std::env::var("IMAGE_GEN_URL"))
            .unwrap_or_else(|_| "http://127.0.0.1:8014".into());
        let comfy_url = comfy_url.trim_end_matches('/').to_owned();

        Self {
            comfy_url,
            ui_port: env_parse("WYLDE_IMAGES_UI_PORT", 8015),
            generate_timeout: Duration::from_secs(env_parse(
                "WYLDE_IMAGES_GENERATE_TIMEOUT_S",
                600,
            )),
            http_timeout: Duration::from_secs(env_parse("WYLDE_IMAGES_HTTP_TIMEOUT_S", 30)),
            library_dir: resolve_library_dir(),
        }
    }

    pub fn get() -> &'static Self {
        static CFG: OnceLock<Config> = OnceLock::new();
        CFG.get_or_init(Self::load)
    }
}

/// `WYLDE_IMAGES_DATA_DIR` (daemon-injected) → else `$WYLDE_ROOT/data/images`
/// → else `./data/images`. Mirrors the gateway route's `library_dir()`
/// fallback exactly when the env var is absent.
fn resolve_library_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("WYLDE_IMAGES_DATA_DIR") {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    let root = std::env::var_os("WYLDE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    root.join("data").join("images")
}

fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let cfg = Config::load();
        assert!(!cfg.comfy_url.ends_with('/'));
        assert!(cfg.ui_port > 0);
        assert!(cfg.generate_timeout.as_secs() > 0);
        assert!(cfg.library_dir.ends_with("images"));
    }
}
