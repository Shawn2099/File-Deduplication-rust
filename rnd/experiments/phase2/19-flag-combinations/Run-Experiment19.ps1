param(
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)

$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: do not execute before all experiment harnesses are built and the user authorizes running them.'}
$root=$PSScriptRoot
$data=Join-Path $root 'data'
$rootA=Join-Path $data 'RootA'
$rootB=Join-Path $data 'RootB'
$tag=Get-Date -Format 'yyyyMMdd-HHmmss'
$runs=Join-Path $root (Join-Path 'runs' $tag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Executable missing: $Binary"}
if(Test-Path -LiteralPath $data){throw "Fixture exists; refusing overwrite: $data"}
if(Test-Path -LiteralPath $runs){throw "Run output exists; refusing overwrite: $runs"}
New-Item -ItemType Directory -Path $rootA,$rootB,$runs,(Join-Path $runs 'cache') -Force|Out-Null

$help=& $Binary dup --help 2>&1|Out-String
foreach($option in @('--directories','--not-recursive','--excluded-directories','--excluded-items','--allowed-extensions','--excluded-extensions','--compact-file-to-save','--pretty-file-to-save','--file-to-save','--disable-cache')){
    if($help -notmatch [regex]::Escape($option)){throw "Installed dup --help lacks $option; stop before running."}
}

function New-Bytes([int]$Seed,[int]$Length=8192){$b=New-Object byte[] $Length;$r=New-Object System.Random($Seed);$r.NextBytes($b);return ,$b}
function Write-Pair([string]$RelativeA,[string]$RelativeB,[int]$Seed,[int]$Length=8192){
    $bytes=New-Bytes $Seed $Length
    foreach($rel in @($RelativeA,$RelativeB)){$p=Join-Path $data $rel;New-Item -ItemType Directory -Path (Split-Path -Parent $p) -Force|Out-Null;[IO.File]::WriteAllBytes($p,$bytes)}
}
function Get-Manifest {
    return ,@(Get-ChildItem -LiteralPath $data -Recurse -Force -File|ForEach-Object{[pscustomobject]@{path=[IO.Path]::GetFullPath($_.FullName).ToLowerInvariant();size=[int64]$_.Length;extension=$_.Extension.ToLowerInvariant();sha256=(Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})
}
function Get-Expected([object[]]$Manifest,[string]$Case){
    $eligible=@($Manifest|Where-Object{
        $ok=$true
        if($Case -in @('filtered','nonrecursive')){
            if($_.path -match '\\excluded-dir\\' -or $_.extension -eq '.tmp' -or $_.path -match '\\wildcard\\'){$ok=$false}
        }
        if($Case -eq 'filtered' -and $_.extension -ne '.bin'){$ok=$false}
        if($Case -eq 'nonrecursive'){
            $parent=Split-Path -Parent $_.path
            if($parent -notin @($rootA.ToLowerInvariant(),$rootB.ToLowerInvariant())){$ok=$false}
        }
        $ok
    })
    $keys=@()
    foreach($g in @($eligible|Group-Object sha256|Where-Object{$_.Count -gt 1})){$keys+=(@($g.Group.path|Sort-Object)-join '|')}
    return ,$keys
}
function Get-JsonMembership([string]$Path,[string]$Name){
    if(-not(Test-Path -LiteralPath $Path -PathType Leaf)){throw "$Name missing JSON output: $Path"}
    $json=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $Path -Encoding UTF8 -Raw)
    $keys=@()
    foreach($prop in $json.PSObject.Properties){foreach($group in $prop.Value){
        $paths=@($group|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object)
        if($paths.Count -lt 2){throw "$Name returned a singleton group."}
        if(@($paths|Select-Object -Unique).Count -ne $paths.Count){throw "$Name returned a repeated path in one group."}
        $hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw "$Name returned a missing or inconsistent BLAKE3 value."}
        foreach($file in $group){if(-not(Test-Path -LiteralPath $file.path -PathType Leaf)){throw "$Name returned a missing path."};if([int64](Get-Item $file.path).Length -ne [int64]$file.size -or [int64]$file.size -ne [int64]$prop.Name){throw "$Name returned a size mismatch."}}
        $keys+=($paths-join '|')
    }}
    if(@($keys|Select-Object -Unique).Count -ne $keys.Count){throw "$Name returned a duplicate group more than once."}
    return ,$keys
}
function Run-Combination([string]$Name,[string]$Case,[object[]]$ExtraArgs,[switch]$AllOutputs){
    $dir=Join-Path $runs $Name;New-Item -ItemType Directory -Path $dir -Force|Out-Null
    $compact=Join-Path $dir 'compact.json';$pretty=Join-Path $dir 'pretty.json';$human=Join-Path $dir 'human.txt'
    $engineArgs=@('dup','-d',$rootA,'-d',$rootB,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-N','-W')
    $engineArgs+=@($ExtraArgs)
    $engineArgs+=@('-C',$compact)
    if($AllOutputs){$engineArgs+=@('-p',$pretty,'-f',$human)}
    $old=$env:CZKAWKA_CACHE_PATH;$env:CZKAWKA_CACHE_PATH=Join-Path $runs 'cache'
    try{& $Binary @engineArgs 1> (Join-Path $dir 'stdout.txt') 2> (Join-Path $dir 'stderr.txt');$code=$LASTEXITCODE}
    finally{$env:CZKAWKA_CACHE_PATH=$old}
    if($code -ne 0){throw "$Name exit code $code."}
    foreach($path in @($compact)){if(-not(Test-Path -LiteralPath $path -PathType Leaf)){throw "$Name missing JSON output."}}
    if($AllOutputs -and (-not(Test-Path $pretty) -or -not(Test-Path $human))){throw "$Name did not create all requested output formats."}
    $actual=Get-JsonMembership $compact "$Name compact"
    $manifest=Get-Manifest;$manifest|ConvertTo-Json -Depth 4|Set-Content (Join-Path $dir 'sha256-manifest.json') -Encoding UTF8
    $expected=Get-Expected $manifest $Case
    $missing=@($expected|Where-Object{$_ -notin $actual});$extra=@($actual|Where-Object{$_ -notin $expected})
    if($missing.Count -or $extra.Count){throw "$Name membership mismatch: missing=$($missing.Count), extra=$($extra.Count)"}
    if($AllOutputs){
        $prettyKeys=Get-JsonMembership $pretty "$Name pretty"
        $pmissing=@($expected|Where-Object{$_ -notin $prettyKeys});$pextra=@($prettyKeys|Where-Object{$_ -notin $expected})
        if($pmissing.Count -or $pextra.Count){throw "$Name pretty JSON membership mismatch: missing=$($pmissing.Count), extra=$($pextra.Count)"}
        $humanText=[IO.File]::ReadAllText($human,[Text.Encoding]::UTF8)
        foreach($path in $expected){foreach($member in ($path -split '\|')){if($humanText.IndexOf($member,[StringComparison]::OrdinalIgnoreCase) -lt 0){throw "$Name formatted text omitted $member"}}}
    }
    $stdoutPath=Join-Path $dir 'stdout.txt';$stdoutText=Get-Content -LiteralPath $stdoutPath -Raw -ErrorAction SilentlyContinue
    if($stdoutText){foreach($key in $expected){foreach($member in ($key -split '\|')){if($stdoutText.IndexOf($member,[StringComparison]::OrdinalIgnoreCase) -ge 0){throw "$Name -N output unexpectedly printed result path $member"}}}}
    [pscustomobject]@{name=$Name;arguments=$engineArgs;exit_code=$code;expected_groups=$expected.Count;actual_groups=$actual.Count;membership_match=$true;all_outputs=$AllOutputs.IsPresent;compact_bytes=(Get-Item $compact).Length;compact_sha256=(Get-FileHash $compact -Algorithm SHA256).Hash.ToLowerInvariant();pretty_bytes=if($AllOutputs){(Get-Item $pretty).Length}else{$null};human_bytes=if($AllOutputs){(Get-Item $human).Length}else{$null};stdout_path=$stdoutPath;stderr_path=(Join-Path $dir 'stderr.txt')}
}

# Exact contents are generated once, then each combination is evaluated against the same manifest.
Write-Pair 'RootA\top-a.bin' 'RootB\top-b.bin' 19001
Write-Pair 'RootA\nested\rec-a.bin' 'RootB\nested\rec-b.bin' 19002
Write-Pair 'RootA\excluded-dir\skip-a.bin' 'RootB\excluded-dir\skip-b.bin' 19003
Write-Pair 'RootA\files\temp-a.tmp' 'RootB\files\temp-b.tmp' 19004
Write-Pair 'RootA\wildcard\bucket\wild-a.bin' 'RootB\wildcard\bucket\wild-b.bin' 19005
Write-Pair 'RootA\keep\allow-a.bin' 'RootB\keep\allow-b.bin' 19006
Write-Pair 'RootA\files\text-a.txt' 'RootB\files\text-b.txt' 19007

$records=[System.Collections.Generic.List[object]]::new()
$records.Add((Run-Combination 'multi-root-all-output-formats' 'baseline' @() -AllOutputs))
$filterArgs=@('-e',(Join-Path $rootA 'excluded-dir'),'-e',(Join-Path $rootB 'excluded-dir'),'-P','tmp','-x','bin','-E','*/wildcard/*')
$records.Add((Run-Combination 'multi-root-combined-exclusions' 'filtered' $filterArgs))
$records.Add((Run-Combination 'nonrecursive-plus-extension-exclusion' 'nonrecursive' @('-R','-P','tmp')))
$summary=[pscustomobject]@{experiment='phase2-item19-combined-flags';file_count=@(Get-ChildItem -LiteralPath $data -Recurse -File).Count;binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash;results=$records;result='PASS'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Completed $($records.Count) membership-verified flag combinations. Evidence: $runs"
