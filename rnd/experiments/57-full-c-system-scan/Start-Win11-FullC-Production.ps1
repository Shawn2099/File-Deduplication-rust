param(
    [int]$SampleSeconds=15,
    [long]$MinimumFreeBytes=2147483648
)
$ErrorActionPreference='Stop'
$experimentRoot=$PSScriptRoot
$workspaceRoot=Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$engine=Join-Path $workspaceRoot 'engine\czkawka_cli.exe'
$worker=Join-Path $experimentRoot 'Run-Win11-FullC-Production.ps1'
if(-not(Test-Path -LiteralPath $engine -PathType Leaf)){throw "Czkawka not found: $engine"}
if(-not(Test-Path -LiteralPath $worker -PathType Leaf)){throw "Production monitor worker not found: $worker"}
if(Get-Process -Name 'czkawka_cli' -ErrorAction SilentlyContinue){throw 'A Czkawka scan is already running; refusing to start a duplicate.'}
$help=& $engine dup --help 2>&1|Out-String
foreach($option in @('--directories','--pretty-file-to-save','--minimal-file-size','--search-method','--hash-type','--thread-number','--do-not-print-results','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($option)){throw "Installed Czkawka does not advertise $option"}}
$drive=[IO.DriveInfo]::new('C:\')
if($drive.AvailableFreeSpace -lt $MinimumFreeBytes){throw "Not starting: C: free space $($drive.AvailableFreeSpace) is below reserve $MinimumFreeBytes."}
$stamp=Get-Date -Format 'yyyyMMdd-HHmmss'
$runDirectory=Join-Path $experimentRoot "win11\production-run-$stamp"
if(Test-Path $runDirectory){throw "Run folder exists: $runDirectory"}
New-Item -ItemType Directory -Path $runDirectory -Force|Out-Null
$cacheDirectory=Join-Path $experimentRoot 'win11\production-cache'
New-Item -ItemType Directory -Path $cacheDirectory -Force|Out-Null
$taskName="Dedup-FullC-Production-$stamp"
$configPath=Join-Path $experimentRoot 'production-task-worker-config.json'
[pscustomobject]@{run_directory=$runDirectory;cache_directory=$cacheDirectory;task_name=$taskName;sample_seconds=$SampleSeconds;minimum_free_bytes=$MinimumFreeBytes}|ConvertTo-Json -Depth 4|Set-Content -LiteralPath $configPath -Encoding UTF8
$taskAction='powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "{0}"' -f $worker
if($taskAction.Length -gt 261){throw "Scheduled task action is $($taskAction.Length) characters; exceeds the Windows 261-character limit."}
$scheduledDate=(Get-Date).AddDays(30).ToString('dd/MM/yyyy',[Globalization.CultureInfo]::InvariantCulture)
$createArgs=@('/Create','/F','/TN',$taskName,'/SC','ONCE','/ST','23:59','/SD',$scheduledDate,'/TR',$taskAction,'/IT')
$createOutput=& schtasks.exe @createArgs 2>&1
if($LASTEXITCODE -ne 0){throw "Could not register production scan monitor task: $($createOutput -join ' ')"}
$runOutput=& schtasks.exe /Run /TN $taskName 2>&1
if($LASTEXITCODE -ne 0){throw "Task was registered but could not be started: $($runOutput -join ' ')"}
$resultPath=Join-Path $runDirectory 'full-c-pretty.json'
$launch=[ordered]@{host=$env:COMPUTERNAME;scan_root='C:\';engine=$engine;engine_version=((& $engine --version 2>&1|Out-String).Trim());engine_sha256=(Get-FileHash $engine -Algorithm SHA256).Hash.ToLowerInvariant();command='czkawka_cli.exe dup -d C:\ -m 1 -s HASH -t BLAKE3 -T 0 -p full-c-pretty.json -N -W';task_name=$taskName;task_start_method='Windows Task Scheduler';registered_local=(Get-Date).ToString('o');started_local=$null;initial_free_bytes=$drive.AvailableFreeSpace;minimum_free_bytes=$MinimumFreeBytes;sample_seconds=$SampleSeconds;cache_enabled=$true;cache_directory=$cacheDirectory;json_format='pretty';result_path=$resultPath;worker_config=$configPath;scheduled_action_length=$taskAction.Length;destructive_options_used=$false;outputs=@('full-c-pretty.json','metrics.csv','status.json','stdout.txt','stderr.txt','run.json','system-groups.json')}
$launchPath=Join-Path $runDirectory 'launch.json';$launch|ConvertTo-Json -Depth 6|Set-Content -LiteralPath $launchPath -Encoding UTF8
Start-Sleep -Seconds 3
if(Test-Path -LiteralPath (Join-Path $runDirectory 'run.json')){$launch.started_local=(Get-Date).ToString('o');$launch|ConvertTo-Json -Depth 6|Set-Content -LiteralPath $launchPath -Encoding UTF8}
[pscustomobject]@{run_directory=$runDirectory;task_name=$taskName;task_registration=($createOutput -join ' ');task_run=($runOutput -join ' ');worker_started=(Test-Path -LiteralPath (Join-Path $runDirectory 'run.json'));launch_manifest=$launchPath;cache_directory=$cacheDirectory}|ConvertTo-Json -Compress
