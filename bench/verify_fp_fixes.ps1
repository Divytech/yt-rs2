param(
    [Parameter(Mandatory = $true)]
    [string]$ExePath,
    # Optional: run the seek-recovery cases (expects the process-local HTTPS CONNECT relay
    # described in WINDOWS_TEST_PLAN.md to already be listening on -RelayPort).
    [switch]$SeekCases,
    [int]$RelayPort = 12799,
    [string]$RelayHost = "127.0.0.1"
)

# FP1/FP2 corrective-phase regression suite (WIN-FP2-001, WIN-FP1-001).
# Browse cases assert playlist pagination end-state via TRACE_DISCOVERY lines; seek cases
# assert the pending-seek tracker lands the requested position after a CDN outage window.

$ErrorActionPreference = "Stop"
$exe = (Resolve-Path -LiteralPath $ExePath).Path
$workspace = Split-Path -Parent $PSScriptRoot
$runRoot = Join-Path $workspace ("target\fp-fix-verify-" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
New-Item -Path $runRoot -ItemType Directory | Out-Null
$dll = Join-Path (Split-Path -Parent $exe) "libmpv-2.dll"
if (!(Test-Path -LiteralPath $dll)) { $dll = Join-Path $workspace "dist\libmpv-2.dll" }
$stagedExe = Join-Path $runRoot "yt-rs.exe"
Copy-Item -LiteralPath $exe -Destination $stagedExe
Copy-Item -LiteralPath $dll -Destination $runRoot

$cases = @(
    # WIN-FP2-001: finite 16-item playlist must offer no continuation (16 of 16 advertised).
    @{ Name = "fp2_finite_playlist"; Route = "https://www.youtube.com/playlist?list=PLZHQObOWTQDPD3MizzM2xVFitgF8hE_ab"
       Steps = "close:12"; Seconds = 12; SignedOut = $true
       Pass = {
           param($lines, $code)
           $disc = @($lines | Where-Object { $_ -match '^TRACE_DISCOVERY' })
           $first = $disc | Where-Object { $_ -match 'appended=false' } | Select-Object -First 1
           $code -eq 0 -and $null -ne $first -and $first -match 'videos=16 ' -and $first -match 'more=false' -and
               !(@($lines) -match 'unrecognized continuation')
       } },
    # WIN-FP2-001 fallback: even if YouTube keeps advertising a trailing token, Load More must
    # end pagination cleanly (empty terminal page) instead of surfacing a parse error.
    @{ Name = "fp2_finite_loadmore"; Route = "https://www.youtube.com/playlist?list=PLZHQObOWTQDPD3MizzM2xVFitgF8hE_ab"
       Steps = "more:6,close:12"; Seconds = 12; SignedOut = $true
       Pass = {
           param($lines, $code)
           $disc = @($lines | Where-Object { $_ -match '^TRACE_DISCOVERY' })
           $last = $disc | Select-Object -Last 1
           $code -eq 0 -and $null -ne $last -and $last -match 'more=false' -and
               !(@($lines) -match 'unrecognized continuation') -and !(@($lines) -match '\[yt-rs error\]')
       } },
    # WIN-FP2-001 guard: the long playlist must keep paging 100 -> 200 -> 300 with more=true.
    @{ Name = "fp2_long_playlist"; Route = "https://www.youtube.com/playlist?list=UUBR8-60-B28hp2BmDPdntcQ"
       Steps = "more:6,more:9,close:13"; Seconds = 13; SignedOut = $true
       Pass = {
           param($lines, $code)
           $disc = @($lines | Where-Object { $_ -match '^TRACE_DISCOVERY ' })
           $code -eq 0 -and
               ($disc -match 'appended=false videos=100 ') -and
               ($disc -match 'appended=true videos=200 ') -and
               ($disc -match 'appended=true videos=300 ') -and
               (($disc | Select-Object -Last 1) -match 'more=true')
       } },
    # WIN-FP2-003 step 1: direct startup search on a clean portable store must wait for Snapshot
    # so boot privacy clears and public search results cache to SQLite.
    @{ Name = "fp2_direct_search_warmup"; Route = "search:rust language"
       DataDir = "portable-fp2_offline_search"
       Steps = "close:10"; Seconds = 10; SignedOut = $true
       Pass = {
           param($lines, $code)
           $disc = @($lines | Where-Object { $_ -match '^TRACE_DISCOVERY appended=false videos=([1-9]\d*)' })
           $code -eq 0 -and $disc.Count -gt 0 -and !(@($lines) -match '\[yt-rs error\]')
       } },
    # WIN-FP2-003 step 2: relaunch offline (dead local proxy) on the warmed store with direct startup
    # search; must serve cached results immediately via SearchCached without erroring.
    @{ Name = "fp2_direct_offline_search"; Route = "search:rust language"
       DataDir = "portable-fp2_offline_search"; ProxyOverride = "http://127.0.0.1:9"
       Steps = "close:8"; Seconds = 8; SignedOut = $true
       Pass = {
           param($lines, $code)
           $cached = @($lines | Where-Object { $_ -match '^TRACE_DISCOVERY_CACHE kind=search videos=([1-9]\d*)' })
           $code -eq 0 -and $cached.Count -gt 0 -and !(@($lines) -match '\[yt-rs error\]')
       } }
)
if ($SeekCases) {
    $cases += @(
        # WIN-FP1-001: seek to 440s at t=20 through a ~13s fast-refusal CDN outage window
        # (relay active; see WINDOWS_TEST_PLAN.md for the outage schedule).
        @{ Name = "fp1_seek_fast_refusal"; Route = "https://youtu.be/aqz-KE-bpKQ?t=15s"
           Steps = "seek:20:440,close:50"; Seconds = 50; SignedOut = $false; UseRelay = $true
           Pass = {
               param($lines, $code)
               $pos = [double]::NaN
               foreach ($m in @($lines | Where-Object { $_ -match '^TRACE t=([0-9.]+)s' } | Select-Object -Last 5)) {
                   if ($m -match '^TRACE t=([0-9.]+)s') { $pos = [double]$Matches[1] }
               }
               $code -eq 0 -and $pos -ge 435.0 -and $pos -le 470.0
           } },
        # WIN-FP1-001 + WIN-FP1-005: paused seek to 440s during fast refusal must land near 440s
        # and stay user-paused (must not revert to ~48-59s or jump to EOF/duration).
        @{ Name = "fp1_seek_paused_fast_refusal"; Route = "https://youtu.be/aqz-KE-bpKQ?t=15s"
           Steps = "pause:18,seek:20:440,close:50"; Seconds = 50; SignedOut = $false; UseRelay = $true
           Pass = {
               param($lines, $code)
               $pos = [double]::NaN
               $phase = ""
               foreach ($m in @($lines | Where-Object { $_ -match '^TRACE t=([0-9.]+)s phase=(\S+)' } | Select-Object -Last 5)) {
                   if ($m -match '^TRACE t=([0-9.]+)s phase=(\S+)') {
                       $pos = [double]$Matches[1]
                       $phase = $Matches[2]
                   }
               }
               $code -eq 0 -and $pos -ge 435.0 -and $pos -le 445.0 -and $phase -eq "Paused"
           } },
        # WIN-FP1-001: repeated seeking during the outage — the latest target wins.
        @{ Name = "fp1_seek_repeated"; Route = "https://youtu.be/aqz-KE-bpKQ?t=15s"
           Steps = "seek:20:440,seek:25:200,close:50"; Seconds = 50; SignedOut = $false; UseRelay = $true
           Pass = {
               param($lines, $code)
               $pos = [double]::NaN
               foreach ($m in @($lines | Where-Object { $_ -match '^TRACE t=([0-9.]+)s' } | Select-Object -Last 5)) {
                   if ($m -match '^TRACE t=([0-9.]+)s') { $pos = [double]$Matches[1] }
               }
               $code -eq 0 -and $pos -ge 195.0 -and $pos -le 235.0
           } }
    )
}

$failed = @()
foreach ($case in $cases) {
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $stagedExe
    $psi.WorkingDirectory = $runRoot
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $dataDirName = if ($case.DataDir) { $case.DataDir } else { "portable-" + $case.Name }
    $psi.EnvironmentVariables["YT_DATA_DIR"] = Join-Path $runRoot $dataDirName
    $psi.EnvironmentVariables["YT_ROUTE"] = $case.Route
    $psi.EnvironmentVariables["YT_BENCH"] = $case.Steps
    $psi.EnvironmentVariables["YT_TRACE"] = "1"
    $psi.EnvironmentVariables["TEMP"] = $runRoot
    $psi.EnvironmentVariables["TMP"] = $runRoot
    $psi.EnvironmentVariables.Remove("YT_SHOT")
    if ($case.SignedOut) { $psi.EnvironmentVariables["YT_SIGNED_OUT"] = "1" }
    else { $psi.EnvironmentVariables.Remove("YT_SIGNED_OUT") }
    if ($case.UseRelay) {
        $psi.EnvironmentVariables["HTTPS_PROXY"] = "http://${RelayHost}:${RelayPort}"
        $psi.EnvironmentVariables["HTTP_PROXY"] = "http://${RelayHost}:${RelayPort}"
    } elseif ($case.ProxyOverride) {
        $psi.EnvironmentVariables["HTTPS_PROXY"] = $case.ProxyOverride
        $psi.EnvironmentVariables["HTTP_PROXY"] = $case.ProxyOverride
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($psi)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        while (!$process.WaitForExit(350) -and $timer.Elapsed.TotalSeconds -lt ($case.Seconds + 15)) { }
        if (!$process.HasExited) {
            $process.CloseMainWindow() | Out-Null
            if (!$process.WaitForExit(3000)) { $process.Kill(); $process.WaitForExit() }
        }
        $lines = @($stdout.GetAwaiter().GetResult() -split '\r?\n')
        $lines += @($stderr.GetAwaiter().GetResult() -split '\r?\n')
        $ok = & $case.Pass $lines $process.ExitCode
        $status = if ($ok) { "PASS" } else { "FAIL" }
        if (-not $ok) { $failed += $case.Name }
        $evidence = @(
            "case=$($case.Name) status=$status exit=$($process.ExitCode) wall_ms=$($timer.ElapsedMilliseconds)",
            "steps=$($case.Steps)"
        )
        $evidence += @($lines | Where-Object { $_ -match '^(TRACE_DISCOVERY|TRACE_DISCOVERY_CACHE|TRACE_SEEK|TRACE_RECOVERY|BENCH_EXEC|BENCH_SETTLED|TRACE t=)' } | Select-Object -Last 40)
        $evidence += @($lines | Where-Object { $_ -match 'unrecognized continuation|\[yt-rs error\]' } | Select-Object -First 5)
        $evidence | Tee-Object -FilePath (Join-Path $runRoot "$($case.Name).log")
    } finally {
        if (!$process.HasExited) { $process.Kill() }
        $process.Dispose()
    }
}
"RESULTS=$runRoot"
if ($failed.Count -gt 0) {
    "FAILED=" + ($failed -join ',')
    exit 1
}
"ALL_PASS"
