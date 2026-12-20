# Compile Proxboard en release puis crée l'installeur dist\Proxboard-Setup-<version>.exe
# Prérequis : Rust (rustup) et Inno Setup 6 :  winget install JRSoftware.InnoSetup
# Lancer depuis la racine du projet :
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\installer\build-installer.ps1
# (ou, après Set-ExecutionPolicy -Scope CurrentUser RemoteSigned : .\installer\build-installer.ps1)

$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
Set-Location $racine

# Version lue dans Cargo.toml
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
Write-Host "Proxboard $version" -ForegroundColor Cyan

# 1. Compilation optimisée
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "La compilation a échoué" }

# 2. Recherche du compilateur Inno Setup
$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    $cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
    if ($cmd) { $iscc = $cmd.Source }
}
if (-not $iscc) { throw "Inno Setup 6 introuvable. Installe-le avec : winget install JRSoftware.InnoSetup" }

# 3. Création de l'installeur
& $iscc "/DAppVersion=$version" "installer\proxboard.iss"
if ($LASTEXITCODE -ne 0) { throw "La création de l'installeur a échoué" }

$sortie = Join-Path $racine "dist\Proxboard-Setup-$version.exe"
Write-Host "Installeur prêt : $sortie" -ForegroundColor Green
