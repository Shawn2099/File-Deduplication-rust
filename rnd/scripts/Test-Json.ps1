. 'C:\Dedup-Development\scripts\Common.ps1'
$r = Invoke-CzkawkaScan -Directories 'C:\Dedup-Development\experiments\01-basic-detection\data' -OutJson 'C:\Dedup-Development\results\probe8.json' -CacheDir 'C:\Dedup-Development\logs\_probecache5' -ExtraArgs @('-m','1','-H') -Label 'probe8' -SampleMs 20
$groups = @(Get-CzkawkaGroups -JsonPath $r.json_path)
$summary = [pscustomobject]@{
    experiment = 'x'
    scan = $r
    groups = $groups
    group_count = $groups.Count
}
Write-Host "built"
foreach ($p in $summary.PSObject.Properties) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    try {
        $s = $p.Value | ConvertTo-Json -Depth 12 -Compress
        $len = $s.Length
    } catch {
        $len = -1
    }
    $sw.Stop()
    Write-Host ("prop={0} type={1} len={2} ms={3}" -f $p.Name, $p.Value.GetType().Name, $len, $sw.ElapsedMilliseconds)
}
Write-Host "full"
$sw = [Diagnostics.Stopwatch]::StartNew()
$full = $summary | ConvertTo-Json -Depth 12
$sw.Stop()
Write-Host ("full len={0} ms={1}" -f $full.Length, $sw.ElapsedMilliseconds)
