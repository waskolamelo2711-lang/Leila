$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$localApp = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { Join-Path $env:USERPROFILE 'AppData\Local' }
$homeDir = Join-Path $localApp 'SandBar'
$env:VICTORY_HOME = $homeDir
New-Item -ItemType Directory -Force -Path $homeDir | Out-Null

$victory = Join-Path $root 'target\release\victory.exe'
$playScript = Join-Path $root 'scripts\play-nvidia.ps1'
if (-not (Test-Path -LiteralPath $victory -PathType Leaf)) {
    Write-Host "Moteur introuvable : $victory" -ForegroundColor Red
    Read-Host 'Appuie sur Entree pour fermer'
    exit 1
}
if (-not (Test-Path -LiteralPath $playScript -PathType Leaf)) {
    Write-Host "Script de lancement introuvable : $playScript" -ForegroundColor Red
    Read-Host 'Appuie sur Entree pour fermer'
    exit 1
}

$pathFile = Join-Path $homeDir 'game-path.txt'
$gameExe = ''
if (Test-Path -LiteralPath $pathFile) {
    $saved = (Get-Content -LiteralPath $pathFile -Raw).Trim()
    if ($saved -and (Test-Path -LiteralPath $saved -PathType Leaf) -and ([IO.Path]::GetFileName($saved) -ieq 'game_scarlett_master.exe')) {
        $gameExe = (Resolve-Path -LiteralPath $saved).Path
    }
}

if (-not $gameExe) {
    Add-Type -AssemblyName System.Windows.Forms
    $dialog = New-Object System.Windows.Forms.OpenFileDialog
    $dialog.Title = 'Choisis ton propre fichier game_scarlett_master.exe'
    $dialog.Filter = 'Executable du jeu (game_scarlett_master.exe)|game_scarlett_master.exe'
    $dialog.FileName = 'game_scarlett_master.exe'
    $dialog.CheckFileExists = $true
    $dialog.Multiselect = $false
    if ($dialog.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) {
        Write-Host 'Selection annulee. Aucun fichier du jeu n a ete modifie.'
        exit 0
    }
    $gameExe = (Resolve-Path -LiteralPath $dialog.FileName).Path
    if ([IO.Path]::GetFileName($gameExe) -ine 'game_scarlett_master.exe') {
        throw 'Le fichier choisi doit s appeler game_scarlett_master.exe.'
    }
    Set-Content -LiteralPath $pathFile -Value $gameExe -Encoding utf8
}

# The path remains stable between launches so Windows/NVIDIA can reuse its driver pipeline cache.
$windowsPowerShell = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
$arguments = '-NoProfile -ExecutionPolicy Bypass -File "{0}" -Exe "{1}" -SeriesS -Dlss off -NoFrameGenReady -Fps 30 -NoMenu -AutoWarmUsed' -f $playScript, $gameExe
Write-Host 'SandBar + Foxhound - profil prudent 8 Go VRAM / 16 Go RAM'
Write-Host 'Profil : Series S, DLSS desactive, Frame Generation desactive, limite 30 FPS.'
Write-Host 'Les pipelines utilises seront prepares apres la fermeture normale du jeu.'
$process = Start-Process -FilePath $windowsPowerShell -ArgumentList $arguments -WorkingDirectory $root -Wait -PassThru
exit $process.ExitCode
