param([string]$ReadyFile,[string]$ReleaseFile,[string]$StatusFile,[int]$Megabytes=512,[int]$TimeoutSeconds=900,[switch]$RunAfterSuiteBuild)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'This helper is only intended to be started by the gated experiment harness.'}
if($Megabytes -lt 128 -or $Megabytes -gt 2048){throw 'Memory pressure allocation must be 128–2048 MiB.'}
$chunks=New-Object 'System.Collections.Generic.List[byte[]]'
for($n=0;$n -lt $Megabytes;$n+=64){$size=[Math]::Min(64,$Megabytes-$n)*1048576;$chunk=New-Object byte[] $size;for($i=0;$i -lt $chunk.Length;$i+=4096){$chunk[$i]=[byte](($i+$n)%251)};$chunks.Add($chunk)}
$state=[ordered]@{pid=$PID;requested_megabytes=$Megabytes;allocated_bytes=[long](($chunks|Measure-Object Length -Sum).Sum);ready_utc=[DateTime]::UtcNow.ToString('o')}
$state|ConvertTo-Json|Set-Content -LiteralPath $StatusFile -Encoding UTF8
Set-Content -LiteralPath $ReadyFile -Value 'ready' -Encoding ASCII
$deadline=[DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
while(-not(Test-Path -LiteralPath $ReleaseFile) -and [DateTime]::UtcNow -lt $deadline){Start-Sleep -Milliseconds 500}
$state.finished_utc=[DateTime]::UtcNow.ToString('o');$state.released_by_parent=Test-Path -LiteralPath $ReleaseFile
$state|ConvertTo-Json|Set-Content -LiteralPath $StatusFile -Encoding UTF8
