$ErrorActionPreference = 'Stop'
$directory = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
$manifestPath = Join-Path $directory 'package.json'
if (-not (Test-Path -LiteralPath $manifestPath)) {
    throw 'Use Uninstall.cmd from an installed Lite Wallpaper folder'
}
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
if ($manifest.product -cne 'Lite Wallpaper') {
    throw 'Use Uninstall.cmd from an installed Lite Wallpaper folder'
}

. (Join-Path $directory 'StartupTask.ps1')
$uiExe = Join-Path $directory 'LiteWallpaper.exe'
if (Get-Process LiteWallpaper -ErrorAction SilentlyContinue | Where-Object { try { $_.Path -eq $uiExe } catch { $false } }) {
    throw 'Close the Lite Wallpaper window before uninstalling'
}
$engine = Join-Path $directory 'LiteWallpaper.Runtime.exe'
$owners = @(Get-Process LiteWallpaper.Runtime, LiteWallpaperRuntime -ErrorAction SilentlyContinue)
if ($owners.Count) {
    if (-not (Test-Path -LiteralPath $engine)) {
        throw 'Stop/restore wallpaper before uninstalling'
    }
    $client = Start-Process -FilePath $engine -ArgumentList '--restore' -PassThru
    if (-not $client.WaitForExit(15000) -or $client.ExitCode -ne 0) {
        throw 'Stop/restore wallpaper before uninstalling'
    }
    foreach ($owner in $owners) {
        if (-not $owner.WaitForExit(15000)) { throw 'Runtime still active' }
    }
}
$journal = Join-Path $env:LOCALAPPDATA 'LiteWallpaper\static-restore.json'
if ((Test-Path $journal) -and @((Get-Content $journal -Raw | ConvertFrom-Json)).Count -ne 0) {
    throw 'Reconnect displays and complete Stop/restore before uninstalling'
}
Remove-LiteStartupTask $engine
$welcomeState = Join-Path $env:LOCALAPPDATA 'LiteWallpaper\welcome-state.json'
if (Test-Path -LiteralPath $welcomeState) {
    Remove-Item -LiteralPath $welcomeState -Force -ErrorAction SilentlyContinue
}

$installKey = 'HKCU:\Software\LiteWallpaper'
$registeredPath = Get-ItemPropertyValue -LiteralPath $installKey -Name 'InstallPath' -ErrorAction SilentlyContinue
if ($registeredPath -and [IO.Path]::GetFullPath($registeredPath).TrimEnd('\') -eq $directory) {
    Remove-ItemProperty -LiteralPath $installKey -Name 'InstallPath'
}
foreach ($file in $manifest.files) {
    if ([IO.Path]::GetFileName($file.name) -ne $file.name) { throw 'Invalid installed file name' }
    $target = Join-Path $directory $file.name
    if ((Test-Path -LiteralPath $target) -and (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -eq $file.sha256) {
        Remove-Item -LiteralPath $target
    }
}

$shell = New-Object -ComObject WScript.Shell
foreach ($shortcut in @(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Lite Wallpaper.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Lite Wallpaper.lnk')
)) {
    if (Test-Path -LiteralPath $shortcut) {
        if ($shell.CreateShortcut($shortcut).TargetPath -eq (Join-Path $directory 'LiteWallpaper.exe')) {
            Remove-Item -LiteralPath $shortcut
        }
    }
}

$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Lite Wallpaper'
$registered = Get-ItemProperty -LiteralPath $uninstallKey -ErrorAction SilentlyContinue
if ($registered) {
    $registeredLocation = $registered.PSObject.Properties['InstallLocation']
    $registeredPath = if ($registeredLocation) { $registeredLocation.Value } else { $null }
    if (-not $registeredPath -or [IO.Path]::GetFullPath($registeredPath).TrimEnd('\') -eq $directory) {
        Remove-Item -LiteralPath $uninstallKey -Recurse -Force
    }
}
Write-Host 'Lite Wallpaper removed. Your videos, saved settings and static poster files were preserved.'
Write-Host 'You can remove the remaining installer/readme files from this folder yourself.'
