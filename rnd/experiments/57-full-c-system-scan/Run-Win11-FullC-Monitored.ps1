param(
    [switch]$Worker,
    [string]$RunDirectory,
    [int]$SampleSeconds = 15,
    [long]$MinimumFreeBytes = 2147483648
)

$ErrorActionPreference = 'Stop'
$scriptPath = $PSCommandPath
$engine = Join-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)) 'engine\czkawka_cli.exe'

if (-not $Worker) {
    if (-not (Test-Path -LiteralPath $engine -PathType Leaf)) { throw "Czkawka executable not found: $engine" }
    $help = & $engine dup --help 2>&1 | Out-String
    foreach ($required in @('--directories', '--compact-file-to-save', '--minimal-file-size', '--search-method', '--hash-type', '--thread-number', '--disable-cache', '--do-not-print-results', '--ignore-error-code-on-found')) {
        if ($help -notmatch [regex]::Escape($required)) { throw "Installed Czkawka does not advertise required option $required" }
    }

    $drive = [System.IO.DriveInfo]::new('C:\')
    if ($drive.AvailableFreeSpace -lt $MinimumFreeBytes) {
        throw "Not starting full C: scan: only $($drive.AvailableFreeSpace) bytes free; minimum reserve is $MinimumFreeBytes bytes."
    }

    if (-not $RunDirectory) {
        $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
        $RunDirectory = Join-Path $PSScriptRoot "win11\run-$stamp"
    }
    if (Test-Path -LiteralPath $RunDirectory) { throw "Run folder already exists: $RunDirectory" }
    New-Item -ItemType Directory -Path $RunDirectory -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $RunDirectory 'cache') -Force | Out-Null

    $resultPath = Join-Path $RunDirectory 'full-c.json'
    $arguments = @('-NoProfile','-ExecutionPolicy','Bypass','-File',"`"$scriptPath`"",'-Worker','-RunDirectory',"`"$RunDirectory`"",'-SampleSeconds',"$SampleSeconds",'-MinimumFreeBytes',"$MinimumFreeBytes")
    $workerStdout = Join-Path $RunDirectory 'worker.stdout.txt'
    $workerStderr = Join-Path $RunDirectory 'worker.stderr.txt'
    $workerProcess = Start-Process -FilePath 'powershell.exe' -ArgumentList $arguments -WindowStyle Hidden -PassThru -RedirectStandardOutput $workerStdout -RedirectStandardError $workerStderr
    Start-Sleep -Seconds 2
    if (-not (Get-Process -Id $workerProcess.Id -ErrorAction SilentlyContinue)) {
        $startupError = if (Test-Path -LiteralPath $workerStderr) { Get-Content -LiteralPath $workerStderr -Raw } else { '(no stderr captured)' }
        throw "Background monitor exited during startup. See $workerStdout and $workerStderr. $startupError"
    }
    $launch = [pscustomobject]@{
        host = $env:COMPUTERNAME
        scan_root = 'C:\'
        engine = (Resolve-Path -LiteralPath $engine).Path
        engine_version = ((& $engine --version 2>&1 | Out-String).Trim())
        command = 'czkawka_cli.exe dup -d C:\ -m 1 -s HASH -t BLAKE3 -T 2 -H -C full-c.json -N -W'
        worker_pid = $workerProcess.Id
        started_local = (Get-Date).ToString('o')
        started_utc = [DateTime]::UtcNow.ToString('o')
        initial_free_bytes = $drive.AvailableFreeSpace
        minimum_free_bytes = $MinimumFreeBytes
        sample_seconds = $SampleSeconds
        cache_disabled = $true
        destructive_options_used = $false
        outputs = @('full-c.json','metrics.csv','status.json','stdout.txt','stderr.txt','worker.stdout.txt','worker.stderr.txt','run.json','system-groups.json')
    }
    $launch | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $RunDirectory 'launch.json') -Encoding UTF8
    Write-Output ($launch | ConvertTo-Json -Compress -Depth 5)
    exit 0
}

