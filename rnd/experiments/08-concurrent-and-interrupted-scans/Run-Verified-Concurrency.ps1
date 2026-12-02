$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\08-concurrent-and-interrupted-scans'
$data=Join-Path $root 'revalidation2\data';$base=Join-Path $root 'revalidation3'
$raw=Join-Path $base 'raw'
if(-not(Test-Path $data)){throw "Expected generated corpus missing: $data"}
if(Test-Path $base){throw "Refusing to overwrite prior run: $base"}
New-Item -ItemType Directory -Force $raw|Out-Null
$exe='C:\Dedup-Development\engine\czkawka_cli.exe';$procs=@();$clock=[Diagnostics.Stopwatch]::StartNew()
foreach($i in 1..3){
  $name="parallel-$i";$json=Join-Path $raw ($name+'.json');$stdout=Join-Path $raw ($name+'.stdout.txt');$stderr=Join-Path $raw ($name+'.stderr.txt');$cache=Join-Path $base ("cache-$i");New-Item -ItemType Directory -Force $cache|Out-Null
  $args='dup -d "'+$data+'" -m 1 -s HASH -t BLAKE3 -T 2 -u -N -W -p "'+$json+'"'
  $psi=New-Object Diagnostics.ProcessStartInfo;$psi.FileName=$exe;$psi.Arguments=$args;$psi.UseShellExecute=$false;$psi.CreateNoWindow=$true;$psi.RedirectStandardOutput=$true;$psi.RedirectStandardError=$true;$psi.EnvironmentVariables['CZKAWKA_CACHE_PATH']=$cache;$psi.EnvironmentVariables['RUST_LOG']='warn'
  $p=New-Object Diagnostics.Process;$p.StartInfo=$psi;[void]$p.Start();$outTask=$p.StandardOutput.ReadToEndAsync();$errTask=$p.StandardError.ReadToEndAsync()
  $procs+=,[pscustomobject]@{name=$name;process=$p;stdout_task=$outTask;stderr_task=$errTask;command="$exe $args";json=$json;stdout=$stdout;stderr=$stderr;cache=$cache}
}
$runs=@();foreach($x in $procs){$x.process.WaitForExit();$stdoutText=$x.stdout_task.Result;$stderrText=$x.stderr_task.Result;Set-Content -LiteralPath $x.stdout -Value $stdoutText -Encoding UTF8;Set-Content -LiteralPath $x.stderr -Value $stderrText -Encoding UTF8;$x.process.Refresh();$obj=Get-Content $x.json -Raw|ConvertFrom-Json;$members=@();$groups=@();foreach($prop in $obj.PSObject.Properties){foreach($g in $prop.Value){$groups+=,@(($g|%{$_.path.ToLowerInvariant()}|Sort-Object)-join '|');$members+=@($g|%{$_.path})}};$runs += [pscustomobject]@{name=$x.name;command=$x.command;exit_code=$x.process.ExitCode;json_valid=$true;group_count=$groups.Count;member_count=$members.Count;groups=$groups;stdout_bytes=[Text.Encoding]::UTF8.GetByteCount($stdoutText);stderr_bytes=[Text.Encoding]::UTF8.GetByteCount($stderrText);cache_files=@(Get-ChildItem $x.cache -File|% Name)}}
$clock.Stop();$sets=@($runs|%{($_.groups|Sort-Object)-join "`n"}|Sort-Object -Unique)
$summary=[pscustomobject]@{experiment='08-concurrent-and-interrupted-scans-verified';parallel_processes=3;elapsed_seconds=[Math]::Round($clock.Elapsed.TotalSeconds,3);runs=$runs;all_exit_zero=(@($runs|? exit_code -ne 0).Count -eq 0);all_json_valid=(@($runs|?{-not $_.json_valid}).Count -eq 0);membership_identical=($sets.Count -eq 1);interruption='Use the independently recorded experiment 11 termination probe; see ../../11-flag-correctness/interrupt-probe.json.'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $base 'metrics.json') -Encoding UTF8
$summary|ConvertTo-Json -Depth 4
