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
$cred = "credential.helper=!'$($gh -replace '\\','/')' auth git-credential"

# Lance git ; s'arrête avec son message s'il échoue (git écrit sur stderr même quand tout va bien :
# sous Windows PowerShell 5.1, avec « Stop », ce simple message arrêterait le script).
function Invoke-Git {
    $old = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $out = & git @args 2>&1
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $old }
    $text = (@($out) | ForEach-Object { "$_" }) -join "`n"
    if ($code -ne 0) { throw "git $($args -join ' ') : échec (code $code)`n$text" }
    return $text
}

# 1. Nouveau numéro de version (calculé seulement : rien n'est modifié avant les vérifications)
$confPath = Join-Path $root "src-tauri\tauri.conf.json"
$conf = Get-Content $confPath -Raw -Encoding UTF8 | ConvertFrom-Json
$v = [version]$conf.version
$new = if ($Bump -eq "major") { "$($v.Major + 1).0.0" } elseif ($Bump -eq "minor") { "$($v.Major).$($v.Minor + 1).0" } else { "$($v.Major).$($v.Minor).$($v.Build + 1)" }
$tag = "v$new"

Push-Location $root
try {
    # 2. Vérifications AVANT de changer quoi que ce soit
    $branch = (Invoke-Git rev-parse --abbrev-ref HEAD).Trim()
    if ($branch -ne "main") { throw "Il faut être sur la branche main (actuelle : $branch)." }
    if ((Invoke-Git tag --list $tag).Trim()) { throw "L'étiquette $tag existe déjà sur ce PC." }
    if ((Invoke-Git -c credential.helper= -c $cred ls-remote --tags origin "refs/tags/$tag").Trim()) { throw "L'étiquette $tag existe déjà sur GitHub." }

    # 3. Numéro de version écrit dans tauri.conf.json et package.json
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

    # 4. Envoi sur GitHub : le code + l'étiquette qui déclenche la compilation
    Invoke-Git add -A | Out-Null
    Write-Host "Fichiers envoyés avec cette version :" -ForegroundColor Cyan
    Write-Host (Invoke-Git diff --cached --name-status)
    # messages passés par fichier : guillemets et accents des notes intacts sous PowerShell 5.1
    $msg = Join-Path ([IO.Path]::GetTempPath()) "mediamanager-version-$new.txt"
    $tagMsg = Join-Path ([IO.Path]::GetTempPath()) "mediamanager-tag-$new.txt"
    [IO.File]::WriteAllText($msg, "Version $new`n`n$Notes`n", $utf8)
    [IO.File]::WriteAllText($tagMsg, "$Notes`n", $utf8)
    try {
        Invoke-Git commit -q -F $msg | Out-Null
        Invoke-Git tag -a $tag -F $tagMsg | Out-Null
    } finally { Remove-Item $msg, $tagMsg -ErrorAction SilentlyContinue }
    Invoke-Git -c credential.helper= -c $cred push -q origin HEAD --follow-tags | Out-Null
} finally { Pop-Location }

Write-Host "Envoyé. GitHub compile et publie la version $new (environ 15 min)." -ForegroundColor Green
Write-Host "Suivre : & '$gh' run watch --repo dev-webxdev/mediamanager" -ForegroundColor DarkGray
