# SandBar texture replacement and Darner port audit

Base: SandBar upstream commit `a1bc0cc4b8a54ef453e6d6cd4e54d586d2e8dfee`
Branch: `agent/sandbar-texture-memory-upgrade`

## Decision on the descriptor/old-texture diagram

The mechanism in the screenshot is already present in this SandBar revision. Do not add a second texture cache or immediately free the old allocation.

The relevant path is:

1. `crates/victory-gpu/src/resource.rs::want_level` marks the texture as needing a larger host copy, unstages the previous copy, and moves the previous `Made` allocation into `REPLACED`. The old copy is not destroyed while the replacement is being prepared.
2. `grow_small` uses the same replacement queue when it restores a texture's full mip levels.
3. `hosted_with` creates the replacement host texture. The comments and `remade_due` path describe the descriptor slots being made due for the next texture pass, so they continue showing the old valid copy until the new upload has run.
4. `resource.rs::let_go_idle` waits until a replaced copy has been idle for 1,000 ms and four frames, then hands it to `host::retire`. It also performs ordinary idle texture eviction.
5. The host retirement path is deliberately separate from dropping a COM resource immediately. Lists and descriptor slots retain references to resources they can still use; the GPU submission/fence retirement path is responsible for not destroying an in-flight object.

This is the safe version of the diagram: update the descriptor only when the replacement is ready, keep the old allocation alive while it may still be read, then retire it. The two allocations can overlap temporarily; that overlap is the safety cost, not necessarily a leak.

## Why the first Darner patch was removed

A proposed startup warning based only on `MEMORYSTATUSEX::ullAvailPageFile` would duplicate and potentially contradict SandBar's existing `victory-gpu/src/residency.rs` accounting. SandBar already samples physical memory and available commit, accounts for page-file growth where possible, applies upload admission thresholds, and sweeps idle host texture copies. The simple extra warning was therefore removed rather than layering a second, less-informed memory policy over it.

## What should be measured before changing the algorithm

- Peak and steady-state dedicated VRAM, shared GPU memory, and Windows commit.
- Bytes/count in `REPLACED` before and after the idle sweep.
- Time from replacement request to new descriptor-slot flip.
- Time from slot flip to old allocation retirement.
- Frame-time percentiles and hitch count during repeated texture/mipmap replacement.
- Whether the old resource is still held by a recorded-but-not-submitted list or a descriptor slot.

A change to the 1,000 ms / four-frame grace period is not justified without those measurements. Shortening it blindly could turn a temporary memory overlap into a GPU use-after-free.

## Darner port boundary

Continue selectively from Darner only where it adds behavior SandBar does not already have. Keep SandBar's existing residency, descriptor ownership, staging, and fence-retirement machinery as the single source of truth. Do not import Darner's parallel texture cache/sweeper or reduced-mip quality modes on top of it.

## Build status

The workflow must compile and test the pinned SandBar source before any package is considered. A package is publishable only after the Windows build and the Microsoft Defender scan both pass.
