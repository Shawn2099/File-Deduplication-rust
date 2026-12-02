param(
    [ValidateSet('Prepare','Scan')][string]$Mode='Prepare',
    [int]$Groups=50,
    [int]$UniqueFiles=900,
    [int]$FileSizeBytes=262144,
    [int]$PressureMegabytes=512,
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [string]$RunId,
    [switch]$ConfirmNonProductionHost,
    [switch]$RunAfterSuiteBuild
)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: finish all harnesses and obtain user authorization before running.'}
if($Mode -eq 'Scan' -and -not $ConfirmNonProductionHost){throw 'Memory pressure is limited to a non-production test host; pass -ConfirmNonProductionHost only there.'}
if($Groups -lt 1 -or $UniqueFiles -lt 1 -or $FileSizeBytes -lt 262144){throw 'Require positive file counts and files at least 262144 bytes.'}
if($PressureMegabytes -lt 128 -or $PressureMegabytes -gt 2048){throw 'PressureMegabytes must be 128–2048 MiB.'}
if($Mode -eq 'Scan' -and -not $RunId){throw 'Supply the RunId printed by Prepare when using Scan.'}
if($RunId -and $RunId -notmatch '^[A-Za-z0-9-]{8,64}$'){throw 'RunId may contain only letters, digits, and hyphens.'}
$root=$PSScriptRoot;$dataRoot=Join-Path $root 'data';if(-not(Test-Path $dataRoot)){New-Item -ItemType Directory -Path $dataRoot|Out-Null}
function Get-MemoryStatus {
    if(-not ('DedupMemoryStatus' -as [type])){Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DedupMemoryStatus {
 [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Auto)] public class MEMORYSTATUSEX {
  public uint dwLength= (uint)Marshal.SizeOf(typeof(MEMORYSTATUSEX)); public uint dwMemoryLoad; public ulong ullTotalPhys; public ulong ullAvailPhys; public ulong ullTotalPageFile; public ulong ullAvailPageFile; public ulong ullTotalVirtual; public ulong ullAvailVirtual; public ulong ullAvailExtendedVirtual;
 }
 [DllImport("kernel32.dll", CharSet=CharSet.Auto, SetLastError=true)] public static extern bool GlobalMemoryStatusEx([In,Out] MEMORYSTATUSEX lpBuffer);
}
'@}
    $m=New-Object DedupMemoryStatus+MEMORYSTATUSEX
    if(-not [DedupMemoryStatus]::GlobalMemoryStatusEx($m)){throw 'GlobalMemoryStatusEx failed.'}
    return [pscustomobject]@{total_bytes=[long]$m.ullTotalPhys;available_bytes=[long]$m.ullAvailPhys;available_megabytes=[Math]::Round($m.ullAvailPhys/1MB,1);memory_load_percent=$m.dwMemoryLoad}
}
function Write-Json($Value,[string]$Path){$Value|ConvertTo-Json -Depth 10|Set-Content -LiteralPath $Path -Encoding UTF8}
function Read-Groups([string]$Path){if(-not(Test-Path $Path)){throw "Missing result JSON: $Path"};$j=ConvertFrom-Json -InputObject (Get-Content $Path -Raw -Encoding UTF8);$a=@();foreach($p in $j.PSObject.Properties){foreach($g in $p.Value){$paths=@($g|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object);if($paths.Count -lt 2 -or @($paths|Select-Object -Unique).Count -ne $paths.Count){throw 'Malformed result group.'};$h=@($g|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique);if($h.Count -ne 1 -or $h[0] -notmatch '^[0-9a-f]{64}$'){throw 'Invalid BLAKE3 values.'};foreach($f in $g){if(-not(Test-Path $f.path) -or [long](Get-Item $f.path).Length -ne [long]$f.size -or [long]$f.size -ne [long]$p.Name){throw 'Result path/size validation failed.'}};$a+=($paths -join '|')}};if(@($a|Select-Object -Unique).Count -ne $a.Count){throw 'Repeated group returned.'};return @($a|Sort-Object)}

