param(
    [Parameter(Mandatory=$true)][string]$PackageZip,
    [Parameter(Mandatory=$true)][string]$OutputExe,
    [string]$SetupMetadata=''
)
$ErrorActionPreference='Stop'
$package=(Resolve-Path -LiteralPath $PackageZip).Path
$expected=(Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash
$length=(Get-Item -LiteralPath $package).Length
Add-Type -AssemblyName System.IO.Compression.FileSystem
# The installer embeds the *exact* archive produced by the packaging pipeline. It never
# rebuilds or substitutes a payload: the archive root is discovered, the manifest is
# required to describe that same root, and every manifest file must be present with the
# recorded hash before compilation starts.
$manifest=$null;$root=$null;$zipFiles=@()
$archive=[IO.Compression.ZipFile]::OpenRead($package)
try {
 $entries=@($archive.Entries|Where-Object {$_.Name})
 $roots=@($entries|ForEach-Object {
   $parts=@($_.FullName.Replace('\','/').Split('/')|Where-Object {$_})
   if($parts.Count -eq 2 -and $parts[1] -ieq 'package.json'){$parts[0]}
   elseif($parts.Count -eq 1 -and $parts[0] -ieq 'package.json'){''}
 }|Sort-Object -Unique)
 if($roots.Count -ne 1){throw "Exactly one archive root containing package.json is required; found $($roots.Count)"}
 $root=$roots[0]
 $prefix=if($root){$root+'/'}else{''}
 $entry=$archive.GetEntry($prefix+'package.json')
 if(-not $entry){throw 'Payload manifest missing at the discovered archive root'}
 $reader=[IO.StreamReader]::new($entry.Open())
 try{$manifest=$reader.ReadToEnd()|ConvertFrom-Json}finally{$reader.Dispose()}
 if($manifest.commit -notmatch '^[a-f0-9]{40}$' -or $manifest.product -cne 'Lite Wallpaper' -or $manifest.fault_hooks){throw 'Invalid production package identity'}
 if($manifest.PSObject.Properties['package_root'] -and $manifest.package_root -cne $root){throw "Archive root '$root' does not match the manifest package_root '$($manifest.package_root)'"}
 if(-not ($manifest.files|Where-Object {$_.name -ceq 'LiteWallpaper.exe'}) -or -not ($manifest.files|Where-Object {$_.name -ceq 'LiteWallpaper.Runtime.exe'})){throw 'Payload must contain both product executables'}
 $zipFiles=@($entries|ForEach-Object {$_.FullName.Replace('\','/')})
 foreach($file in $manifest.files){
  if([IO.Path]::GetFileName($file.name) -ne $file.name){throw "Invalid manifest file name: $($file.name)"}
  $fileEntry=$archive.GetEntry($prefix+$file.name)
  if(-not $fileEntry){throw "Payload file missing from the archive: $($file.name)"}
  $stream=$fileEntry.Open()
  try{
   $sha=[Security.Cryptography.SHA256]::Create();try{$hash=([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-','')}finally{$sha.Dispose()}
  }finally{$stream.Dispose()}
  if($hash -ne $file.sha256){throw "Payload hash mismatch for $($file.name)"}
 }
 $expectedEntries=@(@($manifest.files.name)+@('package.json')|ForEach-Object {$prefix+$_})
 $extra=@(Compare-Object $expectedEntries $zipFiles)
 if($extra.Count){throw 'ZIP contents do not match the payload allowlist'}
 $commit=$manifest.commit;$version=$manifest.version
}finally{$archive.Dispose()}
$compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$template=Join-Path $PSScriptRoot 'SetupWizard.cs'
$icon=Join-Path $PSScriptRoot '..\..\assets\lite-wallpaper.ico'
$manifestFile=Join-Path $PSScriptRoot '..\..\assets\app.manifest'
$output=[IO.Path]::GetFullPath($OutputExe)
New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($output)) -Force | Out-Null
$source=Join-Path ([IO.Path]::GetTempPath()) ('setup-generated-'+[Guid]::NewGuid().ToString('N')+'.cs')
$assemblyVersion="$version.0"
$code=[IO.File]::ReadAllText($template).Replace('@PACKAGE_COMMIT@',$commit).Replace('@PACKAGE_SHA256@',$expected).Replace('@PACKAGE_VERSION@',$version).Replace('@PACKAGE_ASSEMBLY_VERSION@',$assemblyVersion).Replace('@PAYLOAD_ROOT@',$root)
if($code -match '@[A-Z_]+@'){throw 'Unreplaced setup template token'}
[IO.File]::WriteAllText($source,$code,[Text.UTF8Encoding]::new($false))
& $compiler /nologo /target:winexe /platform:x64 /optimize+ /highentropyva+ /debug- /subsystemversion:6.01 "/out:$output" "/win32icon:$icon" "/win32manifest:$manifestFile" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /reference:System.IO.Compression.dll /reference:System.IO.Compression.FileSystem.dll /reference:System.Web.Extensions.dll "/resource:$package,WallpaperPackage" $source
if($LASTEXITCODE -ne 0){throw "Setup compilation failed (generated source kept at $source)"}
# The generated source is a build intermediate: never ship it beside the installer, where it
# would show up in the asset hash list. Remove it once the compiler succeeded.
Remove-Item -LiteralPath $source -Force
# Prove the compiled installer reproduces the same payload: it re-verifies the embedded
# bytes, the manifest and the runtime commit before returning success.
$verify=Start-Process -FilePath $output -ArgumentList '--verify-payload' -WindowStyle Hidden -PassThru -Wait
if($verify.ExitCode -ne 0){throw "Compiled setup failed embedded payload verification (exit $($verify.ExitCode))"}
$setupHash=(Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash
$metadataPath=if($SetupMetadata){[IO.Path]::GetFullPath($SetupMetadata)}else{$output+'.json'}
[ordered]@{product='Lite Wallpaper';version=$version;commit=$commit;payload_zip=[IO.Path]::GetFileName($package);payload_sha256=$expected;payload_bytes=$length;payload_root=$root;setup=$([IO.Path]::GetFileName($output));setup_sha256=$setupHash;setup_bytes=(Get-Item -LiteralPath $output).Length;setup_verified=$true;built_utc=[DateTime]::UtcNow.ToString('o')}|ConvertTo-Json -Depth 4|Set-Content -LiteralPath $metadataPath -Encoding UTF8
Write-Output $setupHash
