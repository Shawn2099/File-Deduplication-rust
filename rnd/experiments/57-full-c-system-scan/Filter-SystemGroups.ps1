param(
    [Parameter(Mandatory)][string]$InputJson,
    [Parameter(Mandatory)][string]$OutputJson,
    [Parameter(Mandatory)][string]$HostLabel
)

$ErrorActionPreference='Stop'
if(-not(Test-Path -LiteralPath $InputJson -PathType Leaf)){throw "Completed scan JSON not found: $InputJson"}
if(Test-Path -LiteralPath $OutputJson){throw "Filtered output already exists; refusing to overwrite: $OutputJson"}

function Get-ProtectedCategory([string]$Path){
    $p=$Path.TrimEnd('\')
    $roots=@(
        @{prefix='C:\Windows\';category='Windows'},
        @{prefix='C:\Windows.old\';category='Windows.old'},
        @{prefix='C:\Program Files\';category='Program Files'},
        @{prefix='C:\Program Files (x86)\';category='Program Files (x86)'},
        @{prefix='C:\ProgramData\';category='ProgramData'},
        @{prefix='C:\System Volume Information\';category='System Volume Information'},
        @{prefix='C:\$Recycle.Bin\';category='Recycle Bin'},
        @{prefix='C:\Recovery\';category='Recovery'},
        @{prefix='C:\PerfLogs\';category='PerfLogs'},
        @{prefix='C:\Boot\';category='Boot'},
        @{prefix='C:\EFI\';category='EFI'}
    )
    foreach($root in $roots){if($p.StartsWith($root.prefix,[StringComparison]::OrdinalIgnoreCase)){return $root.category}}
    if($p -match '^C:\\Users\\[^\\]+\\AppData\\'){return 'User AppData'}
    if($p -match '^C:\\(pagefile\.sys|hiberfil\.sys|swapfile\.sys|bootmgr|bootnxt)$'){return 'OS root file'}
    if($p -match '^C:\\Documents and Settings\\'){return 'Legacy user-profile junction'}
    return $null
}

$fileBytes=(Get-Item -LiteralPath $InputJson).Length
$rawHash=(Get-FileHash -LiteralPath $InputJson -Algorithm SHA256).Hash.ToLowerInvariant()
$json=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $InputJson -Encoding UTF8 -Raw)
$filtered=[System.Collections.Generic.List[object]]::new()
$allGroupCount=0
$allMemberCount=0
foreach($sizeProp in $json.PSObject.Properties){
    foreach($group in $sizeProp.Value){
        $allGroupCount++
        $allMemberCount+=@($group).Count
        $protected=[System.Collections.Generic.List[object]]::new()
        $windowsCount=0
        foreach($file in $group){
            $category=Get-ProtectedCategory ([string]$file.path)
            if($null -ne $category){
                $protected.Add([pscustomobject]@{path=$file.path;category=$category;size_bytes=[int64]$file.size;modified_date_unix=[int64]$file.modified_date;blake3=$file.hash})
                if($category -eq 'Windows'){$windowsCount++}
            }
        }
        if($protected.Count -gt 0){
            $filtered.Add([pscustomobject]@{
                size_bytes=[int64]$sizeProp.Name
                total_group_members=@($group).Count
                protected_member_count=$protected.Count
                windows_directory_member_count=$windowsCount
                other_protected_member_count=($protected.Count-$windowsCount)
                outside_protected_copy_count=(@($group).Count-$protected.Count)
                contains_windows_directory_path=($windowsCount -gt 0)
                protected_files=@($protected)
            })
        }
    }
}

$summary=[pscustomobject]@{
    host=$HostLabel
    scan_root='C:\'
    engine='Czkawka CLI 12.0.2; HASH/BLAKE3; minimum 1 byte; cache disabled'
    full_scan_json_bytes=[int64]$fileBytes
    full_scan_json_sha256=$rawHash
    total_duplicate_groups_in_scan=$allGroupCount
    total_members_in_scan=$allMemberCount
    groups_with_protected_system_path=$filtered.Count
    groups_with_windows_directory_path=@($filtered|Where-Object contains_windows_directory_path).Count
    protected_group_memberships=(@($filtered|ForEach-Object {$_.protected_member_count}|Measure-Object -Sum).Sum)
    outside_protected_copy_memberships=(@($filtered|ForEach-Object {$_.outside_protected_copy_count}|Measure-Object -Sum).Sum)
    system_groups=@($filtered)
    user_file_paths_in_summary=$false
}
$summary|ConvertTo-Json -Depth 8|Set-Content -LiteralPath $OutputJson -Encoding UTF8
Write-Output ([pscustomobject]@{host=$HostLabel;result_groups=$allGroupCount;result_members=$allMemberCount;protected_groups=$filtered.Count;windows_directory_groups=$summary.groups_with_windows_directory_path;full_json_bytes=$fileBytes;full_json_sha256=$rawHash;filtered_summary=$OutputJson}|ConvertTo-Json -Compress)
