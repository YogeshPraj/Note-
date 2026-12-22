<#
.SYNOPSIS
  Package dist\NotePP-GPUI as the files the in-app updater downloads, ready to attach to a preview release.

.DESCRIPTION
  Run scripts\package-gpui.ps1 first. Writes to dist\release:
    NotePP-GPUI-windows-x64.zip
    NotePP-GPUI-windows-x64.zip.sha256
  CI then signs the digest file (NotePP-GPUI-windows-x64.zip.sha256.sig) and publishes a release tagged v<version>
  (the version in Cargo.toml) in the private preview repository. The app only offers releases that are newer than
  itself, not drafts or prereleases, and have all three files.
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$app = Join-Path $root 'dist\NotePP-GPUI'
if (-not (Test-Path (Join-Path $app 'notepp-gpui.exe'))) { throw 'Run scripts\package-gpui.ps1 first.' }
$out = Join-Path $root 'dist\release'
New-Item $out -ItemType Directory -Force | Out-Null
$zip = Join-Path $out 'NotePP-GPUI-windows-x64.zip'
Remove-Item $zip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $app '*') -DestinationPath $zip
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
"$hash  NotePP-GPUI-windows-x64.zip" | Set-Content "$zip.sha256" -Encoding ascii
Write-Host "Ready: $zip"
