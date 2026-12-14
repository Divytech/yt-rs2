param(
    [Parameter(Mandatory = $true)]
    [string]$ExePath,
    [Parameter(Mandatory = $true)]
    [string]$Tag,
    [ValidateSet("core", "playback", "startup", "long", "hwdec", "power", "storage")]
    [string]$Suite = "core",
    [string]$OutDir = "",
    [string]$DllPath = ""
)

$ErrorActionPreference = "Stop"
if ([string]::IsNullOrWhiteSpace($OutDir)) { $OutDir = Join-Path $PSScriptRoot "results" }
if ([string]::IsNullOrWhiteSpace($DllPath)) { $DllPath = Join-Path (Split-Path -Parent $PSScriptRoot) "dist\libmpv-2.dll" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win32Profile {
    [DllImport("user32.dll")]
    public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);
    [StructLayout(LayoutKind.Sequential)]
    public struct IoCounters {
        public ulong ReadOps, WriteOps, OtherOps, ReadBytes, WriteBytes, OtherBytes;
    }
    [DllImport("kernel32.dll")]
    public static extern bool GetProcessIoCounters(IntPtr process, out IoCounters counters);
}
"@

function Get-RaplSample([System.Diagnostics.PerformanceCounter]$pc) {
    if ($null -eq $pc) { return $null }
    try { return [double]$pc.NextValue() / 1000.0 } catch { return $null }
}

$raplPc = $null
try {
    $raplPc = New-Object System.Diagnostics.PerformanceCounter("Energy Meter", "Power", "RAPL_Package0_PKG")
    $null = $raplPc.NextValue()
    Start-Sleep -Milliseconds 150
} catch { $raplPc = $null }

function Measure-DesktopIdleWatts([int]$secs = 3) {
    if ($null -eq $raplPc) { return $null }
    $vals = New-Object System.Collections.Generic.List[double]
    $end = (Get-Date).AddSeconds($secs)
    while ((Get-Date) -lt $end) {
        Start-Sleep -Milliseconds 250
        $w = Get-RaplSample $raplPc
        if ($null -ne $w -and $w -gt 0.1 -and $w -lt 200.0) { $vals.Add($w) }
    }
    if ($vals.Count -eq 0) { return $null }
    return [math]::Round(($vals | Measure-Object -Average).Average, 2)
}

function Get-Percentile([double[]]$arr, [double]$pct) {
    if ($null -eq $arr -or $arr.Length -eq 0) { return $null }
    $sorted = $arr | Sort-Object
    $idx = [math]::Min($sorted.Length - 1, [int][math]::Floor(($pct / 100.0) * ($sorted.Length - 1)))
    return [math]::Round($sorted[$idx], 2)
}

function Get-TreeProcesses([int]$rootPid) {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, ThreadCount, HandleCount, ReadTransferCount, WriteTransferCount, PageFaults
    $byParent = @{}
    foreach ($p in $all) {
        $pp = [int]$p.ParentProcessId
        if (-not $byParent.ContainsKey($pp)) { $byParent[$pp] = New-Object System.Collections.Generic.List[object] }
        $byParent[$pp].Add($p)
    }
    $visited = New-Object System.Collections.Generic.HashSet[int]
    $q = New-Object System.Collections.Generic.Queue[int]
    $out = New-Object System.Collections.Generic.List[object]
    $byId = @{}
    foreach ($p in $all) { $byId[[int]$p.ProcessId] = $p }
    $q.Enqueue($rootPid)
    while ($q.Count -gt 0) {
        $cur = $q.Dequeue()
        if (-not $visited.Add($cur)) { continue }
        if ($byId.ContainsKey($cur)) { $out.Add($byId[$cur]) }
        if ($byParent.ContainsKey($cur)) {
            foreach ($ch in $byParent[$cur]) { $q.Enqueue([int]$ch.ProcessId) }
        }
    }
    return ,$out
}

