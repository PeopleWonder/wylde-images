# wylde-images

> ## ⚠️ PARKED — not maintained, not planned for revival
>
> This repository is an **archive**. It is preserved **for reference only**.
>
> - **Parked.** Development stopped; nothing here is being worked on.
> - **Not actively maintained.** No fixes, no dependency bumps, no security
>   patches, no issue triage, no PR review.
> - **Not planned for revival.** This is not "paused" or "on the roadmap" —
>   there is no intent to bring it back. Do not read this repo as a
>   forthcoming Wylde feature.
> - **Preserved for reference.** The full git history is kept because the
>   code is a working, worked example of Wylde's out-of-tree Service model,
>   and that pattern is worth reading even though this particular Service
>   is retired.
>
> **What it was:** the ComfyUI-backed image-generation Service for
> [Wylde](https://github.com/PeopleWonder/wylde) — a generate proxy in front
> of an external ComfyUI instance, plus an on-disk gallery library, exposed
> as a native action-verb pipe and a loopback iframe UI.
>
> ComfyUI has been removed from Wylde entirely. Core no longer references
> this Service, and the GUI no longer surfaces its panel. Nothing in Wylde
> depends on this repo.
>
> It will not build as a standalone checkout — see
> [Building](#building-historical) below.

---

## What it was

A standalone **Wylde Service**: image generation (ComfyUI proxy) plus an
on-disk gallery library, with two surfaces — a native **action-verb pipe**
for Core and other consumers, and a **loopback iframe** gallery UI for the
Wylde GUI.

It was a removable sibling: **Core worked with or without it.** Dropped into
the (git-ignored) `Services/wylde-images/` bucket of a Wylde checkout, it was
discovered, spawned, heart-beat and stopped by the lifecycle daemon's
out-of-tree runtime foundation — no edit to Core was needed to install it.
That removability is exactly why parking it required no surgery on Core.

It replaced the gateway-embedded `/api/images` routes:

- **ComfyUI proxy** — `generate`, `list_models`, `list_loras` against the
  external, user-managed image-gen service (default `http://127.0.0.1:8014`).
  ComfyUI was **never** packaged here; it stayed user-managed, the same
  posture as n8n / Ollama.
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

The runtime action contract was written to
`<WYLDE_ROOT>/data/contracts/actions/wylde-images.json` on boot; a static
copy lives at `contracts/actions/wylde-images.json`.

### Loopback gallery UI — `http://127.0.0.1:8015`

The service served its own gallery (generate bar, grid, metadata pane,
inline delete, and an honest "Stop = detach, not abort" generation state).
The GUI surfaced it as an iframe via the n8n-style stub kept here at
[`extension-stub/mcp-server.json`](extension-stub/mcp-server.json)
(`transport: "none"`), which was deployed to `Extensions/wylde-images/` in a
Wylde checkout. No gpui panel was ever compiled into Core — true
removability.

## Configuration (env)

| Var                               | Default                 | Meaning                        |
|-----------------------------------|-------------------------|--------------------------------|
| `WYLDE_IMAGES_DATA_DIR`           | injected by the daemon¹ | Where the image library lives. |
| `WYLDE_IMAGES_COMFY_URL`          | `http://127.0.0.1:8014` | ComfyUI base URL.              |
| `WYLDE_IMAGES_UI_PORT`            | `8015`                  | Loopback gallery UI port.      |
| `WYLDE_IMAGES_GENERATE_TIMEOUT_S` | `600`                   | Generate proxy timeout.        |

¹ The daemon injected `WYLDE_IMAGES_DATA_DIR` from Core-owned
`service_paths.json` (default `<root-parent>/WyldeData/images/`, with a
first-open picker override). With no daemon, it fell back to
`<WYLDE_ROOT>/data/images`.

These `WYLDE_IMAGES_*` variables are no longer read by anything in Wylde.

## Building (historical)

**This repo does not build on its own.** `Cargo.toml` carries a path
dependency into a Wylde checkout:

```toml
wylde-shared = { path = "../../rust/crates/wylde-shared" }
```

so it only ever compiled from inside `<wylde-checkout>/Services/wylde-images/`.
To build it for reference you would need a Wylde checkout of a compatible
vintage, placed so that relative path resolves. It is recorded here as it
was; it is **not** being fixed to build standalone.

## Status of the code as archived

The final commit on `master` is green: `cargo test` passes 22 tests,
including the `#224` fix below, verified against a deliberately hostile
ambient environment.

### Preserved fix — Wylde issue #224

`PeopleWonder/wylde#224` tracked an env-collision defect in this Service's
tests: `Config::load()` read ambient `WYLDE_IMAGES_*`, `IMAGE_GEN_URL` and
`WYLDE_ROOT`, so `defaults_are_sane` and
`generate_budget_exceeds_default_http_timeout` asserted against the *host's*
environment — green on a clean CI box, red on a configured dev box. CI was
permanently blind to it.

The fix (commit `9ec8402`) adds an RAII `EnvSandbox` under a serial
`ENV_LOCK` that clears and restores every variable those code paths consult.
**That fix is included in this archive.** Since this Service is parked, #224
is preserved here rather than tracked in the Wylde repo — there is no open
work remaining on it.

## License

GPL-3.0-or-later. This code was carved out of, and links, the GPLv3 Wylde
Core (`wylde-shared`), so it inherits the copyleft. See [`LICENSE`](LICENSE).
