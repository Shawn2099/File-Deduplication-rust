$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\02-false-positive-testing'
$data=Join-Path $root 'data'
$raw=Join-Path $root 'revalidation\raw'
$manifest=@(Get-ChildItem $data -Recurse -File|ForEach-Object {
  [pscustomobject]@{path=$_.FullName.ToLowerInvariant();size=$_.Length;sha256=(Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}
})
$manifest|ConvertTo-Json -Depth 4|Set-Content (Join-Path $root 'revalidation\sha256-ground-truth.json') -Encoding UTF8
$byPath=@{};foreach($f in $manifest){$byPath[$f.path]=$f}
$expected=New-Object Collections.ArrayList
foreach($shaGroup in ($manifest|Group-Object sha256|Where-Object Count -gt 1)){
  if($shaGroup.Group[0].size -gt 0){$expectedKey=((@($shaGroup.Group|ForEach-Object{$_.path}|Sort-Object))-join '|');[void]$expected.Add($expectedKey)}
}
$rows=@()
foreach($method in @('HASH','SIZE','NAME','SIZE_NAME')){
  $j=Get-Content (Join-Path $raw ("search-{0}.json" -f $method)) -Raw|ConvertFrom-Json
  $groups=New-Object Collections.ArrayList
  if($method -eq 'SIZE_NAME'){
    foreach($g in $j){[void]$groups.Add($g)}
  } elseif($method -eq 'HASH'){
    foreach($prop in $j.PSObject.Properties){foreach($g in $prop.Value){[void]$groups.Add($g)}}
  } else {
    foreach($prop in $j.PSObject.Properties){[void]$groups.Add($prop.Value)}
  }
  $observed=New-Object Collections.ArrayList;$falsePos=0;$entries=0;$allPaths=$true;$allSizes=$true
  foreach($group in $groups){
    $paths=@();$shaValues=@()
    foreach($file in $group){
      $path=$file.path.ToLowerInvariant();$paths+=$path;$entries++
      if($byPath.ContainsKey($path)){$shaValues+=$byPath[$path].sha256;if((Get-Item -LiteralPath $path).Length -ne [int64]$file.size){$allSizes=$false}}else{$allPaths=$false}
    }
    [void]$observed.Add(((@($paths|Sort-Object))-join '|'))
    if(@($shaValues|Sort-Object -Unique).Count -gt 1){$falsePos++}
  }
  $exact=0;foreach($expectedKey in $expected){if($observed.Contains($expectedKey)){$exact++}}
  $rows += [pscustomobject]@{method=$method;groups=$groups.Count;reported_items=$entries;false_positive_groups=$falsePos;expected_nonempty_sha256_groups=$expected.Count;exact_expected_groups_found=$exact;missing_expected_groups=($expected.Count-$exact);all_paths_in_dataset=$allPaths;all_sizes_match_disk=$allSizes}
}
$rows|ConvertTo-Json -Depth 5|Set-Content (Join-Path $root 'revalidation\search-method-comparison.json') -Encoding UTF8
$rows|Format-Table -AutoSize
