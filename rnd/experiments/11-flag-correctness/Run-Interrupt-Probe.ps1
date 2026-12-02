$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\11-flag-correctness'
$data=Join-Path $root 'interrupt-data'
$raw=Join-Path $root 'raw'
if (Test-Path -LiteralPath $data) { throw "Refusing to overwrite prior generated interrupt data: $data" }
New-Item -ItemType Directory -Force $data,$raw | Out-Null
$seed=Join-Path $data 'seed.bin'
$bytes=New-Object byte[] (4MB)
(New-Object Random(811)).NextBytes($bytes)
[IO.File]::WriteAllBytes($seed,$bytes)
for($i=0;$i -lt 48;$i++){Copy-Item -LiteralPath $seed -Destination (Join-Path $data ("copy-{0:D3}.bin" -f $i))}
$json=Join-Path $raw 'interrupted.json';$stdout=Join-Path $raw 'interrupted.stdout.txt';$stderr=Join-Path $raw 'interrupted.stderr.txt'
if ((Test-Path $json) -or (Test-Path $stdout) -or (Test-Path $stderr)) { throw 'Refusing to overwrite prior interruption evidence.' }
$env:CZKAWKA_CACHE_PATH=Join-Path $root 'interrupt-cache'
$env:RUST_LOG='warn'
$exe='C:\Dedup-Development\engine\czkawka_cli.exe'
$args='dup -d "'+$data+'" -m 1 -s HASH -t BLAKE3 -T 1 -H -p "'+$json+'"'
$sw=[Diagnostics.Stopwatch]::StartNew()
$p=Start-Process -FilePath $exe -ArgumentList $args -PassThru -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr
Start-Sleep -Milliseconds 150
$wasRunning=-not $p.HasExited
if($wasRunning){$p.Kill();$p.WaitForExit()}
$sw.Stop()
$parse='absent';$length=0
if(Test-Path $json){$length=(Get-Item $json).Length;try{Get-Content $json -Raw|ConvertFrom-Json|Out-Null;$parse='valid'}catch{$parse='invalid'} }
$record=[pscustomobject]@{command="$exe $args";files=(Get-ChildItem $data -File).Count;total_bytes=((Get-ChildItem $data -File|Measure-Object Length -Sum).Sum);kill_delay_ms=150;process_was_running_at_kill=$wasRunning;exit_code=try{$p.ExitCode}catch{$null};wall_seconds=[Math]::Round($sw.Elapsed.TotalSeconds,3);json_state=$parse;json_bytes=$length;stdout_bytes=(Get-Item $stdout).Length;stderr_bytes=(Get-Item $stderr).Length;data_root=$data}
$record|ConvertTo-Json|Set-Content (Join-Path $root 'interrupt-probe.json') -Encoding UTF8
$record|ConvertTo-Json -Depth 4
