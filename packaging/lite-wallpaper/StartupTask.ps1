# Task Scheduler COM only. The action is the installed runtime, never PowerShell.
$liteTaskName='Lite Wallpaper Startup'
$liteTaskSource='LiteWallpaper/Startup/v1'
$liteRunKey='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Get-LiteTaskStore {
 $service=New-Object -ComObject 'Schedule.Service';$service.Connect()
 return @{service=$service;folder=$service.GetFolder('\');sid=[Security.Principal.WindowsIdentity]::GetCurrent().User.Value}
}
function Get-LiteTask($store) {
 try{return $store.folder.GetTask($liteTaskName)}catch{
  $code=$_.Exception.GetBaseException().HResult
  if($code -eq -2147024894 -or $code -eq -2147024893){return $null};throw
 }
}
function Test-LiteTaskOwned($task,$store) {
 if(-not(Test-LiteTaskUser $task.Definition.Principal.UserId $store.sid)){return $false}
 $src=[string]$task.Definition.RegistrationInfo.Source
 if($src -ceq $liteTaskSource){return $true}
 if(-not [string]::IsNullOrWhiteSpace($src) -or $task.Definition.Actions.Count -ne 1){return $false}
 $act=$task.Definition.Actions.Item(1)
 if($act.Type -ne 0){return $false}
 $file=[IO.Path]::GetFileName(([string]$act.Path).Trim().Trim('"'))
 return ($file -iin @('LiteWallpaper.Runtime.exe','LiteWallpaperRuntime.exe','QuietWall.Runtime.exe','quietwall-runtime.exe')) -and (([string]$act.Arguments).Trim() -ieq '--autostart')
}
function Test-LiteTaskUser([string]$User,[string]$Sid) {
 $User=$User.Trim();$Sid=$Sid.Trim()
 if(-not $User -or -not $Sid){return $false}
 if($User -ieq $Sid){return $true}
 $names=@($User)
 if($User.StartsWith('.\')){$bare=$User.Substring(2);$names+=$bare;if($env:USERDOMAIN){$names+="$env:USERDOMAIN\$bare"};if($env:COMPUTERNAME){$names+="$env:COMPUTERNAME\$bare"}}
 elseif($User -notmatch '[\\@]'){
  if($env:USERDOMAIN){$names+="$env:USERDOMAIN\$User"}
  if($env:COMPUTERNAME){$names+="$env:COMPUTERNAME\$User"}
 }
 foreach($name in $names){
  $resolved=$null
  try{$resolved=[Security.Principal.NTAccount]::new($name).Translate([Security.Principal.SecurityIdentifier]).Value}catch{}
  if($resolved -ieq $Sid){return $true}
 }
 $currentSid=$null;$currentName=$null
 try{$id=[Security.Principal.WindowsIdentity]::GetCurrent();$currentSid=$id.User.Value;$currentName=$id.Name}catch{}
 if($currentSid -and ($Sid -ieq $currentSid)){
  if($currentName -and ($User -ieq $currentName)){return $true}
  if($env:USERNAME){
   if($User -ieq $env:USERNAME -or $User -ieq ".\$env:USERNAME"){return $true}
   if($env:USERDOMAIN -and ($User -ieq "$env:USERDOMAIN\$env:USERNAME")){return $true}
   if($env:COMPUTERNAME -and ($User -ieq "$env:COMPUTERNAME\$env:USERNAME")){return $true}
  }
 }
 return $false
}
function Get-LiteLegacyRuns {
 $entries=@()
 $values=Get-ItemProperty -LiteralPath $liteRunKey -ErrorAction SilentlyContinue
 foreach($name in @('Lite Wallpaper','LiteWallpaper','QuietWall')){
  $property=if($values){$values.PSObject.Properties[$name]}else{$null}
  $command=if($property){$property.Value}else{$null}
  if(-not $command -or $command -notmatch '(?i)^(".*"|[^"].*) --autostart\s*$'){continue}
  $path=$Matches[1].Trim('"');$file=[IO.Path]::GetFileName($path)
  if($file -iin @('LiteWallpaper.Runtime.exe','LiteWallpaperRuntime.exe','QuietWall.Runtime.exe','quietwall-runtime.exe')){$entries+=@{name=$name;path=$path;command=$command}}
 }
 return $entries
}
function Get-LiteStartupEnabled {
 $store=Get-LiteTaskStore;$task=Get-LiteTask $store
 return ($task -and (Test-LiteTaskOwned $task $store) -and $task.Enabled) -or @(Get-LiteLegacyRuns).Count -gt 0
}
function Set-LiteStartupTask([string]$RuntimePath) {
 $path=[IO.Path]::GetFullPath($RuntimePath)
 if(-not(Test-Path -LiteralPath $path -PathType Leaf) -or $path.StartsWith('\\') -or $path.Contains('"')){throw 'Local installed runtime path required'}
 $store=Get-LiteTaskStore;$prior=Get-LiteTask $store
 if($prior -and -not(Test-LiteTaskOwned $prior $store)){throw 'Startup task name belongs to another user/application'}
 $definition=$store.service.NewTask(0)
 $definition.RegistrationInfo.Source=$liteTaskSource
 $definition.RegistrationInfo.Description='Start the native wallpaper runtime at this user''s logon; no UI or helper.'
 $definition.Principal.UserId=$store.sid;$definition.Principal.LogonType=3;$definition.Principal.RunLevel=0
 $settings=$definition.Settings;$settings.Enabled=$true;$settings.StartWhenAvailable=$true
 $settings.DisallowStartIfOnBatteries=$false;$settings.StopIfGoingOnBatteries=$false
 $settings.RunOnlyIfIdle=$false;$settings.RunOnlyIfNetworkAvailable=$false
 $settings.ExecutionTimeLimit='PT0S';$settings.AllowHardTerminate=$false;$settings.MultipleInstances=2;$settings.Priority=4
 $trigger=$definition.Triggers.Create(9);$trigger.UserId=$store.sid;$trigger.Delay='PT0S'
 $action=$definition.Actions.Create(0);$action.Path=$path;$action.Arguments='--autostart';$action.WorkingDirectory=Split-Path $path
 $registered=$store.folder.RegisterTaskDefinition($liteTaskName,$definition,6,$store.sid,$null,3,$null)
 $verified=$registered.Definition
 if(-not(Test-LiteTaskOwned $registered $store) -or -not $registered.Enabled -or $verified.Principal.LogonType -ne 3 -or $verified.Principal.RunLevel -ne 0 -or $verified.Triggers.Count -ne 1 -or $verified.Triggers.Item(1).Type -ne 9 -or -not(Test-LiteTaskUser $verified.Triggers.Item(1).UserId $store.sid) -or ($verified.Triggers.Item(1).Delay -and $verified.Triggers.Item(1).Delay -cne 'PT0S') -or $verified.Actions.Count -ne 1 -or ([string]$verified.Actions.Item(1).Path).Trim().Trim('"') -ine $path -or ([string]$verified.Actions.Item(1).Arguments).Trim() -ine '--autostart' -or $verified.Settings.ExecutionTimeLimit -cne 'PT0S' -or $verified.Settings.DisallowStartIfOnBatteries -or $verified.Settings.StopIfGoingOnBatteries){throw 'Startup task verification failed'}
 # Migrate only recognized product commands, after the task is verified.
 foreach($entry in Get-LiteLegacyRuns){Remove-ItemProperty -LiteralPath $liteRunKey -Name $entry.name}
}
function Remove-LiteStartupTask([string]$ExpectedRuntimePath='') {
 $store=Get-LiteTaskStore;$task=Get-LiteTask $store
 if($task -and (Test-LiteTaskOwned $task $store)){
  if(-not $ExpectedRuntimePath -or ($task.Definition.Actions.Count -eq 1 -and $task.Definition.Actions.Item(1).Path.Trim('"') -ieq [IO.Path]::GetFullPath($ExpectedRuntimePath))){$store.folder.DeleteTask($liteTaskName,0)}
 }
 foreach($entry in Get-LiteLegacyRuns){if(-not $ExpectedRuntimePath -or $entry.path -ieq [IO.Path]::GetFullPath($ExpectedRuntimePath)){Remove-ItemProperty -LiteralPath $liteRunKey -Name $entry.name}}
}
