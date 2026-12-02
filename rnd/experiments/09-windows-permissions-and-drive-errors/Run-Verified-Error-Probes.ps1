$ErrorActionPreference='Stop'
$root='C:\Dedup-Development\experiments\09-windows-permissions-and-drive-errors'
$base=Join-Path $root 'revalidation4';$data=Join-Path $base 'data';$out=Join-Path $base 'raw'
if(Test-Path $base){throw "Refusing to overwrite prior probes: $base"}
New-Item -ItemType Directory -Force $data,$out|Out-Null
$accessible=Join-Path $data 'accessible';$protected=Join-Path $data 'protected'
New-Item -ItemType Directory -Force $accessible,$protected|Out-Null
$text='generated access probe content';[IO.File]::WriteAllText((Join-Path $accessible 'a.txt'),$text);[IO.File]::WriteAllText((Join-Path $accessible 'b.txt'),$text);[IO.File]::WriteAllText((Join-Path $protected 'hidden-copy.txt'),$text)
$exe='C:\Dedup-Development\engine\czkawka_cli.exe';$runs=@();$aclAttempt='not attempted';$aclBackup=$null;$aclChanged=$false
try{
  $aclBackup=Get-Acl -LiteralPath $protected;$aclToApply=Get-Acl -LiteralPath $protected
  $sid=[Security.Principal.WindowsIdentity]::GetCurrent().User
  $deny=New-Object Security.AccessControl.FileSystemAccessRule($sid,'ReadAndExecute','ContainerInherit,ObjectInherit','None','Deny')
  $aclToApply.AddAccessRule($deny);Set-Acl -LiteralPath $protected -AclObject $aclToApply;$aclChanged=$true
  try{$fs=[IO.File]::Open((Join-Path $protected 'hidden-copy.txt'),'Open','Read','ReadWrite');$fs.Dispose();$aclAttempt='deny rule applied but read remained possible'}catch{$aclAttempt='read denied as intended: '+$_.Exception.GetType().Name}
}catch{$aclAttempt='ACL mutation unavailable: '+$_.Exception.Message}
try{
if($aclAttempt -like 'read denied*'){
  $json=Join-Path $out 'acl-protected-root.json';$stdout=Join-Path $out 'acl-protected-root.stdout.txt';$stderr=Join-Path $out 'acl-protected-root.stderr.txt';$args='dup -d "'+$data+'" -m 1 -s HASH -H -N -W -p "'+$json+'"';$psi=New-Object Diagnostics.ProcessStartInfo;$psi.FileName=$exe;$psi.Arguments=$args;$psi.UseShellExecute=$false;$psi.CreateNoWindow=$true;$psi.RedirectStandardOutput=$true;$psi.RedirectStandardError=$true;$psi.EnvironmentVariables['RUST_LOG']='debug';$p=New-Object Diagnostics.Process;$p.StartInfo=$psi;[void]$p.Start();$ot=$p.StandardOutput.ReadToEndAsync();$et=$p.StandardError.ReadToEndAsync();$p.WaitForExit();$o=$ot.Result;$e=$et.Result;Set-Content $stdout $o -Encoding UTF8;Set-Content $stderr $e -Encoding UTF8;$groups=@();try{$j=Get-Content $json -Raw|ConvertFrom-Json;foreach($prop in $j.PSObject.Properties){foreach($g in $prop.Value){$groups+=,@($g)}}}catch{};$runs += [pscustomobject]@{name='acl-protected-root';command="$exe $args";exit_code=$p.ExitCode;json_exists=(Test-Path $json);json_valid=($null -ne $j);group_count=$groups.Count;stdout_bytes=[Text.Encoding]::UTF8.GetByteCount($o);stderr_bytes=[Text.Encoding]::UTF8.GetByteCount($e);stdout_path=$stdout;stderr_path=$stderr}
}
}finally{if($aclChanged -and $null -ne $aclBackup){try{Set-Acl -LiteralPath $protected -AclObject $aclBackup}catch{$aclAttempt+='; ACL restore error: '+$_.Exception.Message}}}
function Invoke-ReadOnlyProbe([string]$name,[string]$dir,[string]$json){$stdout=Join-Path $out ($name+'.stdout.txt');$stderr=Join-Path $out ($name+'.stderr.txt');$args='dup -d "'+$dir+'" -m 1 -s HASH -H -N -W -p "'+$json+'"';$psi=New-Object Diagnostics.ProcessStartInfo;$psi.FileName=$exe;$psi.Arguments=$args;$psi.UseShellExecute=$false;$psi.CreateNoWindow=$true;$psi.RedirectStandardOutput=$true;$psi.RedirectStandardError=$true;$psi.EnvironmentVariables['RUST_LOG']='debug';$p=New-Object Diagnostics.Process;$p.StartInfo=$psi;[void]$p.Start();$ot=$p.StandardOutput.ReadToEndAsync();$et=$p.StandardError.ReadToEndAsync();$p.WaitForExit();$o=$ot.Result;$e=$et.Result;Set-Content $stdout $o -Encoding UTF8;Set-Content $stderr $e -Encoding UTF8;$p.Refresh();$valid=$false;$groups=0;if(Test-Path $json){try{$j=Get-Content $json -Raw|ConvertFrom-Json;$valid=$true;foreach($prop in $j.PSObject.Properties){$groups+=@($prop.Value).Count}}catch{}};return [pscustomobject]@{name=$name;command="$exe $args";exit_code=$p.ExitCode;json_exists=(Test-Path $json);json_valid=$valid;group_count=$groups;stdout_bytes=[Text.Encoding]::UTF8.GetByteCount($o);stderr_bytes=[Text.Encoding]::UTF8.GetByteCount($e);stdout_path=$stdout;stderr_path=$stderr}}
$missing=Join-Path $data 'not-present';$runs+=Invoke-ReadOnlyProbe 'missing-generated-root' $missing (Join-Path $out 'missing-generated-root.json')
$noParent=Join-Path $base 'absent-output-directory\result.json';$runs+=Invoke-ReadOnlyProbe 'unwritable-result-path' $accessible $noParent
$summary=[pscustomobject]@{experiment='09-windows-permissions-and-drive-errors-verified';acl_test=$aclAttempt;runs=$runs;all_generated_data_only=$true;original_acl_changed=$false;interpretation='Record exit status and both streams; exit 0 with an empty JSON object can still accompany a critical diagnostic for a missing scan root.'}
$summary|ConvertTo-Json -Depth 6|Set-Content (Join-Path $base 'metrics.json') -Encoding UTF8
$summary|ConvertTo-Json -Depth 3
