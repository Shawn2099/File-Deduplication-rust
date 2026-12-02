$ErrorActionPreference='Stop'
$configPath=Join-Path $PSScriptRoot 'task-worker-config.json'
if(-not(Test-Path -LiteralPath $configPath -PathType Leaf)){throw "Task worker config missing: $configPath"}
$config=Get-Content -LiteralPath $configPath -Raw -Encoding UTF8|ConvertFrom-Json
$worker=Join-Path $PSScriptRoot 'Run-Win11-FullC-Monitored.ps1'
try {
    & $worker -Worker -RunDirectory $config.run_directory -SampleSeconds ([int]$config.sample_seconds) -MinimumFreeBytes ([long]$config.minimum_free_bytes)
} finally {
    if($config.task_name){& schtasks.exe /Delete /TN $config.task_name /F 2>&1|Out-Null}
}
