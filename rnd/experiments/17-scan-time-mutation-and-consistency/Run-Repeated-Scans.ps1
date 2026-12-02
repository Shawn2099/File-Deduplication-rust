# Runs czkawka multiple times and compares group counts.
$exe = 'C:\Dedup-Development\engine\czkawka_cli.exe'
$base = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\data\base'
$outDir = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\runs'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$counts = @()
for ($i = 1; $i -le 5; $i++) {
    $json = Join-Path $outDir ("run-$i.json")
    $args = "dup -d `"$base`" -m 1 -s HASH -t BLAKE3 -H -N -W -p `"$json`""
    & $exe $args.Split(' ') 2>&1 | Out-Null
    $obj = Get-Content $json -Raw | ConvertFrom-Json
    $groups = 0
    foreach ($prop in $obj.PSObject.Properties) { $groups += @($prop.Value).Count }
    $counts += $groups
    Write-Host "Run $i groups=$groups"
}
Write-Host ("Counts: " + ($counts -join ', '))
if (($counts | Sort-Object -Unique).Count -eq 1) { Write-Host 'CONSISTENT' } else { Write-Host 'INCONSISTENT' }