<#
.SYNOPSIS
  Assemble the build-only GPUI package (dist\NotePP-GPUI). It does not ship, sign, install, upload or publish anything.

.DESCRIPTION
  Lays out, for the notepp-gpui executable (never the gallery or the probe):
    notepp-gpui.exe            the application, a separate identity from the shipping notepp.exe
    assets\                    every web resource, found by the app as a sibling of the executable
      distribution.json        marker and inventory (SHA-256 of every file and of the npm lock files)
      whiteboard\              the Excalidraw page, bundle and fonts
  It fails when any input is missing, empty or not built; run  node scripts\setup-assets.js  first.
  The executable may import only Windows system libraries. Microsoft Edge WebView2 (Evergreen) is a runtime requirement
  of the machine, as for the shipping app; the package does not install it.

  -DryRun validates every input and prints the plan; it builds nothing and writes nothing.
  -SkipBuild packages an already built release executable instead of running cargo.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\package-gpui.ps1 -DryRun
#>
[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$SkipBuild,
    [string]$OutDir
)
$ErrorActionPreference = 'Stop'
$proj = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
if (-not $OutDir) { $OutDir = Join-Path $proj 'dist\NotePP-GPUI' }
$gpui = Join-Path $proj 'ui-gpui'
$exeName = 'notepp-gpui.exe'

# Keep in step with REQUIRED in ui-gpui\app\src\platform\distribution.rs.
$required = @(
    'preview.html', 'preview-export.js', 'mermaid.min.js', 'jsoneditor.min.js', 'jsoneditor.min.css', 'json5.min.js', 'highlight.min.js',
    'katex.min.js', 'html2canvas.min.js', 'jsoneditor-icons.svg', 'imageeditor.html', 'imageagent.js', 'app.ico',
    'whiteboard\whiteboard.html', 'whiteboard\whiteboard.bundle.js', 'whiteboard\whiteboard.bundle.css'
)
$locks = @('assets\preview-export\package-lock.json', 'whiteboard\package-lock.json')
$system = 'icu|icuuc|icuin|ktmw32|uiautomationcore|kernel32|user32|gdi32|gdiplus|advapi32|shell32|shlwapi|ole32|oleaut32|oleacc|comctl32|comdlg32|dwmapi|msimg32|imm32|ws2_32|userenv|ntdll|bcrypt|bcryptprimitives|winspool|wtsapi32|winmm|version|crypt32|secur32|ncrypt|combase|propsys|rpcrt4|uxtheme|opengl32|dxgi|d3d11|d3d12|d3dcompiler_47|dcomp|dwrite|d2d1|windowscodecs|setupapi|cfgmgr32|hid|shcore|iphlpapi|mscms|dbghelp|kernelbase|ucrtbase|msvcrt|cabinet|netapi32|powrprof|avrt|mf|mfplat|mfreadwrite|winhttp|wininet|dnsapi|mswsock|nsi|ntmarta|cryptbase|api-ms-win-[a-z0-9-]+'

