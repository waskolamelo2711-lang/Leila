# Foxhound engine port — Leila migration plan

Status: preparation only. This document does not claim that Foxhound has been integrated, built, or tested.

Target branch: `feature/foxhound-base-8gb-optimization`

Upstream reviewed: `readmet3xt-lab/foxhound` (GPL-3.0-or-later), current `main` tree at preparation time.

## Goals

1. Make Foxhound the new engine foundation for Leila.
2. Keep Leila's existing Tauri launcher, settings and graphics UI, game-folder selection, prerequisites, progress reporting, logs, updates, portable release flow, and install layout.
3. Preserve Leila-only capabilities where they can be safely and legally reimplemented: F4 mod menu, save JSON export, mouse/keyboard options, window branding, ray-tracing toggle, water/lighting fixes and diagnostics.
4. Prioritize an 8 GB VRAM / 16 GB RAM / Ryzen 5 5600 profile without assuming Foxhound's 12 GB VRAM / 32 GB RAM test machine.
5. Keep all game files, executable-derived data, shader dumps, title profiles and title-specific hashes/offsets out of source control and releases.

## What changes structurally

Leila currently builds a patched VIctory-NVIDIA checkout from `engine/BASE` and applies 32 ordered patches in `engine/patches`. That base is no longer a safe integration point: the upstream VIctory-NVIDIA repository is unavailable, while Foxhound is a public, actively maintained Rust workspace with a substantially different crate layout.

Foxhound is not a drop-in replacement. Its workspace is split into `victory-core`, `victory-pe`, `victory-loader`, `victory-hle`, `victory-gpu`, `victory-shader`, `victory-formats`, `victory-pipeline`, `victory-profile`, `victory-game`, and the `apps/victory` CLI. Its launcher is a standalone C# WinForms application; Leila should **not** replace its Tauri launcher with that application.

Foxhound's CLI exposes `shaders`, `warm`, `run`, `get-d3d12`, and diagnostic commands (v0.8.2 dropped `title-profile` and `caches`). Leila currently expects a `victory.exe` with `preload` and `run` flows and a three-line `engine.txt` manifest. The build, preload, profile, environment and version contracts must therefore be adapted together.

## Preserve / port matrix

| Leila capability | Migration treatment |
|---|---|
| Tauri launcher, React UI, navigation, library and settings | Keep unchanged initially |
| Config file and existing user settings | Keep schema; add versioned Foxhound-specific fields with defaults and migration |
| System report, hardware detection, prerequisites and page-file check | Keep; revise thresholds and wording for Foxhound's actual requirements |
| Progress events, logs, stop/launch lifecycle | Keep event contract; adapt parsers to Foxhound CLI output |
| Self-updater and portable `leila.exe` release | Keep; update bundled resources and release manifest |
| Engine install/unpack and version check | Keep Leila install path; replace single-engine assumptions with a manifest and Foxhound binary/runtime set |
| DLSS Streamline download and NVIDIA detection | Keep Leila-managed download; map only switches supported by Foxhound |
| FSR 3 frame generation | Verify against Foxhound's current runtime support and Leila's bundled AMD DLLs before exposing it |
| Shader translation and pipeline warm-up | Replace old preload invocation with Foxhound `shaders` and `warm` stages; preserve progress UI |
| 8 GB VRAM / texture controls | Use Foxhound's Series S / 1080p-class profile and on-demand texture mode; add conservative VRAM budget controls only where supported |
| Leila F4 mod menu, vehicle spawns and title-specific actions | High-risk port: these currently depend on title-specific engine patches. Must be reimplemented behind a Leila-only adapter and external, version-checked profile where possible; otherwise mark unavailable rather than silently breaking |
| Save JSON capture | Port only after checking Foxhound's save APIs and data layout; preserve original save files and make JSON export additive |
| Mouse/keyboard, fullscreen, English layout, game icon/title | Port each independently; keep existing UI options but gate them on verified engine support |
| Leila water, lighting, mirror and 8 GB texture fixes | Compare each patch's behavior to Foxhound's current implementation; port only missing, non-duplicated behavior |
| Watchdog, memory trim and frame-copy patches | Re-evaluate against Foxhound's newer threading, residency and memory paths; do not blindly replay old patches |

## Required integration work

### 1. Pin and vendor the upstream source reproducibly

