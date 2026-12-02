$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments';$first=Join-Path $root 'revalidation-01-07-summary.json';$archived=Join-Path $root 'revalidation-01-07-first-pass-summary.json'
if((Test-Path $first) -and -not(Test-Path $archived)){Move-Item -LiteralPath $first -Destination $archived}
$run1=Get-Content (Join-Path $root '01-basic-detection\revalidation\raw\full-min1.json') -Raw|ConvertFrom-Json;$group1=0;$entry1=0;foreach($p in $run1.PSObject.Properties){foreach($g in $p.Value){$group1++;$entry1+=@($g).Count}
}$default=Get-Content (Join-Path $root '01-basic-detection\revalidation\raw\default-minimum.json') -Raw|ConvertFrom-Json;$groupDefault=0;$entryDefault=0;foreach($p in $default.PSObject.Properties){foreach($g in $p.Value){$groupDefault++;$entryDefault+=@($g).Count}}
$exp2=Get-Content (Join-Path $root '02-false-positive-testing\revalidation\search-method-comparison.json') -Raw|ConvertFrom-Json
$exp3=Get-Content (Join-Path $root '03-cross-drive-scanning\revalidation3\metrics.json') -Raw|ConvertFrom-Json
$exp6=Get-Content (Join-Path $root '06-recursive-and-exclusions\revalidation3\metrics.json') -Raw|ConvertFrom-Json
$exp7=Get-Content (Join-Path $root '07-json-output-and-metadata\revalidation\schema-validation.json') -Raw|ConvertFrom-Json
$summary=[pscustomobject]@{version='Corrected read-only revalidation 01–07';experiment01=[pscustomobject]@{full_min1_groups=$group1;full_min1_items=$entry1;default_groups=$groupDefault;default_items=$entryDefault};experiment02=$exp2;experiment03=[pscustomobject]@{exit_code=$exp3.exit_code;physical_volumes=$exp3.physical_volume_count;groups=$exp3.groups;members=$exp3.members};experiment06=$exp6;experiment07=$exp7;superseded_first_pass='revalidation-01-07-first-pass-summary.json includes malformed multiple-root and uppercase -P helper invocations; corrected results are recorded in the experiment-specific revalidation folders.'}
$summary|ConvertTo-Json -Depth 10|Set-Content (Join-Path $root 'revalidation-01-07-summary.json') -Encoding UTF8
$summary|Select-Object version,@{n='exp01_groups_min1';e={$_.experiment01.full_min1_groups}},@{n='exp01_groups_default';e={$_.experiment01.default_groups}},@{n='exp03_groups';e={$_.experiment03.groups}},@{n='exp07_fields';e={($_.experiment07.json_file_item_keys -join ',')}}|Format-List
