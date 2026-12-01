# Foxhound engine integration

This folder builds the **official Foxhound v0.8.2 engine from source**, pinned to
`readmet3xt-lab/foxhound` commit
`2602512ada19aed78b202820ac0a9179eeefcfef`.

The fork does not download or execute a prebuilt engine binary. The Windows
workflow clones the pinned source, verifies the exact commit, overlays the fork-maintained `residency.rs` and `main.rs` source files after
checking each exact upstream Git blob, and builds `victory.exe` with Cargo.

## Local build

Run from the repository root in PowerShell with Git, Rust/MSVC build tools,
and Node.js installed:

```powershell
.\engine\build.ps1
cd launcher
npm ci
npm run release
```

The CI workflow additionally runs Foxhound's full workspace tests and Clippy
with warnings denied before packaging the launcher.

## Local patch

The source overrides are actual maintained files in this fork:

- `overrides/crates/victory-gpu/src/residency.rs` changes host-memory admission policy.
- `overrides/apps/victory/src/main.rs` disables implicit loading of arbitrary DLLs from `%LOCALAPPDATA%\\victory\\mods` (this fork has no mod manager).
- `patches/0002-8gb-vram-staging-budget.patch` lowers Foxhound's per-frame texture staging budget to 96 MiB when the live WDDM local-memory budget is 8 GiB or less (instead of 192 MiB). Its unit test covers 8 GiB and 9 GiB boundaries.

The residency changes:

- Enter prefetch pressure earlier, preserving a larger physical-memory reserve.
- Use hysteresis when leaving pressure so streaming does not oscillate.
- Limit speculative texture prefetch to 96 MiB on limited-memory PCs, 48 MiB
  under pressure, and 24 MiB under critical commit pressure.
- Refuse new speculative upload-buffer allocations below 3 GiB of physically
  available RAM, while continuing to reuse already-committed staging blocks. Commit headroom for new non-bake staging blocks is 768 MiB.
- Keep deferred texture queue entries available for later frames; this does not
  delete texture slots or remove mip levels.

## RTX 5060 Ti 8 GB profile

- 1080p / Series S low preset, DLSS Performance when Streamline is installed.
- Frame Generation off; ray tracing off; water-light shader path off.
- Full mip chains remain enabled (`VICTORY_LEVELS_ON_DEMAND=0`); this does not promise all mip pages are resident simultaneously while the title streams them.
- Foxhound uses the live Windows DXGI/WDDM VRAM budget instead of a hard-coded
  6 GiB cap. Its texture-upload staging budget is halved for an 8 GiB-class
  WDDM budget to reduce bursts, while deferred texture slots are retried.
  This VRAM-only test variant sets `VICTORY_TEXTURES_IN_PC=0`: textures that do not fit wait for local VRAM rather than receiving a system-memory backing. This avoids deliberate PCIe sampling from shared RAM, but can cause delayed or missing textures while VRAM remains full.
- Foxhound's limited-host-memory mode is explicitly enabled to bound temporary staging and prefetch allocations; this does not enable system-memory texture backing.
- The launcher sets `VICTORY_WIDE_THREADS=4`, matching Foxhound's default worker count on 12 logical processors and leaving CPU time for the game's own threads.
- Texture work uses `VICTORY_TEXTURE_STAGE_MS=16` and `VICTORY_TEXSPK_PASS_MS=8`; the previous 8/5 ms caps were overly restrictive and could leave a large texture backlog waiting across frames.
- `VICTORY_TEXTURE_CATCHUP=0` disables the 3x backlog burst on 16 GiB systems. `VICTORY_TEXTURE_STAGE_MB=64` limits speculative texture staging to 64 MiB per frame. `VICTORY_CARD_ACCOUNTING=1` emits a detailed texture/VRAM queue census every five seconds during full-card pressure.
- On limited-RAM PCs, speculative prefetch ceilings are 64 MiB normally, 32 MiB under memory pressure, and 16 MiB under critical commit pressure. The reusable full-texture staging cache is capped at 384 MiB normally, 192 MiB under pressure and 96 MiB under critical commit pressure; only unheld least-recently-used buffers are evicted. The copy-back snapshot pool is capped at 128 MiB (8 entries by default) instead of 512 MiB. New staging growth is allowed with at least 3 GiB physical RAM free; existing staging-pool blocks remain reusable below that threshold. Full mip chains remain enabled. These are tuning values to validate in-game, not a measured FPS guarantee.

## What is not claimed

The upstream v0.8.2 README reports remaining VRAM pressure on 8 GB cards,
black texture patches, and frame-time drops below 30 fps even on its tested
12 GB RTX 4070 SUPER / Ryzen 7 7800X3D PC. The engine's own measurements also
show a CPU-side submission bottleneck. This fork therefore does **not** claim
a guaranteed 30 fps or a fixed RAM ceiling without a repeatable run on the
target PC. Validate with the same route and duration, recording frame times,
physical RAM, commit, local/shared GPU memory, and texture-residency warnings.

Upstream source and GPL-3.0 licence remain with Foxhound; see
https://github.com/readmet3xt-lab/foxhound.


## VRAM-only comparison build

The separate branch `optimize-rtx5060ti-vram-only` is a comparison build based on the current optimized branch. It sets `VICTORY_TEXTURES_IN_PC=0`, so Foxhound does not create the optional PC-memory backing for textures when local VRAM is full. Such textures wait for VRAM capacity instead of being sampled across PCIe. The 8 GiB staging-budget patch, full mip-chain setting, and limited-host-RAM safeguards remain enabled.

This is an experiment, not a guaranteed FPS improvement: on scenes whose working texture set exceeds the available local VRAM budget, texture uploads can be delayed and visible textures may remain unavailable until space is freed. The operating system and graphics driver may still use shared GPU memory for their own purposes; this setting disables Foxhound's explicit texture fallback, not all Windows shared-memory mechanisms.
