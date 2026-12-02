# Foxhound overlay

Pinned upstream base: `readmet3xt-lab/foxhound@7dbcdcb1db820785b7134db9a33a34c2c6a9b64d`.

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

No executable addresses, byte signatures, title hashes, model identifiers, save data or game assets are included here. Do not enable action dispatch until a supported external title profile is validated.

## Validation status

The source and host integration patch are staged against the pinned Foxhound tree. The patch contexts were checked against that exact upstream source. This repository-side preparation has not run `git apply`, Cargo compilation, Windows D3D12 tests or an in-game test; those are required before treating the overlay as runtime-ready.
