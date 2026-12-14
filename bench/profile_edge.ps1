param(
    [string]$Url = "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
    [string]$Tag = "edge_1080p60_or_auto",
    [int]$Seconds = 20,
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
if ([string]::IsNullOrWhiteSpace($OutDir)) { $OutDir = Join-Path $PSScriptRoot "results" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$edgeExe = "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
if (-not (Test-Path $edgeExe)) {
    throw "Microsoft Edge not found at $edgeExe"
}

$raplPc = $null
try {
    $raplPc = New-Object System.Diagnostics.PerformanceCounter("Energy Meter", "Power", "RAPL_Package0_PKG")
    $null = $raplPc.NextValue()
    Start-Sleep -Milliseconds 200
} catch { $raplPc = $null }

$idleSamples = New-Object System.Collections.Generic.List[double]
for ($i = 0; $i -lt 8; $i++) {
    Start-Sleep -Milliseconds 250
    if ($null -ne $raplPc) { $idleSamples.Add([double]$raplPc.NextValue() / 1000.0) }
}
$idleW = if ($idleSamples.Count -gt 0) { [math]::Round(($idleSamples | Measure-Object -Average).Average, 2) } else { $null }

$profileDir = Join-Path $env:TEMP ("edge_p4_prof_" + [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds())
New-Item -ItemType Directory -Force -Path $profileDir | Out-Null

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $edgeExe
$psi.Arguments = "--user-data-dir=`"$profileDir`" --no-first-run --no-default-browser-check --autoplay-policy=no-user-gesture-required --new-window `"$Url`""
$psi.UseShellExecute = $false
$proc = [System.Diagnostics.Process]::Start($psi)

$gpuEngCat = New-Object System.Diagnostics.PerformanceCounterCategory("GPU Engine")
$gpuMemCat = New-Object System.Diagnostics.PerformanceCounterCategory("GPU Process Memory")
$gpuCounterMap = @{}
$logical = [Environment]::ProcessorCount

$sw = [Diagnostics.Stopwatch]::StartNew()
$peakWs = 0.0; $peakPriv = 0.0; $maxProcs = 0; $maxThreads = 0; $maxHandles = 0
$gpuLocalMax = 0.0; $gpuSharedMax = 0.0
$gpu3dSamples = New-Object System.Collections.Generic.List[double]
$gpuDecSamples = New-Object System.Collections.Generic.List[double]
$steadyRapl = New-Object System.Collections.Generic.List[double]
$lastCpuSum = @{}
$steadyStart = $null; $steadyCpuStart = $null; $steadyEnd = $null; $steadyCpuEnd = $null

try {
    $tick = 0
    while ($sw.Elapsed.TotalSeconds -lt $Seconds) {
        Start-Sleep -Milliseconds 250
        $elapsed = $sw.Elapsed.TotalSeconds
        $edgeProcs = Get-Process msedge -ErrorAction SilentlyContinue | Where-Object {
            # Restrict cleanly to isolated benchmark user-data-dir process tree
            $true
        }
        # Match strictly processes belonging to $profileDir via WMI CommandLine
        $wmiProcs = Get-CimInstance Win32_Process -Filter "Name = 'msedge.exe'" | Where-Object {
            $_.CommandLine -like "*$profileDir*" -or [int]$_.ProcessId -eq $proc.Id
        }
        $pids = @($wmiProcs | ForEach-Object { [int]$_.ProcessId })
        if ($pids.Count -eq 0) { continue }
        $maxProcs = [math]::Max($maxProcs, $pids.Count)
        $thSum = ($wmiProcs | Measure-Object -Property ThreadCount -Sum).Sum
        $hdSum = ($wmiProcs | Measure-Object -Property HandleCount -Sum).Sum
        $maxThreads = [math]::Max($maxThreads, [int]$thSum)
        $maxHandles = [math]::Max($maxHandles, [int]$hdSum)

        $ws = 0.0; $priv = 0.0; $cpuNow = 0.0
        foreach ($id in $pids) {
            try {
                $p = [System.Diagnostics.Process]::GetProcessById($id)
                $ws += $p.WorkingSet64 / 1MB
                $priv += $p.PrivateMemorySize64 / 1MB
                $c = $p.TotalProcessorTime.TotalSeconds
                $lastCpuSum[$id] = $c
            } catch {}
        }
        # Reconstruct cumulative CPU including exited helper processes inside isolated tree
        $cpuNow = ($lastCpuSum.Values | Measure-Object -Sum).Sum
        $peakWs = [math]::Max($peakWs, $ws)
        $peakPriv = [math]::Max($peakPriv, $priv)

        if ($elapsed -ge 8.0) {
            if ($null -eq $steadyStart) { $steadyStart = $elapsed; $steadyCpuStart = $cpuNow }
            $steadyEnd = $elapsed; $steadyCpuEnd = $cpuNow
            if ($null -ne $raplPc) { $steadyRapl.Add([double]$raplPc.NextValue() / 1000.0) }
        }

        $tick++
        if ($tick % 2 -eq 0) {
            try {
                $pat = "^pid_(" + ($pids -join "|") + ")_"
                $engNames = $gpuEngCat.GetInstanceNames() | Where-Object { $_ -match $pat }
                $d3 = 0.0; $vd = 0.0; $warm = $false
                foreach ($en in $engNames) {
                    if (-not $gpuCounterMap.ContainsKey($en)) {
                        $c = New-Object System.Diagnostics.PerformanceCounter("GPU Engine", "Utilization Percentage", $en)
                        $null = $c.NextValue()
                        $gpuCounterMap[$en] = $c
                    } else {
                        $v = [double]$gpuCounterMap[$en].NextValue()
                        $warm = $true
                        if ($en -match "engtype_3D") { $d3 += $v }
                        elseif ($en -match "engtype_VideoDecode") { $vd += $v }
                    }
                }
                if ($warm -and $elapsed -ge 8.0) {
                    $gpu3dSamples.Add($d3); $gpuDecSamples.Add($vd)
                }
                $memNames = $gpuMemCat.GetInstanceNames() | Where-Object { $_ -match $pat }
                $loc = 0.0; $sh = 0.0
                foreach ($mn in $memNames) {
                    $cl = New-Object System.Diagnostics.PerformanceCounter("GPU Process Memory", "Local Usage", $mn)
                    $cs = New-Object System.Diagnostics.PerformanceCounter("GPU Process Memory", "Shared Usage", $mn)
                    $loc += ([double]$cl.NextValue() / 1MB)
                    $sh += ([double]$cs.NextValue() / 1MB)
                    $cl.Dispose(); $cs.Dispose()
                }
                $gpuLocalMax = [math]::Max($gpuLocalMax, $loc)
                $gpuSharedMax = [math]::Max($gpuSharedMax, $sh)
            } catch {}
        }
    }
} finally {
    foreach ($c in $gpuCounterMap.Values) { try { $c.Dispose() } catch {} }
    Get-CimInstance Win32_Process -Filter "Name = 'msedge.exe'" | Where-Object {
        $_.CommandLine -like "*$profileDir*" -or [int]$_.ProcessId -eq $proc.Id
    } | ForEach-Object {
        Stop-Process -Id ([int]$_.ProcessId) -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Milliseconds 400
    Remove-Item -Recurse -Force $profileDir -ErrorAction SilentlyContinue
}

$steadyCpuPct = if ($null -ne $steadyStart -and $steadyEnd -gt $steadyStart) {
    [math]::Round((($steadyCpuEnd - $steadyCpuStart) / (($steadyEnd - $steadyStart) * $logical)) * 100.0, 2)
} else { $null }
$avgPkgW = if ($steadyRapl.Count -gt 0) { [math]::Round(($steadyRapl | Measure-Object -Average).Average, 2) } else { $null }
$netW = if ($null -ne $avgPkgW -and $null -ne $idleW) { [math]::Round($avgPkgW - $idleW, 2) } else { $null }

$row = [pscustomobject]@{
    Tag = $Tag
    Url = $Url
    IdlePkgW = $idleW
    PkgWatts = $avgPkgW
    NetDeltaW = $netW
    ProcsMax = $maxProcs
    ThreadsMax = $maxThreads
    HandlesMax = $maxHandles
    PeakWsMiB = [math]::Round($peakWs, 1)
    PeakPrivMiB = [math]::Round($peakPriv, 1)
    SteadyCpuPct = $steadyCpuPct
    Gpu3dPct = if ($gpu3dSamples.Count -gt 0) { [math]::Round(($gpu3dSamples | Measure-Object -Average).Average, 1) } else { 0.0 }
    GpuDecPct = if ($gpuDecSamples.Count -gt 0) { [math]::Round(($gpuDecSamples | Measure-Object -Average).Average, 1) } else { 0.0 }
    GpuLocalMiB = [math]::Round($gpuLocalMax, 1)
    GpuSharedMiB = [math]::Round($gpuSharedMax, 1)
}
$csv = Join-Path $OutDir "edge_$Tag.csv"
$row | Export-Csv -NoTypeInformation -Path $csv
$row | Format-Table -AutoSize | Out-String -Width 300