if (-not (Test-Path -LiteralPath $RunDirectory -PathType Container)) { throw "Run directory not found: $RunDirectory" }
$RunDirectory = (Resolve-Path -LiteralPath $RunDirectory).Path
$resultPath = Join-Path $RunDirectory 'full-c.json'
$statusPath = Join-Path $RunDirectory 'status.json'
$metricsPath = Join-Path $RunDirectory 'metrics.csv'
$runInfoPath = Join-Path $RunDirectory 'run.json'
$stdoutPath = Join-Path $RunDirectory 'stdout.txt'
$stderrPath = Join-Path $RunDirectory 'stderr.txt'
$engineHash = (Get-FileHash -LiteralPath $engine -Algorithm SHA256).Hash.ToLowerInvariant()
$startUtc = [DateTime]::UtcNow
$drive = [System.IO.DriveInfo]::new('C:\')
$cpuCount = [Environment]::ProcessorCount
Add-Type -AssemblyName Microsoft.VisualBasic
$computer = [Microsoft.VisualBasic.Devices.ComputerInfo]::new()

$run = [ordered]@{
    host = $env:COMPUTERNAME
    scan_root = 'C:\'
    engine_version = ((& $engine --version 2>&1 | Out-String).Trim())
    engine_sha256 = $engineHash
    command = 'czkawka_cli.exe dup -d C:\ -m 1 -s HASH -t BLAKE3 -T 2 -H -C full-c.json -N -W'
    started_utc = $startUtc.ToString('o')
    finished_utc = $null
    duration_seconds = $null
    engine_exit_code = $null
    status = 'starting'
    error = $null
    result_bytes = 0
    result_sha256 = $null
    minimum_free_bytes = $MinimumFreeBytes
    system_cpu_metric_method = 'Approximate: delta of summed process CPU time / elapsed / logical processor count'
    system_disk_io_metrics = 'Not available: Windows performance counters are inaccessible in this environment'
}
$run | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $runInfoPath -Encoding UTF8

function Save-RunInfo {
    $run | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $runInfoPath -Encoding UTF8
}
function Get-ApproxSystemCpuSeconds {
    $sum = 0.0
    foreach ($p in (Get-Process -ErrorAction SilentlyContinue)) { if ($null -ne $p.CPU) { $sum += [double]$p.CPU } }
    return $sum
}
function Add-Sample([System.Diagnostics.Process]$ScanProcess, [double]$PriorSystemCpu, [DateTime]$PriorSampleUtc, [DateTime]$StartTimeUtc) {
    $now = [DateTime]::UtcNow
    $elapsed = ($now - $StartTimeUtc).TotalSeconds
    $interval = [Math]::Max(0.001, ($now - $PriorSampleUtc).TotalSeconds)
    $systemCpuNow = Get-ApproxSystemCpuSeconds
    $systemCpuPercent = [Math]::Max(0, [Math]::Min(100, (($systemCpuNow - $PriorSystemCpu) / $interval / $cpuCount) * 100))
    $proc = Get-Process -Id $ScanProcess.Id -ErrorAction SilentlyContinue
    $free = [System.IO.DriveInfo]::new('C:\').AvailableFreeSpace
    $resultBytes = if (Test-Path -LiteralPath $resultPath) { (Get-Item -LiteralPath $resultPath).Length } else { 0 }
    $sample = [pscustomobject]@{
        timestamp_utc = $now.ToString('o')
        elapsed_seconds = [Math]::Round($elapsed, 1)
        engine_pid = $ScanProcess.Id
        engine_cpu_seconds = if ($proc) { [Math]::Round([double]$proc.CPU, 2) } else { $null }
        engine_working_set_bytes = if ($proc) { [long]$proc.WorkingSet64 } else { $null }
        engine_private_bytes = if ($proc) { [long]$proc.PrivateMemorySize64 } else { $null }
        engine_threads = if ($proc) { [int]$proc.Threads.Count } else { $null }
        approximate_system_cpu_percent = [Math]::Round($systemCpuPercent, 1)
        available_ram_bytes = [long]$computer.AvailablePhysicalMemory
        total_ram_bytes = [long]$computer.TotalPhysicalMemory
        c_free_bytes = [long]$free
        result_json_bytes = [long]$resultBytes
    }
    $sample | Export-Csv -LiteralPath $metricsPath -NoTypeInformation -Append -Encoding UTF8
    $sample | ConvertTo-Json -Compress | Set-Content -LiteralPath $statusPath -Encoding UTF8
    return ,@($systemCpuNow, $now)
}

$scan = $null
try {
    $env:CZKAWKA_CACHE_PATH = Join-Path $RunDirectory 'cache'
    $scanArgs = @('dup','-d','C:\','-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-C',$resultPath,'-N','-W')
    $scan = Start-Process -FilePath $engine -ArgumentList $scanArgs -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
    $run.status = 'running'
    $run.engine_pid = $scan.Id
    Save-RunInfo
    $priorSystemCpu = Get-ApproxSystemCpuSeconds
    $priorUtc = [DateTime]::UtcNow
    while (-not $scan.HasExited) {
        Start-Sleep -Seconds $SampleSeconds
        $scan.Refresh()
        if ($scan.HasExited) { break }
        $sampleResult = Add-Sample $scan $priorSystemCpu $priorUtc $startUtc
        $priorSystemCpu = [double]$sampleResult[0]
        $priorUtc = [DateTime]$sampleResult[1]
        $free = [System.IO.DriveInfo]::new('C:\').AvailableFreeSpace
        if ($free -lt $MinimumFreeBytes) {
            $run.status = 'stopped_low_disk_space'
            $run.error = "Stopped scan because C: free space fell below $MinimumFreeBytes bytes."
            Stop-Process -Id $scan.Id -Force -ErrorAction SilentlyContinue
            break
        }
    }
    $scan.Refresh()
    if ($run.status -eq 'running') {
        $run.engine_exit_code = $scan.ExitCode
        if ($scan.ExitCode -eq 0 -and (Test-Path -LiteralPath $resultPath)) {
            $null = ConvertFrom-Json -InputObject (Get-Content -LiteralPath $resultPath -Raw -Encoding UTF8)
            $run.status = 'completed'
            $run.result_bytes = (Get-Item -LiteralPath $resultPath).Length
            $run.result_sha256 = (Get-FileHash -LiteralPath $resultPath -Algorithm SHA256).Hash.ToLowerInvariant()
            $filter = Join-Path $PSScriptRoot 'Filter-SystemGroups.ps1'
            & $filter -InputJson $resultPath -OutputJson (Join-Path $RunDirectory 'system-groups.json') -HostLabel 'Windows 11 local workstation' | Set-Content -LiteralPath (Join-Path $RunDirectory 'filter-summary.txt') -Encoding UTF8
        } else {
            $run.status = 'failed_or_incomplete'
            $run.error = "Czkawka exit code $($scan.ExitCode); see stdout.txt and stderr.txt."
            if (Test-Path -LiteralPath $resultPath) { $run.result_bytes = (Get-Item -LiteralPath $resultPath).Length }
        }
    }
} catch {
    $run.status = 'worker_error'
    $run.error = $_.Exception.ToString()
    if ($scan -and -not $scan.HasExited) { Stop-Process -Id $scan.Id -Force -ErrorAction SilentlyContinue }
} finally {
    $run.finished_utc = [DateTime]::UtcNow.ToString('o')
    $run.duration_seconds = [Math]::Round(([DateTime]::UtcNow - $startUtc).TotalSeconds, 1)
    Save-RunInfo
    [pscustomobject]@{timestamp_utc=[DateTime]::UtcNow.ToString('o');elapsed_seconds=$run.duration_seconds;status=$run.status;engine_pid=$run.engine_pid;c_free_bytes=[System.IO.DriveInfo]::new('C:\').AvailableFreeSpace;result_json_bytes=$run.result_bytes} | Export-Csv -LiteralPath $metricsPath -NoTypeInformation -Append -Encoding UTF8
    $finalStatus = [pscustomobject]@{status=$run.status;duration_seconds=$run.duration_seconds;finished_utc=$run.finished_utc;engine_exit_code=$run.engine_exit_code;result_bytes=$run.result_bytes;error=$run.error}
    $finalStatus | ConvertTo-Json -Compress | Set-Content -LiteralPath $statusPath -Encoding UTF8
}
