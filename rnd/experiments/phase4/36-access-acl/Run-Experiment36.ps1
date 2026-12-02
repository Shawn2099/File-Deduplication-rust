param(
    [ValidateSet('Prepare','Scan')][string]$Mode='Prepare',
    [string]$FixtureRoot='C:\ProgramData\Dedup-Experiment36',
    [string]$RunId,
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: finish all harnesses and obtain user authorization before running.'}
if($Mode -eq 'Scan' -and -not $RunId){throw 'Supply the RunId printed by Prepare when using Scan.'}
if($RunId -and $RunId -notmatch '^[A-Za-z0-9-]{8,64}$'){throw 'RunId may contain only letters, digits, and hyphens.'}
$FixtureRoot=[IO.Path]::GetFullPath($FixtureRoot)
$runPath=Join-Path $FixtureRoot $RunId
$statePath=Join-Path $runPath 'fixture-state.json'

function Test-AdminToken {
    $identity=[Security.Principal.WindowsIdentity]::GetCurrent()
    $principal=New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
function Save-Json($Object,[string]$Path) {
    $Object | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $Path -Encoding UTF8
}
function Assert-Engine {
    if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"}
    $help=& $Binary dup --help 2>&1 | Out-String
    foreach($flag in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--compact-file-to-save','--ignore-error-code-on-found')){
        if($help -notmatch [regex]::Escape($flag)){throw "Installed help lacks $flag"}
    }
}
function Read-Groups([string]$JsonPath) {
    if(-not(Test-Path -LiteralPath $JsonPath)){return @()}
    $obj=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $JsonPath -Raw -Encoding UTF8)
    $groups=@()
    foreach($prop in $obj.PSObject.Properties){foreach($group in $prop.Value){
        $paths=@($group | ForEach-Object {[IO.Path]::GetFullPath($_.path).ToLowerInvariant()} | Sort-Object)
        if($paths.Count -lt 2 -or @($paths | Select-Object -Unique).Count -ne $paths.Count){throw 'JSON contains a singleton or duplicate path.'}
        $hashes=@($group | ForEach-Object {([string]$_.hash).ToLowerInvariant()} | Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw 'JSON contains an invalid or inconsistent BLAKE3 value.'}
        foreach($entry in $group){
            if([int64]$entry.size -ne [int64]$prop.Name){throw 'JSON group-size key does not match member size.'}
            if(-not(Test-Path -LiteralPath $entry.path -PathType Leaf)){throw "Result path is not readable/existing in this token: $($entry.path)"}
            if([int64](Get-Item -LiteralPath $entry.path).Length -ne [int64]$entry.size){throw "Result file size mismatch: $($entry.path)"}
        }
        $groups+=($paths -join '|')
    }}
    return @($groups | Sort-Object)
}

if($Mode -eq 'Prepare'){
    if(-not(Test-AdminToken)){throw 'Prepare must run in an elevated PowerShell session to create the Administrators-only ACL fixture.'}
    if(Test-Path -LiteralPath $FixtureRoot){throw "Fixture root already exists; refusing to overwrite or alter it: $FixtureRoot"}
    New-Item -ItemType Directory -Path $FixtureRoot | Out-Null
    $id=[guid]::NewGuid().ToString()
    $runPath=Join-Path $FixtureRoot $id
    $open=Join-Path $runPath 'standard-readable'
    $admin=Join-Path $runPath 'administrators-only'
    New-Item -ItemType Directory -Path $open,$admin -Force | Out-Null
    $users='BUILTIN\Users';$admins='BUILTIN\Administrators';$system='NT AUTHORITY\SYSTEM'
    & icacls.exe $runPath /inheritance:r /grant:r "$admins`:(OI)(CI)F" "$system`:(OI)(CI)F" "$users`:(OI)(CI)RX" | Out-Null
    if($LASTEXITCODE -ne 0){throw 'Could not set Users-readable fixture-root ACL.'}
    & icacls.exe $admin /inheritance:r /grant:r "$admins`:(OI)(CI)F" "$system`:(OI)(CI)F" | Out-Null
    if($LASTEXITCODE -ne 0){throw 'Could not set Administrators-only ACL.'}
    $payload=New-Object byte[] 131072
    $rng=New-Object System.Random(360036);$rng.NextBytes($payload)
    $pairs=@(
        @{Scope='standard-readable';A='A\standard-a.bin';B='B\standard-b.bin'},
        @{Scope='administrators-only';A='A\admin-a.bin';B='B\admin-b.bin'}
    )
    $expected=[ordered]@{}
    foreach($pair in $pairs){
        $scopeRoot=Join-Path $runPath $pair.Scope
        $a=Join-Path $scopeRoot $pair.A;$b=Join-Path $scopeRoot $pair.B
        New-Item -ItemType Directory -Path (Split-Path -Parent $a),(Split-Path -Parent $b) -Force | Out-Null
        [IO.File]::WriteAllBytes($a,$payload);[IO.File]::WriteAllBytes($b,$payload)
        $ha=(Get-FileHash -LiteralPath $a -Algorithm SHA256).Hash.ToLowerInvariant()
        $hb=(Get-FileHash -LiteralPath $b -Algorithm SHA256).Hash.ToLowerInvariant()
        if($ha -ne $hb){throw 'Generated fixture SHA-256 mismatch.'}
        $expected[$pair.Scope]=@(@($a,$b) | ForEach-Object {[IO.Path]::GetFullPath($_).ToLowerInvariant()} | Sort-Object) -join '|'
    }
    $state=[ordered]@{experiment='phase4-item36-access-acl';run_id=$id;fixture_root=$runPath;created_utc=[DateTime]::UtcNow.ToString('o');creator=[Security.Principal.WindowsIdentity]::GetCurrent().Name;creator_elevated=(Test-AdminToken);fixture_sha256=(Get-FileHash -LiteralPath (Join-Path $runPath 'standard-readable\A\standard-a.bin') -Algorithm SHA256).Hash.ToLowerInvariant();expected_groups_by_scope=$expected;acl_commands=@('Users: read and execute on root and standard-readable subtree','Administrators: full control on root and administrators-only subtree','SYSTEM: full control');destructive_flags_used=$false}
    Save-Json $state $statePath
    Write-Output "Prepared generated ACL fixture. RunId=$id"
    Write-Output "Then run Scan once in a normal PowerShell session and once in an elevated session, using -RunId '$id'. Do not remove the fixture until both runs are reviewed."
    exit 0
}

Assert-Engine
if(-not(Test-Path -LiteralPath $statePath -PathType Leaf)){throw "Fixture state manifest missing: $statePath"}
$state=Get-Content -LiteralPath $statePath -Raw -Encoding UTF8 | ConvertFrom-Json
if($state.run_id -ne $RunId -or [IO.Path]::GetFullPath($state.fixture_root) -ne $runPath){throw 'RunId/state manifest mismatch.'}
if(-not(Test-Path -LiteralPath (Join-Path $runPath 'standard-readable\A\standard-a.bin') -PathType Leaf)){throw 'Readable control fixture is missing or inaccessible; do not classify this token.'}
$label=if(Test-AdminToken){'elevated'}else{'standard'}
$evidence=Join-Path $env:TEMP ("Dedup-Experiment36-"+$RunId+'-'+$label+'-'+(Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Path $evidence | Out-Null
$json=Join-Path $evidence 'results.json'
$args=@('dup','-d',$runPath,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-C',$json,'-N','-W')
$old=$env:CZKAWKA_CACHE_PATH;$env:CZKAWKA_CACHE_PATH=Join-Path $evidence 'cache'
$watch=[Diagnostics.Stopwatch]::StartNew()
try{& $Binary @args 1> (Join-Path $evidence 'stdout.txt') 2> (Join-Path $evidence 'stderr.txt');$code=$LASTEXITCODE}
finally{$watch.Stop();$env:CZKAWKA_CACHE_PATH=$old}
$actual=Read-Groups $json
$expected=@($state.expected_groups_by_scope.'standard-readable')
if($label -eq 'elevated'){$expected+=@($state.expected_groups_by_scope.'administrators-only')}
$expected=@($expected | Sort-Object)
$membershipMatch=(@($actual)-join "`n") -ceq (@($expected)-join "`n")
$restrictedFile=Join-Path $runPath 'administrators-only\A\admin-a.bin';$restrictedReadable=$false;$restrictedReadError=$null
try{[void](Get-FileHash -LiteralPath $restrictedFile -Algorithm SHA256 -ErrorAction Stop);$restrictedReadable=$true}catch{$restrictedReadError=$_.Exception.Message}
$accessExpectation=if($label -eq 'elevated'){$restrictedReadable}else{-not $restrictedReadable}
$summary=[ordered]@{experiment='phase4-item36-access-acl';run_id=$RunId;token_class=$label;identity=[Security.Principal.WindowsIdentity]::GetCurrent().Name;identity_sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value;evidence_directory=$evidence;fixture_root=$runPath;binary=[IO.Path]::GetFullPath($Binary);binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();arguments=$args;exit_code=$code;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3);expected_groups=$expected;actual_groups=$actual;membership_match=$membershipMatch;restricted_file_readable_before_scan=$restrictedReadable;restricted_file_access_error=$restrictedReadError;access_expectation_match=$accessExpectation;json_valid=(Test-Path -LiteralPath $json);json_path=$json;json_bytes=if(Test-Path $json){(Get-Item $json).Length}else{0};json_sha256=if(Test-Path $json){(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant()}else{$null};stdout=(Join-Path $evidence 'stdout.txt');stderr=(Join-Path $evidence 'stderr.txt');result=if($code -eq 0 -and $membershipMatch -and $accessExpectation){'PASS'}else{'INCOMPLETE_OR_MISMATCH'};destructive_flags_used=$false}
Save-Json $summary (Join-Path $evidence 'summary.json')
Write-Output "ACL scan $label`: $($summary.result). Review stdout/stderr for access-denied diagnostics; evidence: $evidence"
