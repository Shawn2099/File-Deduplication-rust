# Common helpers for the Dedup / Czkawka validation experiments.
# Windows PowerShell 5.1 compatible.

$script:CzkawkaExe = 'C:\Dedup-Development\engine\czkawka_cli.exe'

function New-RandomFile {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][int64]$Size,
        [int]$Seed = 1
    )
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $rng = New-Object System.Random($Seed)
    $bufSize = [int][Math]::Min([int64]1048576, [Math]::Max([int64]1, $Size))
    $buf = New-Object byte[] $bufSize
    $fs = [IO.File]::Open($Path, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try {
        $remaining = $Size
        while ($remaining -gt 0) {
            $chunk = [int][Math]::Min($remaining, [int64]$buf.Length)
            if ($chunk -eq $buf.Length) {
                $rng.NextBytes($buf)
                $fs.Write($buf, 0, $chunk)
            } else {
                $tmp = New-Object byte[] $chunk
                $rng.NextBytes($tmp)
                $fs.Write($tmp, 0, $chunk)
            }
            $remaining -= $chunk
        }
    } finally {
        $fs.Dispose()
    }
}

function New-TextFile {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][AllowEmptyString()][string]$Content
    )
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $enc = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText($Path, $Content, $enc)
}

function Copy-TestFile {
    param(
        [Parameter(Mandatory)][string]$Source,
        [Parameter(Mandatory)][string]$Destination
    )
    $dir = Split-Path -Parent $Destination
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    Copy-Item -LiteralPath $Source -Destination $Destination -Force
}

function Get-CzkawkaGroups {
    param([Parameter(Mandatory)][string]$JsonPath)
    if (-not (Test-Path -LiteralPath $JsonPath)) { return @() }
    $raw = Get-Content -LiteralPath $JsonPath -Raw -Encoding UTF8
    if ([string]::IsNullOrWhiteSpace($raw)) { return @() }
    $obj = $raw | ConvertFrom-Json
    $groups = New-Object System.Collections.ArrayList
    foreach ($prop in $obj.PSObject.Properties) {
        $groupIndex = 0
        foreach ($g in @($prop.Value)) {
            $files = @()
            foreach ($f in @($g)) {
                $files += [pscustomobject]@{
                    path          = $f.path
                    size          = [int64]$f.size
                    hash          = $f.hash
                    modified_date = [int64]$f.modified_date
                }
            }
            [void]$groups.Add([pscustomobject]@{
                size_key    = [int64]$prop.Name
                group_index = $groupIndex
                file_count  = $files.Count
                files       = $files
            })
            $groupIndex++
        }
    }
    return @($groups)
}

function Get-ProcessIo {
    param([System.Diagnostics.Process]$Process)
    try {
        $io = New-Object DedupIo+IO_COUNTERS
        if ([DedupIo]::GetProcessIoCounters($Process.Handle, [ref]$io)) {
            return $io
        }
    } catch { }
    return $null
}

