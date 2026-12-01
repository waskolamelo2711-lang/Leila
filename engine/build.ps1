param(
    [string]$Work = (Join-Path $PSScriptRoot 'work'),
    [string]$Out = (Join-Path $PSScriptRoot '..\launcher\src-tauri\resources\engine')
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# Foxhound v0.8.2, pinned to the commit behind its release tag.
# Build from source; never download or run a prebuilt engine executable.
$upstream = 'https://github.com/readmet3xt-lab/foxhound.git'
$base = (Get-Content (Join-Path $PSScriptRoot 'BASE') -Raw).Trim()
if ($base -ne '2602512ada19aed78b202820ac0a9179eeefcfef') {
    throw "Unexpected Foxhound source revision: $base"
}

if (Test-Path (Join-Path $Work '.git')) {
    $remote = (git -C $Work remote get-url origin).Trim()
    if ($remote -ne $upstream) { Remove-Item -Recurse -Force $Work }
}
if (-not (Test-Path (Join-Path $Work '.git'))) {
    git clone --quiet --filter=blob:none $upstream $Work
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound source clone failed' }
}
Push-Location $Work
try {
    git fetch --quiet origin $base
    if ($LASTEXITCODE -ne 0) { throw "Could not fetch Foxhound revision $base" }
    git checkout --quiet --detach $base
    if ($LASTEXITCODE -ne 0) { throw "Could not check out Foxhound revision $base" }
    $actual = (git rev-parse HEAD).Trim()
    if ($actual -ne $base) { throw "Source revision mismatch: expected $base, got $actual" }

    # Fail the build if the pinned engine no longer exposes the detailed counters
    # consumed by the Leila profiling log (CPU, copies, GPU waits, residency).
    $profileChecks = @(
        @{ Path = 'crates\victory-gpu\src\host.rs'; Text = 'Time spent in submissions since the last frame-rate line' },
        @{ Path = 'crates\victory-gpu\src\host.rs'; Text = 'the submitting thread stood waiting for the card' },
        @{ Path = 'crates\victory-gpu\src\host.rs'; Text = 'COPY_BACK' },
        @{ Path = 'crates\victory-gpu\src\draw.rs'; Text = 'HEAP_TEXTURE_NANOS' },
        @{ Path = 'crates\victory-gpu\src\shadow.rs'; Text = 'the waits for the card the fetches added and their microseconds' },
        @{ Path = 'crates\victory-gpu\src\resource.rs'; Text = 'textures made in the PC''s memory, the card having no room' },
        @{ Path = 'crates\victory-gpu\src\resource.rs'; Text = 'textures in the PC''s memory let go to be made again in the card''s memory' },
        @{ Path = 'crates\victory-gpu\src\resource.rs'; Text = 'card accounting: room' }
    )
    foreach ($check in $profileChecks) {
        $source = Join-Path $Work $check.Path
        if (-not (Select-String -Path $source -SimpleMatch -Quiet -Pattern $check.Text)) {
            throw "Required Foxhound profiling counter is missing: $($check.Path) / $($check.Text)"
        }
    }
    Write-Host 'Foxhound profiling counters verified: CPU, copies, GPU waits, VRAM/RAM residency.'

    # Overlay the fork-maintained entrypoint: this build does not implicitly load
    # arbitrary DLLs from %LOCALAPPDATA%\victory\mods.
    $upstreamMain = Join-Path $Work 'apps\victory\src\main.rs'
    $upstreamMainBlob = (git hash-object $upstreamMain).Trim()
    if ($LASTEXITCODE -ne 0 -or $upstreamMainBlob -ne '9f6c9ca7e24f5c6e0a5a706e23a2297d07859435') {
        throw "Unexpected upstream Foxhound main.rs blob: $upstreamMainBlob"
    }
    $forkMain = Join-Path $PSScriptRoot 'overrides\apps\victory\src\main.rs'
    Copy-Item $forkMain $upstreamMain -Force

    # Overlay the fork-maintained Foxhound source file on the exact pinned upstream blob.
    # Fail closed if upstream changed, so the override can never land on an unreviewed source version.
    $upstreamResidency = Join-Path $Work 'crates\victory-gpu\src\residency.rs'
    $upstreamBlob = (git hash-object $upstreamResidency).Trim()
    if ($LASTEXITCODE -ne 0 -or $upstreamBlob -ne 'a2a305afbdd7c83bb9a68c9d819e7b1a209e238b') {
        throw "Unexpected upstream Foxhound residency.rs blob: $upstreamBlob"
    }
    $forkResidency = Join-Path $PSScriptRoot 'overrides\crates\victory-gpu\src\residency.rs'
    Copy-Item $forkResidency $upstreamResidency -Force

    # Apply the small, reviewable 8 GiB adapter streaming-budget patch.
    $drawPatch = Join-Path $PSScriptRoot 'patches\0002-8gb-vram-staging-budget.patch'
    git apply --check $drawPatch
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound 8 GB VRAM patch does not apply cleanly' }
    git apply $drawPatch
    if ($LASTEXITCODE -ne 0) { throw 'Could not apply the Foxhound 8 GB VRAM patch' }

    # Bound reusable texture staging and copy-back snapshot memory on 16 GiB PCs.
    $memoryPatch = Join-Path $PSScriptRoot 'patches\0003-16gb-temporary-memory-budget.patch'
    git apply --check $memoryPatch
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound 16 GB temporary-memory patch does not apply cleanly' }
    git apply $memoryPatch
    if ($LASTEXITCODE -ne 0) { throw 'Could not apply the Foxhound 16 GB temporary-memory patch' }

    cargo build --release --locked -p victory
    if ($LASTEXITCODE -ne 0) { throw 'Foxhound engine build failed' }

    New-Item -ItemType Directory -Force $Out | Out-Null
    Copy-Item 'target\release\victory.exe' (Join-Path $Out 'victory.exe') -Force
    Copy-Item 'LICENSE' (Join-Path $Out 'LICENSE.txt') -Force
}
finally { Pop-Location }

# AMD FidelityFX files are optional; retain the upstream SHA-256 checks.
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
Write-Host "Foxhound engine ready in $((Resolve-Path $Out).Path)"
