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

    # Do not load arbitrary third-party DLLs from %LOCALAPPDATA%\\victory\\mods.
    # This fork ships no mod manager, so silently loading that directory is unnecessary.
    $mainFile = Join-Path $Work 'apps\victory\src\main.rs'
    $mainText = (Get-Content $mainFile -Raw).Replace("`r`n", "`n")
    $loadStart = $mainText.IndexOf("#[cfg(windows)]`nfn load_mods()")
    if ($loadStart -lt 0) { throw 'Could not locate Foxhound mod loader for the safe-build patch' }
    $mainText = $mainText.Substring(0, $loadStart) + "#[cfg(windows)]`nfn load_mods() {}`n`n#[cfg(not(windows))]`nfn load_mods() {}`n"
    [System.IO.File]::WriteAllText($mainFile, $mainText, [System.Text.UTF8Encoding]::new($false))

    # Keep every mip level available, but make speculative texture streaming
    # more conservative on <=32 GiB hosts. Required uploads and bake inputs
    # keep their existing priority; deferred queue entries are retried later.
    $residencyFile = Join-Path $Work 'crates\victory-gpu\src\residency.rs'
    $residencyText = (Get-Content $residencyFile -Raw).Replace("`r`n", "`n")
    $oldPressure = @'
fn next_pressure(was: bool, physical: u64, commit: u64) -> bool {
    if was {
        physical < 5 * GIB || commit < 6 * GIB
    } else {
        physical <= 3 * GIB || commit <= 4 * GIB
    }
}
'@
    $oldPressure = $oldPressure.Replace("`r`n", "`n")
    $newPressure = @'
fn next_pressure(was: bool, physical: u64, commit: u64) -> bool {
    // Enter pressure earlier on 16 GiB systems; leave a larger reserve for the game.
    if was {
        physical < 6 * GIB || commit < 8 * GIB
    } else {
        physical <= 4 * GIB || commit <= 6 * GIB
    }
}
'@
    $newPressure = $newPressure.Replace("`r`n", "`n")
    if (-not $residencyText.Contains($oldPressure)) { throw 'Could not locate Foxhound host-memory pressure policy' }
    $residencyText = $residencyText.Replace($oldPressure, $newPressure)

    $oldPrefetch = @'
pub(crate) fn prefetch_limit(bytes: u64, pressure: bool, critical: bool, limited: bool, staging: u64) -> u64 {
    if critical {
        bytes.min(16 << 20)
    } else if pressure || (limited && staging >= GIB) {
        bytes.min(64 << 20)
    } else {
        bytes
    }
}
'@
    $oldPrefetch = $oldPrefetch.Replace("`r`n", "`n")
    $newPrefetch = @'
pub(crate) fn prefetch_limit(bytes: u64, pressure: bool, critical: bool, limited: bool, _staging: u64) -> u64 {
    if critical {
        bytes.min(16 << 20)
    } else if pressure {
        bytes.min(32 << 20)
    } else if limited {
        // Keep speculative staging bounded even before Windows reports pressure.
        bytes.min(64 << 20)
    } else {
        bytes
    }
}
'@
    $newPrefetch = $newPrefetch.Replace("`r`n", "`n")
    if (-not $residencyText.Contains($oldPrefetch)) { throw 'Could not locate Foxhound texture-prefetch budget' }
    $residencyText = $residencyText.Replace($oldPrefetch, $newPrefetch)

    $oldPressureTests = @'
    fn either_constraint_enters_pressure_and_both_must_recover() {
        assert!(next_pressure(false, 12 * GIB, 4 * GIB));
        assert!(next_pressure(false, 3 * GIB, 16 * GIB));
        assert!(next_pressure(true, 4 * GIB, 7 * GIB));
        assert!(next_pressure(true, 6 * GIB, 5 * GIB));
        assert!(!next_pressure(true, 5 * GIB, 6 * GIB));
        assert!(!next_pressure(false, 4 * GIB, 5 * GIB));
    }
'@
    $oldPressureTests = $oldPressureTests.Replace("`r`n", "`n")
    $newPressureTests = @'
    fn either_constraint_enters_pressure_and_both_must_recover() {
        assert!(next_pressure(false, 12 * GIB, 6 * GIB));
        assert!(next_pressure(false, 4 * GIB, 16 * GIB));
        assert!(next_pressure(true, 5 * GIB, 9 * GIB));
        assert!(next_pressure(true, 7 * GIB, 7 * GIB));
        assert!(!next_pressure(true, 6 * GIB, 8 * GIB));
        assert!(!next_pressure(false, 5 * GIB, 7 * GIB));
    }
'@
    $newPressureTests = $newPressureTests.Replace("`r`n", "`n")
    if (-not $residencyText.Contains($oldPressureTests)) { throw 'Could not locate Foxhound memory-pressure tests' }
    $residencyText = $residencyText.Replace($oldPressureTests, $newPressureTests)

    $oldPrefetchTests = @'
    fn prefetch_respects_existing_budgets_and_resumes_after_recovery() {
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB - 1), 512 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, false, 2 * GIB), 512 << 20);
        assert_eq!(prefetch_limit(0, true, true, false, 0), 0);
        assert_eq!(prefetch_limit(8 << 20, true, true, false, 0), 8 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, false, false, 0), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, true, false, 0), 16 << 20);
        assert_eq!(prefetch_limit(192 << 20, false, false, false, 0), 192 << 20);
    }
'@
    $oldPrefetchTests = $oldPrefetchTests.Replace("`r`n", "`n")
    $newPrefetchTests = @'
    fn prefetch_respects_existing_budgets_and_resumes_after_recovery() {
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB - 1), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, false, 2 * GIB), 512 << 20);
        assert_eq!(prefetch_limit(0, true, true, false, 0), 0);
        assert_eq!(prefetch_limit(8 << 20, true, true, false, 0), 8 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, false, false, 0), 32 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, false, true, 0), 32 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, true, false, 0), 16 << 20);
        assert_eq!(prefetch_limit(192 << 20, false, false, false, 0), 192 << 20);
    }
'@
    $newPrefetchTests = $newPrefetchTests.Replace("`r`n", "`n")
    if (-not $residencyText.Contains($oldPrefetchTests)) { throw 'Could not locate Foxhound prefetch tests' }
    $residencyText = $residencyText.Replace($oldPrefetchTests, $newPrefetchTests)
    [System.IO.File]::WriteAllText($residencyFile, $residencyText, [System.Text.UTF8Encoding]::new($false))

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