- Record the exact Foxhound commit SHA in a dedicated engine lock file.
- Fetch that exact commit during a clean build; never build from a floating `main`.
- Preserve Foxhound's `Cargo.lock`, `rust-toolchain.toml`, license and third-party notices.
- Keep Leila-specific integration in a clearly separated patch/adapter layer. Do not edit upstream files without a documented reason.
- Keep the existing engine build path available until the Foxhound build passes CI and a local smoke test.

### 2. Add a Leila engine adapter

Introduce a single adapter responsible for:
- engine executable path and manifest/version/hash;
- Foxhound CLI argument construction;
- environment-variable allowlist and mapping;
- profile status/install;
- shader translation and pipeline warm-up;
- run process lifecycle, stdout/stderr capture, stop handling and exit diagnostics.

Do not forward Leila's old `VICTORY_*` environment wholesale. The existing `launch.rs` sets many VIctory-NVIDIA switches; some names have changed, some may no longer exist, and some are unsafe to carry over without source verification. Build an explicit, tested allowlist from Foxhound's current code.

### 3. Title profile and Leila-only functionality

Foxhound explicitly keeps real-title profiles outside its source repository and releases. Its profile format can describe version-checked executable patch groups, shader roles and external data tables, but it is not a general-purpose plugin system. Leila's mod menu, save hooks and other game-specific behavior may need engine-side support that cannot be represented by the profile format alone.

Before porting those features:
- classify each existing Leila patch as generic engine optimization, supported profile metadata, or title-specific runtime behavior;
- compare it with Foxhound's implementation to avoid duplicate or conflicting changes;
- keep any real-title profile and its supporting tables outside GitHub and outside the release archive;
- refuse unsupported executable versions and fail closed when a profile does not match;
- never commit game dumps, executable hashes/offsets, shader dumps, extracted tables, screenshots or game assets.

### 4. Initial target profile for this PC

Conservative starting point, not a promise of 30 FPS:
- Console profile: Series S.
- Output: 1920×1080 / 1080p class.
- Texture loading: on-demand / low-memory mode; do not preload all texture detail.
- VRAM budget: auto-detected, with headroom below the full 8 GB Windows-reported capacity.
- DLSS: Performance as the initial baseline; compare Balanced only after frame-time and memory measurements.
- Frame Generation: off for baseline testing; test separately after base frame time is stable.
- Ray tracing: off.
- Page file: Windows-managed (already configured by the user).
- Avoid aggressive prefetch when available system RAM is low; log working set, committed memory, VRAM budget/current usage and texture residency where the engine exposes them.

The Ryzen 5 5600 may remain CPU/submission-thread limited. Measure per-thread CPU time and frame-time percentiles; do not use total CPU utilization or generated FPS alone to judge success.

### 5. Validation gates

Do not publish a release until all gates pass:

1. Clean Windows x64 build from the pinned Foxhound commit.
2. `cargo test --locked` and Foxhound's asset-policy check pass.
3. Leila launcher builds and starts; existing config loads without losing user settings.
4. Engine install/update is atomic and verifies the manifest/hash.
5. Shader translation and pipeline warm-up work and report progress.
6. Game starts and exits cleanly; logs and stop controls work.
7. DLSS on/off paths are verified; FSR frame generation is either verified or explicitly hidden.
8. Profile mismatch is refused; no profile or game-derived material enters the repository or release.
9. Regression checklist covers F4 menu, saves JSON, keyboard/mouse, fullscreen, window icon, water/lighting and texture correctness.
10. A repeatable 15–20 minute test records average/p95 frame time, 1% lows, per-thread CPU, VRAM, RAM committed/used, texture stalls and crashes. Compare the same route and settings before/after.

## Current blockers / known unknowns

- Old Leila patches are based on a different engine layout and cannot be applied with `git am` to Foxhound.
- Foxhound v0.8.2 has no title-profile format: Leila's custom F4 menu and save-capture implementation need engine-side support of their own.
- Foxhound documents 8 GB VRAM as constrained and dense scenes below 30 FPS even on its stronger test PC; the target is to improve stability and reduce stalls, not to promise a fixed frame rate.
- A successful GitHub source fetch is not a successful Windows build or game test. Those must be performed on a Windows machine with the required toolchain and the user's own game files.

## First implementation sequence

1. Land this migration plan and keep the existing engine build untouched.
2. Add the pinned Foxhound source fetch/build as an opt-in build target, with no change to the default release.
3. Implement the Leila engine adapter and manifest; retain the old launcher UI.
4. Port the low-risk generic features and memory/performance defaults.
5. Implement or explicitly gate each Leila-only feature.
6. Build, run the regression checklist, then switch the release pipeline only after validation.
