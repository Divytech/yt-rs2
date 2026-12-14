param(
    [Parameter(Mandatory = $true)]
    [string]$ExePath,
    [ValidateSet("browse", "playlist", "playback")]
    [string]$Suite = "browse"
)

$ErrorActionPreference = "Stop"
$exe = (Resolve-Path -LiteralPath $ExePath).Path
$workspace = Split-Path -Parent $PSScriptRoot
$runRoot = Join-Path $workspace ("target\phase6-verify-" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
New-Item -Path $runRoot -ItemType Directory | Out-Null
$dll = Join-Path (Split-Path -Parent $exe) "libmpv-2.dll"
if (!(Test-Path -LiteralPath $dll)) { $dll = Join-Path $workspace "dist\libmpv-2.dll" }
$stagedExe = Join-Path $runRoot "yt-rs.exe"
Copy-Item -LiteralPath $exe -Destination $stagedExe
Copy-Item -LiteralPath $dll -Destination $runRoot
$cases = if ($Suite -ne "playback") {
    @(
        @{ Name = "home_cold"; Route = "home"; Steps = "close:8"; Seconds = 8 },
        @{ Name = "home_warm"; Route = "home"; Steps = "close:60"; Seconds = 60 },
        @{ Name = "search"; Route = "search:rust programming"; Steps = "suggest:2:rust,more:5,close:11"; Seconds = 11 },
        @{ Name = "filtered_search"; Route = "search:rust programming"; Steps = "filter:3:channels,close:9"; Seconds = 9 },
        @{ Name = "channel"; Route = "https://www.youtube.com/@YouTube"; Steps = "more:5,close:11"; Seconds = 11 },
        @{ Name = "playlist"; Route = "https://www.youtube.com/playlist?list=PLZHQObOWTQDPD3MizzM2xVFitgF8hE_ab"; Steps = "more:5,close:11"; Seconds = 11 },
        @{ Name = "long_playlist"; Route = "https://www.youtube.com/playlist?list=UUBR8-60-B28hp2BmDPdntcQ"; Steps = "more:5,more:8,close:12"; Seconds = 12 },
        @{ Name = "queue"; Route = "home"; Steps = "enqueue:2:aqz-KE-bpKQ,close:5"; Seconds = 5 }
    )
} else {
    @(
        @{ Name = "timestamp_watch"; Route = "https://youtu.be/aqz-KE-bpKQ?t=35s"; Steps = "close:30"; Seconds = 30 }
    )
}
if ($Suite -eq "playlist") { $cases = @($cases | Where-Object { $_.Name -eq "long_playlist" }) }

foreach ($case in $cases) {
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $stagedExe
    $psi.WorkingDirectory = $runRoot
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.EnvironmentVariables["YT_DATA_DIR"] = Join-Path $runRoot "portable"
    $psi.EnvironmentVariables["YT_ROUTE"] = $case.Route
    $psi.EnvironmentVariables["YT_BENCH"] = $case.Steps
    $psi.EnvironmentVariables["YT_TRACE"] = "1"
    $psi.EnvironmentVariables["TEMP"] = $runRoot
    $psi.EnvironmentVariables["TMP"] = $runRoot
    $psi.EnvironmentVariables.Remove("YT_SHOT")
    if ($Suite -ne "playback") { $psi.EnvironmentVariables["YT_SIGNED_OUT"] = "1" }
    else { $psi.EnvironmentVariables.Remove("YT_SIGNED_OUT") }
    $process = [Diagnostics.Process]::Start($psi)
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $samples = @()
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        while (!$process.WaitForExit(350) -and $timer.Elapsed.TotalSeconds -lt ($case.Seconds + 8)) {
            $process.Refresh()
            try {
                $samples += [pscustomobject]@{
                    Time = $timer.Elapsed.TotalSeconds
                    Cpu = $process.TotalProcessorTime.TotalSeconds
                    Ws = $process.WorkingSet64 / 1MB
                }
            } catch [InvalidOperationException] {}
        }
        if (!$process.HasExited) {
            $process.CloseMainWindow() | Out-Null
            if (!$process.WaitForExit(2000)) { $process.Kill(); $process.WaitForExit() }
        }
        $lines = $stdout.GetAwaiter().GetResult() -split '\r?\n'
        $errors = $stderr.GetAwaiter().GetResult()
        $trace = @($lines | Where-Object { $_ -match "^TRACE_(DISCOVERY|SUGGESTIONS|FIRST_UI|FIRST_FRAME|PERF_SUMMARY)" })
        $trace = @($trace | ForEach-Object { $_ -replace ' summary=.*$', '' })
        $trace += $lines | Where-Object { $_ -match "^TRACE t=[0-9.]+s phase=Playing " } | Select-Object -First 1
        $trace += $lines | Where-Object { $_ -match "^TRACE t=[0-9.]+s phase=Playing " } | Select-Object -Last 1
        $trace += $errors -split '\r?\n' | Where-Object { $_ -match '^\[yt-rs error\]' }
        $summary = @("case=$($case.Name) exit=$($process.ExitCode) wall_ms=$($timer.ElapsedMilliseconds)")
        if ($samples.Count -gt 1) {
            $steady = @($samples | Where-Object { $_.Time -ge 5 })
            $summary += "peak_ws_mib=$([math]::Round(($samples | Measure-Object Ws -Maximum).Maximum, 1))"
            if ($steady.Count -gt 1) {
                $cpu = 100 * ($steady[-1].Cpu - $steady[0].Cpu) / (($steady[-1].Time - $steady[0].Time) * [Environment]::ProcessorCount)
                $summary += "steady_cpu_pct=$([math]::Round($cpu, 2)) steady_ws_mib=$([math]::Round(($steady | Measure-Object Ws -Average).Average, 1))"
            }
        }
        $summary + $trace | Tee-Object -FilePath (Join-Path $runRoot "$($case.Name).log")
    } finally {
        if (!$process.HasExited) { $process.Kill() }
        $process.Dispose()
    }
}
"RESULTS=$runRoot"
