# Installs Lucerna without questions, looks at what came of it, installs it
# again over itself while something holds it open, and removes it.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = "Stop"

function Invoke-Setup([string]$Program, [string[]]$With) {
  $run = Start-Process $Program -ArgumentList $With -PassThru
  if (-not $run.WaitForExit(300000)) { $run.Kill(); throw "$Program didn't end" }
  return $run.ExitCode
}

$quiet = @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")
$place = Join-Path $env:TEMP "lucerna-try"
$there = @("/DIR=$place")

if ((Invoke-Setup $Setup ($quiet + $there)) -ne 0) { throw "It didn't install" }
foreach ($file in "lucerna.exe", "libcef.dll", "gstreamer-1.0-0.dll", "gstreamer\plugins", "locales",
    "licenses", "LICENSE.txt", "unins000.exe") {
  if (-not (Test-Path (Join-Path $place $file))) { throw "$file is missing" }
}
if (Test-Path (Join-Path $place "clips")) { throw "The test clips came along" }

# While Lucerna is open, nothing is replaced.
$made = $false
$open = [System.Threading.Mutex]::new($false, "LucernaPresenterRunning", [ref]$made)
$code = Invoke-Setup $Setup ($quiet + $there)
$open.Dispose()
if ($code -eq 0) { throw "It replaced a Lucerna that was open" }

Set-Content (Join-Path $place "left-over.dll") "from an older version"
if ((Invoke-Setup $Setup ($quiet + $there)) -ne 0) { throw "It didn't update" }
if (Test-Path (Join-Path $place "left-over.dll")) { throw "The older version's files stayed" }

Invoke-Setup (Join-Path $place "unins000.exe") $quiet | Out-Null
for ($n = 0; $n -lt 60 -and (Test-Path (Join-Path $place "lucerna.exe")); $n++) { Start-Sleep 1 }
if (Test-Path (Join-Path $place "lucerna.exe")) { throw "It didn't uninstall" }
Write-Host "Installed, updated and removed without trouble."
