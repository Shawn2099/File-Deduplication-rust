$ErrorActionPreference = 'Stop'
$root = 'C:\Dedup-Development\experiments\11-flag-correctness'
$exe = 'C:\Dedup-Development\engine\czkawka_cli.exe'
$data = Join-Path $root 'data'
$raw = Join-Path $root 'raw'
$cache = Join-Path $root 'cache'
if (Test-Path -LiteralPath $data) { throw "Refusing to overwrite existing generated corpus: $data" }
New-Item -ItemType Directory -Force -Path $data,$raw,$cache | Out-Null
function Write-Bytes([string]$name,[byte[]]$bytes) {
  $p=Join-Path $data $name; New-Item -ItemType Directory -Force (Split-Path $p) | Out-Null
  [IO.File]::WriteAllBytes($p,$bytes)
}
function Random-Bytes([int]$n,[int]$seed) { $r=New-Object Random($seed); $b=New-Object byte[] $n; $r.NextBytes($b); return ,$b }
$payload=Random-Bytes 32768 741
Write-Bytes 'dups\alpha.bin' $payload
Write-Bytes 'dups\renamed.copy' $payload
Write-Bytes 'dups\third.dat' $payload
Write-Bytes 'controls\same-size-different.bin' (Random-Bytes 32768 742)
Write-Bytes 'modified\v1.dat' ([Text.Encoding]::UTF8.GetBytes(('changed-content-' * 100)))
Write-Bytes 'modified\v2.dat' ([Text.Encoding]::UTF8.GetBytes(('changed-content-' * 99)+'X'))
Write-Bytes 'empty\zero-a' ([byte[]]@())
Write-Bytes 'empty\zero-b' ([byte[]]@())
Write-Bytes 'small\eight.bin' (Random-Bytes 8 8)
Write-Bytes 'small\one.bin' ([byte[]]@(65))
foreach($n in @(1,8,8191,8192,8193)) {
  $boundary=Random-Bytes $n (9000+$n)
  Write-Bytes ("boundaries\{0}-a.bin" -f $n) $boundary
  Write-Bytes ("boundaries\{0}-b.bin" -f $n) $boundary
}
Write-Bytes 'filters\skip.tmp' $payload
Write-Bytes 'filters\keep.bin' $payload
Write-Bytes 'filters\excluded-dir\inside.bin' $payload
Write-Bytes 'cachecase\large-a.bin' (Random-Bytes 300000 743)
Write-Bytes 'cachecase\large-b.bin' ([IO.File]::ReadAllBytes((Join-Path $data 'cachecase\large-a.bin')))
$manifest=@(Get-ChildItem $data -Recurse -File | ForEach-Object { $h=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(); [pscustomobject]@{path=$_.FullName;size=$_.Length;sha256=$h} })
$manifest | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $root 'sha256-ground-truth.json') -Encoding UTF8
$records=New-Object Collections.Generic.List[object]
function Run([string]$name,[string[]]$extra,[string[]]$dirs=@($data),[string]$cachePath=$null,[switch]$noText) {
  $json=Join-Path $raw ($name+'.json'); $stdout=Join-Path $raw ($name+'.stdout.txt'); $stderr=Join-Path $raw ($name+'.stderr.txt')
  if ((Test-Path $json) -or (Test-Path $stdout) -or (Test-Path $stderr)) { throw "Refusing to overwrite raw evidence for run '$name'" }
  $args=@('dup','-d')+$dirs+$extra+@('-p',$json)
  if ($noText) {$args+='-N'}
  if ($cachePath) { $env:CZKAWKA_CACHE_PATH=$cachePath } else { Remove-Item Env:\CZKAWKA_CACHE_PATH -ErrorAction SilentlyContinue }
  $env:RUST_LOG='warn'
  $argline=($args | ForEach-Object { '"'+($_ -replace '"','\"')+'"' }) -join ' '
  $sw=[Diagnostics.Stopwatch]::StartNew()
  $p=Start-Process -FilePath $exe -ArgumentList $argline -PassThru -Wait -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr
  $sw.Stop()
  $valid=$false; $groupCount=$null; $members=@()
  if(Test-Path $json){try{$o=Get-Content $json -Raw | ConvertFrom-Json;$valid=$true;foreach($prop in $o.PSObject.Properties){foreach($g in $prop.Value){$members+=@($g|ForEach-Object{$_.path})}};$groupCount=$members.Count}catch{}}
  $rec=[pscustomobject]@{name=$name;command="$exe $argline";exit_code=$p.ExitCode;wall_seconds=[Math]::Round($sw.Elapsed.TotalSeconds,3);json_valid=$valid;reported_file_entries=$groupCount;json_path=$json;stdout_path=$stdout;stderr_path=$stderr;cache_path=$cachePath;members=$members}
  $records.Add($rec); return $rec
}
# Algorithm and required-size boundary matrix, plus explicit invalid enum probe.
foreach($alg in @('BLAKE3','CRC32','XXH3')) { Run "algorithm-$alg" @('-m','1','-s','HASH','-t',$alg,'-H','-W') -noText | Out-Null }
Run 'algorithm-invalid' @('-m','1','-s','HASH','-t','SHA256','-H') -noText | Out-Null
foreach($min in @(0,1,8,9,8191,8192,8193)) { Run "minimum-$min" @('-m',[string]$min,'-s','HASH','-t','BLAKE3','-H','-W') -noText | Out-Null }
foreach($threads in @(0,1,2,8)) { Run "threads-$threads" @('-m','1','-s','HASH','-T',[string]$threads,'-H','-W') -noText | Out-Null }
Run 'exclude-dir' @('-m','1','-s','HASH','-H','-e',(Join-Path $data 'filters\excluded-dir'),'-W') -noText | Out-Null
Run 'exclude-extension' @('-m','1','-s','HASH','-H','-P','tmp','-W') -noText | Out-Null
Run 'allow-extension' @('-m','1','-s','HASH','-H','-x','bin','-W') -noText | Out-Null
Run 'json-only' @('-m','1','-s','HASH','-H','-W') -noText | Out-Null
Run 'json-and-console' @('-m','1','-s','HASH','-H','-W') | Out-Null
Run 'exit-found' @('-m','1','-s','HASH','-H') -noText | Out-Null
Run 'exit-found-ignore' @('-m','1','-s','HASH','-H','-W') -noText | Out-Null
Run 'cache-first' @('-m','1','-s','HASH','-u','-W') -cachePath $cache -noText | Out-Null
Run 'cache-reuse' @('-m','1','-s','HASH','-u','-W') -cachePath $cache -noText | Out-Null
Run 'cache-disabled' @('-m','1','-s','HASH','-H','-W') -cachePath $cache -noText | Out-Null
$records | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $root 'run-matrix.json') -Encoding UTF8
Get-ChildItem $raw -File | Get-FileHash -Algorithm SHA256 | Select-Object Path,Hash | ConvertTo-Json | Set-Content (Join-Path $root 'raw-output-sha256.json') -Encoding UTF8
Write-Host "Generated $($manifest.Count) files; manifest at $(Join-Path $root 'sha256-ground-truth.json')"
Write-Host "Recorded $($records.Count) CLI runs; see $(Join-Path $root 'run-matrix.json')"
