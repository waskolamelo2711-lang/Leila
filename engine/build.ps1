param(
    [string]$Work = (Join-Path $PSScriptRoot 'work'),
    [string]$Out = (Join-Path $PSScriptRoot '..\launcher\src-tauri\resources\engine')
)
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$PSDefaultParameterValues['*:ErrorAction'] = 'Stop'

$upstream = 'https://github.com/trustno1-coder/VIctory-NVIDIA.git'
$base = (Get-Content (Join-Path $PSScriptRoot 'BASE') -Raw).Trim()
# `patches` also holds Foxhound's source patches (0002-8gb-vram-staging-budget and the other
# three, applied by apply-foxhound-overlay.ps1). This Victory build takes only the Leila series,
# which every one of its files names; `git am` cannot apply the Foxhound patches to another tree.
$patches = Get-ChildItem (Join-Path $PSScriptRoot 'patches') -Filter '*.patch' |
    Where-Object { $_.Name -match '-Leila-' } | Sort-Object Name

if (-not (Test-Path (Join-Path $Work '.git'))) {
    git clone --quiet --filter=blob:none $upstream $Work 2>$null
    if ($LASTEXITCODE -ne 0) { throw 'clone failed' }
}
Push-Location $Work
try {
    git fetch --quiet origin $base 2>$null
    git checkout --quiet -B leila $base 2>$null
    if ($LASTEXITCODE -ne 0) { throw "could not check out $base" }
    foreach ($p in $patches) {
        git -c user.name=leila -c user.email=leila@localhost am --quiet $p.FullName
        if ($LASTEXITCODE -ne 0) { git am --abort; throw "patch $($p.Name) did not apply" }
    }
    cargo build --release --locked -p victory
    if ($LASTEXITCODE -ne 0) { throw 'engine build failed' }
    New-Item -ItemType Directory -Force $Out | Out-Null
    Copy-Item 'target\release\victory.exe' (Join-Path $Out 'victory.exe') -Force
    Copy-Item 'LICENSE' (Join-Path $Out 'LICENSE.txt') -Force
}
finally { Pop-Location }

$fsrTag = 'v2.4.0'
$fsrBase = "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/$fsrTag/Kits/FidelityFX"
$fsr = [ordered]@{
    'amd_fidelityfx_loader_dx12.dll'          = 'E2191D3C0828BE45EB8AFFD4E3EC0378F2293ADC345B772A7170EDCF3B021ECB'
    'amd_fidelityfx_framegeneration_dx12.dll' = 'E6843252F58B0341A0D80F6A20BC0D840643EE95BC48C22CAC08745344577BB6'
}
$fsrDir = Join-Path $Out 'amd'
New-Item -ItemType Directory -Force $fsrDir | Out-Null
foreach ($name in $fsr.Keys) {
    $to = Join-Path $fsrDir $name
    if (-not (Test-Path $to) -or (Get-FileHash $to -Algorithm SHA256).Hash -ne $fsr[$name]) {
        Invoke-WebRequest -Uri "$fsrBase/signedbin/$name" -OutFile $to -UseBasicParsing
    }
    if ((Get-FileHash $to -Algorithm SHA256).Hash -ne $fsr[$name]) { Remove-Item $to; throw "$name does not match its expected hash" }
}
Invoke-WebRequest -Uri "$fsrBase/docs/license.md" -OutFile (Join-Path $fsrDir 'LICENSE.md') -UseBasicParsing

$hash = (Get-FileHash (Join-Path $Out 'victory.exe') -Algorithm SHA256).Hash.ToLower()
$translator = & (Join-Path $PSScriptRoot 'translator-key.ps1') -Source $Work
Set-Content -Path (Join-Path $Out 'engine.txt') -Value "$base`n$hash`n$translator" -NoNewline
Write-Host "Engine ready in $((Resolve-Path $Out).Path)"
