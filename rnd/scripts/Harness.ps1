# Harness.ps1 - measurement + artifact helpers for the Czkawka engine validation.
# Windows PowerShell 5.1 compatible. Dot-source from each experiment runner.

$script:Root      = 'C:\Dedup-Development'
$script:CzkawkaExe = Join-Path $script:Root 'engine\czkawka_cli.exe'
$script:ExpRoot   = Join-Path $script:Root 'experiments'

if (-not ('DedupIo2' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DedupIo2 {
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

function Get-IoCounters {
    param([System.Diagnostics.Process]$Process)
    try {
        $io = New-Object DedupIo2+IO_COUNTERS
        if ([DedupIo2]::GetProcessIoCounters($Process.Handle, [ref]$io)) { return $io }
    } catch { }
    return $null
}

function New-RandomFile {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][int64]$Size, [int]$Seed = 1)
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $rng = New-Object System.Random($Seed)
    $bufSize = [int][Math]::Min([int64]4194304, [Math]::Max([int64]1, $Size))
    $buf = New-Object byte[] $bufSize
    $fs = [IO.File]::Open($Path, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try {
        $remaining = $Size
        while ($remaining -gt 0) {
            $chunk = [int][Math]::Min($remaining, [int64]$buf.Length)
            if ($chunk -eq $buf.Length) { $rng.NextBytes($buf); $fs.Write($buf, 0, $chunk) }
            else { $tmp = New-Object byte[] $chunk; $rng.NextBytes($tmp); $fs.Write($tmp, 0, $chunk) }
            $remaining -= $chunk
        }
    } finally { $fs.Dispose() }
}

function New-TextFile {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][AllowEmptyString()][string]$Content)
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    [IO.File]::WriteAllText($Path, $Content, (New-Object System.Text.UTF8Encoding($false)))
}

