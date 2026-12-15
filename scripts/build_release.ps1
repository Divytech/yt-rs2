#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$LibMpvPath = $env:YT_LIBMPV_PATH,
    [string]$LibMpvSha256 = $env:YT_LIBMPV_SHA256,
    [ValidateSet("alpha", "beta", "rc", "stable")]
    [string]$Channel = "alpha",
    [switch]$SkipChecks,
    [switch]$SkipInstaller,
    [string]$SignCertPath = $env:YT_SIGN_CERT_PATH,
    [string]$SignCertPasswordEnv = "YT_SIGN_CERT_PASSWORD",
    [string]$TimestampUrl = "http://timestamp.digicert.com",
    [string]$IsccPath = $env:ISCC_PATH
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $RepoRoot

function Get-CargoVersion {
    $toml = Get-Content -Path (Join-Path $RepoRoot "Cargo.toml") -Raw
    if ($toml -match '(?m)^version\s*=\s*"([^"]+)"') {
        return $Matches[1]
    }
    throw "Unable to parse version from Cargo.toml"
}

function Invoke-CodeSign {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [Parameter(Mandatory = $true)][string]$CertPath,
        [Parameter(Mandatory = $true)][string]$Password,
        [Parameter(Mandatory = $true)][string]$TsUrl
    )
    $signtool = Get-Command "signtool.exe" -ErrorAction SilentlyContinue
    if (-not $signtool) {
        throw "Signing requested (-SignCertPath) but signtool.exe was not found on PATH."
    }
    & $signtool.Source sign /fd SHA256 /tr $TsUrl /td SHA256 /f $CertPath /p $Password $FilePath
    if ($LASTEXITCODE -ne 0) {
        throw "signtool failed for $FilePath (exit code $LASTEXITCODE)"
    }
}

function Write-CycloneDxSbom {
    param(
        [Parameter(Mandatory = $true)][string]$LockPath,
        [Parameter(Mandatory = $true)][string]$OutPath,
        [Parameter(Mandatory = $true)][string]$AppVersion,
        [Parameter(Mandatory = $true)][string]$MpvHash
    )
    $raw = Get-Content -Path $LockPath -Raw
    $blocks = [regex]::Split($raw, '(?m)^\[\[package\]\]\r?\n') | Select-Object -Skip 1
    $components = New-Object System.Collections.Generic.List[object]
    foreach ($blk in $blocks) {
        $name = if ($blk -match '(?m)^name\s*=\s*"([^"]+)"') { $Matches[1] } else { continue }
        $ver = if ($blk -match '(?m)^version\s*=\s*"([^"]+)"') { $Matches[1] } else { continue }
        $src = if ($blk -match '(?m)^source\s*=\s*"([^"]+)"') { $Matches[1] } else { "local" }
        $chk = if ($blk -match '(?m)^checksum\s*=\s*"([^"]+)"') { $Matches[1] } else { $null }
        $comp = [ordered]@{
            type    = "library"
            name    = $name
            version = $ver
            purl    = "pkg:cargo/$name@$ver"
        }
        if ($chk) {
            $comp["hashes"] = @([ordered]@{ alg = "SHA-256"; content = $chk })
        }
        if ($src -ne "local") {
            $comp["properties"] = @([ordered]@{ name = "cargo:source"; value = $src })
        }
        $components.Add($comp)
    }

    $components.Add([ordered]@{
        type = "file"
        name = "libmpv-2.dll"
        hashes = @([ordered]@{ alg = "SHA-256"; content = $MpvHash })
    })
    $sbom = [ordered]@{
        bomFormat   = "CycloneDX"
        specVersion = "1.5"
        version     = 1
        metadata    = [ordered]@{
            timestamp = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
            component = [ordered]@{
                type    = "application"
                name    = "yt-rs"
                version = $AppVersion
            }
        }
        components  = $components
    }
    $sbom | ConvertTo-Json -Depth 6 | Set-Content -Path $OutPath -Encoding UTF8
}

