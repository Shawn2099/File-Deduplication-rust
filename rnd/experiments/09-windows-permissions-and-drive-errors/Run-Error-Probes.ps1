$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\09-windows-permissions-and-drive-errors'
$out=Join-Path $root 'revalidation2\raw';$data=Join-Path $root 'revalidation2\data'
if(Test-Path $data){throw "Probe corpus exists; refusing overwrite: $data"}
New-Item -ItemType Directory -Force $out,$data|Out-Null
$exe='C:\Dedup-Development\engine\czkawka_cli.exe';$runs=@()
$env:RUST_LOG='debug'
function Invoke-Probe([string]$name,[string]$dir,[switch]$makeOutputParentMissing){$json=Join-Path $out ($name+'.json');$stdout=Join-Path $out ($name+'.stdout.txt');$stderr=Join-Path $out ($name+'.stderr.txt');$jsonArg=$json;if($makeOutputParentMissing){$jsonArg=Join-Path (Join-Path $root 'revalidation2\missing-output-parent') 'result.json'};$args='dup -d "'+$dir+'" -m 1 -s HASH -H -N -W -p "'+$jsonArg+'"';$sw=[Diagnostics.Stopwatch]::StartNew();$p=Start-Process -FilePath $exe -ArgumentList $args -PassThru -Wait -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr;$sw.Stop();$p.Refresh();$valid=$false;if(Test-Path $jsonArg){try{Get-Content $jsonArg -Raw|ConvertFrom-Json|Out-Null;$valid=$true}catch{}};return [pscustomobject]@{name=$name;command="$exe $args";exit_code=$p.ExitCode;wall_seconds=[Math]::Round($sw.Elapsed.TotalSeconds,3);json_path=$jsonArg;json_exists=(Test-Path $jsonArg);json_valid=$valid;stdout_path=$stdout;stderr_path=$stderr;stderr=(Get-Content $stderr -Raw -ErrorAction SilentlyContinue);stdout=(Get-Content $stdout -Raw -ErrorAction SilentlyContinue)}}
$missing=Join-Path $data 'not-present';$runs+=Invoke-Probe 'missing-scan-root' $missing
$empty=Join-Path $data 'empty-readable';New-Item -ItemType Directory $empty|Out-Null;$runs+=Invoke-Probe 'empty-readable-root' $empty
$runs+=Invoke-Probe 'missing-json-parent' $empty -makeOutputParentMissing
$summary=[pscustomobject]@{experiment='09-windows-permissions-and-drive-errors-revalidation';safe_generated_roots_only=$true;runs=$runs;note='No original folder ACLs changed. A true Access Denied ACL case was not attempted in this run; D: was not used as a scan root because it is unavailable/inaccessible in this workspace.'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $root 'revalidation2\metrics.json') -Encoding UTF8
$summary|ConvertTo-Json -Depth 5
