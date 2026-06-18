# wylde-images

A standalone **Wylde Service**: image generation (ComfyUI proxy) plus an
on-disk gallery library, with two surfaces — a native **action-verb pipe**
for Core/other consumers and a **loopback iframe** gallery UI for the GUI.

It is a removable sibling: **Core works with or without it**. Dropped into
the (git-ignored) `Wylde-release/Services/wylde-images/` bucket, it is
discovered, spawned, heart-beat and stopped by the lifecycle daemon's
out-of-tree runtime foundation — no edit to Core is needed to install it.

## License

GPL-3.0-or-later. This code is carved out of, and links, the GPLv3 Wylde
Core (`wylde-shared`), so it inherits the copyleft. See `LICENSE`.

## What it does

It replaces the gateway-embedded `/api/images` routes:

- **ComfyUI proxy** — `generate`, `list_models`, `list_loras` against the
  external, user-managed image-gen service (default `http://127.0.0.1:8014`).
  ComfyUI is **not** packaged here; it stays user-managed (same posture as
  n8n / Ollama).
- **Library I/O** — list / fetch / delete generated images and their
  sidecar `<id>.json` metadata.

## Surfaces

### Action-verb pipe — `\\.\pipe\wylde-images`

| Action                  | Purpose                                            |
|-------------------------|----------------------------------------------------|
| `images.generate`       | Proxy a generate request to ComfyUI.               |
| `images.library.list`   | List saved images (newest first).                  |
| `images.library.get`    | One image inline as base64 + metadata.             |
| `images.library.delete` | Delete every file matching `<id>.*`.               |
| `images.models.list`    | ComfyUI `/list_models` passthrough.                |
| `images.loras.list`     | ComfyUI `/list_loras` passthrough.                 |

The runtime action contract is written to
`<WYLDE_ROOT>/data/contracts/actions/wylde-images.json` on boot; a static
copy lives at `contracts/actions/wylde-images.json`.

### Loopback gallery UI — `http://127.0.0.1:8015`

The service serves its own gallery (generate bar, grid, metadata pane,
inline delete, honest "Stop = detach not abort" generation state). The GUI
surfaces it as an iframe via the N8N-style stub
`Extensions/wylde-images/mcp-server.json` (`transport: "none"`). No gpui
panel is compiled into Core — true removability.

## Configuration (env)

| Var                       | Default                  | Meaning                              |
|---------------------------|--------------------------|--------------------------------------|
| `WYLDE_IMAGES_DATA_DIR`   | injected by the daemon¹  | Where the image library lives.       |
| `WYLDE_IMAGES_COMFY_URL`  | `http://127.0.0.1:8014`  | ComfyUI base URL.                    |
| `WYLDE_IMAGES_UI_PORT`    | `8015`                   | Loopback gallery UI port.            |
| `WYLDE_IMAGES_GENERATE_TIMEOUT_S` | `600`            | Generate proxy timeout.              |

¹ The daemon injects `WYLDE_IMAGES_DATA_DIR` from Core-owned
`service_paths.json` (default `<root-parent>/WyldeData/images/`, first-open
picker override). With no daemon, it falls back to `<WYLDE_ROOT>/data/images`.

## Build

```
cargo build --release
```

Or, from Core, `cargo xtask build-all` builds this sibling and stages the
binary beside `manifest.json` for the daemon to spawn.
