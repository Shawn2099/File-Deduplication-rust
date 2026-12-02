# Run this in a separate window while czkawka is scanning the base folder.
$base = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\data\base'
$end = (Get-Date).AddSeconds(30)
while ((Get-Date) -lt $end) {
    try {
        # append to a file
        Add-Content -LiteralPath (Join-Path $base 'unique-000.txt') -Value 'APPENDED DURING SCAN' -Encoding UTF8
        # truncate a file
        [IO.File]::WriteAllText((Join-Path $base 'unique-001.txt'), 'TRUNCATED', (New-Object System.Text.UTF8Encoding($false)))
        # rename
        $p = Join-Path $base 'unique-002.txt'
        if (Test-Path -LiteralPath $p) { Rename-Item -LiteralPath $p -NewName 'unique-002-renamed.txt' }
        # create new file
        [IO.File]::WriteAllText((Join-Path $base 'created-during-scan.txt'), 'CREATED DURING SCAN', (New-Object System.Text.UTF8Encoding($false)))
    } catch { }
    Start-Sleep -Milliseconds 200
}
Write-Host 'Mutation window finished.'