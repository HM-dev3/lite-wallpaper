param([Parameter(Mandatory=$true)][string]$PackageDirectory,
 [Parameter(Mandatory=$true)][string]$CertificateThumbprint,
 [Parameter(Mandatory=$true)][string]$TimestampUrl,
 [Parameter(Mandatory=$true)][string]$SignTool)
$ErrorActionPreference='Stop'
if($TimestampUrl -notmatch '^https://[^\s/@]+(?:/|$)'){throw 'HTTPS RFC3161 timestamp URL required'}
$cert=Get-Item -LiteralPath ('Cert:\CurrentUser\My\'+$CertificateThumbprint)
if(-not $cert.HasPrivateKey){throw 'Signing certificate needs its private key'}
if(-not($cert.EnhancedKeyUsageList | Where-Object ObjectId -eq '1.3.6.1.5.5.7.3.3')){throw 'Code-signing EKU required'}
$chain=[Security.Cryptography.X509Certificates.X509Chain]::new()
try{if(-not $chain.Build($cert)){throw 'A trusted, valid signing chain is required; self-signed identity is not a release substitute'}}finally{$chain.Dispose()}
foreach($name in @('LiteWallpaper.exe','LiteWallpaper.Runtime.exe','LiteWallpaper.TaskbarTap.dll','LiteWallpaper.LockTap.dll','LiteWallpaper.LockSvc.exe')){
 $file=Join-Path $PackageDirectory $name
 if(-not(Test-Path -LiteralPath $file)){continue}
 & $SignTool sign /sha1 $CertificateThumbprint /fd SHA256 /tr $TimestampUrl /td SHA256 $file
 if($LASTEXITCODE -ne 0){throw 'SHA256/RFC3161 signing failed'}
 & $SignTool verify /pa /all /v $file
 if($LASTEXITCODE -ne 0){throw 'Signature verification failed'}
 $sig=Get-AuthenticodeSignature -LiteralPath $file
 if($sig.Status -ne 'Valid' -or -not $sig.TimeStamperCertificate -or $sig.SignerCertificate.Thumbprint -ne $cert.Thumbprint){throw 'Expected trusted signer and timestamp required'}
}
# Repackage with -SignedDirectory to regenerate payload hashes.
