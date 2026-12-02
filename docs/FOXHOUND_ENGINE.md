# Foxhound engine in Leila

Status: adapter, install/update and fallback implemented in the launcher. A Windows build of the
engine and an in-game run still have to be done on a machine with the game files.

Pinned upstream: `readmet3xt-lab/foxhound@7dbcdcb1db820785b7134db9a33a34c2c6a9b64d`
(`engine/FOXHOUND`), GPL-3.0-or-later. Leila's F4 GPU overlay is applied by
`engine/build-foxhound.ps1` through `engine/apply-foxhound-overlay.ps1`.

## What was verified in the Foxhound source at that commit

| Command | Verified in | Used by Leila for |
| --- | --- | --- |
| `victory shaders <paths> [--jobs N]` | `apps/victory/src/main.rs`, `translate::precompile` | shader translation, progress from `N shaders in the cache, ...` |
| `victory warm [--jobs N] [--limit N] [--again] [--used]` | `main.rs`, `warm::run` | host pipelines recorded by earlier runs |
| `victory run <exe> --console series-s\|series-x --execute` | `main.rs`, `run::run` | the game itself |
| `victory get-d3d12` | `main.rs`, `agility::get_d3d12` | Direct3D 12 runtime on Windows 10, written into `D3D12` beside `victory.exe` |
| `victory title-profile status <exe>` | `main.rs`, `title_profile::command` | one line, `loaded <folder>` / `not-loaded`; gates the 1440p switches |

Environment variables read at that commit (checked in `crates/victory-core/src/config.rs`,
`crates/victory-hle/src/streamline.rs`, `crates/victory-gpu/src/host.rs`):

- paths: `VICTORY_GAME_DIR`, `VICTORY_CACHE_DIR`, `VICTORY_DATA_DIR`;
- display/light: `VICTORY_NATIVE_1440P`, `VICTORY_RENDER_1080P`, `VICTORY_AMBIENT`,
  `VICTORY_BVH_BUILDER`, `VICTORY_FRAME_INTERVAL_MS`;
- upscaling: `VICTORY_DLSS`, `VICTORY_DLSS_MODE`, `VICTORY_STREAMLINE_DIR`,
  `VICTORY_FRAMEGEN`, `VICTORY_FSR_FRAMEGEN`, `VICTORY_FIDELITYFX_DIR`,
  `VICTORY_TEXTURE_ROOM_PERCENT`;
- pipelines: `VICTORY_PIPELINE_BOOK`.

Not present at that commit, so never set by the Foxhound adapter: `VICTORY_FULLSCREEN`,
`VICTORY_MNK`, `VICTORY_MOUSE_CAPTURE`, `VICTORY_IME_ENGLISH`, `VICTORY_SAVE_CAPTURE`,
`VICTORY_TITLE_WATCHDOG`, `VICTORY_WATER_LIGHT`, `VICTORY_LEILA_LAUNCHER`, `VICTORY_HOME`,
`VICTORY_FRAME_INTERVAL_US`, `VICTORY_FRAMEGEN_X`. The matching Leila options stay in
`config.json` and are named in the launch log as unavailable in this engine build.

`VICTORY_LEILA_MENU` is not upstream either: Leila's overlay adds it. The adapter sets it only
when the installed engine's `capabilities.txt` lists `f4-overlay`.

## Install layout and updates

- `<install>/engine` — previous engine, untouched, used as the fallback.
- `<install>/foxhound` — Foxhound, installed from the launcher's embedded resources.
- `<install>/engine-backups/foxhound-<commit>-<stamp>` — the copy replaced by the last install,
  two kept.

An install writes into `foxhound.new`, checks `victory.exe` against `foxhound.txt`, then swaps
the folder. A failed write leaves the previous copy working. `engine_rollback` (Settings, Engine)
restores the newest kept copy. Leila updates itself as before; a new Leila build carries a new
`foxhound.txt` and the engine is reinstalled on the next launch.

## Fallback

`launch::select_backend` picks Foxhound unless the user chose `victory` or the build has no
Foxhound. If Foxhound fails while installing, preloading or starting, `launch::steps` stops it,
records the reason in `config.engineFallback`, and runs the same launch on the previous engine.
The game is not restarted automatically after it has begun playing.

## Still needed

- Build `resources/foxhound` on Windows and run the game: `.\engine\build-foxhound.ps1`.
- Port the options listed as unavailable (fullscreen, mouse/keyboard, English layout, save JSON,
  watchdog, water light) into Foxhound behind the same adapter, or leave them off explicitly.
- F4 overlay game actions still need the external, executable-checked title profile; the GPU
  overlay alone does not dispatch them.