if($Mode -eq 'Prepare'){
    $id=[guid]::NewGuid().ToString();$runRoot=Join-Path $dataRoot $id;$fixture=Join-Path $runRoot 'corpus';if(Test-Path $runRoot){throw "Fixture exists: $runRoot"}
    $estimated=[long](2*$Groups+$UniqueFiles)*$FileSizeBytes;$drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($runRoot));if($drive.AvailableFreeSpace -lt ([long]($estimated*1.2)+1073741824)){throw 'Insufficient free space for generated fixture plus reserve.'}
    New-Item -ItemType Directory -Path $fixture -Force|Out-Null;$m=New-Object 'System.Collections.Generic.List[object]'
    for($g=0;$g -lt $Groups;$g++){$b=New-Object byte[] $FileSizeBytes;$rng=New-Object System.Random(430000+$g);$rng.NextBytes($b);foreach($copy in @('a','b')){$p=Join-Path $fixture ("duplicate\g-{0:D3}\{1}.bin" -f $g,$copy);New-Item -ItemType Directory -Path (Split-Path -Parent $p) -Force|Out-Null;[IO.File]::WriteAllBytes($p,$b);$m.Add([pscustomobject]@{path=[IO.Path]::GetFullPath($p).ToLowerInvariant();size=[long]$FileSizeBytes;sha256=(Get-FileHash $p -Algorithm SHA256).Hash.ToLowerInvariant()})}}
    for($i=0;$i -lt $UniqueFiles;$i++){$b=New-Object byte[] $FileSizeBytes;$rng=New-Object System.Random(431000+$i);$rng.NextBytes($b);$p=Join-Path $fixture ("unique\b-{0:D2}\u-{1:D4}.bin" -f ($i%30),$i);New-Item -ItemType Directory -Path (Split-Path -Parent $p) -Force|Out-Null;[IO.File]::WriteAllBytes($p,$b);$m.Add([pscustomobject]@{path=[IO.Path]::GetFullPath($p).ToLowerInvariant();size=[long]$FileSizeBytes;sha256=(Get-FileHash $p -Algorithm SHA256).Hash.ToLowerInvariant()})}
    $expected=@(foreach($g in @($m.ToArray()|Group-Object sha256|Where-Object Count -gt 1)){(@($g.Group.path|Sort-Object)-join '|')});if($m.Count -ne (2*$Groups+$UniqueFiles) -or $expected.Count -ne $Groups){throw 'Fixture ground truth mismatch.'}
    $manifest=Join-Path $runRoot 'sha256-manifest.json';Write-Json $m.ToArray() $manifest;$state=[ordered]@{experiment='phase5-item43-memory-pressure';run_id=$id;fixture_root=$fixture;file_count=$m.Count;file_size_bytes=$FileSizeBytes;expected_membership=@($expected|Sort-Object);manifest=$manifest;manifest_sha256=(Get-FileHash $manifest -Algorithm SHA256).Hash.ToLowerInvariant();groups=$Groups;unique_files=$UniqueFiles;created_utc=[DateTime]::UtcNow.ToString('o')};Write-Json $state (Join-Path $runRoot 'fixture-state.json');Write-Output "Prepared generated fixture. RunId=$id; fixture=$fixture";exit 0
}