function Reset-Dir {
    param([Parameter(Mandatory)][string]$Path)
    if (Test-Path -LiteralPath $Path) {
        cmd /c "rd /s /q `"$Path`"" 2>&1 | Out-Null
        if (Test-Path -LiteralPath $Path) { Remove-Item -LiteralPath $Path -Recurse -Force -ErrorAction SilentlyContinue }
    }
    New-Item -ItemType Directory -Force -Path $Path | Out-Null
}

function Get-TreeStats {
    param([Parameter(Mandatory)][string]$Path)
    $files = @(Get-ChildItem -LiteralPath $Path -Recurse -Force -File -ErrorAction SilentlyContinue)
    $sum = ($files | Measure-Object -Property Length -Sum).Sum
    if ($null -eq $sum) { $sum = 0 }
    [pscustomobject]@{ files = $files.Count; bytes = [int64]$sum; mb = [Math]::Round($sum/1MB,2) }
}

function Get-CacheSnapshot {
    param([Parameter(Mandatory)][string]$CacheDir)
    if (-not (Test-Path -LiteralPath $CacheDir)) { return @() }
    @(Get-ChildItem -LiteralPath $CacheDir -File -Force -ErrorAction SilentlyContinue |
        Select-Object Name, Length, LastWriteTimeUtc | Sort-Object Name)
}

# Core scan invoker. Returns a rich measurement object; never throws on non-zero exit.
function Invoke-Czkawka {
    param(
        [string]$Subcommand = 'dup',
        [Parameter(Mandatory)][string[]]$Directories,
        [string[]]$ExtraArgs = @(),
        [string]$OutJson,
        [string]$OutText,
        [string]$CacheDir,
        [string]$Label = 'scan',
        [int]$SampleMs = 50,
        [string]$LogLevel = 'warn',
        [int]$TimeoutSec = 0,
        [string]$WorkingDir
    )
    $exe = $script:CzkawkaExe
    if ($CacheDir) { New-Item -ItemType Directory -Force -Path $CacheDir | Out-Null }

    $args = @($Subcommand)
    foreach ($dd in $Directories) { $args += @('-d', $dd) }
    if ($OutText) { $args += @('-f', $OutText) }
    if ($OutJson) { $args += @('-p', $OutJson) }
    if ($CacheDir -and -not (($ExtraArgs -contains '-W') -or ($ExtraArgs -contains '--ignore-error-code-on-found'))) { $args += @('-W') }
    $args += $ExtraArgs

    $argString = (($args | ForEach-Object { if ($_ -match '\s') { '"' + $_ + '"' } else { $_ } }) -join ' ')

    $cacheBefore = if ($CacheDir) { Get-CacheSnapshot -CacheDir $CacheDir } else { @() }

    $stdoutFile = Join-Path $env:TEMP ("czk_$([guid]::NewGuid().ToString('N')).out")
    $stderrFile = Join-Path $env:TEMP ("czk_$([guid]::NewGuid().ToString('N')).err")

    if ($CacheDir) { $env:CZKAWKA_CACHE_PATH = $CacheDir } else { Remove-Item Env:\CZKAWKA_CACHE_PATH -ErrorAction SilentlyContinue }
    if ($LogLevel) { $env:RUST_LOG = $LogLevel } else { Remove-Item Env:\RUST_LOG -ErrorAction SilentlyContinue }

    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $sp = @{
        FilePath = $exe; ArgumentList = $argString; NoNewWindow = $true; PassThru = $true
        RedirectStandardOutput = $stdoutFile; RedirectStandardError = $stderrFile
    }
    if ($WorkingDir) { $sp.WorkingDirectory = $WorkingDir }
    $p = Start-Process @sp

    $peakWs = 0; $peakPrivate = 0; $peakThreads = 0
    $cpuStart = $null; $ioStart = $null; $cpuEnd = $null; $ioEnd = $null
    try { $cpuStart = $p.TotalProcessorTime } catch { }
    $ioStart = Get-IoCounters -Process $p
    $lastCpu = $cpuStart; $lastIo = $ioStart
    $killed = $false
    while (-not $p.HasExited) {
        try {
            $p.Refresh()
            if ($p.WorkingSet64 -gt $peakWs) { $peakWs = $p.WorkingSet64 }
            if ($p.PrivateMemorySize64 -gt $peakPrivate) { $peakPrivate = $p.PrivateMemorySize64 }
            if ($p.Threads.Count -gt $peakThreads) { $peakThreads = $p.Threads.Count }
            $lastCpu = $p.TotalProcessorTime
            $io = Get-IoCounters -Process $p
            if ($null -ne $io) { $lastIo = $io }
        } catch { }
        if ($TimeoutSec -gt 0 -and $sw.Elapsed.TotalSeconds -gt $TimeoutSec) {
            try { $p.Kill(); $killed = $true } catch { }
            break
        }
        Start-Sleep -Milliseconds $SampleMs
    }
    $sw.Stop()
    try { $p.WaitForExit() } catch { }
    $cpuEnd = $lastCpu
    try { $cpuEnd = $p.TotalProcessorTime } catch { }
    $ioEnd = $lastIo
    $ioAfter = Get-IoCounters -Process $p
    if ($null -ne $ioAfter) { $ioEnd = $ioAfter }

    $exitCode = $null
    try { $exitCode = $p.ExitCode } catch { }

    $stdoutRaw = if (Test-Path $stdoutFile) { Get-Content $stdoutFile -Raw -Encoding UTF8 } else { '' }
    $stderrRaw = if (Test-Path $stderrFile) { Get-Content $stderrFile -Raw -Encoding UTF8 } else { '' }
    Remove-Item $stdoutFile, $stderrFile -Force -ErrorAction SilentlyContinue
    $cap = 4096
    $stdout = if ($stdoutRaw.Length -gt $cap) { $stdoutRaw.Substring(0,$cap) + '...[truncated]' } else { $stdoutRaw }
    $stderr = if ($stderrRaw.Length -gt $cap) { $stderrRaw.Substring(0,$cap) + '...[truncated]' } else { $stderrRaw }
    $stderr_full_bytes = $stderrRaw.Length

    $cacheAfter = if ($CacheDir) { Get-CacheSnapshot -CacheDir $CacheDir } else { @() }

    $cpuSeconds = 0.0
    if ($null -ne $cpuStart -and $null -ne $cpuEnd) { $cpuSeconds = ($cpuEnd - $cpuStart).TotalSeconds }
    $readBytes = 0; $writeBytes = 0
    if ($null -ne $ioStart -and $null -ne $ioEnd) {
        $readBytes  = [int64]$ioEnd.ReadTransferCount  - [int64]$ioStart.ReadTransferCount
        $writeBytes = [int64]$ioEnd.WriteTransferCount - [int64]$ioStart.WriteTransferCount
        if ($readBytes -lt 0)  { $readBytes  = [int64]$ioEnd.ReadTransferCount }
        if ($writeBytes -lt 0) { $writeBytes = [int64]$ioEnd.WriteTransferCount }
    }
    $elapsed = $sw.Elapsed.TotalSeconds
    $logical = [Environment]::ProcessorCount

    [pscustomobject]@{
        label                = $Label
        started_utc          = (Get-Date).ToUniversalTime().ToString('o')
        command              = "$exe $argString"
        exit_code            = $exitCode
        killed_by_harness    = $killed
        wall_seconds         = [Math]::Round($elapsed, 3)
        cpu_seconds          = [Math]::Round($cpuSeconds, 3)
        cpu_percent_of_all   = if ($elapsed -gt 0) { [Math]::Round(($cpuSeconds / $elapsed / $logical) * 100.0, 1) } else { 0 }
        peak_working_set_mb  = [Math]::Round($peakWs / 1MB, 1)
        peak_private_mb      = [Math]::Round($peakPrivate / 1MB, 1)
        peak_threads         = $peakThreads
        read_mb              = [Math]::Round($readBytes / 1MB, 1)
        write_mb             = [Math]::Round($writeBytes / 1MB, 1)
        read_mbps            = if ($elapsed -gt 0) { [Math]::Round(($readBytes / 1MB) / $elapsed, 1) } else { 0 }
        stdout               = $stdout
        stderr               = $stderr
        stderr_full_bytes    = $stderr_full_bytes
        cache_dir            = $CacheDir
        cache_before         = $cacheBefore
        cache_after          = $cacheAfter
        json_path            = $OutJson
        text_path            = $OutText
    }
}

function Get-CzkawkaGroups {
    param([Parameter(Mandatory)][string]$JsonPath)
    if (-not (Test-Path -LiteralPath $JsonPath)) { return @() }
    $raw = Get-Content -LiteralPath $JsonPath -Raw -Encoding UTF8
    if ([string]::IsNullOrWhiteSpace($raw)) { return @() }
    $obj = $raw | ConvertFrom-Json
    $out = New-Object System.Collections.ArrayList
    foreach ($prop in $obj.PSObject.Properties) {
        $gi = 0
        foreach ($g in @($prop.Value)) {
            $files = @()
            foreach ($f in @($g)) {
                $files += [pscustomobject]@{
                    path = $f.path; size = [int64]$f.size; hash = $f.hash; modified_date = [int64]$f.modified_date
                }
            }
            [void]$out.Add([pscustomobject]@{
                size_key = [int64]$prop.Name; group_index = $gi; file_count = $files.Count; files = $files
            })
            $gi++
        }
    }
    return @($out)
}

function Save-Json {
    param([Parameter(Mandatory)]$InputObject, [Parameter(Mandatory)][string]$Path, [int]$Depth = 14)
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $InputObject | ConvertTo-Json -Depth $Depth | Set-Content -LiteralPath $Path -Encoding UTF8
}

# Appends a command record to the experiment's commands.txt
function Add-CommandRecord {
    param(
        [Parameter(Mandatory)][string]$ExperimentDir,
        [Parameter(Mandatory)][string]$Command,
        [AllowNull()][object]$ExitCode,
        [double]$Seconds = 0,
        [string]$Note = ''
    )
    $f = Join-Path $ExperimentDir 'commands.txt'
    $line = "{0}  exit={1}  wall={2:N3}s  {3}{4}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'),
        $(if ($null -eq $ExitCode) { 'n/a' } else { $ExitCode }), $Seconds, $Command,
        $(if ($Note) { "   # $Note" } else { '' })
    Add-Content -LiteralPath $f -Value $line -Encoding UTF8
}

function Get-HostFacts {
    $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
    $os  = Get-CimInstance Win32_OperatingSystem
    $disk = Get-CimInstance Win32_DiskDrive | Select-Object -First 1
    [pscustomobject]@{
        os_caption        = $os.Caption
        os_version        = $os.Version
        os_build          = $os.BuildNumber
        cpu_name          = $cpu.Name.Trim()
        logical_cpus      = [Environment]::ProcessorCount
        physical_cores    = $cpu.NumberOfCores
        ram_gb            = [Math]::Round($os.TotalVisibleMemorySize/1MB, 1)
        disk_model        = $disk.Model
        disk_media        = $disk.MediaType
        disk_size_gb      = [Math]::Round($disk.Size/1GB, 1)
        filesystem        = (Get-Volume -DriveLetter C).FileSystem
        powershell        = $PSVersionTable.PSVersion.ToString()
        czkawka_version   = (& $script:CzkawkaExe --version 2>&1 | Out-String).Trim()
        czkawka_sha256    = (Get-FileHash $script:CzkawkaExe -Algorithm SHA256).Hash
    }
}
