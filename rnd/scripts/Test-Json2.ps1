. 'C:\Dedup-Development\scripts\Common.ps1'
$r = Invoke-CzkawkaScan -Directories 'C:\Dedup-Development\experiments\01-basic-detection\data' -OutJson 'C:\Dedup-Development\results\probe9.json' -CacheDir 'C:\Dedup-Development\logs\_probecache6' -ExtraArgs @('-m','1','-H') -Label 'probe9' -SampleMs 20
Write-Host "built"
foreach ($p in $r.PSObject.Properties) {
    Write-Host ("before {0} ({1})" -f $p.Name, $p.Value.GetType().Name)
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $s = $p.Value | ConvertTo-Json -Depth 12 -Compress
    $sw.Stop()
    Write-Host ("after {0} len={1} ms={2}" -f $p.Name, $s.Length, $sw.ElapsedMilliseconds)
}
