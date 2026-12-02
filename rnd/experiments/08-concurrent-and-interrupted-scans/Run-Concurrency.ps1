$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\08-concurrent-and-interrupted-scans'
$data=Join-Path $root 'revalidation2\data';$raw=Join-Path $root 'revalidation2\raw'
if(Test-Path $data){throw "Corpus already exists; refusing to overwrite: $data"}
New-Item -ItemType Directory -Force $data,$raw|Out-Null
$payload=New-Object byte[] 65536;(New-Object Random(8008)).NextBytes($payload)
for($i=0;$i -lt 96;$i++){[IO.File]::WriteAllBytes((Join-Path $data ("copy-{0:D3}.bin" -f $i)),$payload)}
for($i=0;$i -lt 48;$i++){$b=New-Object byte[] 65536;(New-Object Random(12000+$i)).NextBytes($b);[IO.File]::WriteAllBytes((Join-Path $data ("unique-{0:D3}.bin" -f $i)),$b)}
$exe='C:\Dedup-Development\engine\czkawka_cli.exe';$procs=@();$started=[Diagnostics.Stopwatch]::StartNew()
foreach($i in 1..3){$n="parallel-$i";$json=Join-Path $raw ($n+'.json');$stdout=Join-Path $raw ($n+'.stdout.txt');$stderr=Join-Path $raw ($n+'.stderr.txt');$cache=Join-Path $root ("revalidation\cache-$i");New-Item -ItemType Directory -Force $cache|Out-Null;$args='dup -d "'+$data+'" -m 1 -s HASH -t BLAKE3 -T 2 -u -N -W -p "'+$json+'"';$env:CZKAWKA_CACHE_PATH=$cache;$env:RUST_LOG='warn';$p=Start-Process -FilePath $exe -ArgumentList $args -PassThru -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr;$procs+=,[pscustomobject]@{name=$n;process=$p;command="$exe $args";json=$json;stdout=$stdout;stderr=$stderr;cache=$cache}}
$runs=@();foreach($x in $procs){$x.process.WaitForExit();$x.process.Refresh();$valid=$false;$members=@();$groups=@();try{$o=Get-Content $x.json -Raw|ConvertFrom-Json;$valid=$true;foreach($prop in $o.PSObject.Properties){foreach($g in $prop.Value){$groups+=,@(($g|%{$_.path.ToLowerInvariant()}|Sort-Object)-join '|');$members+=@($g|%{$_.path})}}}catch{};$runs += [pscustomobject]@{name=$x.name;command=$x.command;exit_code=$x.process.ExitCode;json_valid=$valid;groups=$groups.Count;group_membership=$groups;member_count=$members.Count;stdout_bytes=(Get-Item $x.stdout).Length;stderr_bytes=(Get-Item $x.stderr).Length;cache_files=@(Get-ChildItem $x.cache -File|% Name)}}
$started.Stop();$same=(@($runs|%{($_.group_membership|Sort-Object)-join "`n"}|Sort-Object -Unique).Count -eq 1)
$summary=[pscustomobject]@{experiment='08-concurrent-and-interrupted-scans-revalidation';files=(Get-ChildItem $data -File).Count;total_bytes=[int64]((Get-ChildItem $data -File|Measure-Object Length -Sum).Sum);parallel_processes=3;elapsed_seconds=[Math]::Round($started.Elapsed.TotalSeconds,3);runs=$runs;all_outputs_complete_and_parseable=(@($runs|?{(-not $_.json_valid)-or $_.exit_code -ne 0}).Count -eq 0);same_membership_counts=$same;interruption_evidence='See ../11-flag-correctness/interrupt-probe.json: terminated live process, no JSON artifact at 150 ms.'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $root 'revalidation2\metrics.json') -Encoding UTF8
$summary|ConvertTo-Json -Depth 5
