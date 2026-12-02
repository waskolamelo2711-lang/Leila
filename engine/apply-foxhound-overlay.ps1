[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$FoxhoundRoot,
    [string]$ExpectedCommit = ''
)

$ErrorActionPreference = "Stop"
if (-not $ExpectedCommit) {
    $ExpectedCommit = (Get-Content (Join-Path $PSScriptRoot 'FOXHOUND') -Raw).Trim()
}
$ActualCommit = (& git -C $FoxhoundRoot rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0) { throw "Unable to read Foxhound checkout HEAD." }
if ($ActualCommit -ne $ExpectedCommit) {
    throw "Foxhound base mismatch. Expected $ExpectedCommit, got $ActualCommit. Rebase/review the overlay before applying it."
}

$Source = Join-Path $PSScriptRoot "foxhound-overlay/crates/victory-gpu/src/host/leila.rs"
$Destination = Join-Path $FoxhoundRoot "crates/victory-gpu/src/host/leila.rs"
$Patch = Join-Path $PSScriptRoot "foxhound-overlay/host-integration.patch"

if (-not (Test-Path $Source)) { throw "Missing Leila F4 overlay source: $Source" }
if (-not (Test-Path $Patch)) { throw "Missing Foxhound host integration patch: $Patch" }
if (Test-Path $Destination) { throw "Foxhound already contains host/leila.rs; refusing to overwrite it." }

# Residency is a fork-maintained file, not a patch: it replaces the whole module. Copying it
# onto a different upstream blob would silently drop whatever that revision changed, so the
# upstream blob is checked first and the build fails closed.
$ResidencySource = Join-Path $PSScriptRoot "overrides/crates/victory-gpu/src/residency.rs"
$ResidencyTarget = Join-Path $FoxhoundRoot "crates/victory-gpu/src/residency.rs"
$ResidencyBlob = 'a2a305afbdd7c83bb9a68c9d819e7b1a209e238b'
if (-not (Test-Path $ResidencySource)) { throw "Missing Foxhound residency override: $ResidencySource" }
if (-not (Test-Path $ResidencyTarget)) { throw "Foxhound has no residency module to override: $ResidencyTarget" }
$ActualResidencyBlob = (& git -C $FoxhoundRoot hash-object -- $ResidencyTarget).Trim()
if ($LASTEXITCODE -ne 0) { throw "Unable to hash Foxhound residency source." }
if ($ActualResidencyBlob -ne $ResidencyBlob) {
    throw "Unexpected upstream Foxhound residency.rs blob: $ActualResidencyBlob (expected $ResidencyBlob). Review the override before applying it."
}

# OpenCode's measured order: the residency override first, then the patches that rely on it,
# and only then the F4 overlay and the compilation.
$PatchSeries = @(
    '0002-8gb-vram-staging-budget.patch',
    '0003-16gb-temporary-memory-budget.patch',
    '0004-logical-cpu-thin-threads.patch',
    '0005-16gb-texture-window-defaults.patch'
)

$Applied = 0
try {
    Copy-Item -LiteralPath $ResidencySource -Destination $ResidencyTarget -Force

    foreach ($Name in $PatchSeries) {
        $File = Join-Path $PSScriptRoot "patches/$Name"
        if (-not (Test-Path $File)) { throw "Missing Foxhound patch: $File" }
        & git -C $FoxhoundRoot apply --check $File
        if ($LASTEXITCODE -ne 0) { throw "Foxhound patch does not apply cleanly: $Name" }
        & git -C $FoxhoundRoot apply $File
        if ($LASTEXITCODE -ne 0) { throw "Failed to apply Foxhound patch: $Name" }
        $Applied++
    }

    # The counters the Leila profiling log reads must still exist in the source being compiled,
    # so an upstream change cannot quietly delete a measured metric.
    $ProfileChecks = @(
        @{ Path = 'crates/victory-gpu/src/host.rs'; Text = 'Time spent in submissions since the last frame-rate line' },
        @{ Path = 'crates/victory-gpu/src/host.rs'; Text = 'the submitting thread stood waiting for the card' },
        @{ Path = 'crates/victory-gpu/src/host.rs'; Text = 'COPY_BACK' },
        @{ Path = 'crates/victory-gpu/src/draw.rs'; Text = 'HEAP_TEXTURE_NANOS' },
        @{ Path = 'crates/victory-gpu/src/shadow.rs'; Text = 'the waits for the card the fetches added and their microseconds' },
        @{ Path = 'crates/victory-gpu/src/resource.rs'; Text = "textures made in the PC's memory, the card having no room" },
        @{ Path = 'crates/victory-gpu/src/resource.rs'; Text = "textures in the PC's memory let go to be made again in the card's memory" },
        @{ Path = 'crates/victory-gpu/src/resource.rs'; Text = 'card accounting: room' }
    )
    foreach ($Check in $ProfileChecks) {
        $File = Join-Path $FoxhoundRoot $Check.Path
        if (-not (Test-Path $File)) { throw "Missing Foxhound profiling source: $($Check.Path)" }
        if (-not (Select-String -Path $File -SimpleMatch -Quiet -Pattern $Check.Text)) {
            throw "Required Foxhound profiling counter is missing: $($Check.Path) / $($Check.Text)"
        }
    }

    # The tuning must actually be in the tree that is about to be compiled.
    $TuningChecks = @(
        @{ File = 'crates/victory-gpu/src/residency.rs'; Text = 'compact_host_ram' },
        @{ File = 'crates/victory-gpu/src/list/thin.rs'; Text = 'fn default_threads' },
        @{ File = 'crates/victory-gpu/src/shadow.rs'; Text = 'VICTORY_WINDOW_TAILS' }
    )
    foreach ($Check in $TuningChecks) {
        $File = Join-Path $FoxhoundRoot $Check.File
        if (-not (Select-String -Path $File -SimpleMatch -Quiet -Pattern $Check.Text)) {
            throw "Foxhound tuning is missing after the patches: $($Check.File) / $($Check.Text)"
        }
    }

    New-Item -ItemType Directory -Force -Path (Split-Path $Destination) | Out-Null
    Copy-Item -LiteralPath $Source -Destination $Destination

    & git -C $FoxhoundRoot apply --check $Patch
    if ($LASTEXITCODE -ne 0) { throw "Foxhound host integration patch does not apply cleanly." }
    & git -C $FoxhoundRoot apply $Patch
    if ($LASTEXITCODE -ne 0) { throw "Failed to apply Foxhound host integration patch." }
}
catch {
    # Leave the checkout as it was so a corrected overlay can be applied again.
    Remove-Item -LiteralPath $Destination -Force -ErrorAction SilentlyContinue
    & git -C $FoxhoundRoot checkout -- .
    throw
}

Write-Host "Leila F4 GPU overlay applied to pinned Foxhound $ExpectedCommit."
Write-Host "OpenCode performance overlay applied: residency override and $Applied patch(es)."
Write-Host "The F4 UI is present; game actions and HLE keyboard suppression are not wired by this overlay yet."