try {
    $Version = Get-CargoVersion
    $Commit = "unknown"
    try {
        $gitOut = & git rev-parse --short=12 HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and $gitOut) { $Commit = $gitOut.Trim() }
    } catch {}

    Write-Host "=== yt-rs Windows x64 Release Pipeline ===" -ForegroundColor Cyan
    Write-Host "Version : $Version ($Channel)"
    Write-Host "Commit  : $Commit"

    if (-not $SkipChecks) {
        Write-Host "`n[1/7] Running fmt, check, clippy, and unit tests..." -ForegroundColor Yellow
        & cargo fmt --check
        if ($LASTEXITCODE -ne 0) { throw "cargo fmt --check failed" }
        & cargo check --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo check --locked failed" }
        & cargo clippy --locked --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }
        & cargo test --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo test --locked failed" }
    } else {
        Write-Host "`n[1/7] Skipping pre-build checks (-SkipChecks specified)." -ForegroundColor DarkYellow
    }

    Write-Host "`n[2/7] Building release binary (--release --locked)..." -ForegroundColor Yellow
    $env:YT_RELEASE_CHANNEL = $Channel
    $env:YT_BUILD_COMMIT = $Commit
    & cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release --locked failed" }

    $ExePath = Join-Path $RepoRoot "target\release\yt-rs.exe"
    $PdbPath = Join-Path $RepoRoot "target\release\yt_rs.pdb"
    if (-not (Test-Path $ExePath)) {
        throw "Expected release binary not found at $ExePath"
    }

    Write-Host "`n[3/7] Verifying native libmpv-2.dll dependency..." -ForegroundColor Yellow
    if (-not $LibMpvPath) {
        $candidates = @(
            (Join-Path $RepoRoot "libmpv-2.dll"),
            (Join-Path $RepoRoot "target\release\libmpv-2.dll")
        )
        foreach ($cand in $candidates) {
            if (Test-Path $cand) { $LibMpvPath = $cand; break }
        }
    }
    if (-not $LibMpvPath -or -not (Test-Path $LibMpvPath)) {
        throw "libmpv-2.dll not found. Pass -LibMpvPath <path> or set YT_LIBMPV_PATH."
    }
    $ActualMpvHash = (Get-FileHash -Path $LibMpvPath -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host "libmpv-2.dll : $LibMpvPath"
    Write-Host "SHA-256      : $ActualMpvHash"
    if ($LibMpvSha256 -and ($ActualMpvHash -ne $LibMpvSha256.Trim().ToLowerInvariant())) {
        throw "libmpv-2.dll SHA-256 mismatch! Expected $LibMpvSha256, got $ActualMpvHash"
    }

    $DistDir = Join-Path $RepoRoot "dist"
    $StageDir = Join-Path $DistDir "stage"
    $SymbolsDir = Join-Path $DistDir "symbols"
    if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
    New-Item -ItemType Directory -Force -Path $DistDir, $StageDir, $SymbolsDir | Out-Null

    Copy-Item -Path $ExePath -Destination (Join-Path $StageDir "yt-rs.exe") -Force
    Copy-Item -Path $LibMpvPath -Destination (Join-Path $StageDir "libmpv-2.dll") -Force
    Copy-Item -Path (Join-Path $RepoRoot "LICENSE") -Destination (Join-Path $StageDir "LICENSE") -Force
    Copy-Item -Path (Join-Path $RepoRoot "THIRD_PARTY_NOTICES.txt") -Destination (Join-Path $StageDir "THIRD_PARTY_NOTICES.txt") -Force
    Copy-Item -Path (Join-Path $RepoRoot "packaging\windows\PORTABLE_README.txt") -Destination (Join-Path $StageDir "PORTABLE_README.txt") -Force
    $UserGuide = Join-Path $RepoRoot "docs\USER_GUIDE.md"
    if (Test-Path $UserGuide) {
        Copy-Item -Path $UserGuide -Destination (Join-Path $StageDir "USER_GUIDE.md") -Force
    }
    if (Test-Path $PdbPath) {
        Copy-Item -Path $PdbPath -Destination (Join-Path $SymbolsDir "yt-rs-$Version-windows-x64.pdb") -Force
        Write-Host "Retained debug symbols separately in dist\symbols\yt-rs-$Version-windows-x64.pdb"
    }

    $Signed = $false
    if ($SignCertPath) {
        Write-Host "`n[4/7] Signing staged yt-rs.exe with Authenticode..." -ForegroundColor Yellow
        $CertPassword = [Environment]::GetEnvironmentVariable($SignCertPasswordEnv)
        if (-not $CertPassword) {
            throw "Signing requested, but environment variable '$SignCertPasswordEnv' is empty."
        }
        Invoke-CodeSign -FilePath (Join-Path $StageDir "yt-rs.exe") -CertPath $SignCertPath -Password $CertPassword -TsUrl $TimestampUrl
        $Signed = $true
    } else {
        Write-Host "`n[4/7] Skipping Authenticode signing (no -SignCertPath provided; output is UNSIGNED)." -ForegroundColor DarkYellow
    }

    Write-Host "`n[5/7] Creating portable ZIP archive..." -ForegroundColor Yellow
    $PortableStage = Join-Path $DistDir "portable-stage"
    if (Test-Path $PortableStage) { Remove-Item -Recurse -Force $PortableStage }
    Copy-Item -Path $StageDir -Destination $PortableStage -Recurse -Force
    Set-Content -Path (Join-Path $PortableStage "portable.txt") -Value "" -Encoding ASCII

    $ZipName = "yt-rs-$Version-windows-x64-portable.zip"
    $ZipPath = Join-Path $DistDir $ZipName
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    Compress-Archive -Path (Join-Path $PortableStage "*") -DestinationPath $ZipPath -CompressionLevel Optimal
    Remove-Item -Recurse -Force $PortableStage

    $InstallerPath = $null
    if (-not $SkipInstaller) {
        if (-not $IsccPath) {
            $cmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
            if ($cmd) { $IsccPath = $cmd.Source }
            elseif (Test-Path "C:\Program Files (x86)\Inno Setup 6\ISCC.exe") {
                $IsccPath = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
            }
        }
        if ($IsccPath -and (Test-Path $IsccPath)) {
            Write-Host "`n[6/7] Building Inno Setup per-user installer..." -ForegroundColor Yellow
            & $IsccPath "/DMyAppVersion=$Version" "/DStageDir=$StageDir" "/DOutputDir=$DistDir" (Join-Path $RepoRoot "packaging\windows\yt-rs.iss")
            if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed (exit code $LASTEXITCODE)" }
            $InstallerPath = Join-Path $DistDir "yt-rs-$Version-windows-x64-setup.exe"
            if ($Signed -and (Test-Path $InstallerPath)) {
                $CertPassword = [Environment]::GetEnvironmentVariable($SignCertPasswordEnv)
                Invoke-CodeSign -FilePath $InstallerPath -CertPath $SignCertPath -Password $CertPassword -TsUrl $TimestampUrl
            }
        } else {
            Write-Host "`n[6/7] Inno Setup (ISCC.exe) not found; skipped installer build." -ForegroundColor DarkYellow
        }
    } else {
        Write-Host "`n[6/7] Skipping installer build (-SkipInstaller specified)." -ForegroundColor DarkYellow
    }

    Write-Host "`n[7/7] Generating CycloneDX SBOM, SHA256SUMS.txt, and RELEASE_NOTES.md..." -ForegroundColor Yellow
    $SbomPath = Join-Path $DistDir "yt-rs-$Version-sbom.cdx.json"
    Write-CycloneDxSbom -LockPath (Join-Path $RepoRoot "Cargo.lock") -OutPath $SbomPath -AppVersion $Version -MpvHash $ActualMpvHash

    $Artifacts = @($ZipPath, $SbomPath)
    if ($InstallerPath -and (Test-Path $InstallerPath)) {
        $Artifacts += $InstallerPath
    }
    $HashLines = foreach ($a in $Artifacts) {
        $h = (Get-FileHash -Path $a -Algorithm SHA256).Hash.ToLowerInvariant()
        "$h  $(Split-Path -Leaf $a)"
    }
    $ShaPath = Join-Path $DistDir "SHA256SUMS.txt"
    $HashLines | Set-Content -Path $ShaPath -Encoding ASCII

    $SignLabel = if ($Signed) { "Authenticode signed (SHA-256 + RFC 3161 timestamp)" } else { "UNSIGNED (Windows SmartScreen warning expected until signed)" }
    $NotesPath = Join-Path $DistDir "RELEASE_NOTES.md"
    @"
# yt-rs v$Version ($Channel)

- **Commit:** ``$Commit``
- **Target:** Windows x64 (`x86_64-pc-windows-msvc`)
- **Signing Status:** $SignLabel
- **Bundled `libmpv-2.dll` SHA-256:** ``$ActualMpvHash``

## Artifacts
$(($Artifacts | ForEach-Object { "- ``$(Split-Path -Leaf $_)``" }) -join "`n")

## Verification
Verify downloads against ``SHA256SUMS.txt``:
``````powershell
Get-FileHash .\yt-rs-$Version-windows-x64-portable.zip -Algorithm SHA256
``````

## Licensing Note
See ``LICENSE`` and ``THIRD_PARTY_NOTICES.txt`` included in the package. Verify the exact license (GPL vs. LGPL) of the bundled ``libmpv-2.dll`` before public redistribution (see ``docs/LICENSING.md``).
"@ | Set-Content -Path $NotesPath -Encoding UTF8

    Write-Host "`nRelease build complete. Artifacts in: $DistDir" -ForegroundColor Green
    $HashLines | ForEach-Object { Write-Host "  $_" }
}
finally {
    Pop-Location
}
