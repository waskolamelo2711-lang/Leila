# SandBar + Darner feature integration

Status: integration plan only; no Darner runtime code has been copied yet.

## Pinned inputs

- SandBar base: `SandBar-developer/VIctory-SandBar@a1bc0cc4b8a54ef453e6d6cd4e54d586d2e8dfee`.
- Darner reference snapshot: `tyr0nsur/Darner@9ad92827c1456b7f555232a7cfc0eaf57f7515da`. This GitHub repository describes itself as an unofficial mirror; it is a code reference, not proof of the official publisher or release provenance.
- Work stays on `agent/sandbar-texture-memory-upgrade`; never merge or push to `main` as part of this work.

## Keep from SandBar

- Keep the existing `victory-gpu::cardpool` implementation. It is a SandBar-specific GPU-upload placement optimization and should not be replaced by Darner's texture-pool code.
- Keep SandBar's existing `pool`, texture staging and upload-ahead paths where the implementations already match Darner's equivalents. Avoid maintaining duplicate copies of the same mechanism.
- Preserve the full texture mip chain and the existing 8 GB card safeguards.

## Darner features to evaluate and port selectively

1. **Texture parking, full-resolution only** (`resource/park.rs`): move eligible, idle, title-filled texture copies between VRAM and system memory without dropping mip levels. Keep disabled by default until the move/restore path is validated on 8 GB cards; add bounded movement, hysteresis and safe resource retirement.
2. **Card-memory ledger** (`cardledger.rs`): diagnostics only at first. Report allocations by category and reconcile totals with DXGI's local-memory budget before using those figures to drive eviction.
3. **Low-commit warning** (`host/low_commit.rs`): expose Windows commit headroom/pagefile pressure clearly. Do not silently change the user's pagefile settings.
4. **Off-thread sweep** (`host/sweeper.rs`): evaluate only after profiling shows the once-per-second sweep is a frame-time spike. Preserve submission/fence ordering and keep an immediate fallback.
5. **Texture-pass claims and upload ordering** (`texture/claim.rs`, `texture/hoist.rs`): evaluate for duplicate work and black/late texture fixes; port only with concurrency tests and a measured win.

## Do not enable by default

- `resource/quality.rs` and tiny-copy texture residency modes: they deliberately remove top mip levels or temporarily show reduced-resolution copies. That conflicts with the requirement to keep texture quality stable.
- Aggressive prefetch or unbounded staging growth: the target PC has 16 GiB RAM and an 8 GiB GPU.
- Frame generation during baseline testing: first stabilize real frame time, memory use and texture streaming.

## Target profile

- 8 GiB VRAM: leave driver/desktop headroom; do not treat the nominal 8 GiB as fully available to the game.
- 16 GiB RAM: keep staging pools bounded, account for Windows commit growth, avoid speculative allocations when physical/commit headroom is low.
- Keep full texture mip chains. If full-resolution parking is added, restore the original full copy before a texture is used again.
- Measure real frame time, 1% lows, texture upload delay, local-memory budget/use, host commit and physical RAM. Generated FPS is reported separately from native FPS.

## Licensing and provenance gate

- Review each file's own notices and upstream history before copying. The Darner mirror's top-level GPL-3.0-or-later notice is not sufficient by itself to clear every file.
- Do not copy Darner's XCL-derived CPU-instruction decoder: its documented XCL component is GPL-2.0-only and is explicitly not compatible with the project's GPL-3.0-or-later terms.
- Do not copy third-party shader code or binaries (including NIS) without separately preserving and satisfying their license and notice requirements.
- Prefer a small, documented patch against the pinned SandBar source; reject an overlay if its source anchors no longer match.

## Validation gates

1. Apply each candidate feature independently; no bulk cherry-pick.
2. Run `cargo fmt --check`, `cargo test --locked -p victory-gpu`, and the full `cargo test --locked -p victory` on Windows.
3. Build the optimized Windows binary and retain the Microsoft Defender scan as a release gate. A scan that cannot run is not a clean scan and must not publish an artifact.
4. Compare repeatable same-scene runs: native frame time and 1% lows, VRAM budget/use, RAM/commit, texture pop-in and stutter. Keep a feature only if it improves the target PC without visual regression or stability loss.
5. No FPS target is promised until a real local run confirms it.
