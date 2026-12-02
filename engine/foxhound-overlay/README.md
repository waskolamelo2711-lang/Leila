# Foxhound overlay

Pinned upstream base: `readmet3xt-lab/foxhound@2602512ada19aed78b202820ac0a9179eeefcfef`
(release `v0.8.2`).

This directory contains Leila's first GPU-side F4 overlay port:

- `crates/victory-gpu/src/host/leila.rs`: menu presenter, input navigation, rose/violet UI, D3D12 upload ring and paint tests.
- `host-integration.patch`: wires the presenter into Foxhound's D3D12 host presenter.
- `../apply-foxhound-overlay.ps1`: applies the source overlay after verifying the exact upstream commit.
- `../build-foxhound-stage.ps1`: builds an isolated staging binary; it does not overwrite Leila's current engine resources.

Build an isolated staging binary from the Leila repository root:

```powershell
.\engine\build-foxhound-stage.ps1
```

To apply only the source overlay to an existing checkout at the pinned commit:

```powershell
.\engine\apply-foxhound-overlay.ps1 -FoxhoundRoot C:\path\to\foxhound
```

## Port boundary

This is the GPU/UI stage only. The F4 key opens the overlay when `VICTORY_LEILA_MENU=1`; navigation and rendering are ported. The typed action interface is deliberately not connected to title-specific executable hooks yet, so the footer reports that game actions are unavailable. `menu_open()` is exposed for a later HLE input bridge, but game keyboard suppression is not yet connected.

No executable addresses, byte signatures, title hashes, model identifiers, save data or game assets are included here. Do not enable action dispatch until the game-side bridge is implemented and validated against a build of our own.

## Validation status

The source and host integration patch were regenerated for the v0.8.2 tree and checked there:
`git apply --check` passes, and `cargo check --locked -p victory-gpu` succeeds with the overlay
applied (two `dead_code` warnings: `menu_open` and `provide` are not called yet). No in-game test
has been run, and the full release build of `victory.exe` is still to be done on Windows.
