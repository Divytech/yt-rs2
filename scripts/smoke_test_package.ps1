#Requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$PortableZipPath
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (-not (Test-Path $PortableZipPath)) {
    throw "Portable zip not found: $PortableZipPath"
}

$TempBase = Join-Path ([System.IO.Path]::GetTempPath()) ("yt-rs smoke 测试 " + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$ExtractDir = Join-Path $TempBase "app dir"
$ReadOnlyDir = Join-Path $TempBase "readonly-portable"

try {
    Write-Host "=== yt-rs Portable Package Smoke Test ===" -ForegroundColor Cyan
    Write-Host "Extract path (spaces + Unicode): $ExtractDir"
    New-Item -ItemType Directory -Force -Path $ExtractDir, $ReadOnlyDir | Out-Null
    Expand-Archive -Path $PortableZipPath -DestinationPath $ExtractDir -Force

    $Exe = Join-Path $ExtractDir "yt-rs.exe"
    $Dll = Join-Path $ExtractDir "libmpv-2.dll"
    foreach ($req in @("yt-rs.exe", "libmpv-2.dll", "LICENSE", "THIRD_PARTY_NOTICES.txt", "PORTABLE_README.txt", "portable.txt")) {
        $p = Join-Path $ExtractDir $req
        if (-not (Test-Path $p)) {
            throw "Required file missing from portable package: $req"
        }
    }

    # Clear developer env vars so smoke test validates standalone runtime behavior.
    $env:YT_DATA_DIR = $null
    $env:YT_TRACE = $null
    $env:YT_BENCH = $null

    Write-Host "[1/4] Checking --version..."
    $verOut = & $Exe --version
    if ($LASTEXITCODE -ne 0 -or ($verOut -notmatch "yt-rs")) {
        throw "--version failed (exit=$LASTEXITCODE): $verOut"
    }
    Write-Host "  $verOut"

    Write-Host "[2/4] Checking --help..."
    $helpOut = & $Exe --help
    if ($LASTEXITCODE -ne 0 -or ($helpOut -notmatch "--safe-mode") -or ($helpOut -notmatch "--portable")) {
        throw "--help missing expected Phase 8 flags (exit=$LASTEXITCODE)"
    }

    Write-Host "[3/4] Checking portable --export-diagnostics..."
    $diagOut = & $Exe --portable --export-diagnostics
    if ($LASTEXITCODE -ne 0) {
        throw "--portable --export-diagnostics failed (exit=$LASTEXITCODE): $diagOut"
    }
    Write-Host "  $diagOut"
    $PortableDataDir = Join-Path $ExtractDir "yt-rs-data"
    if (-not (Test-Path $PortableDataDir)) {
        throw "Portable data directory was not created beside yt-rs.exe"
    }

    Write-Host "[4/4] Checking invalid CLI flag rejection..."
    & $Exe --definitely-unknown-flag 2>$null
    if ($LASTEXITCODE -eq 0) {
        throw "Expected non-zero exit code for unknown CLI flag"
    }

    Write-Host "`nPortable package smoke test PASSED." -ForegroundColor Green
}
finally {
    if (Test-Path $TempBase) {
        Remove-Item -Recurse -Force $TempBase -ErrorAction SilentlyContinue
    }
}
