param(
    [int]$SampleSeconds = 15,
    [long]$MinimumFreeBytes = 2147483648
)
$ErrorActionPreference='Stop'
$experimentRoot=$PSScriptRoot
$workspaceRoot=Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$engine=Join-Path $workspaceRoot 'engine\czkawka_cli.exe'
$workerScript=Join-Path $experimentRoot 'Run-Win11-FullC-Monitored.ps1'
if(-not(Test-Path -LiteralPath $engine -PathType Leaf)){throw "Czkawka not found: $engine"}
if(-not(Test-Path -LiteralPath $workerScript -PathType Leaf)){throw "Worker script not found: $workerScript"}
if(Get-Process -Name 'czkawka_cli' -ErrorAction SilentlyContinue){throw 'A Czkawka scan is already running; refusing to start a duplicate.'}
$help=& $engine dup --help 2>&1|Out-String
foreach($option in @('--directories','--compact-file-to-save','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--do-not-print-results','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($option)){throw "Installed Czkawka does not advertise $option"}}
$drive=[System.IO.DriveInfo]::new('C:\')
if($drive.AvailableFreeSpace -lt $MinimumFreeBytes){throw "Not starting: C: free space $($drive.AvailableFreeSpace) is below reserve $MinimumFreeBytes."}
$stamp=Get-Date -Format 'yyyyMMdd-HHmmss'
$runDirectory=Join-Path $experimentRoot "win11\run-$stamp"
New-Item -ItemType Directory -Path (Join-Path $runDirectory 'cache') -Force|Out-Null
$taskName="Dedup-FullC-Monitor-$stamp"
$resultPath=Join-Path $runDirectory 'full-c.json'
$configPath=Join-Path $experimentRoot 'task-worker-config.json'
[pscustomobject]@{run_directory=$runDirectory;sample_seconds=$SampleSeconds;minimum_free_bytes=$MinimumFreeBytes;task_name=$taskName}|ConvertTo-Json|Set-Content -LiteralPath $configPath -Encoding UTF8
$taskBootstrap=Join-Path $experimentRoot 'Run-TaskWorker.ps1'
$taskAction='powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "{0}"' -f $taskBootstrap
# Run it immediately, with a one-time trigger 30 days away as a recovery trigger.
# The task worker removes this task after its scan finishes.
$scheduledDate=(Get-Date).AddDays(30) | ForEach-Object { $_.ToString('dd/MM/yyyy',[Globalization.CultureInfo]::InvariantCulture) }
$createArgs=@('/Create','/F','/TN',$taskName,'/SC','ONCE','/ST','23:59','/SD',$scheduledDate,'/TR',$taskAction,'/IT')
$createOutput=& schtasks.exe @createArgs 2>&1
if($LASTEXITCODE -ne 0){throw "Could not register the persistent local monitor task: $($createOutput -join ' ')"}
$runOutput=& schtasks.exe /Run /TN $taskName 2>&1
if($LASTEXITCODE -ne 0){throw "Task was registered but could not be started: $($runOutput -join ' ')"}
$launch=[pscustomobject]@{
    host=$env:COMPUTERNAME;scan_root='C:\';engine=$engine;engine_version=((& $engine --version 2>&1|Out-String).Trim())
    command='czkawka_cli.exe dup -d C:\ -m 1 -s HASH -t BLAKE3 -T 2 -H -C full-c.json -N -W'
    task_name=$taskName;task_start_method='Windows Task Scheduler';registered_local=(Get-Date).ToString('o');started_local=$null
    initial_free_bytes=$drive.AvailableFreeSpace;minimum_free_bytes=$MinimumFreeBytes;sample_seconds=$SampleSeconds
    cache_disabled=$true;destructive_options_used=$false
    outputs=@('full-c.json','metrics.csv','status.json','stdout.txt','stderr.txt','run.json','system-groups.json')
}
$launch|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $runDirectory 'launch.json') -Encoding UTF8
Start-Sleep -Seconds 3
$runInfo=Join-Path $runDirectory 'run.json'
if(Test-Path -LiteralPath $runInfo){$launch.started_local=(Get-Date).ToString('o');$launch|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $runDirectory 'launch.json') -Encoding UTF8}
Write-Output ([pscustomobject]@{run_directory=$runDirectory;task_name=$taskName;task_registration=($createOutput -join ' ');task_run=($runOutput -join ' ');worker_started=(Test-Path -LiteralPath $runInfo);launch_manifest=(Join-Path $runDirectory 'launch.json')}|ConvertTo-Json -Compress)
