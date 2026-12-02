param(
    [Parameter(Mandatory)][int]$ProcessId,
    [Parameter(Mandatory)][string]$RunDirectory,
    [int]$SampleSeconds = 15
)
$ErrorActionPreference = 'Stop'
$RunDirectory = (Resolve-Path -LiteralPath $RunDirectory).Path
$metrics = Join-Path $RunDirectory 'external-metrics.csv'
$statusPath = Join-Path $RunDirectory 'external-status.json'
$resultPath = Join-Path $RunDirectory 'full-c.json'
Add-Type -AssemblyName Microsoft.VisualBasic
$computer = [Microsoft.VisualBasic.Devices.ComputerInfo]::new()
$cpuCount = [Environment]::ProcessorCount
$startUtc = [DateTime]::UtcNow
$scan = [System.Diagnostics.Process]::GetProcessById($ProcessId)

function Get-SystemCpuSeconds {
    $total = 0.0
    foreach ($p in (Get-Process -ErrorAction SilentlyContinue)) { if ($null -ne $p.CPU) { $total += [double]$p.CPU } }
    return $total
}
function Write-Status($Value) {
    $tmp = "$statusPath.tmp"
    $Value | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $tmp -Encoding UTF8
    Move-Item -LiteralPath $tmp -Destination $statusPath -Force
}

$priorCpu = Get-SystemCpuSeconds
$priorUtc = [DateTime]::UtcNow
$state = 'running'
while (-not $scan.HasExited) {
    Start-Sleep -Seconds $SampleSeconds
    $scan.Refresh()
    if ($scan.HasExited) { break }
    $now = [DateTime]::UtcNow
    $elapsed = ($now - $startUtc).TotalSeconds
    $interval = [Math]::Max(0.001, ($now - $priorUtc).TotalSeconds)
    $cpuNow = Get-SystemCpuSeconds
    $systemCpu = [Math]::Max(0,[Math]::Min(100,(($cpuNow-$priorCpu)/$interval/$cpuCount)*100))
    $scan.Refresh()
    $drive = [System.IO.DriveInfo]::new('C:\')
    $resultBytes = if (Test-Path -LiteralPath $resultPath) { (Get-Item -LiteralPath $resultPath).Length } else { 0 }
    $sample = [pscustomobject]@{
        timestamp_utc=$now.ToString('o'); elapsed_seconds=[Math]::Round($elapsed,1); scan_pid=$ProcessId
        engine_cpu_seconds=[Math]::Round([double]$scan.CPU,2); engine_working_set_bytes=[long]$scan.WorkingSet64
        engine_private_bytes=[long]$scan.PrivateMemorySize64; engine_threads=[int]$scan.Threads.Count
        approximate_system_cpu_percent=[Math]::Round($systemCpu,1)
        available_ram_bytes=[long]$computer.AvailablePhysicalMemory; total_ram_bytes=[long]$computer.TotalPhysicalMemory
        c_free_bytes=[long]$drive.AvailableFreeSpace; result_json_bytes=[long]$resultBytes
    }
    $sample | Export-Csv -LiteralPath $metrics -NoTypeInformation -Append -Encoding UTF8
    Write-Status ([pscustomobject]@{status='running';latest_sample=$sample})
    $priorCpu=$cpuNow; $priorUtc=$now
}
$scan.Refresh()
$exitCode = $null
try { $exitCode = $scan.ExitCode } catch {}
$validJson = $false
$resultBytes = 0
$hash = $null
if (Test-Path -LiteralPath $resultPath) {
    $resultBytes = (Get-Item -LiteralPath $resultPath).Length
    $hash = (Get-FileHash -LiteralPath $resultPath -Algorithm SHA256).Hash.ToLowerInvariant()
    try { $null=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $resultPath -Raw -Encoding UTF8); $validJson=$true } catch {}
}
$duration = [Math]::Round(([DateTime]::UtcNow-$startUtc).TotalSeconds,1)
$final = [pscustomobject]@{status='process_exited';scan_pid=$ProcessId;finished_utc=[DateTime]::UtcNow.ToString('o');duration_seconds=$duration;engine_exit_code=$exitCode;result_exists=(Test-Path -LiteralPath $resultPath);result_json_valid=$validJson;result_json_bytes=$resultBytes;result_sha256=$hash}
$final | Export-Csv -LiteralPath $metrics -NoTypeInformation -Append -Encoding UTF8
Write-Status $final