$runRoot=Join-Path $dataRoot $RunId;$statePath=Join-Path $runRoot 'fixture-state.json';if(-not(Test-Path $statePath)){throw "Fixture state missing: $statePath"};$state=Get-Content $statePath -Raw|ConvertFrom-Json
if($state.run_id -ne $RunId -or $state.groups -ne $Groups -or $state.unique_files -ne $UniqueFiles -or $state.file_size_bytes -ne $FileSizeBytes){throw 'Run parameters do not match fixture state.'}
if(-not(Test-Path $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"};$help=& $Binary dup --help 2>&1|Out-String;foreach($f in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($f)){throw "Installed help lacks $f"}}
$manifest=@(Get-Content $state.manifest -Raw|ConvertFrom-Json);if($manifest.Count -ne $state.file_count -or (Get-FileHash $state.manifest -Algorithm SHA256).Hash.ToLowerInvariant() -ne $state.manifest_sha256){throw 'Fixture manifest hash/count mismatch.'};foreach($row in $manifest){if(-not(Test-Path $row.path) -or [long](Get-Item $row.path).Length -ne $row.size -or (Get-FileHash $row.path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $row.sha256){throw "Fixture file differs from ground truth: $($row.path)"}}
$memoryBefore=Get-MemoryStatus;$reserveBytes=4GB;if($memoryBefore.available_bytes -lt ($reserveBytes+($PressureMegabytes*1MB))){throw "Available memory is too low for requested pressure while preserving 4 GiB reserve: $($memoryBefore.available_megabytes) MiB available."}
$runs=Join-Path $root (Join-Path 'runs' ($RunId+'-'+(Get-Date -Format 'yyyyMMdd-HHmmss')));if(Test-Path $runs){throw "Run folder exists: $runs"};New-Item -ItemType Directory -Path $runs|Out-Null;$expected=@($state.expected_membership)
function Invoke-Scan([string]$Name){$dir=Join-Path $runs $Name;New-Item -ItemType Directory -Path $dir|Out-Null;$json=Join-Path $dir 'results.json';$args=@('dup','-d',$state.fixture_root,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-C',$json,'-N','-W');$watch=[Diagnostics.Stopwatch]::StartNew();$p=Start-Process -FilePath $Binary -ArgumentList $args -PassThru -Wait -WorkingDirectory $root -RedirectStandardOutput (Join-Path $dir 'stdout.txt') -RedirectStandardError (Join-Path $dir 'stderr.txt');$watch.Stop();$actual=Read-Groups $json;$match=($actual -join "`n") -ceq (@($expected|Sort-Object)-join "`n");[pscustomobject]@{name=$Name;arguments=$args;exit_code=$p.ExitCode;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3);process_cpu_seconds=[Math]::Round($p.TotalProcessorTime.TotalSeconds,3);peak_working_set_bytes=[long]$p.PeakWorkingSet64;membership_match=$match;actual_groups=$actual;json_bytes=(Get-Item $json).Length;json_sha256=(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant();stdout=(Join-Path $dir 'stdout.txt');stderr=(Join-Path $dir 'stderr.txt');result=if($p.ExitCode -eq 0 -and $match){'PASS'}else{'INCOMPLETE_OR_MISMATCH'}}}
$baseline=Invoke-Scan 'baseline';$ready=Join-Path $runs 'pressure-ready.txt';$release=Join-Path $runs 'pressure-release.txt';$helperState=Join-Path $runs 'pressure-helper.json';$helperLog=Join-Path $runs 'pressure-helper.log';$helper=Join-Path $PSScriptRoot 'Hold-MemoryPressure.ps1';$psExe=(Get-Process -Id $PID).Path
$helperArgs=@('-NoProfile','-ExecutionPolicy','Bypass','-File',$helper,'-ReadyFile',$ready,'-ReleaseFile',$release,'-StatusFile',$helperState,'-Megabytes',[string]$PressureMegabytes,'-RunAfterSuiteBuild')
$helperError=Join-Path $runs 'pressure-helper-stderr.txt'
$worker=Start-Process -FilePath $psExe -ArgumentList $helperArgs -PassThru -WindowStyle Hidden -RedirectStandardOutput $helperLog -RedirectStandardError $helperError
$pressureRecord=$null;$memoryDuring=$null
try{$deadline=[DateTime]::UtcNow.AddSeconds(90);while(-not(Test-Path $ready) -and [DateTime]::UtcNow -lt $deadline){if($worker.HasExited){throw "Memory helper exited early with code $($worker.ExitCode)."};Start-Sleep -Milliseconds 500};if(-not(Test-Path $ready)){throw 'Timed out waiting for memory helper.'};$memoryDuring=Get-MemoryStatus;if($memoryDuring.available_bytes -gt ($memoryBefore.available_bytes-([long]$PressureMegabytes*1MB*0.6))){throw 'Requested memory pressure was not confirmed by available-memory telemetry.'};$pressureRecord=Invoke-Scan 'memory-pressure'}finally{New-Item -ItemType File -Path $release -Force|Out-Null;Wait-Process -Id $worker.Id -Timeout 30 -ErrorAction SilentlyContinue}
$memoryAfter=Get-MemoryStatus;$summary=[ordered]@{experiment='phase5-item43-memory-pressure';run_id=$RunId;binary=[IO.Path]::GetFullPath($Binary);binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();engine_version=((& $Binary --version 2>&1|Out-String).Trim());pressure_megabytes=$PressureMegabytes;memory_before=$memoryBefore;memory_during=$memoryDuring;memory_after=$memoryAfter;helper_status=if(Test-Path $helperState){Get-Content $helperState -Raw|ConvertFrom-Json}else{$null};baseline=$baseline;pressure_scan=$pressureRecord;non_production_host_asserted=$ConfirmNonProductionHost.IsPresent;result=if($baseline.result -eq 'PASS' -and $pressureRecord.result -eq 'PASS'){'PASS'}else{'INCOMPLETE_OR_MISMATCH'};destructive_flags_used=$false;performance_claim='single non-production host run only'};Write-Json $summary (Join-Path $runs 'summary.json');Write-Output "Memory-pressure experiment $($summary.result). Evidence: $runs"
