# Downloads a prebuilt libmpv for Windows (x86_64) and makes the import
# library the MSVC linker needs. Used by CI.
#
# The build is shinchiro/mpv-winbuild-cmake, which is GPL (it includes GPL
# parts of FFmpeg). It is only for private test builds; anything published
# needs an LGPL build first (M3 proposal, decision 2).
#
# Needs: gh (with GH_TOKEN), 7z, and lib.exe from an MSVC developer shell.
# shinchiro keeps only recent releases, so the default is the latest one;
# the log records which tag and archive hash each build used. Pass -Tag to
# repeat a build with a release that still exists.
#
# Usage: scripts/get-libmpv-windows.ps1 [-Tag latest] [-Dest mpv]
param(
    [string]$Tag = "latest",
    [string]$Dest = "mpv"
)
$ErrorActionPreference = "Stop"

$path = if ($Tag -eq "latest") { "releases/latest" } else { "releases/tags/$Tag" }
$json = gh api "repos/shinchiro/mpv-winbuild-cmake/$path"
if ($LASTEXITCODE -ne 0) { throw "Could not read shinchiro release '$Tag'" }
$release = $json | ConvertFrom-Json
$Tag = $release.tag_name
$asset = $release.assets |
    Where-Object { $_.name -match '^mpv-dev-x86_64-\d{8}-git-[0-9a-f]+\.7z$' } |
    Select-Object -First 1
if (-not $asset) { throw "No mpv-dev-x86_64 archive in release $Tag" }

New-Item -ItemType Directory -Force $Dest | Out-Null
$Dest = (Resolve-Path $Dest).Path
$archive = Join-Path $Dest $asset.name
Invoke-WebRequest $asset.browser_download_url -OutFile $archive
Write-Host "Release $Tag, $($asset.name) sha256 $((Get-FileHash $archive -Algorithm SHA256).Hash)"
7z x $archive "-o$Dest" -y | Out-Null
if ($LASTEXITCODE -ne 0) { throw "7z could not unpack $($asset.name)" }
Get-ChildItem $Dest -Recurse -File | ForEach-Object { Write-Host "  $($_.FullName) $($_.Length)" }

$dll = Get-ChildItem $Dest -Recurse -Filter "libmpv*.dll" | Select-Object -First 1
if (-not $dll) { throw "The archive has no libmpv DLL" }
$def = Get-ChildItem $Dest -Recurse -Filter *.def | Select-Object -First 1
if ($def) {
    $defPath = $def.FullName
} else {
    # No .def in the archive: list the DLL's mpv_ exports to make one.
    $defPath = Join-Path $Dest "mpv.def"
    $exports = dumpbin /nologo /exports $dll.FullName |
        ForEach-Object { if ($_ -match '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]+\s+(mpv_\w+)') { $Matches[1] } }
    if (-not $exports) { throw "Found no mpv_ exports in $($dll.Name)" }
    @("EXPORTS") + $exports | Set-Content -Encoding ascii $defPath
    Write-Host "Made mpv.def with $($exports.Count) exports"
}
lib /nologo "/def:$defPath" "/name:$($dll.Name)" /machine:x64 "/out:$Dest\mpv.lib"
if ($LASTEXITCODE -ne 0) { throw "lib.exe failed" }

# Later steps: link against mpv.lib and find the DLL at run time.
"RUSTFLAGS=-L native=$Dest" | Out-File -Append -Encoding utf8 $env:GITHUB_ENV
$Dest | Out-File -Append -Encoding utf8 $env:GITHUB_PATH
"LIBMPV_DLL=$($dll.FullName)" | Out-File -Append -Encoding utf8 $env:GITHUB_ENV
Write-Host "libmpv ready: $($dll.FullName)"
