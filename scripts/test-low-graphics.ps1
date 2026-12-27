param(
    [Parameter(Mandatory)][string]$Executable,
    [string]$Output = "graphics-benchmark",
    [ValidateRange(30, 2000)][int]$Frames = 120,
    [switch]$Software,
    [ValidateRange(0, 32)][int]$CpuThreads = 4,
    [ValidateRange(0, 8192)][int]$PrivateMemoryLimitMiB = 2048,
    [switch]$RequireWindows10,
    [switch]$Require30Fps,
    [switch]$Motion,
    [switch]$LightOnly
)
$ErrorActionPreference = "Stop"
$exe = (Resolve-Path $Executable).Path
$null = New-Item -ItemType Directory -Force $Output
$out = (Resolve-Path $Output).Path
$temp = Join-Path ([IO.Path]::GetTempPath()) ("mochy-perf-" + [guid]::NewGuid())
$oldData = $env:MOCHY_DATA_DIR
$oldProfile = $env:MOCHY_GRAPHICS_PROFILE
$results = @()
$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
Write-Host "OS: $($os.Caption) build $($os.BuildNumber); CPU: $($cpu.Name)"
if ($RequireWindows10 -and ($os.Caption -notmatch 'Windows 10' -or [int]$os.BuildNumber -ge 22000)) {
    throw "This is not a Windows 10 client system."
}
$affinity = [long]0
if ($CpuThreads -gt 0) {
    $available = (Get-Process -Id $PID).ProcessorAffinity.ToInt64()
    $count = 0
    for ($bit = 0; $bit -lt ([IntPtr]::Size * 8 - 1) -and $count -lt $CpuThreads; $bit++) {
        $one = [long]1 -shl $bit
        if ($available -band $one) { $affinity = $affinity -bor $one; $count++ }
    }
    if ($count -eq 0) { throw "No available processor affinity bits." }
    Write-Host "CPU constraint: $count logical processors (requested $CpuThreads)"
}
# Real process commit limit using a Windows Job Object, not a fake system-wide RAM limit.
if ($PrivateMemoryLimitMiB -gt 0 -and -not ('MochyBenchJob' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class MochyBenchJob {
    [StructLayout(LayoutKind.Sequential)]
    struct Basic {
        public long PerProcessUserTimeLimit, PerJobUserTimeLimit;
        public uint LimitFlags;
        public UIntPtr MinimumWorkingSetSize, MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass, SchedulingClass;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct IoCounters {
        public ulong ReadOperationCount, WriteOperationCount, OtherOperationCount;
        public ulong ReadTransferCount, WriteTransferCount, OtherTransferCount;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Extended {
        public Basic BasicLimitInformation;
        public IoCounters IoInfo;
        public UIntPtr ProcessMemoryLimit, JobMemoryLimit, PeakProcessMemoryUsed, PeakJobMemoryUsed;
    }
    [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
    static extern IntPtr CreateJobObject(IntPtr security, string name);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool SetInformationJobObject(IntPtr job, int infoClass, ref Extended info, uint size);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll", SetLastError=true)]
    public static extern bool CloseHandle(IntPtr handle);
    public static IntPtr Limit(IntPtr process, ulong bytes) {
        IntPtr job = CreateJobObject(IntPtr.Zero, null);
        if (job == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
        var info = new Extended();
        info.BasicLimitInformation.LimitFlags = 0x100 | 0x2000;
        info.ProcessMemoryLimit = new UIntPtr(bytes);
        if (!SetInformationJobObject(job, 9, ref info, (uint)Marshal.SizeOf(typeof(Extended))) ||
            !AssignProcessToJobObject(job, process)) {
            int error = Marshal.GetLastWin32Error();
            CloseHandle(job);
            throw new Win32Exception(error);
        }
        return job;
    }
}
'@
}
try {
    $modes = if ($LightOnly) { @("light") } else { @("full", "light") }
    foreach ($mode in $modes) {
        foreach ($scenario in @("library", "settings")) {
            # Never touch the real music library or configuration.
            $env:MOCHY_DATA_DIR = Join-Path $temp "$mode-$scenario"
            $env:MOCHY_GRAPHICS_PROFILE = $mode
            $fixture = Join-Path $env:MOCHY_DATA_DIR "Mochy"
            $null = New-Item -ItemType Directory -Force $fixture
            # Complete required settings fields and suppress onboarding; both modes receive identical data.
            $fixtureJson = @'
{"settings":{"playerBarStyle":"auto","highQualityAudio":true,"normalizeVolume":true,"hideExplicit":false,"lyricsBlur":true,"lyricsGlow":true,"animatedBackgrounds":true,"lyricsSize":1,"lyricsPosition":"left","lyricsOpen":false,"playerVolume":1,"profileName":"","recentSearches":[],"lyricsProviderOrder":[],"lyricsProvidersDisabled":[],"prefs":{"onboarding":{"completed":true}}}}
'@
            if ($Motion) {
                $store = $fixtureJson | ConvertFrom-Json -AsHashtable
                $store.songs = @{}
                foreach ($i in 1..100) {
                    $id = "fixture-$i"
                    $store.songs[$id] = @{id=$id;item=@{id=$id;title="Test track $i";artists=@(@{name="Test artist";id=$null});thumbnail="";duration=180};likedAt=1700000000000+$i;lastPlayedAt=$null;playCount=0}
                }
                $fixtureJson = $store | ConvertTo-Json -Depth 20 -Compress
            }
            [IO.File]::WriteAllText((Join-Path $fixture "Library.json"), $fixtureJson, [Text.UTF8Encoding]::new($false))
            $cli = @("--bench", "$Frames", "--profile", "--size", "1366x768", "--scale", "1", "--tab", "library")
            if ($scenario -eq "settings") { $cli += @("--settings", "--settings-cat", "appearance") }
            if ($Software) { $cli += "--software" }
            if ($Motion) { $cli += @("--bench-motion", "--filter", "2", "--bench-expected-liked", "100") }
            $stdout = Join-Path $out "$mode-$scenario.txt"
            $stderr = Join-Path $out "$mode-$scenario.stderr.txt"
            $proc = Start-Process -FilePath $exe -ArgumentList $cli -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
            $job = [IntPtr]::Zero
            $peakMiB = 0.0
            try {
                if ($affinity -ne 0) { $proc.ProcessorAffinity = [IntPtr]$affinity }
                if ($PrivateMemoryLimitMiB -gt 0) {
                    $job = [MochyBenchJob]::Limit($proc.Handle, ([uint64]$PrivateMemoryLimitMiB * 1MB))
                }
                $deadline = [DateTime]::UtcNow.AddMinutes(3)
                while (-not $proc.WaitForExit(200)) {
                    $proc.Refresh()
                    try { $peakMiB = [Math]::Max($peakMiB, $proc.PeakWorkingSet64 / 1MB) } catch { }
                    if ([DateTime]::UtcNow -gt $deadline) { throw "Benchmark timed out: $mode / $scenario" }
                }
                if ($proc.ExitCode -ne 0) { throw "Benchmark failed: $mode / $scenario (see $stderr)" }
            } finally {
                if (-not $proc.HasExited) { $proc.Kill(); $proc.WaitForExit() }
                if ($job -ne [IntPtr]::Zero) { [void][MochyBenchJob]::CloseHandle($job) }
                $proc.Dispose()
            }
            $log = Get-Content -Raw $stdout
            if ($log -notmatch "graphics profile: $mode") { throw "Wrong graphics profile: $mode" }
            $mean = [regex]::Match($log, 'frames at 1366x768: ([\d.]+) ms each')
            $stats = [regex]::Match($log, 'p50=([\d.]+)ms p95=([\d.]+)ms p99=([\d.]+)ms max=([\d.]+)ms; over 33.3ms=(\d+)/(\d+)')
            $passes = [regex]::Match($log, 'passes=(\d+)')
            $path = [regex]::Match($log, 'render path: ([a-z-]+)')
            if ($Software -and $mode -eq "light" -and $path.Groups[1].Value -ne "cpu-gdi") {
                throw "Expected native GDI presentation path: $scenario"
            }
            if (-not ($mean.Success -and $stats.Success -and $passes.Success)) { throw "Missing frame metrics: $mode / $scenario" }
            $parse = { param($v) [double]::Parse($v, [Globalization.CultureInfo]::InvariantCulture) }
            $results += [pscustomobject]@{
                Mode = $mode; Scenario = $scenario; MeanMs = (& $parse $mean.Groups[1].Value);
                P50Ms = (& $parse $stats.Groups[1].Value); P95Ms = (& $parse $stats.Groups[2].Value);
                P99Ms = (& $parse $stats.Groups[3].Value); MaxMs = (& $parse $stats.Groups[4].Value);
                SlowFrames = [int]$stats.Groups[5].Value; Frames = [int]$stats.Groups[6].Value;
                Passes = [int]$passes.Groups[1].Value; RenderPath = $path.Groups[1].Value; PeakWorkingSetMiB = [Math]::Round($peakMiB, 1)
            }
        }
    }
    $results | Format-Table -AutoSize
    $results | Export-Csv (Join-Path $out "results.csv") -NoTypeInformation
    [pscustomobject]@{ OS = $os.Caption; Build = $os.BuildNumber; CPU = $cpu.Name; TotalRAMMiB = [Math]::Round($os.TotalVisibleMemorySize / 1024); LogicalCpuLimit = $CpuThreads; PrivateMemoryLimitMiB = $PrivateMemoryLimitMiB; SoftwareGPU = [bool]$Software } | ConvertTo-Json | Set-Content (Join-Path $out "environment.json")
    $full = $results | Where-Object { $_.Mode -eq "full" -and $_.Scenario -eq "settings" }
    $light = $results | Where-Object { $_.Mode -eq "light" -and $_.Scenario -eq "settings" }
    if (-not $LightOnly -and $light.Passes -ge $full.Passes) { throw "Light profile did not reduce render passes in Settings." }
    if ($Require30Fps -and ($results | Where-Object { $_.Mode -eq "light" -and $_.P95Ms -gt 33.3 })) {
        throw "Light profile missed the 30 FPS p95 target."
    }
} finally {
    $env:MOCHY_DATA_DIR = $oldData
    $env:MOCHY_GRAPHICS_PROFILE = $oldProfile
    if (Test-Path $temp) { Remove-Item -LiteralPath $temp -Recurse -Force }
}