if (-not ('DedupIo' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DedupIo {
    [StructLayout(LayoutKind.Sequential)]
    public struct IO_COUNTERS {
        public ulong ReadOperationCount;
        public ulong WriteOperationCount;
        public ulong OtherOperationCount;
        public ulong ReadTransferCount;
        public ulong WriteTransferCount;
        public ulong OtherTransferCount;
    }
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool GetProcessIoCounters(IntPtr hProcess, out IO_COUNTERS lpIoCounters);
}
'@
}

function Convert-DurationToMs {
    param([double]$Value, [string]$Unit)
    switch ($Unit) {
        'ns' { return $Value / 1000000.0 }
        'us' { return $Value / 1000.0 }
        'µs' { return $Value / 1000.0 }
        'ms' { return $Value }
        's'  { return $Value * 1000.0 }
        default { return 0.0 }
    }
}

function Get-LogStageTimings {
    param([string[]]$Lines)
    $stages = @{}
    foreach ($line in $Lines) {
        $m = [regex]::Match($line, ' - (?<stage>[A-Za-z0-9_]+): Done in (?<val>[0-9.]+)\s*(?<unit>ns|us|µs|ms|s)')
        if ($m.Success) {
            $stages[$m.Groups['stage'].Value] = [Math]::Round((Convert-DurationToMs -Value ([double]$m.Groups['val'].Value) -Unit $m.Groups['unit'].Value), 3)
        }
    }
    return $stages
}

function Invoke-CzkawkaScan {
    param(
        [Parameter(Mandatory)][string[]]$Directories,
        [Parameter(Mandatory)][string]$OutJson,
        [Parameter(Mandatory)][string]$CacheDir,
        [string[]]$ExtraArgs = @(),
        [string]$Label = 'scan',
        [int]$SampleMs = 50,
        [switch]$KeepCache
    )
    $exe = $script:CzkawkaExe
    New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null
    $outDir = Split-Path -Parent $OutJson
    if ($outDir) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }

    $logFile = Join-Path $CacheDir 'czkawka_cli.log'
    $logLineStart = 0
    if (Test-Path -LiteralPath $logFile) { $logLineStart = @(Get-Content -LiteralPath $logFile -Encoding UTF8).Count }

    $allArgs = @('dup', '-d') + $Directories + $ExtraArgs + @('-p', $OutJson, '-N', '-W')
    $argString = (($allArgs | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' }) -join ' ')

    $stdoutPath = "$OutJson.stdout.txt"
    $stderrPath = "$OutJson.stderr.txt"
    $env:CZKAWKA_CACHE_PATH = $CacheDir
    $env:RUST_LOG = 'debug'

    Write-Host "[scan] starting: $Label"
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process -FilePath $exe -ArgumentList $argString -NoNewWindow -PassThru `
        -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    Write-Host "[scan] pid=$($p.Id)"
    $cpuStart = $null
    $ioStart = $null
    try { $cpuStart = $p.TotalProcessorTime } catch { }
    $ioStart = Get-ProcessIo -Process $p
    $peakWs = 0
    $lastCpu = $cpuStart
    $lastIo = $ioStart

    while (-not $p.HasExited) {
        try {
            $p.Refresh()
            if ($p.WorkingSet64 -gt $peakWs) { $peakWs = $p.WorkingSet64 }
            $lastCpu = $p.TotalProcessorTime
            $io = Get-ProcessIo -Process $p
            if ($null -ne $io) { $lastIo = $io }
        } catch { }
        Start-Sleep -Milliseconds $SampleMs
    }
    $sw.Stop()
    Write-Host "[scan] exited=$($p.HasExited) wall=$([Math]::Round($sw.Elapsed.TotalSeconds,3))s"
    try { $p.WaitForExit() } catch { }
    $cpuEnd = $lastCpu
    try { $cpuEnd = $p.TotalProcessorTime } catch { }
    $ioEnd = $lastIo
    $ioAfter = Get-ProcessIo -Process $p
    if ($null -ne $ioAfter) { $ioEnd = $ioAfter }
    Write-Host "[scan] io done"

    $stdout = if (Test-Path -LiteralPath $stdoutPath) { Get-Content -LiteralPath $stdoutPath -Raw -Encoding UTF8 } else { '' }
    $stderr = if (Test-Path -LiteralPath $stderrPath) { Get-Content -LiteralPath $stderrPath -Raw -Encoding UTF8 } else { '' }
    # Strip ANSI SGR sequences; PowerShell 5.1 ConvertTo-Json can hang on them.
    $ansi = "$([char]27)\[[0-9;?]*[A-Za-z]"
    if ($null -ne $stdout) { $stdout = $stdout -replace $ansi, '' }
    if ($null -ne $stderr) { $stderr = $stderr -replace $ansi, '' }

    $logLines = @()
    if (Test-Path -LiteralPath $logFile) {
        $allLines = @(Get-Content -LiteralPath $logFile -Encoding UTF8)
        if ($allLines.Count -gt $logLineStart) {
            $logLines = $allLines[$logLineStart..($allLines.Count - 1)]
        }
    }
    $stages = Get-LogStageTimings -Lines $logLines
    Write-Host "[scan] log lines=$($logLines.Count) stages=$($stages.Count)"

    $cpuSeconds = 0.0
    if ($null -ne $cpuStart -and $null -ne $cpuEnd) { $cpuSeconds = ($cpuEnd - $cpuStart).TotalSeconds }
    $readBytes = 0
    if ($null -ne $ioStart -and $null -ne $ioEnd) { $readBytes = [int64]$ioEnd.ReadTransferCount - [int64]$ioStart.ReadTransferCount }
    if ($readBytes -lt 0) { $readBytes = [int64]$ioEnd.ReadTransferCount }

    $elapsed = $sw.Elapsed.TotalSeconds
    $logicalCpus = [Environment]::ProcessorCount
    $cpuPercent = 0.0
    if ($elapsed -gt 0) { $cpuPercent = ($cpuSeconds / $elapsed / $logicalCpus) * 100.0 }
    $readMBps = 0.0
    if ($elapsed -gt 0) { $readMBps = ($readBytes / 1MB) / $elapsed }

    $cacheFiles = @()
    if (Test-Path -LiteralPath $CacheDir) {
        $cacheFiles = @(Get-ChildItem -LiteralPath $CacheDir -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -ne 'czkawka_cli.log' } |
            ForEach-Object { [pscustomobject]@{ name = $_.Name; bytes = [int64]$_.Length; last_write_utc = $_.LastWriteTimeUtc.ToString('o') } })
    }
    $cacheBytes = ($cacheFiles | Measure-Object -Property bytes -Sum).Sum
    if ($null -eq $cacheBytes) { $cacheBytes = 0 }
    Write-Host "[scan] cache files=$($cacheFiles.Count) bytes=$cacheBytes"
    Write-Host "[scan] exitcode=$($p.ExitCode)"

    $result = [pscustomobject]@{
        label              = $Label
        started_utc        = (Get-Date).ToUniversalTime().ToString('o')
        directories        = $Directories
        extra_args         = $ExtraArgs
        command_line       = "$exe $argString"
        exit_code          = $p.ExitCode
        wall_seconds       = [Math]::Round($elapsed, 3)
        cpu_seconds        = [Math]::Round($cpuSeconds, 3)
        cpu_percent_of_all = [Math]::Round($cpuPercent, 1)
        peak_working_set_mb = [Math]::Round($peakWs / 1MB, 1)
        process_read_mb    = [Math]::Round($readBytes / 1MB, 1)
        process_read_mbps  = [Math]::Round($readMBps, 1)
        stage_ms           = $stages
        cache_dir          = $CacheDir
        cache_files        = $cacheFiles
        cache_bytes        = [int64]$cacheBytes
        stdout             = $stdout
        stderr             = $stderr
        log_file           = $logFile
        log_line_count     = $logLines.Count
        json_path          = $OutJson
    }
    return $result
}

function Get-StageSeconds {
    param($StageMs, [string]$Name)
    if ($null -ne $StageMs -and $StageMs.ContainsKey($Name)) {
        return [Math]::Round([double]$StageMs[$Name] / 1000.0, 3)
    }
    return 0
}

function Save-ObjectJson {
    param(
        [Parameter(Mandatory)]$InputObject,
        [Parameter(Mandatory)][string]$Path,
        [int]$Depth = 12
    )
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $InputObject | ConvertTo-Json -Depth $Depth | Set-Content -LiteralPath $Path -Encoding UTF8
}

function Format-GroupsTable {
    param($Groups)
    $rows = @()
    foreach ($g in $Groups) {
        $rows += [pscustomobject]@{
            size_key    = $g.size_key
            group_index = $g.group_index
            files       = $g.file_count
            paths       = (($g.files | ForEach-Object { $_.path }) -join ' | ')
        }
    }
    return $rows
}
