param(
    [string]$Version = "1.0.3.0",
    [string]$IdentityName = "MhDTam.BlinkFind",
    [string]$Publisher = "CN=REPLACE-WITH-PARTNER-CENTER-PUBLISHER-ID",
    [string]$PublisherDisplayName = "MhDTam",
    [string]$PfxPath = "",
    [string]$PfxPassword = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$msixDir = $PSScriptRoot
$stageDir = Join-Path $msixDir "staging"
$distDir = Join-Path $root "dist"

if (-not $SkipBuild) {
    Write-Host "Building release binary..."
    Push-Location $root
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
    Pop-Location
}

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
$exe = Join-Path $targetDir "release\blinkfind.exe"
if (-not (Test-Path $exe)) { throw "Missing release binary: $exe" }

$makeappx = (Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending | Select-Object -First 1).FullName
if (-not $makeappx) { throw "makeappx.exe not found (install Windows 10/11 SDK)" }

if (Test-Path $stageDir) { Remove-Item -Recurse -Force $stageDir }
New-Item -ItemType Directory -Force (Join-Path $stageDir "Assets") | Out-Null
New-Item -ItemType Directory -Force $distDir | Out-Null

Copy-Item $exe (Join-Path $stageDir "blinkfind.exe")
Copy-Item (Join-Path $msixDir "Assets\*.png") (Join-Path $stageDir "Assets\")

$manifest = Get-Content (Join-Path $msixDir "AppxManifest.xml") -Raw
$manifest = $manifest -replace 'Name="MhDTam\.BlinkFind"', "Name=`"$IdentityName`""
$manifest = $manifest -replace 'Publisher="CN=REPLACE-WITH-PARTNER-CENTER-PUBLISHER-ID"', "Publisher=`"$Publisher`""
$manifest = $manifest -replace 'Version="1\.0\.[0-9]+\.0"', "Version=`"$Version`""
$manifest = $manifest -replace '<PublisherDisplayName>MhDTam</PublisherDisplayName>', "<PublisherDisplayName>$PublisherDisplayName</PublisherDisplayName>"
[System.IO.File]::WriteAllText((Join-Path $stageDir "AppxManifest.xml"), $manifest, [System.Text.UTF8Encoding]::new($false))

$outMsix = Join-Path $distDir "BlinkFind-$Version-x64.msix"
if (Test-Path $outMsix) { Remove-Item -Force $outMsix }

Write-Host "Packing MSIX with $makeappx ..."
& $makeappx pack /d $stageDir /p $outMsix /o
if ($LASTEXITCODE -ne 0) { throw "makeappx pack failed" }

if ($PfxPath -and (Test-Path $PfxPath)) {
    $signtool = (Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1).FullName
    if (-not $signtool) { throw "signtool.exe not found" }
    Write-Host "Signing MSIX..."
    $args = @("sign", "/fd", "SHA256", "/a", "/f", $PfxPath)
    if ($PfxPassword) { $args += @("/p", $PfxPassword) }
    $args += $outMsix
    & $signtool @args
    if ($LASTEXITCODE -ne 0) { throw "signtool failed" }
}

Write-Host "MSIX ready: $outMsix"
