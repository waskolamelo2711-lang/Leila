[CmdletBinding()]
param(
    [string]$Work = (Join-Path $PSScriptRoot 'foxhound-work'),
    [string]$Out = (Join-Path $PSScriptRoot '..\launcher\src-tauri\resources\foxhound-staging')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Foxhound = 'https://github.com/readmet3xt-lab/foxhound.git'
$Commit = (Get-Content (Join-Path $PSScriptRoot 'FOXHOUND') -Raw).Trim()

if (-not (Test-Path (Join-Path $Work '.git'))) {
    if (Test-Path $Work) { throw "Work path exists but is not a Git checkout: $Work" }
    git clone --quiet --filter=blob:none $Foxhound $Work
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound clone failed' }
}

git -C $Work fetch --quiet origin $Commit
if ($LASTEXITCODE -ne 0) { throw "Could not fetch pinned Foxhound commit $Commit" }
git -C $Work checkout --quiet --detach $Commit
if ($LASTEXITCODE -ne 0) { throw "Could not check out pinned Foxhound commit $Commit" }

& (Join-Path $PSScriptRoot 'apply-foxhound-overlay.ps1') -FoxhoundRoot $Work
if ($LASTEXITCODE -ne 0) { throw 'Foxhound overlay application failed' }

Push-Location $Work
try {
    cargo build --profile dist --locked -p victory
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound staging build failed' }

    $Binary = Join-Path $Work 'target\dist\victory.exe'
    if (-not (Test-Path $Binary)) { throw "Expected CLI binary was not produced: $Binary" }
    New-Item -ItemType Directory -Force $Out | Out-Null
    Copy-Item $Binary (Join-Path $Out 'victory.exe') -Force
    Copy-Item (Join-Path $Work 'LICENSE') (Join-Path $Out 'LICENSE.txt') -Force
    $Hash = (Get-FileHash (Join-Path $Out 'victory.exe') -Algorithm SHA256).Hash.ToLower()
    $Manifest = @($Commit, $Hash, 'F4 GPU overlay and 16 GiB CPU/memory tuning: staged; game actions not wired') -join [Environment]::NewLine
    Set-Content -Path (Join-Path $Out 'foxhound-staging.txt') -Value $Manifest -NoNewline
}
finally { Pop-Location }

Write-Host "Foxhound staging binary ready in $((Resolve-Path $Out).Path)"
Write-Host 'This is a staging artifact only; Leila launcher CLI adaptation and game-action bridge are still pending.'
