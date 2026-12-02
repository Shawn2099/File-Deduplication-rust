$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\10-large-scale-stress-test\revalidation2'
$json=Join-Path $root 'raw\threads-0.json';$manifest=Get-Content (Join-Path $root 'sha256-ground-truth.json') -Raw|ConvertFrom-Json
$shaByPath=@{};foreach($group in $manifest){foreach($path in $group.paths){$shaByPath[$path.ToLowerInvariant()]=$group.sha256}}
$result=Get-Content $json -Raw|ConvertFrom-Json;$inventory=New-Object Collections.Generic.List[object];$groupNumber=0
foreach($prop in $result.PSObject.Properties){$groupIndex=0;foreach($group in $prop.Value){foreach($f in $group){$path=$f.path.ToLowerInvariant();$actual=Get-FileHash -LiteralPath $f.path -Algorithm SHA256;$item=[pscustomobject]@{group_id=("size-{0}-group-{1}" -f $prop.Name,$groupIndex);group_size_key=[int64]$prop.Name;source_result='raw/threads-0.json';engine='Czkawka 12.0.2';hash_algorithm='BLAKE3';czkawka=[pscustomobject]@{path=$f.path;modified_date=[int64]$f.modified_date;size=[int64]$f.size;hash=$f.hash};independent_verification=[pscustomobject]@{sha256=$actual.Hash.ToLowerInvariant();sha256_matches_expected=($shaByPath[$path] -eq $actual.Hash.ToLowerInvariant());exists=(Test-Path -LiteralPath $f.path);actual_size=[int64](Get-Item -LiteralPath $f.path).Length}};$inventory.Add($item)};$groupIndex++;$groupNumber++}}
$metrics=Get-Content (Join-Path $root 'metrics.json') -Raw|ConvertFrom-Json;$run=@($metrics.runs|Where-Object name -eq 'threads-0')[0];$command=$run.command
$itemsOut=[object[]]$inventory.ToArray()
$out=[pscustomobject]@{title='Generated duplicate candidate inventory';dataset='experiment 10, 5,000 generated files';scan_command=$command;group_count=$groupNumber;item_count=$inventory.Count;attributes_from_czkawka=@('path','modified_date','size','hash');items=$itemsOut}
$out|ConvertTo-Json -Depth 10|Set-Content (Join-Path $root 'duplicate-inventory.json') -Encoding UTF8
$rows=@($inventory|ForEach-Object{[pscustomobject]@{group_id=$_.group_id;group_size_key=$_.group_size_key;path=$_.czkawka.path;modified_date=$_.czkawka.modified_date;size=$_.czkawka.size;hash=$_.czkawka.hash;sha256=$_.independent_verification.sha256;sha256_matches_expected=$_.independent_verification.sha256_matches_expected;exists=$_.independent_verification.exists;actual_size=$_.independent_verification.actual_size}})
$rows|Export-Csv -NoTypeInformation -Encoding UTF8 (Join-Path $root 'duplicate-inventory.csv')
"groups=$groupNumber items=$($inventory.Count) sha256AllMatch=$(@($inventory|?{-not $_.independent_verification.sha256_matches_expected}).Count -eq 0)"
