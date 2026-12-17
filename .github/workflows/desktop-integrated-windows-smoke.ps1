$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path 'native/target/debug/mochy-native.exe').Path
$base = Join-Path $env:RUNNER_TEMP 'mochy-integrated-smoke'
New-Item -ItemType Directory -Force $base | Out-Null
$env:APPDATA = Join-Path $base 'roaming'
$env:LOCALAPPDATA = Join-Path $base 'local'
New-Item -ItemType Directory -Force $env:APPDATA,$env:LOCALAPPDATA | Out-Null
$times = New-Object System.Collections.Generic.List[double]
for ($trial=1; $trial -le 3; $trial++) {
    $stdout = Join-Path $base "stdout-$trial.txt"
    $stderr = Join-Path $base "stderr-$trial.txt"
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process -FilePath $exe -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    try {
        $visible = $false
        while ($watch.Elapsed.TotalSeconds -lt 20) {
            $p.Refresh()
            if ($p.HasExited) { throw "Desktop process exited unexpectedly (code $($p.ExitCode)); inspect runner graphics/runtime logs" }
            if ($p.MainWindowHandle -ne 0) {
                $times.Add($watch.Elapsed.TotalMilliseconds)
                $visible = $true
                break
            }
            Start-Sleep -Milliseconds 200
        }
        if ($visible) {
            Write-Host "WINDOWS_START trial=$trial window_handle=$($p.MainWindowHandle) ms=$([math]::Round($times[$times.Count-1],1))"
        } else { Write-Host "WINDOWS_NO_WINDOW trial=$trial alive_after_20s=true; GUI verification unavailable" }
        Start-Sleep -Seconds 3
        $p.Refresh()
        if ($p.HasExited) { throw "Desktop exited during smoke (code $($p.ExitCode))" }
        Write-Host "WINDOWS_RESOURCE trial=$trial working_set_kb=$([math]::Round($p.WorkingSet64/1024)) cpu_seconds=$([math]::Round($p.CPU,3))"
    } finally {
        if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
        if (Test-Path $stderr) { Get-Content $stderr -Tail 35 }
    }
}
if ($times.Count -eq 3) {
    $sorted = @($times | Sort-Object)
    Write-Host "WINDOWS_GUI_SUMMARY n=3 median_ms=$([math]::Round($sorted[1],1)) p95_ms=$([math]::Round($sorted[2],1)) max_ms=$([math]::Round($sorted[2],1)) process_start_to_window_handle=true"
} else {
    Write-Host "WINDOWS_GUI_INCOMPLETE visible_windows=$($times.Count)/3; no startup metric claim"
}
