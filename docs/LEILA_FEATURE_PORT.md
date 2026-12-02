# Port F4 menu and JSON save export to Foxhound

Status: source analysis and port boundary defined; runtime implementation is not yet integrated or validated.

Target branch: `feature/foxhound-base-8gb-optimization`

## Existing Leila implementation (source of truth)

The feature is split across these existing Leila patches:

- `0017`: F4 overlay, keyboard capture, pages and dispatch of actions onto the title's own update thread.
- `0018`: typography, gradients, rounded selection highlight and high-quality overlay painting.
- `0019`: expanded pages (player, vehicles, world, teleport, info, settings), live readouts and asynchronous vehicle-model loading.
- `0015`: optional save-read diagnostics; this is a developer probe, not the normal JSON export path.
- `0016`: optional story-save capture; copies the title's plain save payload, validates/decodes the LZ4/JSAV container, and writes JSON plus a binary JSAV sidecar. The game-owned buffer is read, not modified.
- `0031`: follow-up cleanup to the save probe.
- `0032`: keyboard/mouse support and launcher integration; related but not identical to the F4 menu.

Leila's launcher currently enables the menu with `VICTORY_LEILA_MENU=1` when `options.mod_menu` is enabled and always points `VICTORY_SAVE_CAPTURE` at `<install>/saves-json`. The current `Options.mod_menu` default is true.

## Foxhound compatibility findings

Foxhound has the corresponding broad extension points, but not the old Leila APIs:

- The GPU host has its own overlay/panel/FPS code, but no Leila F4 presenter or `LeilaActions` bridge.
- The loader has a Windows exception handler and generic checked patch groups, but no `leila_actions`, `save_probe`, or `save_capture` modules.
- Foxhound's title-profile format supports version-checked executable patch groups, shader roles and shader-code patches. It does **not** currently describe arbitrary runtime callbacks, a save-cipher tap, or a game-thread action dispatcher.
- Foxhound's CLI and launcher use a different run/configuration contract. Leila's current launcher environment cannot simply be forwarded to it.

Therefore this is not a source-file copy. The F4 menu's rendering/input layer can be made title-agnostic, but its action backend and save-capture hook depend on verified title-build metadata and the game's own thread/cipher call sequence.

## Port design

### A. F4 UI (generic engine-side code)

Create a UI-only component in the Foxhound GPU host:

- Reuse the Leila page/navigation model and visual treatment from patches 0017–0019.
- Keep the UI independent of executable addresses, model hashes, save formats and game memory layouts.
- Define a narrow action interface: submit a typed action; read a cached status snapshot; retrieve the last action result.
- Keep the input poller dormant unless the Leila menu option is enabled. While open, suppress game keyboard input only through Foxhound's established input path; do not install a second competing input hook.
- Reuse Foxhound's existing upload/resource lifetime rules. The menu must not allocate a new GPU texture every frame; keep a small bounded upload-buffer ring and repaint only when the view changes.
- If the game build is unsupported or the backend cannot initialise, leave F4 disabled and log a single explicit reason.

### B. F4 action backend (title-specific, external metadata)

The action backend must run on the title's own update thread. It must not call game functions from the UI/input thread.

Required typed actions and status:
- Player: heal/armour, wanted level, clear wanted, never-wanted toggle.
- Vehicles: the nine existing vehicle actions; keep a pending model request alive until loaded or timed out, then release it exactly once.
- World: time, clock pause, named weather, weather freeze/normal.
- Teleport: save position, return to saved position, move forward.
- Info: position, time, weather and wanted-level snapshot; FPS comes from the host meter.
- Settings: FPS counter toggle.

Move all build-specific function discovery, expected instruction bytes, data offsets and model identifiers out of the generic UI. They must be kept in the user's external, executable-hash-checked Leila title profile. Do not copy real-game offsets, hashes, executable-derived data, or profile tables into the Foxhound source tree or release archive. If Foxhound's profile schema cannot safely express a required hook, extend the generic profile reader with a documented, bounded hook descriptor before enabling that feature. Refuse mismatched or ambiguous matches; never fall back to writing at an unchecked address.

### C. JSON save capture (generic decoder + profile-bound hook)

Split the old patch 0016 into two independently testable parts:

1. Generic capture/decoder:
   - Accept an owned copy of a bounded plain payload; never retain a pointer into game memory after the hook returns.
   - Enforce a strict maximum payload size (the current Leila implementation uses 64 MiB).
   - Validate LZ4 bounds, output size, JSAV magic/header and block-table ranges before decoding.
   - Write the JSON and optional JSAV sidecar atomically to the configured output folder.
   - Use a worker thread with a bounded queue; if full, drop a capture with a log entry rather than stalling the game's save thread.
   - Never alter the title's save buffer, cipher state, save files or checksums.
2. Runtime tap:
   - Resolve and verify the save-cipher entry/return sites through the external profile for the exact executable hash.
   - Copy only the input/output bytes that correspond to a successfully validated story-save payload.
   - Install hooks only when `save_json` is enabled; no hook or worker should run when disabled.
   - Refuse capture if the two hook sites do not match the same expected build. Do not partially install one hook.

The save probe from patch 0015 remains a separate developer-only diagnostic, disabled in normal builds and not exposed as a user-facing setting.

### D. Leila launcher contract

Preserve the current user setting and output location:

- `modMenu` remains a persisted boolean; default remains unchanged during migration.
- `saveJson` should become an explicit persisted option (default true to match today's always-on capture) so users can disable export.
- Output stays under `<install>/saves-json`; expose an Open folder action in the launcher.
- Map these options to Foxhound's new CLI/config contract in one adapter. Do not leak old `VICTORY_*` environment variables into Foxhound wholesale.
- On upgrade, preserve the existing `config.json` fields and existing JSON exports.

## Acceptance tests

### F4
- F4 opens/closes only while the game window is foreground.
- Up/down navigation, enter, backspace, left/right sliders and toggles work.
- Game input is restored on close, focus loss, crash and stop.
- Every action is queued and executed only on the game thread.
- Vehicle model requests are released exactly once on success, timeout and shutdown.
- Unknown executable hash or any failed signature check disables the action backend safely.
- Overlay upload allocations remain bounded over a 30-minute session.

### JSON saves
- Unit tests for valid and malformed LZ4 blocks, invalid offsets, truncated headers, invalid block tables, oversized payloads and invalid JSON.
- Round-trip fixtures are synthetic test data only; never commit actual game saves.
- Output files are written atomically; an interrupted write leaves no apparently complete JSON.
- A full worker queue never blocks the title's save thread.
- Existing saves remain byte-for-byte unchanged before/after capture.
- Feature-off test confirms no capture hook, worker or output folder creation.
- Wrong game build test confirms no hook is installed and no file is emitted.

## Current implementation boundary

No runtime code is claimed as ported in this commit. The first implementation commit must add the generic decoder and its synthetic tests, then the bounded profile hook contract, then the F4 UI/action bridge. A Windows build and a test using the user's own supported game installation are required before the feature can be marked complete.


## Progress update — first F4 GPU overlay stage

Implemented in `engine/foxhound-overlay` on the Leila migration branch:

- Reconstructed the latest Leila menu presenter and visual revision into a Foxhound-side `victory-gpu/src/host/leila.rs` overlay module.
- Added the D3D12 presenter integration patch: module declaration, presenter-owned menu state, draw call, per-frame input processing and construction.
- Added a local `MENU_OPEN` state with a public `menu_open()` query for the future HLE input bridge; this avoids depending on Leila's old crate-global symbol.
- Pinned the overlay to Foxhound commit `7dbcdcb1db820785b7134db9a33a34c2c6a9b64d`.
- Added `engine/apply-foxhound-overlay.ps1` and an isolated `engine/build-foxhound-stage.ps1` which builds into `foxhound-staging` rather than replacing the current engine.

### What this stage does not do yet

- The menu's typed `Ask` interface is present, but no provider is registered; the game-specific actions are intentionally unavailable.
- The HLE input bridge does not yet suppress keyboard input while the overlay is open.
- The launcher does not yet set the new engine's menu option or adapt Foxhound's CLI contract.
- JSON save capture is not part of this GPU overlay stage.

### Validation

The five host integration patch hunks were checked against the exact pinned Foxhound `host.rs` and all context/counts match. No Windows `git apply`, Cargo build, D3D12 run or in-game test has been executed in this environment. Do not mark the F4 port runtime-ready until the staging build and Windows regression tests pass.
