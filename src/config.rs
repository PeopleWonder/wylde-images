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
    ///
    /// This is the **deadline treatment for the slow generate path**: the
    /// HTTP analogue of the pipe's `call_with_deadline`. `images.generate`
    /// proxies to ComfyUI over HTTP (`comfy::generate`), so the budget is a
    /// `reqwest` timeout here, *not* a pipe deadline — the generate path
    /// never speaks the named-pipe `call()` whose default `RESPONSE_TIMEOUT`
    /// is 30s. It is deliberately far larger than [`Self::http_timeout`] so a
    /// legitimately long generation is not cut off at the list-op budget.
    /// (`defaults_are_sane` / `generate_budget_exceeds_default_http_timeout`
    /// guard this invariant.)
    pub generate_timeout: Duration,
    /// Default proxy timeout for list_models / list_loras. 30s — these are
    /// quick metadata reads, so they keep the short budget.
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
    use std::ffi::OsString;
    use std::sync::{Mutex, MutexGuard};

    /// Every env var `Config::load` / `resolve_library_dir` consult. The
    /// sandbox clears all of them so a call reads the *compiled-in* defaults,
    /// never whatever the host happens to export.
    const CONFIG_ENV_VARS: &[&str] = &[
        "WYLDE_IMAGES_COMFY_URL",
        "IMAGE_GEN_URL",
        "WYLDE_IMAGES_UI_PORT",
        "WYLDE_IMAGES_GENERATE_TIMEOUT_S",
        "WYLDE_IMAGES_HTTP_TIMEOUT_S",
        "WYLDE_IMAGES_DATA_DIR",
        "WYLDE_ROOT",
    ];

    /// Serialises env mutation across tests — `set_var`/`remove_var` touch
    /// process-global state, and `cargo test` runs cases on parallel threads.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// RAII env sandbox: on construction it clears every var in
    /// [`CONFIG_ENV_VARS`] under a serial lock; on drop it restores each to
    /// its prior value (present or absent). This mirrors `wylde-harness`'s
    /// `model_registry` `Sandbox` — the repo's blessed hermetic-env pattern —
    /// so `defaults_are_sane` / `generate_budget_exceeds_default_http_timeout`
    /// assert facts of the code's defaults, not of the machine running them
    /// (self-collision #80/#224).
    struct EnvSandbox {
        _guard: MutexGuard<'static, ()>,
        prior: Vec<(&'static str, Option<OsString>)>,
    }

    impl EnvSandbox {
        fn new() -> Self {
            let guard = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
            let prior = CONFIG_ENV_VARS
                .iter()
                .map(|&k| {
                    let was = std::env::var_os(k);
                    std::env::remove_var(k);
                    (k, was)
                })
                .collect();
            Self {
                _guard: guard,
                prior,
            }
        }
    }

    impl Drop for EnvSandbox {
        fn drop(&mut self) {
            for (k, was) in self.prior.drain(..) {
                match was {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }

    #[test]
    fn defaults_are_sane() {
        let _env = EnvSandbox::new();
        let cfg = Config::load();
        // Explicit compiled-in defaults, deterministic regardless of host env.
        assert_eq!(cfg.comfy_url, "http://127.0.0.1:8014");
        assert!(!cfg.comfy_url.ends_with('/'));
        assert_eq!(cfg.ui_port, 8015);
        assert_eq!(cfg.generate_timeout, Duration::from_secs(600));
        assert_eq!(cfg.http_timeout, Duration::from_secs(30));
        // WYLDE_ROOT cleared → the gateway-era `./data/images` fallback.
        assert!(cfg.library_dir.ends_with("images"));
        assert_eq!(
            cfg.library_dir,
            PathBuf::from(".").join("data").join("images")
        );
    }

    /// The slow generate path must get a budget far longer than the default
    /// 30s list-op / pipe `RESPONSE_TIMEOUT`, or a legitimate ComfyUI run on
    /// a slow GPU would be cut off mid-generation. This is the HTTP-side
    /// counterpart of the pipe's `call_with_deadline`; locking it here stops
    /// a future default tweak from silently re-capping generation at 30s.
    #[test]
    fn generate_budget_exceeds_default_http_timeout() {
        let _env = EnvSandbox::new();
        let cfg = Config::load();
        assert!(
            cfg.generate_timeout > cfg.http_timeout,
            "generate budget ({:?}) must exceed the list-op budget ({:?})",
            cfg.generate_timeout,
            cfg.http_timeout
        );
        // Comfortably past the 30s pipe default, with headroom for a slow GPU.
        assert!(
            cfg.generate_timeout.as_secs() >= 300,
            "generate budget should be minutes, got {}s",
            cfg.generate_timeout.as_secs()
        );
    }
}
