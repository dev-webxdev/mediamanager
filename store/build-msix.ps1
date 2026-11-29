# Construit le paquet MSIX de MediaManager pour le Microsoft Store.
# Le Store signe lui-même le paquet : il n'est pas signé ici.
#
#   powershell -ExecutionPolicy Bypass -File .\store\build-msix.ps1                # dernière version publiée
#   powershell -ExecutionPolicy Bypass -File .\store\build-msix.ps1 -Version 0.1.39
#
# Résultat : store\out\MediaManager_<version>.0_x64.msix  (à envoyer dans « Packages » de la soumission)
param(
    [string]$Version = "",
    [string]$Exe = ""      # mediamanager.exe déjà téléchargé (sinon : pris dans la version GitHub)
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# --- identité donnée par le Partner Center (Identité du produit) ---
$IdentityName = "WebxDev.MediaManager"
$Publisher = "CN=D6C9F0FB-2603-452F-AEE2-72821A4D5673"
$PublisherDisplayName = "WebxDev"

if (-not $Version) { $Version = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version }
$msixVersion = "$Version.0"   # le Store veut 4 nombres, le dernier à 0

$out = Join-Path $root "store\out"
$layout = Join-Path $out "layout"
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $layout "Assets") | Out-Null

# --- l'appli : l'exe de la version publiée sur GitHub (compilé et testé par GitHub Actions) ---
if (-not $Exe) {
    $gh = "C:\Program Files\GitHub CLI\gh.exe"
    $dl = Join-Path $out "download"
    if (Test-Path $dl) { Remove-Item $dl -Recurse -Force }
    New-Item -ItemType Directory -Force $dl | Out-Null
    & $gh release download "v$Version" --repo dev-webxdev/mediamanager --pattern "mediamanager.exe" --dir $dl
    if ($LASTEXITCODE -ne 0) { throw "Téléchargement de mediamanager.exe (v$Version) impossible" }
    $Exe = Join-Path $dl "mediamanager.exe"
}
Copy-Item $Exe (Join-Path $layout "mediamanager.exe")

# --- images du paquet (logo « Ticket ») ---
$icons = Join-Path $root "src-tauri\icons"
Copy-Item (Join-Path $icons "StoreLogo.png") (Join-Path $layout "Assets\StoreLogo.png")
Copy-Item (Join-Path $icons "Square150x150Logo.png") (Join-Path $layout "Assets\Square150x150Logo.png")
Copy-Item (Join-Path $icons "Square44x44Logo.png") (Join-Path $layout "Assets\Square44x44Logo.png")
Copy-Item (Join-Path $icons "Square310x310Logo.png") (Join-Path $layout "Assets\Square310x310Logo.png")

# --- manifeste ---
$manifest = @"
<?xml version="1.0" encoding="utf-8"?>
<Package
  xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap rescap">
  <Identity Name="$IdentityName" Publisher="$Publisher" Version="$msixVersion" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>MediaManager</DisplayName>
    <PublisherDisplayName>$PublisherDisplayName</PublisherDisplayName>
    <Logo>Assets\StoreLogo.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources>
    <Resource Language="fr-FR" />
    <Resource Language="en-US" />
  </Resources>
  <Applications>
    <Application Id="MediaManager" Executable="mediamanager.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="MediaManager" Description="Films et séries rangés, renommés et complétés pour Jellyfin, Plex, Kodi et Emby."
        BackgroundColor="transparent" Square150x150Logo="Assets\Square150x150Logo.png" Square44x44Logo="Assets\Square44x44Logo.png">
      </uap:VisualElements>
    </Application>
  </Applications>
  <Capabilities>
    <Capability Name="internetClient" />
    <Capability Name="privateNetworkClientServer" />
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
</Package>
"@
[IO.File]::WriteAllText((Join-Path $layout "AppxManifest.xml"), $manifest, (New-Object Text.UTF8Encoding $false))

# --- paquet ---
$makeappx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter makeappx.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\x64\\" } | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx) { throw "makeappx.exe introuvable : installe le SDK Windows (winget install Microsoft.WindowsSDK.10.0.26100)" }
$msix = Join-Path $out "MediaManager_${msixVersion}_x64.msix"
& $makeappx.FullName pack /d $layout /p $msix /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makeappx a échoué ($LASTEXITCODE)" }
"Paquet prêt : $msix ($([math]::Round((Get-Item $msix).Length / 1MB, 1)) Mo)"
