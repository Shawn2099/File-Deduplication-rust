param(
    [Parameter(Mandatory = $true)]
    [string]$ProgressPath
)

$resolvedProgressPath = (Resolve-Path -LiteralPath $ProgressPath).Path
$frames = @('|', '/', '-', '\')
$frameIndex = 0
$Host.UI.RawUI.WindowTitle = 'Czkawka Full-C Scan Progress'

Write-Host "Watching $resolvedProgressPath"
Write-Host 'Close this window to stop watching; the scan will continue.'

Get-Content -LiteralPath $resolvedProgressPath -Tail 1 -Wait | ForEach-Object {
    try {
        $event = $_ | ConvertFrom-Json -ErrorAction Stop
    } catch {
        return
    }

    if ($event.event -eq 'progress') {
        if ($event.is_indeterminate) {
            Write-Progress -Id 1 -Activity 'Czkawka full-C scan' -Completed
            $frame = $frames[$frameIndex % $frames.Count]
            $frameIndex++
            Write-Host -NoNewline ("`r{0} {1} | {2}" -f $frame, $event.stage, $event.label)
            return
        }

        $overall = [Math]::Max(0, [Math]::Min(100, [int]$event.overall_percent))
        $stage = [Math]::Max(0, [Math]::Min(100, [int]$event.stage_percent))
        Write-Progress -Id 0 -Activity 'Czkawka full-C scan' -Status ("Overall {0}%" -f $overall) -PercentComplete $overall
        Write-Progress -Id 1 -ParentId 0 -Activity $event.stage -Status $event.label -PercentComplete $stage
    } elseif ($event.event -eq 'complete') {
        Write-Progress -Id 1 -Activity 'Czkawka full-C scan' -Completed
        Write-Progress -Id 0 -Activity 'Czkawka full-C scan' -Completed
        Write-Host "`nScan ended: $($event.status)"
        Write-Host "Result JSON: $($event.result_file)"
        break
    }
}
