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

New-Item -ItemType Directory -Force -Path (Split-Path $Destination) | Out-Null
Copy-Item -LiteralPath $Source -Destination $Destination

try {
    & git -C $FoxhoundRoot apply --check $Patch
    if ($LASTEXITCODE -ne 0) { throw "Foxhound host integration patch does not apply cleanly." }
    & git -C $FoxhoundRoot apply $Patch
    if ($LASTEXITCODE -ne 0) { throw "Failed to apply Foxhound host integration patch." }
}
catch {
    Remove-Item -LiteralPath $Destination -Force -ErrorAction SilentlyContinue
    throw
}

Write-Host "Leila F4 GPU overlay applied to pinned Foxhound $ExpectedCommit."
Write-Host "The F4 UI is present; game actions and HLE keyboard suppression are not wired by this overlay yet."
