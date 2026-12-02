# Computes independent SHA-256 duplicate groups for the base folder.
$base = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\data\base'
$files = Get-ChildItem -LiteralPath $base -Recurse -File
$map = @{}
foreach ($f in $files) {
    $h = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    if (-not $map.ContainsKey($h)) { $map[$h] = @() }
    $map[$h] += $f.FullName
}
$groups = $map.GetEnumerator() | Where-Object { $_.Value.Count -gt 1 } | ForEach-Object {
    [pscustomobject]@{ sha256 = $_.Key; count = $_.Value.Count; paths = $_.Value }
}
$groups | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path (Split-Path $base -Parent) 'sha256-ground-truth.json') -Encoding UTF8
Write-Host "SHA-256 duplicate groups: $($groups.Count)"