function Invoke-ProfileCase {
    param(
        [string]$Name,
        [hashtable]$EnvVars,
        [string[]]$Args = @(),
        [int]$MaxWallSecs = 22,
        [int]$MinimizeAtSecs = 0,
        [int]$RestoreAtSecs = 0,
        [int]$SteadyStartSecs = 6,
        [string]$WorkDir
    )

    $runTag = "$Tag`_$Name"
    $stdoutLog = Join-Path $OutDir "$runTag.stdout.log"
    $stderrLog = Join-Path $OutDir "$runTag.stderr.log"
    Remove-Item $stdoutLog, $stderrLog -ErrorAction SilentlyContinue

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = (Join-Path $WorkDir "yt-rs.exe")
    $psi.Arguments = ($Args -join " ")
    $psi.WorkingDirectory = $WorkDir
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $false
    foreach ($k in $EnvVars.Keys) {
        $psi.EnvironmentVariables[$k] = [string]$EnvVars[$k]
    }

    $logical = [Environment]::ProcessorCount
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $proc = [System.Diagnostics.Process]::Start($psi)
    $outTask = $proc.StandardOutput.ReadToEndAsync()
    $errTask = $proc.StandardError.ReadToEndAsync()

    $hwndMs = $null
    $minimizedDone = $false
    $restoredDone = $false
    $savedHwnd = [IntPtr]::Zero
    $peakWs = 0.0
    $peakPriv = 0.0
    $endWs = 0.0
    $endPriv = 0.0
    $maxThreads = 0
    $maxHandles = 0
    $endThreads = 0
    $endHandles = 0
    $maxChildren = 0
    $ioReadKb = 0.0
    $ioWriteKb = 0.0
    $ioWriteOps = $null
    $pageFaults = 0

    $steadyStartTime = $null
    $steadyCpuStart = $null
    $steadyCpuEnd = $null
    $steadyEndTime = $null
    $steadyWsSamples = New-Object System.Collections.Generic.List[double]
    $steadyRaplSamples = New-Object System.Collections.Generic.List[double]
    $allRaplSamples = New-Object System.Collections.Generic.List[double]
    $gpu3dSamples = New-Object System.Collections.Generic.List[double]
    $gpuDecSamples = New-Object System.Collections.Generic.List[double]
    $gpuCopySamples = New-Object System.Collections.Generic.List[double]
    $gpuLocalMax = 0.0
    $gpuSharedMax = 0.0
    $threadCpuSnap = ""
    $seenTotalCpu = @{}
    $ctxSwSamples = New-Object System.Collections.Generic.List[double]

    $gpuEngCat = New-Object System.Diagnostics.PerformanceCounterCategory("GPU Engine")
    $gpuMemCat = New-Object System.Diagnostics.PerformanceCounterCategory("GPU Process Memory")
    $procCat = New-Object System.Diagnostics.PerformanceCounterCategory("Process")
    $gpuCounterMap = @{}
    $ctxSwName = $null
    $lastValidCpu = 0.0
    $lastEndWs = 0.0
    $lastEndPriv = 0.0
    $lastProcPriv = $null

    $gpuSampleTick = 0
    while (-not $proc.HasExited -and $sw.Elapsed.TotalSeconds -lt $MaxWallSecs) {
        Start-Sleep -Milliseconds 150
        $elapsed = $sw.Elapsed.TotalSeconds
        try {
            $proc.Refresh()
            if ($null -eq $hwndMs -and $proc.MainWindowHandle -ne [IntPtr]::Zero) {
                $hwndMs = [int]$sw.ElapsedMilliseconds
                $savedHwnd = $proc.MainWindowHandle
            }
            $endThreads = $proc.Threads.Count
            $endHandles = $proc.HandleCount
            $maxThreads = [math]::Max($maxThreads, $endThreads)
            $maxHandles = [math]::Max($maxHandles, $endHandles)
            $io = New-Object Win32Profile+IoCounters
            if ([Win32Profile]::GetProcessIoCounters($proc.Handle, [ref]$io)) {
                $ioReadKb = [math]::Round($io.ReadBytes / 1KB, 1)
                $ioWriteKb = [math]::Round($io.WriteBytes / 1KB, 1)
                $ioWriteOps = $io.WriteOps
            }
            if ($MinimizeAtSecs -gt 0 -and -not $minimizedDone -and $elapsed -ge $MinimizeAtSecs -and $savedHwnd -ne [IntPtr]::Zero) {
                $null = [Win32Profile]::ShowWindowAsync($savedHwnd, 6)
                $minimizedDone = $true
            }
            if ($RestoreAtSecs -gt 0 -and $minimizedDone -and -not $restoredDone -and $elapsed -ge $RestoreAtSecs -and $savedHwnd -ne [IntPtr]::Zero) {
                $null = [Win32Profile]::ShowWindowAsync($savedHwnd, 9)
                $restoredDone = $true
            }
        } catch {}

        $treePids = @($proc.Id)
        try {
            $tree = Get-TreeProcesses $proc.Id
            if ($tree.Count -gt 1) { $maxChildren = [math]::Max($maxChildren, $tree.Count - 1) }
            $treePids = @($tree | ForEach-Object { [int]$_.ProcessId })
            $thSum = ($tree | Measure-Object -Property ThreadCount -Sum).Sum
            $hdSum = ($tree | Measure-Object -Property HandleCount -Sum).Sum
            $rSum = ($tree | Measure-Object -Property ReadTransferCount -Sum).Sum
            $wSum = ($tree | Measure-Object -Property WriteTransferCount -Sum).Sum
            $pfSum = ($tree | Measure-Object -Property PageFaults -Sum).Sum
            $maxThreads = [math]::Max($maxThreads, [int]$thSum)
            $maxHandles = [math]::Max($maxHandles, [int]$hdSum)
            $endThreads = [int]$thSum
            $endHandles = [int]$hdSum
            $ioReadKb = [math]::Round($rSum / 1024.0, 1)
            $ioWriteKb = [math]::Round($wSum / 1024.0, 1)
            $pageFaults = [int64]$pfSum
        } catch {}

        $wsSum = 0.0
        $privSum = 0.0
        $cpuSum = 0.0
        foreach ($tpid in $treePids) {
            try {
                $tp = [System.Diagnostics.Process]::GetProcessById($tpid)
                $wsSum += $tp.WorkingSet64 / 1MB
                $privSum += $tp.PrivateMemorySize64 / 1MB
                $cpu = $tp.TotalProcessorTime.TotalSeconds
                $seenTotalCpu[$tpid] = $cpu
                $cpuSum += $cpu
            } catch {}
        }
        if ($wsSum -gt 0) {
            $peakWs = [math]::Max($peakWs, $wsSum)
            $peakPriv = [math]::Max($peakPriv, $privSum)
            $endWs = $wsSum
            $endPriv = $privSum
            $lastValidCpu = $cpuSum
        } else {
            $cpuSum = $lastValidCpu
        }

        $w = Get-RaplSample $raplPc
        if ($null -ne $w -and $w -gt 0.1 -and $w -lt 200.0) { $allRaplSamples.Add($w) }

        if ($elapsed -ge $SteadyStartSecs -and $cpuSum -gt 0) {
            if ($null -eq $steadyStartTime) {
                $steadyStartTime = $elapsed
                $steadyCpuStart = $cpuSum
            }
            $steadyEndTime = $elapsed
            $steadyCpuEnd = $cpuSum
            $steadyWsSamples.Add($wsSum)
            if ($null -ne $w -and $w -gt 0.1 -and $w -lt 200.0) { $steadyRaplSamples.Add($w) }
        }

        $gpuSampleTick++
        if ($gpuSampleTick % 4 -eq 0) {
            try {
                $pat = "^pid_(" + ($treePids -join "|") + ")_"
                $engNames = $gpuEngCat.GetInstanceNames() | Where-Object { $_ -match $pat }
                $d3 = 0.0; $vd = 0.0; $cp = 0.0
                $hasWarmSample = $false
                foreach ($en in $engNames) {
                    if (-not $gpuCounterMap.ContainsKey($en)) {
                        $c = New-Object System.Diagnostics.PerformanceCounter("GPU Engine", "Utilization Percentage", $en)
                        $null = $c.NextValue()
                        $gpuCounterMap[$en] = $c
                    } else {
                        $v = [double]$gpuCounterMap[$en].NextValue()
                        $hasWarmSample = $true
                        if ($en -match "engtype_3D") { $d3 += $v }
                        elseif ($en -match "engtype_VideoDecode") { $vd += $v }
                        elseif ($en -match "engtype_Copy") { $cp += $v }
                    }
                }
                if ($hasWarmSample) {
                    $gpu3dSamples.Add($d3)
                    $gpuDecSamples.Add($vd)
                    $gpuCopySamples.Add($cp)
                }
                $memNames = $gpuMemCat.GetInstanceNames() | Where-Object { $_ -match $pat }
                $locSum = 0.0; $shSum = 0.0
                foreach ($mn in $memNames) {
                    $cl = New-Object System.Diagnostics.PerformanceCounter("GPU Process Memory", "Local Usage", $mn)
                    $cs = New-Object System.Diagnostics.PerformanceCounter("GPU Process Memory", "Shared Usage", $mn)
                    $locSum += ([double]$cl.NextValue() / 1MB)
                    $shSum += ([double]$cs.NextValue() / 1MB)
                    $cl.Dispose(); $cs.Dispose()
                }
                $gpuLocalMax = [math]::Max($gpuLocalMax, $locSum)
                $gpuSharedMax = [math]::Max($gpuSharedMax, $shSum)

                # Per-thread CPU snapshot near end of steady phase
                $proc.Refresh()
                $topTh = $proc.Threads | Sort-Object TotalProcessorTime -Descending | Select-Object -First 4 | ForEach-Object {
                    "$($_.Id):$([int]$_.TotalProcessorTime.TotalMilliseconds)ms"
                }
                if ($topTh) { $threadCpuSnap = ($topTh -join ",") }
            } catch {}
        }

        # Check PDH context switches for this process instance name when available
        if ($gpuSampleTick -eq 3) {
            try {
                $insts = $procCat.GetInstanceNames() | Where-Object { $_ -like "yt-rs*" }
                foreach ($inst in $insts) {
                    $idPc = New-Object System.Diagnostics.PerformanceCounter("Process", "ID Process", $inst)
                    if ([int]$idPc.NextValue() -eq $proc.Id) {
                        $ctxSwName = $inst
                        $idPc.Dispose()
                        break
                    }
                    $idPc.Dispose()
                }
            } catch {}
        }
        if ($null -ne $ctxSwName -and ($gpuSampleTick % 4 -eq 0)) {
            try {
                if ($null -eq $lastProcPriv) {
                    $lastProcPriv = New-Object System.Diagnostics.PerformanceCounter("Thread", "Context Switches/sec", "$ctxSwName/_Total")
                    $null = $lastProcPriv.NextValue()
                } else {
                    $ctxSwSamples.Add([double]$lastProcPriv.NextValue())
                }
            } catch {}
        }
    }
    foreach ($c in $gpuCounterMap.Values) { try { $c.Dispose() } catch {} }
    if ($null -ne $lastProcPriv) { try { $lastProcPriv.Dispose() } catch {} }

    if (-not $proc.HasExited) {
        try { $proc.CloseMainWindow() | Out-Null } catch {}
        if (-not $proc.WaitForExit(2000)) {
            try { $proc.Kill() } catch {}
        }
    }
    $proc.WaitForExit()
    $wallMs = [int]$sw.ElapsedMilliseconds
    $totalCpuSecs = ($seenTotalCpu.Values | Measure-Object -Sum).Sum
    $stdout = $outTask.GetAwaiter().GetResult()
    $stderr = $errTask.GetAwaiter().GetResult()
    [System.IO.File]::WriteAllText($stdoutLog, $stdout)
    [System.IO.File]::WriteAllText($stderrLog, $stderr)

    $steadyCpuPct = $null
    if ($null -ne $steadyStartTime -and $steadyEndTime -gt $steadyStartTime) {
        $dt = $steadyEndTime - $steadyStartTime
        $dc = [math]::Max(0.0, $steadyCpuEnd - $steadyCpuStart)
        $steadyCpuPct = [math]::Round(($dc / ($dt * $logical)) * 100.0, 2)
    }
    $steadyWsAvg = if ($steadyWsSamples.Count -gt 0) { [math]::Round(($steadyWsSamples | Measure-Object -Average).Average, 1) } else { [math]::Round($endWs, 1) }

    $firstUiMs = $null
    $firstFrameMs = $null
    $cpuGlList = New-Object System.Collections.Generic.List[double]
    $gpuGlList = New-Object System.Collections.Generic.List[double]
    $uiFpsList = New-Object System.Collections.Generic.List[double]
    $renFpsList = New-Object System.Collections.Generic.List[double]
    $vfFpsList = New-Object System.Collections.Generic.List[double]
    $lastDrops = "-"
    $lastPhase = "-"
    $lastSize = "-"
    $dlMb = "-"; $consMb = "-"; $discMb = "-"

    foreach ($line in ($stdout -split "`r?`n")) {
        if ($line -match 'TRACE_FIRST_UI elapsed_ms=(\d+)') { $firstUiMs = [int]$Matches[1] }
        if ($line -match 'TRACE_FIRST_FRAME elapsed_ms=(\d+)') { $firstFrameMs = [int]$Matches[1] }
        if ($line -match 'TRACE t=([0-9.]+)s phase=(\S+) render_fps=([0-9.]+) ui_fps=([0-9.]+) vf_fps=([0-9.]+) cpu_gl_ms=([0-9.]+) gpu_gl_ms=(\S+)') {
            $tVal = [double]$Matches[1]
            $lastPhase = $Matches[2]
            $rf = [double]$Matches[3]; $uf = [double]$Matches[4]; $vf = [double]$Matches[5]; $cg = [double]$Matches[6]; $gg = $Matches[7]
            if ($tVal -ge ($SteadyStartSecs - 2)) {
                $renFpsList.Add($rf); $uiFpsList.Add($uf); $vfFpsList.Add($vf); $cpuGlList.Add($cg)
                if ($gg -ne "-") { $gpuGlList.Add([double]$gg) }
            }
        }
        if ($line -match 'drops=(\S+)') { $lastDrops = $Matches[1] }
        if ($line -match 'size=(\d+x\d+)') { $lastSize = $Matches[1] }
        if ($line -match 'dl_mb=([0-9.]+) cons_mb=([0-9.]+) disc_mb=([0-9.]+)') {
            $dlMb = $Matches[1]; $consMb = $Matches[2]; $discMb = $Matches[3]
        }
    }

    $avgPkgW = if ($steadyRaplSamples.Count -gt 0) {
        [math]::Round(($steadyRaplSamples | Measure-Object -Average).Average, 2)
    } elseif ($allRaplSamples.Count -gt 0) {
        [math]::Round(($allRaplSamples | Measure-Object -Average).Average, 2)
    } else { $null }

    $avgGpu3d = if ($gpu3dSamples.Count -gt 0) { [math]::Round(($gpu3dSamples | Measure-Object -Average).Average, 1) } else { 0.0 }
    $avgGpuDec = if ($gpuDecSamples.Count -gt 0) { [math]::Round(($gpuDecSamples | Measure-Object -Average).Average, 1) } else { 0.0 }

    return [pscustomobject]@{
        Tag            = $Tag
        Case           = $Name
        ExitCode       = $proc.ExitCode
        WallMs         = $wallMs
        HwndMs         = $hwndMs
        FirstUiMs      = $firstUiMs
        FirstFrameMs   = $firstFrameMs
        TotalCpuSecs   = [math]::Round($totalCpuSecs, 3)
        SteadyCpuPct   = $steadyCpuPct
        PeakWsMiB      = [math]::Round($peakWs, 1)
        SteadyWsMiB    = $steadyWsAvg
        PeakPrivMiB    = [math]::Round($peakPriv, 1)
        EndWsMiB       = [math]::Round($endWs, 1)
        EndPrivMiB     = [math]::Round($endPriv, 1)
        Gpu3dPct       = $avgGpu3d
        GpuDecPct      = $avgGpuDec
        GpuLocalMiB    = [math]::Round($gpuLocalMax, 1)
        GpuSharedMiB   = [math]::Round($gpuSharedMax, 1)
        ThreadsMax     = $maxThreads
        ThreadsEnd     = $endThreads
        HandlesMax     = $maxHandles
        CtxSwPerSec    = if ($ctxSwSamples.Count -gt 0) { [math]::Round(($ctxSwSamples | Measure-Object -Average).Average, 0) } else { $null }
        ChildrenMax    = $maxChildren
        IoReadKiB      = $ioReadKb
        IoWriteKiB     = $ioWriteKb
        RootWriteOps   = $ioWriteOps
        PageFaults     = $pageFaults
        PkgWatts       = $avgPkgW
        UiFpsAvg       = if ($uiFpsList.Count -gt 0) { [math]::Round(($uiFpsList | Measure-Object -Average).Average, 1) } else { $null }
        RenFpsAvg      = if ($renFpsList.Count -gt 0) { [math]::Round(($renFpsList | Measure-Object -Average).Average, 1) } else { $null }
        CpuGlMedMs     = Get-Percentile $cpuGlList.ToArray() 50
        CpuGlP95Ms     = Get-Percentile $cpuGlList.ToArray() 95
        CpuGlP99Ms     = Get-Percentile $cpuGlList.ToArray() 99
        GpuGlMedMs     = Get-Percentile $gpuGlList.ToArray() 50
        GpuGlP95Ms     = Get-Percentile $gpuGlList.ToArray() 95
        Drops          = $lastDrops
        VideoSize      = $lastSize
        DlConsDiscMiB  = "$dlMb/$consMb/$discMb"
        TopThreads     = $threadCpuSnap
    }
}

