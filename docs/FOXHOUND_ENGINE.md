# Foxhound engine in Leila

Status: adapter, install/update and fallback implemented in the launcher. A Windows build of the
engine and an in-game run still have to be done on a machine with the game files.

Pinned upstream: `readmet3xt-lab/foxhound@2602512ada19aed78b202820ac0a9179eeefcfef`, release
`v0.8.2` (`engine/FOXHOUND`), GPL-3.0-or-later. Leila's F4 GPU overlay is applied by
`engine/build-foxhound.ps1` through `engine/apply-foxhound-overlay.ps1`.

## What was verified in the Foxhound source at that commit

| Command | Verified in | Used by Leila for |
| --- | --- | --- |
| `victory shaders <paths> [--jobs N]` | `apps/victory/src/main.rs`, `translate::precompile` | shader translation, progress from `N shaders in the cache, ...` |
| `victory warm [--jobs N] [--limit N] [--again] [--used]` | `main.rs`, `warm::run` | host pipelines recorded by earlier runs |
| `victory run <exe> --console series-s\|series-x --execute` | `main.rs`, `run::run` | the game itself |
| `victory get-d3d12` | `main.rs`, `agility::get_d3d12` | Direct3D 12 runtime on Windows 10, written into `D3D12` beside `victory.exe` |

`v0.8.2` removed the `title-profile` subcommand Leila used to call, and `caches`. The 1440p
output is now an image patch `run` applies itself (`apps/victory/src/native_1440p.rs`): it checks
every field against the retail build it knows, and refuses another build with its reason instead
of patching it, so the adapter no longer probes for a profile before asking for 1440p.

Environment variables read at that commit (checked in `crates/victory-core/src/config.rs`,
`crates/victory-hle/src/streamline.rs`, `crates/victory-gpu/src/host.rs`):

- paths: `VICTORY_GAME_DIR`, `VICTORY_CACHE_DIR`, `VICTORY_DATA_DIR`;
- display/light: `VICTORY_NATIVE_1440P`, `VICTORY_RENDER_1080P` (Series X only: `run` refuses
  them on Series S, and only the retail build is patched), `VICTORY_AMBIENT`,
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

## Preload: shaders and pipelines

Two marks, kept apart in `config.json`:

- `preloaded` (`foxhound:<translator>`) — the shader translation cache. `victory shaders` runs
  only when this engine or its translator differs from what the install last translated;
- `pipelinesWarmed` (`foxhound-warm:<translator>`) — the pipelines `victory warm` made out of the
  book earlier runs wrote down. It is cleared as a run starts, because that run adds to the book:
  the next launch warms what the previous one added.

`victory warm` resumes by itself, so the two are safe to run at every launch: what it made is
recorded in `<cache>/pipelines/warm-done.txt` under a fingerprint of the translator, the driver
and the program; a later warm makes nothing again that is listed there, and `warm-bad.txt` names
the pipelines the compiler refused, which it skips as well. A warm that ends with an empty book
(the first run has not written any pipeline down yet) settles nothing, so the next launch tries
again. A failed warm does not stop the launch — a run makes what it needs itself — but the reason
is written to the preload log and the mark stays clear.

## Fallback

`launch::select_backend` picks Foxhound unless the user chose `victory` or the build has no
Foxhound. If Foxhound fails while installing, preloading or starting, `launch::steps` stops it,
records the reason in `config.engineFallback`, and runs the same launch on the previous engine.
The game is not restarted automatically after it has begun playing.

A run that ends with a non-zero code is returned as a failure (`launch::exit_outcome`), so a start
that closes the game within seconds — a missing Direct3D 12 runtime, a refused shader, an
unsupported card — reaches this fallback instead of leaving the player with nothing. The log of
the failed run stays in `<install>/logs`.

Stop is not a failure. The button marks the launch as stopped (`Shared::stopped`), so a process
killed that way is never taken for a failed start, and the game is not started again — on Foxhound
or on the previous engine — even when the killed process reports a non-zero code.

## OpenCode CPU and memory tuning

The fork carries the tuning measured on a 6-core / 12-thread Ryzen 5 5600 with 16 GiB of RAM and an
8 GB RTX 5060 Ti. `engine/apply-foxhound-overlay.ps1` applies it to the pinned v0.8.2 source, in the
order that was validated: the fork-owned `residency.rs` override first, then the four patches, then
the F4 overlay, then the compilation. Every patch is checked with `git apply --check` before it is
applied, and the override only lands on the exact upstream blob it was written against, so a
source change fails the build instead of silently dropping the override.

| File | Effect |
| --- | --- |
| `engine/overrides/crates/victory-gpu/src/residency.rs` | Host-memory admission: earlier pressure with hysteresis, a 4 GiB physical reserve, smaller speculative prefetch ceilings and bounded staging/snapshot caches on limited-RAM PCs. Defines `compact_host_ram()` (16.5 GiB or less) and `limited_host_ram()` (32 GiB or less, or `VICTORY_RESIDENCY_LIMITED`). |
| `engine/patches/0002-8gb-vram-staging-budget.patch` | Per-frame texture staging budget drops to 96 MiB when the live WDDM local-memory budget is 8 GiB or less, instead of 192 MiB. |
| `engine/patches/0003-16gb-temporary-memory-budget.patch` | Bounds the reusable full-texture staging cache (384 / 192 / 96 MiB by pressure) and the copy-back snapshot pool (128 MiB, 8 entries) on limited-RAM PCs; only unheld least-recently-used buffers are evicted. |
| `engine/patches/0004-logical-cpu-thin-threads.patch` | List-translation threads follow the processor: 4 below 12 logical processors, 6 from 12 to 15, 8 from 16. The Ryzen 5 5600 (6 cores / 12 threads) therefore starts 6 instead of 8. |
| `engine/patches/0005-16gb-texture-window-defaults.patch` | On a 16 GiB-class PC the texture-window grid defaults to 1 MiB with trimmed tails, and a rewritten slot keeps showing its previous texture. |

Each default only applies when its own variable is absent. `VICTORY_THIN_THREADS` still wins over
the automatic thread count (and is clamped to 1-32); `VICTORY_WINDOW_KB`, `VICTORY_WINDOW_TAILS`,
`VICTORY_KEEP_SHOWN`, `VICTORY_SNAPSHOT_POOL` and `VICTORY_RESIDENCY_LIMITED` win over the new
defaults. No texture is dropped and no mip level is removed: full mip chains stay enabled
(`VICTORY_LEVELS_ON_DEMAND=0`), and the patch set does not lower texture quality.

`engine/PROFILING.md` lists the log lines to read and `engine/tools/analyze_foxhound_log.py`
summarises one or more `game-*.log` files (standard library only). The preparation step also
refuses to build when the pinned source no longer contains the CPU-submission, copy-back,
texture-pass, GPU-wait and RAM/VRAM-residency counters those documents rely on.

These values are compiled and unit tested, not measured in game: no controlled before/after run
exists yet, so this section claims no FPS gain.

## Still needed

- Build `resources/foxhound` on Windows and run the game: `.\engine\build-foxhound.ps1`.
- Port the options listed as unavailable (fullscreen, mouse/keyboard, English layout, save JSON,
  watchdog, water light) into Foxhound behind the same adapter, or leave them off explicitly.
- F4 overlay game actions still need the game-side bridge (`host::leila::provide`) and an
  executable check of our own: v0.8.2 has no title-profile format to describe them, and the GPU
  overlay alone does not dispatch them.
