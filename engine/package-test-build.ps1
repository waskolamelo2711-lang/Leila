[CmdletBinding()]
param(
    [string]$Out = (Join-Path $PSScriptRoot '..\dist\leila-foxhound-test'),
    [string]$Commit = '',
    [string]$Branch = ''
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$tauri = Join-Path $root 'launcher\src-tauri'
$engineDir = Join-Path $tauri 'resources\engine'
$foxDir = Join-Path $tauri 'resources\foxhound'
$leila = Join-Path $tauri 'target\release\leila.exe'

function Read-Lines([string]$Path) {
    @([IO.File]::ReadAllText($Path) -split "\r?\n" | Where-Object { $_.Trim() })
}

function Get-Sha256([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

if (-not $Commit) { $Commit = (& git -C $root rev-parse HEAD).Trim() }
if (-not $Branch) { $Branch = (& git -C $root rev-parse --abbrev-ref HEAD).Trim() }
if ($Commit -notmatch '^[0-9a-f]{40}$') { throw "Not a full commit: $Commit" }
if (-not (Test-Path $leila)) { throw "The launcher is not built: $leila is missing" }

# --- Victory fallback: the previous engine, kept beside Foxhound. -----------------------------
foreach ($name in 'victory.exe', 'engine.txt') {
    if (-not (Test-Path (Join-Path $engineDir $name))) { throw "The Victory fallback is not built: $name is missing from $engineDir" }
}
$engineLines = Read-Lines (Join-Path $engineDir 'engine.txt')
if ($engineLines.Count -lt 3) { throw 'engine.txt needs three lines: base commit, engine hash, translator key' }
$victoryBase = $engineLines[0].Trim()
$victoryHash = Get-Sha256 (Join-Path $engineDir 'victory.exe')
if ($victoryHash -ne $engineLines[1].Trim()) { throw 'engine.txt does not match the Victory victory.exe beside it' }
$victoryTranslator = $engineLines[2].Trim()
foreach ($dll in 'amd_fidelityfx_loader_dx12.dll', 'amd_fidelityfx_framegeneration_dx12.dll') {
    if (-not (Test-Path (Join-Path $engineDir "amd\$dll"))) { throw "The Victory fallback is missing amd\$dll" }
}

# --- Foxhound: the engine Leila launches by default. ------------------------------------------
foreach ($name in 'victory.exe', 'foxhound.txt', 'capabilities.txt') {
    if (-not (Test-Path (Join-Path $foxDir $name))) { throw "Foxhound is not built: $name is missing from $foxDir" }
}
$foxLines = Read-Lines (Join-Path $foxDir 'foxhound.txt')
if ($foxLines.Count -lt 3) { throw 'foxhound.txt needs three lines: commit, engine hash, translator key' }
$foxCommit = $foxLines[0].Trim()
$pinned = ([IO.File]::ReadAllText((Join-Path $root 'engine\FOXHOUND'))).Trim()
if ($foxCommit -ne $pinned) { throw "foxhound.txt was built from $foxCommit, not the pinned $pinned" }
$foxHash = Get-Sha256 (Join-Path $foxDir 'victory.exe')
if ($foxHash -ne $foxLines[1].Trim()) { throw 'foxhound.txt does not match the Foxhound victory.exe beside it' }
$foxTranslator = $foxLines[2].Trim()
$capabilities = @(Read-Lines (Join-Path $foxDir 'capabilities.txt') | ForEach-Object { ($_ -split '#')[0].Trim() } | Where-Object { $_ })
foreach ($needed in 'f4-overlay', 'performance-16gb') {
    if ($capabilities -notcontains $needed) { throw "Foxhound capabilities.txt does not list $needed" }
}

# --- The launcher exe really carries both engines. -------------------------------------------
$leilaHash = Get-Sha256 $leila
$leilaSize = (Get-Item -LiteralPath $leila).Length
if ($leilaSize -lt 5MB) { throw "leila.exe is only $leilaSize bytes; the engines are probably not embedded" }
$leilaText = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($leila))
foreach ($needle in @($foxCommit, $foxHash, 'f4-overlay', 'performance-16gb', $victoryBase, $victoryHash)) {
    if (-not $leilaText.Contains($needle)) { throw "leila.exe does not embed $needle" }
}

# --- Stage the package. ----------------------------------------------------------------------
$short = $Commit.Substring(0, 12)
$name = "leila-foxhound-test-$short"
# Normalise the paths: a '..' segment in the default output folder would otherwise make
# $stage longer than the FullName of the files below it, and Substring would throw.
$stage = [IO.Path]::GetFullPath((Join-Path $Out $name))
$zip = [IO.Path]::GetFullPath((Join-Path $Out "$name.zip"))
if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
if (Test-Path $zip) { Remove-Item -LiteralPath $zip -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item -LiteralPath $leila -Destination (Join-Path $stage 'Leila.exe')
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $stage 'LICENSE.txt')
Copy-Item -LiteralPath $engineDir -Destination (Join-Path $stage 'engine') -Recurse
Copy-Item -LiteralPath $foxDir -Destination (Join-Path $stage 'foxhound') -Recurse
Set-Content -Path (Join-Path $stage 'foxhound\victory.exe.sha256') -Value "$foxHash  victory.exe" -Encoding ascii
Set-Content -Path (Join-Path $stage 'engine\victory.exe.sha256') -Value "$victoryHash  victory.exe" -Encoding ascii
Remove-Item -LiteralPath (Join-Path $stage 'engine\engine.txt.sha256') -Force -ErrorAction SilentlyContinue

$version = (Get-Content (Join-Path $tauri 'tauri.conf.json') -Raw | ConvertFrom-Json).version
$builtAt = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')

$readme = @"
# Leila + Foxhound — paquet de test Windows

Construit depuis la branche ``$Branch``, commit ``$Commit``.

## Contenu

- ``Leila.exe`` — le lanceur complet. Il embarque les deux moteurs : Foxhound (par défaut) et
  Victory (repli).
- ``foxhound/`` — copie de référence du moteur Foxhound installé par le lanceur, avec
  ``foxhound.txt`` (commit, SHA-256, empreinte du traducteur) et ``capabilities.txt``.
- ``engine/`` — copie de référence du moteur Victory, utilisé si Foxhound échoue.
- ``manifest.json`` — commits, empreintes SHA-256, arborescence d'installation et limites.

Les dossiers ``foxhound/`` et ``engine/`` sont fournis pour inspection et vérification des
empreintes. Le lanceur n'en a pas besoin : il installe ses copies embarquées.

## Installation

1. Extraire tout le dossier où vous voulez.
2. Lancer ``Leila.exe``.
3. Choisir le dossier du jeu (celui qui contient ``game_scarlett_master.exe``).
4. Choisir le dossier d'installation (par défaut ``%LOCALAPPDATA%\Leila``) et appuyer sur Play.

Le lanceur installe Foxhound dans ``<installation>\foxhound``. Le moteur Victory reste intact
dans ``<installation>\engine`` : c'est le repli.

## Repli et retour arrière

- Si Foxhound échoue à s'installer, à précharger ou à démarrer, le lanceur enregistre la raison
  dans ``config.engineFallback`` et relance la partie avec Victory. Le jeu n'est pas relancé
  automatiquement après le début d'une partie.
- Le bouton Stop n'est jamais traité comme un échec : aucune bascule de moteur.
- Les journaux sont dans ``<installation>\logs``.
- Paramètres → Moteur permet de remettre la copie Foxhound précédente (deux copies conservées
  dans ``<installation>\engine-backups``).

## Vérifier les fichiers

```powershell
Get-FileHash .\Leila.exe -Algorithm SHA256
Get-FileHash .\foxhound\victory.exe -Algorithm SHA256
Get-FileHash .\engine\victory.exe -Algorithm SHA256
```

Comparer avec ``manifest.json``.

## Limites

- Les performances en jeu ne sont pas validées par ce paquet : aucun gain FPS n'est revendiqué.
- Le test en jeu demande votre propre copie du jeu ; il n'est pas inclus.
"@
[IO.File]::WriteAllText((Join-Path $stage 'README-TEST.md'), $readme + "`n", (New-Object Text.UTF8Encoding($false)))

# --- Manifest: every shipped file, hashed. ---------------------------------------------------
$files = @(Get-ChildItem -LiteralPath $stage -Recurse -File |
    Sort-Object FullName |
    ForEach-Object {
        [ordered]@{
            path = $_.FullName.Substring($stage.Length).TrimStart('\').Replace('\', '/')
            size = $_.Length
            sha256 = Get-Sha256 $_.FullName
        }
    })

$manifest = [ordered]@{
    package = 'leila-foxhound-test'
    packageVersion = $version
    builtAt = $builtAt
    branch = $Branch
    leila = [ordered]@{
        commit = $Commit
        exe = 'Leila.exe'
        size = $leilaSize
        sha256 = $leilaHash
    }
    foxhound = [ordered]@{
        commit = $foxCommit
        release = 'v0.8.2'
        exe = 'foxhound/victory.exe'
        sha256 = $foxHash
        translator = $foxTranslator
        capabilities = $capabilities
    }
    victoryFallback = [ordered]@{
        baseCommit = $victoryBase
        exe = 'engine/victory.exe'
        sha256 = $victoryHash
        translator = $victoryTranslator
        source = 'Prebuilt previous engine from the repository CI artifact LEILA-8GB-OPTIMIZED-Windows (run 15520433280); the upstream Victory repository is unavailable (DMCA).'
    }
    installLayout = [ordered]@{
        '<install>/foxhound' = 'Foxhound, installed from the launcher'
        '<install>/engine' = 'Victory, untouched fallback'
        '<install>/engine-backups' = 'Previous Foxhound copies kept by an update'
    }
    fallback = 'A failed Foxhound install, preload or start replays the launch on Victory; Stop never falls back.'
    files = $files
    limitations = @(
        'In-game performance is not validated; no FPS gain is claimed.',
        'The game files are not included; an in-game run needs your own copy of the game.'
    )
}
$json = $manifest | ConvertTo-Json -Depth 10
[IO.File]::WriteAllText((Join-Path $stage 'manifest.json'), $json + "`n", (New-Object Text.UTF8Encoding($false)))

Compress-Archive -LiteralPath $stage -DestinationPath $zip -CompressionLevel Optimal
$zipHash = Get-Sha256 $zip
Set-Content -Path "$zip.sha256" -Value "$zipHash  $name.zip" -Encoding ascii

Write-Host "Package: $stage"
Write-Host "Zip:     $zip ($((Get-Item $zip).Length) bytes)"
Write-Host "Zip SHA-256: $zipHash"
Write-Host "Leila.exe SHA-256: $leilaHash"
Write-Host "Foxhound SHA-256:  $foxHash"
Write-Host "Victory SHA-256:   $victoryHash"