function Get-Hash([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }

function Assert-Inputs {
    foreach ($rel in $required + $locks) {
        $base = if ($locks -contains $rel) { $proj } else { Join-Path $proj 'assets' }
        $path = Join-Path $base $rel
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing input $path - run: node scripts\setup-assets.js" }
        if ((Get-Item -LiteralPath $path).Length -eq 0) { throw "Empty input $path" }
    }
    $fonts = Join-Path $proj 'assets\whiteboard\excalidraw-fonts'
    if (-not (Get-ChildItem -LiteralPath $fonts -File -Recurse -ErrorAction SilentlyContinue)) { throw "Missing whiteboard fonts: $fonts - run: node scripts\setup-assets.js" }
    $installer = Join-Path $proj 'installer\NotePP-GPUI.nsi'
    if (-not (Test-Path -LiteralPath $installer)) { throw "Missing $installer" }
}

function Get-Version {
    # The app reports the core's version (update::VERSION), so the package and the release tag use it too.
    $match = Select-String -Path (Join-Path $proj 'Cargo.toml') -Pattern '^version = "(.*)"' | Select-Object -First 1
    if (-not $match) { throw 'No version in Cargo.toml' }
    $match.Matches.Groups[1].Value
}

function Get-RuntimeAssets {
    $assets = Join-Path $proj 'assets'
    $files = Get-ChildItem -LiteralPath $assets -File | Where-Object { $_.Name -notmatch '\.test\.(js|cjs)$' }
    $files + (Get-ChildItem -LiteralPath (Join-Path $assets 'whiteboard') -File -Recurse)
}

function Build-App {
    Push-Location $gpui
    try {
        cargo build -p notepp-gpui --bin notepp-gpui --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
    } finally { Pop-Location }
}

# Microsoft's WebView2 loader, which the GNU build loads at run time. The webview2-com-sys crate the app links against
# carries it; take that exact copy.
function Get-Loader {
    Push-Location $gpui
    try { $meta = cargo metadata --locked --format-version 1 | ConvertFrom-Json } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    $crate = $meta.packages | Where-Object name -EQ 'webview2-com-sys' | Select-Object -First 1
    if (-not $crate) { throw 'webview2-com-sys is not a dependency of the GPUI app' }
    $loader = Join-Path (Split-Path -Parent $crate.manifest_path) 'x64\WebView2Loader.dll'
    if (-not (Test-Path -LiteralPath $loader)) { throw "Missing $loader" }
    $signature = Get-AuthenticodeSignature $loader
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'CN=Microsoft Corporation') { throw "$loader is not signed by Microsoft" }
    $loader
}

function Assert-Imports([string]$Exe) {
    $objdump = Get-Command objdump -ErrorAction Stop
    $imports = & $objdump.Source -p $Exe | Select-String 'DLL Name:' | ForEach-Object { ($_ -split ':')[1].Trim().ToLowerInvariant() } | Sort-Object -Unique
    foreach ($dll in $imports) {
        if ($dll -ne 'webview2loader.dll' -and $dll -notmatch "^($system)(\.dll|\.drv)?$") { throw "$Exe needs $dll, which is neither a Windows system library nor part of the package" }
    }
}

function Write-Package([string]$Exe, [string]$Version) {
    if (Test-Path -LiteralPath $OutDir) { throw "Output $OutDir already exists; this script never deletes or replaces it. Remove it yourself or choose another -OutDir." }
    $assetDir = Join-Path $OutDir 'assets'
    New-Item -ItemType Directory -Path $assetDir | Out-Null
    Copy-Item -LiteralPath $Exe -Destination (Join-Path $OutDir $exeName)
    Copy-Item -LiteralPath (Get-Loader) -Destination (Join-Path $OutDir 'WebView2Loader.dll')
    $source = Join-Path $proj 'assets'
    $inventory = [ordered]@{}
    foreach ($file in Get-RuntimeAssets) {
        $rel = $file.FullName.Substring($source.Length + 1)
        $target = Join-Path $assetDir $rel
        New-Item -ItemType Directory -Path (Split-Path -Parent $target) -Force | Out-Null
        Copy-Item -LiteralPath $file.FullName -Destination $target
        $inventory[$rel.Replace('\', '/')] = Get-Hash $target
    }
    $inputs = [ordered]@{}
    foreach ($lock in $locks) { $inputs[$lock.Replace('\', '/')] = Get-Hash (Join-Path $proj $lock) }
    $marker = [ordered]@{ name = 'notepp-gpui'; version = $Version; executable = $exeName; executableSha256 = Get-Hash $Exe; inputs = $inputs; files = $inventory }
    $marker | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $assetDir 'distribution.json') -Encoding UTF8
}

Assert-Inputs
if (Test-Path -LiteralPath $OutDir) { throw "Output $OutDir already exists; this script never deletes or replaces it. Remove it yourself or choose another -OutDir." }$version = Get-Version
$count = @(Get-RuntimeAssets).Count
if ($DryRun) {
    Write-Host "Dry run passed: $count runtime assets and $($locks.Count) lock inputs verified for notepp-gpui $version; output would be $OutDir" -ForegroundColor Green
    return
}
if (-not $SkipBuild) { Build-App }
$exe = Join-Path $gpui "target\release\$exeName"
if (-not (Test-Path -LiteralPath $exe)) { throw "Missing $exe" }
Assert-Imports $exe
Write-Package $exe $version
Write-Host "Package ready: $OutDir ($count assets). Not installed, signed or published." -ForegroundColor Green
