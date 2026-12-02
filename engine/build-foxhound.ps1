[CmdletBinding()]
param(
    [string]$Work = (Join-Path $PSScriptRoot 'foxhound-work'),
    [string]$Out = (Join-Path $PSScriptRoot '..\launcher\src-tauri\resources\foxhound')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$upstream = 'https://github.com/readmet3xt-lab/foxhound.git'
$commit = (Get-Content (Join-Path $PSScriptRoot 'FOXHOUND') -Raw).Trim()
if ($commit -notmatch '^[0-9a-f]{40}$') { throw "engine/FOXHOUND does not hold a full commit: $commit" }

if (-not (Test-Path (Join-Path $Work '.git'))) {
    if (Test-Path $Work) { throw "Work path exists but is not a Git checkout: $Work" }
    git clone --quiet --filter=blob:none $upstream $Work
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound clone failed' }
}
git -C $Work fetch --quiet origin $commit
if ($LASTEXITCODE -ne 0) { throw "Could not fetch pinned Foxhound commit $commit" }
git -C $Work checkout --quiet --detach $commit
if ($LASTEXITCODE -ne 0) { throw "Could not check out pinned Foxhound commit $commit" }

# Leila's GPU-side F4 overlay, applied only on the exact upstream commit in engine/FOXHOUND.
& (Join-Path $PSScriptRoot 'apply-foxhound-overlay.ps1') -FoxhoundRoot $Work
if ($LASTEXITCODE -ne 0) { throw 'Foxhound overlay application failed' }

Push-Location $Work
try {
    # Foxhound's rust-toolchain.toml pins the compiler this build uses.
    cargo build --profile dist --locked -p victory
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound build failed' }

    $binary = Join-Path $Work 'target\dist\victory.exe'
    if (-not (Test-Path $binary)) { throw "Expected CLI binary was not produced: $binary" }
    New-Item -ItemType Directory -Force $Out | Out-Null
    Copy-Item $binary (Join-Path $Out 'victory.exe') -Force
    Copy-Item (Join-Path $Work 'LICENSE') (Join-Path $Out 'LICENSE.txt') -Force
    # Not every Foxhound revision carries this file; the launcher does not need it.
    $Notices = Join-Path $Work 'THIRD_PARTY_NOTICES.md'
    if (Test-Path $Notices) { Copy-Item $Notices (Join-Path $Out 'THIRD_PARTY_NOTICES.md') -Force }

    $hash = (Get-FileHash (Join-Path $Out 'victory.exe') -Algorithm SHA256).Hash.ToLower()
    $translator = & (Join-Path $PSScriptRoot 'translator-key.ps1') -Source $Work
    $manifest = @($commit, $hash, $translator) -join "`n"
    Set-Content -Path (Join-Path $Out 'foxhound.txt') -Value $manifest -NoNewline

    # What this build carries beyond upstream. The launcher reads this before it asks for the
    # F4 overlay: upstream Foxhound has no such switch, Leila's overlay adds it. The second line
    # records the CPU and 16 GiB memory tuning applied by apply-foxhound-overlay.ps1.
    Set-Content -Path (Join-Path $Out 'capabilities.txt') -Value "f4-overlay`nperformance-16gb" -NoNewline
}
finally { Pop-Location }

Write-Host "Foxhound ready in $((Resolve-Path $Out).Path)"
Write-Host "Pinned commit $commit, victory.exe sha256 $hash"
