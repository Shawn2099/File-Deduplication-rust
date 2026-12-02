$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\10-large-scale-stress-test'
$data=Join-Path $root 'revalidation2\data'
$raw=Join-Path $root 'revalidation2\raw'
if(Test-Path $data){throw "Corpus already exists; refusing to replace: $data"}
New-Item -ItemType Directory -Force $data,$raw | Out-Null
$rng=New-Object Random(10010)
function Write-Random([string]$path,[int]$size,[int]$seed){$r=New-Object Random($seed);$b=New-Object byte[] $size;$r.NextBytes($b);[IO.File]::WriteAllBytes($path,$b)}
$expected=New-Object Collections.Generic.List[object]
for($i=0;$i -lt 100;$i++){
  $bytes=New-Object byte[] 4096;$rng.NextBytes($bytes)
  $a=Join-Path $data ("pair-{0:D3}-a.bin" -f $i);$b=Join-Path $data ("pair-{0:D3}-b.bin" -f $i)
  [IO.File]::WriteAllBytes($a,$bytes);[IO.File]::WriteAllBytes($b,$bytes)
  $sha=(Get-FileHash -LiteralPath $a -Algorithm SHA256).Hash.ToLowerInvariant()
  $expected.Add([pscustomobject]@{sha256=$sha;paths=@($a.ToLowerInvariant(),$b.ToLowerInvariant());size=4096})
}
for($i=0;$i -lt 4800;$i++){Write-Random (Join-Path $data ("unique-{0:D4}.bin" -f $i)) 4096 (20000+$i)}
$files=@(Get-ChildItem $data -File);$bytesTotal=[int64](($files|Measure-Object Length -Sum).Sum)
$expected|ConvertTo-Json -Depth 5|Set-Content (Join-Path $root 'revalidation2\sha256-ground-truth.json') -Encoding UTF8
$runs=@();$base='C:\Dedup-Development\engine\czkawka_cli.exe'
foreach($t in @(1,2,4,0)){
  $n="threads-$t";$json=Join-Path $raw ($n+'.json');$stdout=Join-Path $raw ($n+'.stdout.txt');$stderr=Join-Path $raw ($n+'.stderr.txt')
  $args='dup -d "'+$data+'" -m 1 -s HASH -t BLAKE3 -T '+$t+' -H -N -W -p "'+$json+'"'
  $env:RUST_LOG='warn';$sw=[Diagnostics.Stopwatch]::StartNew();$p=Start-Process -FilePath $base -ArgumentList $args -PassThru -Wait -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr;$sw.Stop()
  $o=Get-Content $json -Raw|ConvertFrom-Json;$groups=@();$paths=@();$schema=@();$allSizesAndHashesValid=$true
  foreach($prop in $o.PSObject.Properties){foreach($g in $prop.Value){$members=@($g);$groups+=,@(($members|%{$_.path.ToLowerInvariant()}|Sort-Object)-join '|');foreach($f in $members){$paths+=$f.path.ToLowerInvariant();$schema+=($f.PSObject.Properties.Name|Sort-Object -Unique)-join ',';if(-not(Test-Path -LiteralPath $f.path) -or (Get-Item -LiteralPath $f.path).Length -ne [int64]$f.size){$allSizesAndHashesValid=$false}};if($members.Count -ne 2 -or @($members|% hash|Sort-Object -Unique).Count -ne 1){$allSizesAndHashesValid=$false}}}
  $uniquePaths=@($paths|Sort-Object -Unique);$expectedSet=New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase);foreach($e in $expected){[void]$expectedSet.Add((@($e.paths|Sort-Object)-join '|'))};$present=($groups.Count -eq 100);foreach($g in $groups){if(-not $expectedSet.Remove($g)){$present=$false}};if($expectedSet.Count -ne 0){$present=$false}
  $schemaUnique=@($schema|Sort-Object -Unique);$schemaOk=($schemaUnique.Count -eq 1 -and $schemaUnique[0] -eq 'hash,modified_date,path,size')
  $p.Refresh()
  $runs += [pscustomobject]@{name=$n;threads=$t;command="$base $args";exit_code=$p.ExitCode;wall_seconds=[Math]::Round($sw.Elapsed.TotalSeconds,3);json_valid=$true;group_count=$groups.Count;group_entries=$paths.Count;expected_100_groups_found=$present;false_positive_groups=($groups.Count-100);duplicate_path_entries=($paths.Count-$uniquePaths.Count);all_items_have_expected_json_fields=$schemaOk;all_paths_exist_sizes_match_and_group_hashes_agree=$allSizesAndHashesValid}
}
$summary=[pscustomobject]@{experiment='10-large-scale-stress-test-revalidation';engine=(& $base --version 2>&1|Out-String).Trim();file_count=$files.Count;total_bytes=$bytesTotal;duplicate_pairs_expected=100;unique_controls=4800;independent_ground_truth='SHA-256';runs=$runs}
$summary|ConvertTo-Json -Depth 10|Set-Content (Join-Path $root 'revalidation2\metrics.json') -Encoding UTF8
Get-ChildItem $raw -File|Get-FileHash -Algorithm SHA256|Select-Object Path,Hash|ConvertTo-Json|Set-Content (Join-Path $root 'revalidation2\raw-output-sha256.json') -Encoding UTF8
$summary|ConvertTo-Json -Depth 5
