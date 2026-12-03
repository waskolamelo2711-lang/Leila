# Darner-to-SandBar port matrix

Audited against:
- SandBar: `SandBar-developer/VIctory-SandBar@a1bc0cc4b8a54ef453e6d6cd4e54d586d2e8dfee`
- Darner mirror snapshot: `tyr0nsur/Darner@9ad92827c1456b7f555232a7cfc0eaf57f7515da`

This is a source comparison, not a claim that Darner runtime code has been merged.

## Findings

| Darner feature | SandBar counterpart | Decision |
|---|---|---|
| `resource/park.rs` full-resolution VRAM parking | SandBar `resource::let_go_idle` evicts idle host copies and re-uploads from title memory; it does not retain a parked full copy in system memory | **Unique feature; candidate for a separate opt-in prototype. Not ported yet.** |
| `cardledger.rs` per-allocation VRAM ledger | SandBar `draw::State::card_accounting`, resource counters, pool accounting, and `host/membench.rs` already provide substantial budget/accounting diagnostics. The memory bench explicitly does not cover every texture/descriptor path. | **Partial overlap. Audit remaining unaccounted categories before porting; don't add a second counter system blindly.** |
| `host/low_commit.rs` | SandBar `residency.rs` samples available commit, applies prefetch/upload admission limits, and exposes commit-pressure state. | **Do not port duplicate policy. Add diagnostics only if a concrete missing signal is found.** |
| `host/sweeper.rs` | SandBar `resource::let_go_idle` runs before submission and retires old resources through `host::retire`. | **Not a safe drop-in. Moving it off-thread requires preserving D3D12 queue/fence ordering and lock ownership. Profile first.** |
| `texture/claim.rs` | SandBar `descriptor/host.rs::TextureRecheck`, `texture_slot_write`, and the `draw.rs::heap_textures` loop already coordinate concurrent slot rechecks. | **Likely duplicate. Do not port unless a race/duplicate-work case survives SandBar's existing claims.** |
| `texture/hoist.rs` | SandBar has prelude uploads, per-list submission ordering, `host/upq.rs`, and `VICTORY_PRELUDE_UPLOADS`. | **Partial/strong overlap. Need a demonstrated submit-order bug before adding a second epoch queue.** |

## Full-resolution parking: requirements before implementation

Darner's `resource/park.rs` is not a simple "move a texture to RAM" helper. It has a bounded policy and several correctness gates:

- Eligible textures only: title-filled, not render targets/depth/UAV/shader-written, not tiled/aliased, and no active list references.
- Never drop mip levels. Parking and promotion both move the complete host copy.
- Use measured DXGI local-memory use and a target with hysteresis; account for pending moves because a pool block may not become free immediately.
- Bound bytes moved per pass, protect recently moved textures from ping-pong, and avoid moving small textures where the upload cost dominates.
- Keep old descriptors/resources valid until the replacement upload is complete, then retire behind GPU submission/fence completion.
- Restore a parked copy before a newly due descriptor can sample it. If restoration cannot complete, retain the previous valid copy rather than expose a black/partial texture.
- Keep the feature off by default until the above has tests and repeatable 8 GiB measurements.

SandBar already has the replacement/retirement safety path: `resource.rs::want_level`, `grow_small`, `hosted_with`, `remade_due`, `let_go_idle`, and `host::retire`. A parking prototype should reuse those ownership rules rather than introduce its own descriptor cache.

## Next implementation gate

The only clearly distinct Darner runtime feature in this audit is full-resolution texture parking. Before changing runtime code, map Darner's `park.rs` dependencies (`pool::park_on/park_card_target/park_shared_room`, descriptor slot-use census, texture move/restore, pool reclaim, and retirement) to SandBar APIs. If any safety precondition cannot be represented, stop rather than approximate it.

## Validation

- Rust unit tests for the park/promotion budget, hysteresis, pending bytes, movement cap, recent-use exclusion, and deterministic candidate ordering.
- Windows integration tests for descriptor flip, old-copy retirement, and no use-after-free with in-flight lists.
- A/B runs on 8 GiB VRAM: same scene and resolution, same texture quality, report native frame-time percentiles, dedicated/shared VRAM, host RAM/commit, texture pop-in, and stalls.
- No default enablement or release claim until a real local run validates those properties.
