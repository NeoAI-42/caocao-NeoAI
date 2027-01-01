param(
  [Parameter(Mandatory=$true)][string]$AppExe,
  [Parameter(Mandatory=$true)][string]$DataZip,
  [string]$Label = "windows"
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$fixture = Join-Path $root 'shell/tests/fixtures/camp-save.json'
if (-not (Test-Path $AppExe)) { Write-Error "找不到可执行文件：$AppExe"; exit 2 }
if (-not (Test-Path $DataZip)) { Write-Error "找不到资料包：$DataZip"; exit 2 }
$out = Join-Path $env:TEMP "ekd5-$Label-smoke-$PID.json"
$log = Join-Path $env:TEMP "ekd5-$Label-smoke-$PID.log"
$dataDir = Join-Path $env:TEMP "ekd5-$Label-data-$PID"
Remove-Item $out,$log -ErrorAction SilentlyContinue
Remove-Item $dataDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $dataDir | Out-Null
$env:EKD5_SMOKE = '1'
$env:EKD5_APP_DATA_DIR = $dataDir
$env:EKD5_IMPORT_ZIP = (Resolve-Path $DataZip).Path
$env:EKD5_SMOKE_SAVE = $fixture
$env:EKD5_SMOKE_OUT = $out
$p = Start-Process -FilePath $AppExe -ArgumentList '--smoke-test' -PassThru
$env:EKD5_REQUIRE_DATA = '1'
$env:EKD5_REQUIRE_FULL = '1'
node (Join-Path $root 'scripts/platform/wait-smoke.mjs') $out 150
$rc = $LASTEXITCODE
if ($rc -ne 0) {
  if (-not $p.HasExited) { $p.Kill() }
  if (Test-Path $log) { Get-Content $log | Select-Object -Last 40 | Write-Host }
  Remove-Item $dataDir -Recurse -Force -ErrorAction SilentlyContinue
  Remove-Item $out,$log -ErrorAction SilentlyContinue
  exit 1
}
if (-not $p.WaitForExit(5000)) { $p.Kill() }
Remove-Item $dataDir -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item $out,$log -ErrorAction SilentlyContinue
Write-Host "[$Label] smoke PASS"
exit 0