$stageDir = Join-Path $env:TEMP ("yt_p4_stage_" + $Tag + "_" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
try {
    Copy-Item -Force $ExePath (Join-Path $stageDir "yt-rs.exe")
    Copy-Item -Force $DllPath (Join-Path $stageDir "libmpv-2.dll")

    $idleW = Measure-DesktopIdleWatts 3
    Write-Host "DESKTOP_IDLE_PKG_W=$idleW"

    $results = New-Object System.Collections.Generic.List[object]

    if ($Suite -in @("core", "startup")) {
        # Cold-binary-copy startup check (window creation & first interactive frame)
        $results.Add((Invoke-ProfileCase -Name "idle_home" -WorkDir $stageDir -MaxWallSecs 16 -SteadyStartSecs 5 -EnvVars @{
            YT_ROUTE = "home"; YT_TRACE = "1"; YT_BENCH = "close:14"
        }))
        $results.Add((Invoke-ProfileCase -Name "idle_search_warm" -WorkDir $stageDir -MaxWallSecs 16 -SteadyStartSecs 5 -EnvVars @{
            YT_ROUTE = "search:rust programming"; YT_TRACE = "1"; YT_BENCH = "close:14"
        }))
        $results.Add((Invoke-ProfileCase -Name "home_minimized" -WorkDir $stageDir -MaxWallSecs 19 -MinimizeAtSecs 5 -RestoreAtSecs 14 -SteadyStartSecs 7 -EnvVars @{
            YT_ROUTE = "home"; YT_TRACE = "1"; YT_BENCH = "close:15"
        }))
    }

    if ($Suite -in @("core", "playback")) {
        if ($Suite -eq "playback") { Start-Sleep -Seconds 3 }
        $results.Add((Invoke-ProfileCase -Name "play_1080p60" -WorkDir $stageDir -MaxWallSecs 22 -SteadyStartSecs 6 -EnvVars @{
            YT_ROUTE = "watch:aqz-KE-bpKQ"; YT_QUALITY = "1080p60"; YT_TRACE = "1"; YT_BENCH = "close:18"
        }))
        if ($Suite -eq "playback") { Start-Sleep -Seconds 3 }
        $results.Add((Invoke-ProfileCase -Name "play_2160p60hdr" -WorkDir $stageDir -MaxWallSecs 24 -SteadyStartSecs 6 -EnvVars @{
            YT_ROUTE = "watch:LXb3EKWsInQ"; YT_QUALITY = "2160p60"; YT_TRACE = "1"; YT_BENCH = "close:18"
        }))
    }
    if ($Suite -eq "core") {
        $results.Add((Invoke-ProfileCase -Name "paused_1080p60" -WorkDir $stageDir -MaxWallSecs 20 -SteadyStartSecs 7 -EnvVars @{
            YT_ROUTE = "watch:aqz-KE-bpKQ"; YT_QUALITY = "1080p60"; YT_TRACE = "1"; YT_BENCH = "pause:5,close:16"
        }))
        $results.Add((Invoke-ProfileCase -Name "minimized_1080p60" -WorkDir $stageDir -MaxWallSecs 21 -MinimizeAtSecs 6 -RestoreAtSecs 15 -SteadyStartSecs 8 -EnvVars @{
            YT_ROUTE = "watch:aqz-KE-bpKQ"; YT_QUALITY = "1080p60"; YT_TRACE = "1"; YT_BENCH = "close:17"
        }))
        $results.Add((Invoke-ProfileCase -Name "hidden_1080p60" -WorkDir $stageDir -MaxWallSecs 20 -SteadyStartSecs 8 -EnvVars @{
            YT_ROUTE = "watch:aqz-KE-bpKQ"; YT_QUALITY = "1080p60"; YT_TRACE = "1"; YT_BENCH = "tab:6:home,close:16"
        }))
        $results.Add((Invoke-ProfileCase -Name "switch_lifecycle" -WorkDir $stageDir -MaxWallSecs 28 -SteadyStartSecs 5 -EnvVars @{
            YT_ROUTE = "watch:5C_HPTJg5ek"; YT_QUALITY = "720p"; YT_TRACE = "1";
            YT_BENCH = "openvid:5:aqz-KE-bpKQ,switch:9:360p,fullscreen:13,fullscreen:16,seek:18:60,close:23"
        }))
    }

    if ($Suite -eq "hwdec") {
        foreach ($mode in @("auto-safe", "dxva2-copy", "d3d11va", "no")) {
            $results.Add((Invoke-ProfileCase -Name ("hw_" + $mode) -WorkDir $stageDir -MaxWallSecs 22 -SteadyStartSecs 6 -EnvVars @{
                YT_ROUTE = "watch:5C_HPTJg5ek"; YT_QUALITY = "2160p30"; YT_HWDEC = $mode; YT_TRACE = "1"; YT_BENCH = "close:18"
            }))
        }
    }

    if ($Suite -eq "power") {
        foreach ($pm in @("balanced", "battery", "max")) {
            $results.Add((Invoke-ProfileCase -Name ("pwr_" + $pm) -WorkDir $stageDir -MaxWallSecs 22 -SteadyStartSecs 6 -EnvVars @{
                YT_ROUTE = "watch:aqz-KE-bpKQ"; YT_POWER = $pm; YT_TRACE = "1"; YT_BENCH = "close:18"
            }))
        }
    }

    if ($Suite -eq "long") {
        $results.Add((Invoke-ProfileCase -Name "long_idle_home_60s" -WorkDir $stageDir -MaxWallSecs 65 -SteadyStartSecs 8 -EnvVars @{
            YT_ROUTE = "home"; YT_TRACE = "1"; YT_BENCH = "close:60"
        }))
        $results.Add((Invoke-ProfileCase -Name "long_1080p60_60s" -WorkDir $stageDir -MaxWallSecs 66 -SteadyStartSecs 8 -EnvVars @{
            YT_ROUTE = "watch:aqz-KE-bpKQ"; YT_QUALITY = "1080p60"; YT_TRACE = "1"; YT_BENCH = "close:60"
        }))
        $results.Add((Invoke-ProfileCase -Name "long_4k60_60s" -WorkDir $stageDir -MaxWallSecs 66 -SteadyStartSecs 8 -EnvVars @{
            YT_ROUTE = "watch:LXb3EKWsInQ"; YT_QUALITY = "2160p60"; YT_TRACE = "1"; YT_BENCH = "close:60"
        }))
    }

    if ($Suite -eq "storage") {
        foreach ($case in @(
            @{ Name = "cold_home"; Route = "home"; Seconds = 14 },
            @{ Name = "warm_home_60s"; Route = "home"; Seconds = 60 },
            @{ Name = "local_history"; Route = "library:history"; Seconds = 10 },
            @{ Name = "local_playlists"; Route = "library:playlists"; Seconds = 10 },
            @{ Name = "local_storage"; Route = "library:storage"; Seconds = 10 },
            @{ Name = "playback_1080p60"; Route = "watch:aqz-KE-bpKQ"; Seconds = 25 }
        )) {
            $results.Add((Invoke-ProfileCase -Name $case.Name -WorkDir $stageDir -MaxWallSecs ($case.Seconds + 7) -SteadyStartSecs 8 -EnvVars @{
                YT_ROUTE = $case.Route; YT_TRACE = "1"; YT_BENCH = "close:$($case.Seconds)"
                YT_QUALITY = "1080p60"; YT_DATA_DIR = (Join-Path $stageDir "storage")
            }))
        }
    }

    foreach ($r in $results) {
        $netW = if ($null -ne $r.PkgWatts -and $null -ne $idleW) { [math]::Round($r.PkgWatts - $idleW, 2) } else { $null }
        Add-Member -InputObject $r -NotePropertyName "IdlePkgW" -NotePropertyValue $idleW -Force
        Add-Member -InputObject $r -NotePropertyName "NetDeltaW" -NotePropertyValue $netW -Force
    }

    $csvPath = Join-Path $OutDir "$Tag`_$Suite.csv"
    $results | Export-Csv -NoTypeInformation -Path $csvPath
    $results | Format-Table Case, WallMs, HwndMs, FirstUiMs, FirstFrameMs, SteadyCpuPct, PeakWsMiB, PeakPrivMiB, Gpu3dPct, GpuDecPct, GpuLocalMiB, GpuSharedMiB, ThreadsMax, HandlesMax, CtxSwPerSec, IoReadKiB, PkgWatts, NetDeltaW, UiFpsAvg, CpuGlMedMs, CpuGlP99Ms, GpuGlMedMs, Drops -AutoSize | Out-String -Width 400
    Write-Host "CSV_SAVED=$csvPath"
} finally {
    $stagePath = [IO.Path]::GetFullPath($stageDir)
    $tempPrefix = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\') + '\'
    if ($stagePath.StartsWith($tempPrefix, [StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $stagePath -Recurse -Force -ErrorAction SilentlyContinue
    }
}
