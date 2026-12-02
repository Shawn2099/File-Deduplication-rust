param(
    [string]$PreviousRunDirectory='C:\Dedup-Development\experiments\57-full-c-system-scan\win11\run-20261129-213948',
    [int]$WaitSeconds=120
)
$ErrorActionPreference='Stop'
$PreviousRunDirectory=[IO.Path]::GetFullPath($PreviousRunDirectory)
$runInfoPath=Join-Path $PreviousRunDirectory 'run.json'
if(-not(Test-Path -LiteralPath $runInfoPath -PathType Leaf)){throw "Previous run manifest missing: $runInfoPath"}
$run=Get-Content -LiteralPath $runInfoPath -Raw -Encoding UTF8|ConvertFrom-Json
if($run.host -ne $env:COMPUTERNAME -or $run.scan_root -ne 'C:\'){throw 'Previous run host/root mismatch; refusing to stop a process.'}
if($run.status -eq 'running'){
    $enginePid=[int]$run.engine_pid
    if($enginePid -gt 0){
        $process=Get-Process -Id $enginePid -ErrorAction SilentlyContinue
        if($process){
            if($process.ProcessName -ne 'czkawka_cli'){throw "PID $enginePid is $($process.ProcessName), not the recorded Czkawka process."}
            $expectedStart=([DateTime]$run.started_utc).ToLocalTime()
            if([Math]::Abs(($process.StartTime-$expectedStart).TotalSeconds) -gt 300){throw "PID $enginePid start time does not match the recorded scan; refusing to stop it."}
            Write-Output "Stopping the prior read-only C: scan (PID $enginePid) so it does not overlap the production-profile retry. Its incomplete result and monitor record will be preserved."
            Stop-Process -Id $enginePid -Force
        }
    }
    $deadline=[DateTime]::UtcNow.AddSeconds($WaitSeconds)
    do{
        Start-Sleep -Seconds 3
        $run=Get-Content -LiteralPath $runInfoPath -Raw -Encoding UTF8|ConvertFrom-Json
        if($run.status -ne 'running' -and $run.status -ne 'starting'){break}
        $left=Get-Process -Id ([int]$run.engine_pid) -ErrorAction SilentlyContinue
        if(-not $left -and [DateTime]::UtcNow -ge $deadline){throw "The prior monitor has not finalized its run record within $WaitSeconds seconds. Do not start another scan yet."}
    }while([DateTime]::UtcNow -lt $deadline)
    if($run.status -eq 'running' -or $run.status -eq 'starting'){throw "Prior monitor status remains '$($run.status)'. Do not start another full-C scan yet."}
}
$remaining=@(Get-Process -Name 'czkawka_cli' -ErrorAction SilentlyContinue)
if($remaining.Count){throw 'A Czkawka process is still present; refusing to start an overlapping full-C scan.'}
$launcher=Join-Path $PSScriptRoot 'Start-Win11-FullC-Production.ps1'
if(-not(Test-Path -LiteralPath $launcher -PathType Leaf)){throw "Production launcher missing: $launcher"}
Write-Output ("Previous run finalized as {0}; launching production settings now." -f $run.status)
& $launcher
if($LASTEXITCODE -and $LASTEXITCODE -ne 0){throw "Production launcher exit code $LASTEXITCODE"}
