# Installs the official GStreamer MSVC x86_64 build (runtime and
# development files) for CI, and tells later steps where it is.
# GStreamer is LGPL; the official Windows build also carries a few plugins
# under the GPL 2 or later, which Lucerna's own GPL 3 allows.
#
# Usage: scripts/get-gstreamer-windows.ps1 [-Version 1.28.9] [-Dest C:\gstreamer]
param(
    [string]$Version = "1.28.9",
    [string]$Dest = "C:\gstreamer"
)
$ErrorActionPreference = "Stop"

$name = "gstreamer-1.0-msvc-x86_64-$Version.exe"
$url = "https://gstreamer.freedesktop.org/data/pkg/windows/$Version/msvc/$name"
$installer = Join-Path $env:RUNNER_TEMP $name
Invoke-WebRequest $url -OutFile $installer
Write-Host "$name sha256 $((Get-FileHash $installer -Algorithm SHA256).Hash)"

$process = Start-Process $installer -Wait -PassThru -ArgumentList @(
    "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/TYPE=devel", "/DIR=$Dest"
)
if ($process.ExitCode -ne 0) { throw "GStreamer installer exited with $($process.ExitCode)" }

$pc = Get-ChildItem $Dest -Recurse -Filter gstreamer-1.0.pc | Select-Object -First 1
if (-not $pc) { throw "No gstreamer-1.0.pc under $Dest" }
$root = $pc.Directory.Parent.Parent.FullName
Write-Host "GStreamer root: $root"

if (-not (Get-Command pkg-config -ErrorAction SilentlyContinue) -and
    -not (Test-Path "$root\bin\pkg-config.exe")) {
    choco install pkgconfiglite --no-progress -y
}

"PKG_CONFIG_PATH=$root\lib\pkgconfig" | Out-File -Append -Encoding utf8 $env:GITHUB_ENV
"GSTREAMER_ROOT=$root" | Out-File -Append -Encoding utf8 $env:GITHUB_ENV
"$root\bin" | Out-File -Append -Encoding utf8 $env:GITHUB_PATH
