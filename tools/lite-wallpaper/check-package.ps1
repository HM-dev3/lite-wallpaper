param(
    [Parameter(Mandatory=$true)][string]$PackageZip,
    [string]$SetupExe='',
    [string]$ExpectVersion='',
    [string]$ExpectCommit='',
    [switch]$Json
)
$ErrorActionPreference='Stop'
$failures=New-Object System.Collections.Generic.List[string]
function Check([bool]$condition,[string]$message){if(-not $condition){$script:failures.Add($message)}}
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Get-PayloadManifest([IO.Compression.ZipArchive]$archive) {
    $entries=@($archive.Entries|Where-Object {$_.Name})
    $roots=@($entries|ForEach-Object {
        $parts=@($_.FullName.Replace('\','/').Split('/')|Where-Object {$_})
        if($parts.Count -eq 2 -and $parts[1] -ieq 'package.json'){$parts[0]}
        elseif($parts.Count -eq 1 -and $parts[0] -ieq 'package.json'){''}
    }|Sort-Object -Unique)
    return @{entries=$entries;roots=$roots}
}
function Get-EntryText($archive,$path) {
    $entry=$archive.GetEntry($path); if(-not $entry){return $null}
    $reader=[IO.StreamReader]::new($entry.Open()); try{return $reader.ReadToEnd()}finally{$reader.Dispose()}
}
function Get-ManifestSummary([IO.Compression.ZipArchive]$archive,[string]$expectedCommit,[string]$expectedVersion,[System.Collections.Generic.List[string]]$failures) {
    $found=Get-PayloadManifest $archive
    if($found.roots.Count -ne 1){$failures.Add("Exactly one archive root containing package.json is required; found $($found.roots.Count)");return $null}
    $root=$found.roots[0];$prefix=if($root){$root+'/'}else{''}
    $manifestText=Get-EntryText $archive ($prefix+'package.json')
    if(-not $manifestText){$failures.Add('package.json missing at the archive root');return $null}
    $manifest=$manifestText|ConvertFrom-Json
    if($manifest.product -cne 'Lite Wallpaper'){$failures.Add("Unexpected product '$($manifest.product)'")}
    if($manifest.fault_hooks){$failures.Add('Production package must not enable fault hooks')}
    if($manifest.commit -notmatch '^[a-f0-9]{40}$'){$failures.Add("Invalid commit '$($manifest.commit)'")}
    if($manifest.PSObject.Properties['package_root'] -and $manifest.package_root -cne $root){$failures.Add("Archive root '$root' does not match manifest package_root '$($manifest.package_root)'")}
    if($expectedCommit -and $manifest.commit -ne $expectedCommit){$failures.Add("Commit mismatch: $($manifest.commit) != $expectedCommit")}
    if($expectedVersion -and $manifest.version -cne $expectedVersion){$failures.Add("Version mismatch: $($manifest.version) != $expectedVersion")}
    $expectedEntries=@(@($manifest.files.name)+@('package.json')|ForEach-Object {$prefix+$_})
    $extra=@(Compare-Object $expectedEntries @($found.entries|ForEach-Object {$_.FullName.Replace('\','/')}))
    if($extra.Count){$failures.Add("ZIP contents do not match the payload allowlist: $($extra -join ', ')")}
    $forbiddenScripts=@($found.entries|Where-Object {[IO.Path]::GetExtension($_.Name) -iin @('.cmd','.bat','.ps1','.vbs','.js','.hta')})
    if($forbiddenScripts.Count){$failures.Add("Package must be script-free; found: $(($forbiddenScripts|ForEach-Object {$_.Name}) -join ', ')")}
    foreach($file in $manifest.files){
        if([IO.Path]::GetFileName($file.name) -ne $file.name){$failures.Add("Invalid manifest file name '$($file.name)'");continue}
        $entry=$archive.GetEntry($prefix+$file.name)
        if(-not $entry){$failures.Add("Payload file missing from the archive: $($file.name)");continue}
        $stream=$entry.Open()
        try{$sha=[Security.Cryptography.SHA256]::Create();try{$hash=([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-','')}finally{$sha.Dispose()}}finally{$stream.Dispose()}
        if($hash -ne $file.sha256){$failures.Add("Payload hash mismatch in the archive: $($file.name)")}
        if($entry.Length -ne $file.bytes){$failures.Add("Payload size mismatch in the archive: $($file.name)")}
    }
    return [ordered]@{root=$root;manifest=$manifest;entries=$found.entries}
}
function Get-EmbeddedPayload([string]$setup) {
    # Reads the ZIP payload embedded by `csc /resource` straight out of the PE image.
    # It walks the CLR header's resource segment to the ZIP local-file-header signature and
    # sizes the stream from its own end-of-central-directory record, so the check needs no
    # assembly load: it works for any executable bitness and never executes the installer.
    $bytes=[IO.File]::ReadAllBytes($setup)
    if($bytes.Length -lt 0x100){throw 'Setup image is too small to be a PE file'}
    $lfanew=[BitConverter]::ToInt32($bytes,0x3C)
    if($lfanew -lt 0 -or [BitConverter]::ToUInt32($bytes,$lfanew) -ne 0x00004550){throw 'Setup is not a PE image'}
    $coff=$lfanew+4
    $sections=[BitConverter]::ToUInt16($bytes,$coff+2)
    $optSize=[BitConverter]::ToUInt16($bytes,$coff+16)
    $opt=$coff+20
    $magic=[BitConverter]::ToUInt16($bytes,$opt)
    $dirs=$opt+$(if($magic -eq 0x20B){112}elseif($magic -eq 0x10B){96}else{throw 'Unsupported PE optional header'})
    $comRva=[BitConverter]::ToInt32($bytes,$dirs+14*8)
    $secStart=$opt+$optSize
    $rvaToOffset={
        param([int]$rva)
        for($section=0;$section -lt $sections;$section++){
            $entry=$secStart+$section*40
            $virtual=[BitConverter]::ToInt32($bytes,$entry+12)
            $span=[Math]::Max([BitConverter]::ToInt32($bytes,$entry+8),[BitConverter]::ToInt32($bytes,$entry+16))
            if($rva -ge $virtual -and $rva -lt $virtual+$span){return [BitConverter]::ToInt32($bytes,$entry+20)+($rva-$virtual)}
        }
        return -1
    }
    $comOff=& $rvaToOffset $comRva
    if($comOff -lt 0){throw 'Setup has no CLR header'}
    $resRva=[BitConverter]::ToInt32($bytes,$comOff+24)
    $resSize=[BitConverter]::ToInt32($bytes,$comOff+28)
    $resOff=& $rvaToOffset $resRva
    if($resOff -lt 0 -or $resSize -le 22 -or $resOff+$resSize -gt $bytes.Length){throw 'Setup has no embedded resource segment'}
    $start=-1
    for($i=$resOff;$i -le $resOff+$resSize-4;$i++){
        if($bytes[$i] -eq 0x50 -and $bytes[$i+1] -eq 0x4B -and $bytes[$i+2] -eq 0x03 -and $bytes[$i+3] -eq 0x04){$start=$i;break}
    }
    if($start -lt 0){throw 'Setup does not embed a ZIP payload'}
    $eocd=-1
    for($i=$start;$i -le $resOff+$resSize-22;$i++){
        if($bytes[$i] -eq 0x50 -and $bytes[$i+1] -eq 0x4B -and $bytes[$i+2] -eq 0x05 -and $bytes[$i+3] -eq 0x06){$eocd=$i}
    }
    if($eocd -lt 0){throw 'Embedded payload has no ZIP end-of-central-directory record'}
    $comment=[BitConverter]::ToUInt16($bytes,$eocd+20)
    $length=($eocd-$start)+22+$comment
    if($length -le 22 -or $start+$length -gt $bytes.Length){throw 'Embedded payload length is out of range'}
    $payload=New-Object byte[] $length
    [Array]::Copy($bytes,$start,$payload,0,$length)
    return ,$payload
}
function Get-EmbeddedPayloadHash([string]$setup) {
    $payload=Get-EmbeddedPayload $setup
    $sha=[Security.Cryptography.SHA256]::Create()
    try{return ([BitConverter]::ToString($sha.ComputeHash($payload))).Replace('-','')}finally{$sha.Dispose()}
}
function Write-EmbeddedPayload([string]$setup,[string]$destination) {
    $payload=Get-EmbeddedPayload $setup
    [IO.File]::WriteAllBytes($destination,$payload)
}

$package=(Resolve-Path -LiteralPath $PackageZip).Path
$zipHash=(Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
$zipBytes=(Get-Item -LiteralPath $package).Length
$archive=[IO.Compression.ZipFile]::OpenRead($package)
try{$summary=Get-ManifestSummary $archive $ExpectCommit $ExpectVersion $failures}finally{$archive.Dispose()}
if($summary){
    $manifest=$summary.manifest
    if($ExpectVersion -and $manifest.version -cne $ExpectVersion){$failures.Add('Portable ZIP version does not match the expected release version')}
    if($ExpectCommit -and $manifest.commit -ne $ExpectCommit){$failures.Add('Portable ZIP commit does not match the expected commit')}
}
if($SetupExe){
    $setup=(Resolve-Path -LiteralPath $SetupExe).Path
    $embedded=Get-EmbeddedPayloadHash $setup
    Check ($null -ne $embedded) 'Setup.exe does not embed a WallpaperPackage payload'
    if($embedded){Check ($embedded -eq $zipHash) "Setup.exe payload hash $embedded does not match the portable ZIP $zipHash"}
    $tempZip=Join-Path ([IO.Path]::GetTempPath()) ('lite-setup-payload-'+[Guid]::NewGuid().ToString('N')+'.zip')
    try{
        Write-EmbeddedPayload $setup $tempZip
        $payloadArchive=[IO.Compression.ZipFile]::OpenRead($tempZip)
        try{$setupSummary=Get-ManifestSummary $payloadArchive $ExpectCommit $ExpectVersion $failures}finally{$payloadArchive.Dispose()}
        if($setupSummary -and $summary){Check ($setupSummary.root -ceq $summary.root) 'Setup payload root differs from the portable ZIP root'}
        if($setupSummary -and $summary){Check ($setupSummary.manifest.commit -ceq $summary.manifest.commit) 'Setup payload commit differs from the portable ZIP commit'}
        $payloadHash=(Get-FileHash -LiteralPath $tempZip -Algorithm SHA256).Hash
        Check ($payloadHash -eq $zipHash) 'Setup payload bytes differ from the portable ZIP'
        # Verify pinned SHA-256 digests embedded inside Runtime and LockSvc (GHSA-m9gj-hrcw-5462)
        $pinArchive=[IO.Compression.ZipFile]::OpenRead($tempZip)
        try{
            $pPrefix=if($setupSummary -and $setupSummary.root){$setupSummary.root+'/'}else{''}
            $getEntryBytes={param($name)
                $en=$pinArchive.GetEntry($pPrefix+$name)
                if(-not $en){return $null}
                $ms=New-Object IO.MemoryStream
                $st=$en.Open(); try{$st.CopyTo($ms); return ,$ms.ToArray()}finally{$st.Dispose();$ms.Dispose()}
            }
            $tapBytes=& $getEntryBytes 'LiteWallpaper.LockTap.dll'
            $svcBytes=& $getEntryBytes 'LiteWallpaper.LockSvc.exe'
            $rtBytes=& $getEntryBytes 'LiteWallpaper.Runtime.exe'
            if($tapBytes -and $svcBytes -and $rtBytes){
                $shaPin=[Security.Cryptography.SHA256]::Create()
                try{
                    $tapHex=([BitConverter]::ToString($shaPin.ComputeHash($tapBytes))).Replace('-','').ToLowerInvariant()
                    $svcHex=([BitConverter]::ToString($shaPin.ComputeHash($svcBytes))).Replace('-','').ToLowerInvariant()
                }finally{$shaPin.Dispose()}
                $svcTxt=[Text.Encoding]::ASCII.GetString($svcBytes)
                $rtTxt=[Text.Encoding]::ASCII.GetString($rtBytes)
                Check $svcTxt.Contains($tapHex) "LockSvc does not embed pinned LockTap SHA-256 ($tapHex)"
                Check $rtTxt.Contains($svcHex) "Runtime does not embed pinned LockSvc SHA-256 ($svcHex)"
                Check $rtTxt.Contains($tapHex) "Runtime does not embed pinned LockTap SHA-256 ($tapHex)"
            }
        }finally{$pinArchive.Dispose()}
    }finally{Remove-Item -LiteralPath $tempZip -Force -ErrorAction SilentlyContinue}
    $versionInfo=(Get-Item -LiteralPath $setup).VersionInfo
    if($summary){
        $parts=@(($summary.manifest.version -split '\.')|ForEach-Object {[int]$_})
        Check ($parts.Count -eq 3) 'Release version must be three numeric parts'
        if($parts.Count -eq 3){
            Check ($versionInfo.FileMajorPart -eq $parts[0] -and $versionInfo.FileMinorPart -eq $parts[1] -and $versionInfo.FileBuildPart -eq $parts[2]) "Setup file version $($versionInfo.FileVersion) does not match package version $($summary.manifest.version)"
        }
        Check ($versionInfo.ProductName -eq 'Lite Wallpaper') 'Setup product name must be Lite Wallpaper'
    }
}
$result=[ordered]@{ok=($failures.Count -eq 0);package=[IO.Path]::GetFileName($package);package_sha256=$zipHash;package_bytes=$zipBytes;setup=$(if($SetupExe){[IO.Path]::GetFileName((Resolve-Path -LiteralPath $SetupExe).Path)}else{''});payload_root=$(if($summary){$summary.root}else{''});version=$(if($summary){$summary.manifest.version}else{''});commit=$(if($summary){$summary.manifest.commit}else{''});files=$(if($summary){@($summary.manifest.files).Count}else{0});failures=@($failures)}
if($Json){$result|ConvertTo-Json -Depth 6;exit ([int]($failures.Count -ne 0))}
if($failures.Count){
    foreach($failure in $failures){Write-Host "FAILED: $failure"}
    exit 1
}
Write-Host "Package OK: $($result.package) ($($result.package_bytes) bytes) root '$($result.payload_root)' version $($result.version) commit $($result.commit) files $($result.files)"
if($SetupExe){Write-Host "Setup matches the portable package: $($result.setup)"}
exit 0
