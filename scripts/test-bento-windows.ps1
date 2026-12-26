param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [string]$Output = 'bento-snapshots'
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$outDir = [IO.Path]::GetFullPath($Output)
New-Item -ItemType Directory -Path $outDir -Force | Out-Null

Add-Type -AssemblyName System.Drawing
$cases = @(
    @{ Name = 'library-wide'; Width = 1440; Height = 900; Flags = @('--tab', 'library', '--sidebar', '--pane', 'queue') },
    @{ Name = 'library-compact'; Width = 800; Height = 600; Flags = @('--tab', 'library') },
    @{ Name = 'audio-lab'; Width = 1440; Height = 900; Flags = @('--tab', 'library', '--settings', '--settings-cat', 'audio') }
)
$os = Get-CimInstance Win32_OperatingSystem
Write-Host "OS: $($os.Caption), build $($os.BuildNumber), $($os.OSArchitecture)"
Write-Host "Process architecture: $([Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture)"
$previousData = $env:MOCHY_DATA_DIR
try {
    foreach ($case in $cases) {
        $png = Join-Path $outDir ($case.Name + '.png')
        $env:MOCHY_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) ("mochy-bento-" + [Guid]::NewGuid())
        $runArgs = @('--snapshot', $png, '--size', "$($case.Width)x$($case.Height)", '--scale', '1', '--backend', 'dx12', '--software', '--profile') + $case.Flags
        & $exe @runArgs
        if ($LASTEXITCODE -ne 0) { throw "Mochy snapshot failed: $($case.Name), exit $LASTEXITCODE" }
        if (-not (Test-Path -LiteralPath $png)) { throw "Missing snapshot: $png" }
        $bitmap = [Drawing.Bitmap]::new($png)
        try {
            if ($bitmap.Width -ne $case.Width -or $bitmap.Height -ne $case.Height) { throw "Unexpected screenshot size: $png" }
            $colors = [Collections.Generic.HashSet[int]]::new()
            for ($y = 0; $y -lt $bitmap.Height; $y += 8) {
                for ($x = 0; $x -lt $bitmap.Width; $x += 8) {
                    [void]$colors.Add($bitmap.GetPixel($x, $y).ToArgb())
                }
            }
            if ($colors.Count -lt 12) { throw "Blank or almost uniform frame: $png" }
            Write-Host "PASS $($case.Name): $($bitmap.Width)x$($bitmap.Height); $($colors.Count) sampled colors"
        } finally { $bitmap.Dispose() }
        Remove-Item -LiteralPath $env:MOCHY_DATA_DIR -Recurse -Force -ErrorAction SilentlyContinue
    }
} finally { $env:MOCHY_DATA_DIR = $previousData }
