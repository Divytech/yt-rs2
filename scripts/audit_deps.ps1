#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch]$StrictTools
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $RepoRoot

try {
    Write-Host "=== yt-rs Dependency & Security Audit ===" -ForegroundColor Cyan

    $lockRaw = Get-Content -Path (Join-Path $RepoRoot "Cargo.lock") -Raw
    $pkgNames = [regex]::Matches($lockRaw, '(?m)^\[\[package\]\]\r?\nname\s*=\s*"([^"]+)"') | ForEach-Object { $_.Groups[1].Value }
    $grouped = $pkgNames | Group-Object
    $dupes = $grouped | Where-Object { $_.Count -gt 1 } | Sort-Object Count -Descending
    Write-Host "Cargo.lock total packages : $($pkgNames.Count)"
    Write-Host "Unique crate names        : $($grouped.Count)"
    Write-Host "Duplicate crate names     : $($dupes.Count)"
    if ($dupes.Count -gt 0) {
        Write-Host "Top duplicates:"
        $dupes | Select-Object -First 10 | ForEach-Object {
            Write-Host "  $($_.Name): $($_.Count) versions"
        }
    }

    $gitDeps = [regex]::Matches($lockRaw, '(?m)^source\s*=\s*"git\+')
    Write-Host "Git dependencies          : $($gitDeps.Count)"
    if ($gitDeps.Count -gt 0) {
        throw "Unexpected git dependency detected in Cargo.lock"
    }

    $hasAudit = Get-Command "cargo-audit" -ErrorAction SilentlyContinue
    if ($hasAudit) {
        Write-Host "`nRunning cargo audit..." -ForegroundColor Yellow
        & cargo audit
        if ($LASTEXITCODE -ne 0) { throw "cargo audit reported vulnerabilities" }
    } elseif ($StrictTools) {
        throw "cargo-audit is not installed (install via: cargo install cargo-audit)"
    } else {
        Write-Warning "cargo-audit not installed; skipped RustSec advisory scan."
    }

    $hasDeny = Get-Command "cargo-deny" -ErrorAction SilentlyContinue
    if ($hasDeny) {
        Write-Host "`nRunning cargo deny check..." -ForegroundColor Yellow
        & cargo deny check
        if ($LASTEXITCODE -ne 0) { throw "cargo deny check failed" }
    } elseif ($StrictTools) {
        throw "cargo-deny is not installed (install via: cargo install cargo-deny)"
    } else {
        Write-Warning "cargo-deny not installed; skipped license/ban/source policy check."
    }

    Write-Host "`nDependency audit script completed." -ForegroundColor Green
}
finally {
    Pop-Location
}
