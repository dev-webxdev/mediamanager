# Publie une nouvelle version de MediaManager.
# Change le numéro de version, envoie le code sur GitHub avec une étiquette vX.Y.Z :
# GitHub compile, signe et publie tout seul (voir .github/workflows/release.yml).
#
#   .\publier.ps1 -Notes "Ce qui change"          -> version 0.1.x suivante
#   .\publier.ps1 -Notes "..." -Bump minor        -> version x.y.0 suivante
#   .\publier.ps1 -Notes "..." -Bump major        -> version x.0.0 suivante (grande étape, ex : 1.0.0)
param(
    [string]$Notes = "Améliorations et corrections",
    [ValidateSet("patch", "minor", "major")][string]$Bump = "patch"
)
$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$utf8 = New-Object System.Text.UTF8Encoding $false
$env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [Environment]::GetEnvironmentVariable("Path", "User")
$gh = "C:\Program Files\GitHub CLI\gh.exe"

# 1. Nouveau numéro de version (tauri.conf.json et package.json)
$confPath = Join-Path $root "src-tauri\tauri.conf.json"
$conf = Get-Content $confPath -Raw -Encoding UTF8 | ConvertFrom-Json
$v = [version]$conf.version
$new = if ($Bump -eq "major") { "$($v.Major + 1).0.0" } elseif ($Bump -eq "minor") { "$($v.Major).$($v.Minor + 1).0" } else { "$($v.Major).$($v.Minor).$($v.Build + 1)" }
$conf.version = $new
[IO.File]::WriteAllText($confPath, ($conf | ConvertTo-Json -Depth 10), $utf8)
# Cargo.toml n'est pas modifié : sa version ne sert pas aux mises à jour, et le changer
# obligerait GitHub à tout recompiler (sa mémoire de compilation dépend de ce fichier)
foreach ($f in @("package.json")) {
    $p = Join-Path $root $f
    $txt = [IO.File]::ReadAllText($p)
    $txt = if ($f -like "*.toml") { ([regex]'(?m)^version = "[^"]+"').Replace($txt, "version = `"$new`"", 1) } else { ([regex]'"version": "[^"]+"').Replace($txt, "`"version`": `"$new`"", 1) }
    [IO.File]::WriteAllText($p, $txt, $utf8)
}
Write-Host "Version $new" -ForegroundColor Cyan

# 2. Envoi sur GitHub : le code + l'étiquette qui déclenche la compilation
Push-Location $root
try {
    git add -A
    git commit -q -m "Version $new" -m $Notes
    git tag -a "v$new" -m $Notes
    git -c credential.helper= -c "credential.helper=!'$($gh -replace '\\','/')' auth git-credential" push -q origin HEAD --follow-tags
    if ($LASTEXITCODE -ne 0) { throw "Envoi sur GitHub échoué" }
} finally { Pop-Location }

Write-Host "Envoyé. GitHub compile et publie la version $new (environ 15 min)." -ForegroundColor Green
Write-Host "Suivre : & '$gh' run watch --repo dev-webxdev/mediamanager" -ForegroundColor DarkGray
