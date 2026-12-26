param(
    [switch]$NoLaunch,
    [string]$InstallDir = '',
    [switch]$DesktopShortcut,
    [switch]$NoStartMenuShortcut,
    [string]$StartWithWindows = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
using System;
using System.IO;
using System.Text;
public static class LiteInstallContext {
 [DllImport("kernel32.dll", CharSet=CharSet.Unicode)]
 public static extern int GetCurrentPackageFullName(ref uint length, System.Text.StringBuilder name);
 [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
 static extern IntPtr CreateFile(string path, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
 [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
 static extern uint GetFinalPathNameByHandle(IntPtr handle, StringBuilder path, uint length, uint flags);
 [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
 public static void VerifyDirectory(string path) {
  if(!Directory.Exists(path)) return;
  string probe=Path.Combine(path,".lite-install-check-"+Guid.NewGuid().ToString("N"));
  IntPtr handle=CreateFile(probe,0xC0010080,7,IntPtr.Zero,1,0x04000100,IntPtr.Zero);
  if(handle==new IntPtr(-1)) throw new IOException("Cannot verify installation directory: " + path);
  var buffer=new StringBuilder(32768);
  try {
   uint size=GetFinalPathNameByHandle(handle,buffer,32768,0);
   if(size==0 || size>=32768) throw new IOException("Cannot resolve installation directory");
   string actual=buffer.ToString();if(actual.StartsWith(@"\\?\")) actual=actual.Substring(4);
   if(!String.Equals(actual,Path.GetFullPath(probe),StringComparison.OrdinalIgnoreCase))
    throw new IOException("Redirected AppData: run Install.cmd from Windows File Explorer");
  } finally {CloseHandle(handle);}
 }
 public static void VerifyWritable(string path) {
  Directory.CreateDirectory(path);
  string probe=Path.Combine(path,".lite-install-write-"+Guid.NewGuid().ToString("N"));
  IntPtr handle=CreateFile(probe,0xC0010080,7,IntPtr.Zero,1,0x04000100,IntPtr.Zero);
  if(handle==new IntPtr(-1)) throw new IOException("Cannot write to installation directory: " + path);
  CloseHandle(handle);
 }
 [DllImport("shell32.dll", CharSet=CharSet.Unicode)]
 static extern void SHChangeNotify(int wEventId, uint uFlags, string dwItem1, string dwItem2);
 [DllImport("shell32.dll")]
 static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
 public static void RefreshShellIcons(string[] paths) {
  if (paths != null) {
   foreach (string path in paths) {
    if (!String.IsNullOrWhiteSpace(path)) {
     SHChangeNotify(0x00002000, 0x1005, path, null);
    }
   }
  }
  SHChangeNotify(0x08000000, 0x1000, IntPtr.Zero, IntPtr.Zero);
 }
}
'@
[uint32]$packageLength = 0
if ([LiteInstallContext]::GetCurrentPackageFullName([ref]$packageLength, $null) -ne 15700) {
    throw 'Run Install.cmd from Windows File Explorer. This packaged launcher redirects AppData; installing here would create a private copy invisible to Windows login.'
}
$source = $PSScriptRoot
. (Join-Path $source 'StartupTask.ps1')

$installRegistration = Get-ItemProperty -LiteralPath 'HKCU:\Software\LiteWallpaper' -ErrorAction SilentlyContinue
$installProperty = if ($installRegistration) { $installRegistration.PSObject.Properties['InstallPath'] } else { $null }
$priorInstall = if ($installProperty) { [string]$installProperty.Value } else { '' }

$rawDest = $InstallDir.Trim()
if ($rawDest) {
    $trimmedDest = $rawDest.TrimEnd('\', '/')
    if (-not $trimmedDest -or $trimmedDest -match '^[A-Za-z]:$') {
        throw 'Choose a subfolder inside a drive instead of a drive root.'
    }
    if ($trimmedDest.StartsWith('\\')) {
        throw 'Choose a local installation folder rather than a network UNC path.'
    }
    $destination = [IO.Path]::GetFullPath($trimmedDest)
} elseif ($priorInstall -and -not [string]::IsNullOrWhiteSpace($priorInstall)) {
    $destination = [IO.Path]::GetFullPath($priorInstall.Trim().TrimEnd('\', '/'))
} else {
    $destination = [IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'Programs\LiteWallpaper'))
}

$winDir = [IO.Path]::GetFullPath($env:WINDIR).TrimEnd('\')
$rootPath = ([IO.Path]::GetPathRoot($destination) + '').TrimEnd('\')
if ($destination.TrimEnd('\') -ieq $rootPath) {
    throw 'Choose a dedicated installation folder rather than a drive root.'
}
if ($destination.TrimEnd('\') -ieq $winDir -or $destination.StartsWith($winDir + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Choose a user folder outside the Windows directory.'
}
if ([IO.Path]::GetFullPath($source).TrimEnd('\') -ieq $destination.TrimEnd('\')) {
    throw 'Run installer from outside the target installation directory.'
}

[LiteInstallContext]::VerifyDirectory($env:LOCALAPPDATA)
[LiteInstallContext]::VerifyDirectory((Join-Path $env:LOCALAPPDATA 'LiteWallpaper'))
$appDataFull = [IO.Path]::GetFullPath($env:LOCALAPPDATA).TrimEnd('\')
if ($destination.StartsWith($appDataFull + '\', [StringComparison]::OrdinalIgnoreCase)) {
    [LiteInstallContext]::VerifyDirectory((Join-Path $env:LOCALAPPDATA 'Programs'))
    New-Item -ItemType Directory -Path $destination -Force | Out-Null
    [LiteInstallContext]::VerifyDirectory($destination)
} else {
    [LiteInstallContext]::VerifyWritable($destination)
}

$manifest = Get-Content -LiteralPath (Join-Path $source 'package.json') -Raw | ConvertFrom-Json
foreach ($file in $manifest.files) {
    if ([IO.Path]::GetFileName($file.name) -ne $file.name) { throw 'Invalid package file name' }
    if ((Get-FileHash -LiteralPath (Join-Path $source $file.name) -Algorithm SHA256).Hash -ne $file.sha256) { throw "Package verification failed: $($file.name)" }
}

$installedUi = Join-Path $destination 'LiteWallpaper.exe'
$uiProcs = @(Get-Process LiteWallpaper -ErrorAction SilentlyContinue)
if ($uiProcs.Count) {
    foreach ($p in $uiProcs) {
        try { [void]$p.CloseMainWindow() } catch {}
    }
    $deadline = [DateTime]::UtcNow.AddMilliseconds(5000)
    while ([DateTime]::UtcNow -lt $deadline) {
        $alive = @(Get-Process LiteWallpaper -ErrorAction SilentlyContinue)
        if (-not $alive.Count) { break }
        Start-Sleep -Milliseconds 150
    }
    if (Get-Process LiteWallpaper -ErrorAction SilentlyContinue) {
        throw 'Close the Lite Wallpaper window, then run installation again'
    }
}

$startupEnabled = Get-LiteStartupEnabled
$configFile = Join-Path $env:LOCALAPPDATA 'LiteWallpaper\config.json'
$selectionFile = Join-Path $env:LOCALAPPDATA 'LiteWallpaper\selection.json'
$emptyStore = -not @('config.json', 'selection.json', 'Library\library.json', 'playlists.json' | Where-Object { Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA ('LiteWallpaper\' + $_)) }).Count -and -not (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'QuietWall\config.json'))
$freshInstall = -not $priorInstall -and $emptyStore
if ($freshInstall) { $startupEnabled = $true }
if ($StartWithWindows -ieq 'true') {
    $startupEnabled = $true
} elseif ($StartWithWindows -ieq 'false') {
    $startupEnabled = $false
}

$wasActive = $false
if (Test-Path $configFile) {
    $prior = Get-Content -LiteralPath $configFile -Raw | ConvertFrom-Json
    $wasActive = $prior.active -eq $true
}
$old = Join-Path $destination 'LiteWallpaper.Runtime.exe'
$owners = @(Get-Process LiteWallpaper.Runtime, LiteWallpaperRuntime -ErrorAction SilentlyContinue)
if ($owners.Count) {
    $client = Start-Process -FilePath (Join-Path $source 'LiteWallpaper.Runtime.exe') -ArgumentList '--restore' -PassThru
    if (-not $client.WaitForExit(15000) -or $client.ExitCode -ne 0) { throw 'Stop/restore the current wallpaper before updating' }
    foreach ($owner in $owners) {
        if (-not $owner.WaitForExit(15000)) { throw 'Runtime did not stop; try Stop in the control app' }
    }
}

New-Item -ItemType Directory -Path $destination -Force | Out-Null
Get-ChildItem -LiteralPath $destination -Filter '*.old-*' -File -ErrorAction SilentlyContinue |
    Remove-Item -Force -ErrorAction SilentlyContinue
$copied = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($file in $manifest.files) {
    $srcPath = Join-Path $source $file.name
    $dstPath = Join-Path $destination $file.name
    try {
        Copy-Item -LiteralPath $srcPath -Destination $dstPath -Force -ErrorAction Stop
    } catch {
        if (-not (Test-Path -LiteralPath $dstPath)) { throw }
        $stalePath = "$dstPath.old-$([DateTime]::UtcNow.Ticks)"
        Move-Item -LiteralPath $dstPath -Destination $stalePath -Force -ErrorAction Stop
        Copy-Item -LiteralPath $srcPath -Destination $dstPath -Force -ErrorAction Stop
    }
    Unblock-File -LiteralPath $dstPath -ErrorAction SilentlyContinue
    [void]$copied.Add($file.name)
}
foreach ($name in @('package.json', 'Install.ps1', 'Install.cmd', 'Uninstall.ps1', 'Uninstall.cmd', 'StartupTask.ps1', 'README.txt', 'build-identity.json')) {
    if (-not $copied.Contains($name) -and (Test-Path -LiteralPath (Join-Path $source $name))) {
        Copy-Item -LiteralPath (Join-Path $source $name) -Destination (Join-Path $destination $name) -Force
    }
}

$tapDll = Join-Path $destination 'LiteWallpaper.TaskbarTap.dll'
if (Test-Path -LiteralPath $tapDll) {
    try {
        $acl = Get-Acl -LiteralPath $tapDll
        foreach ($sid in @('S-1-15-2-1', 'S-1-5-32-545')) {
            $rule = [System.Security.AccessControl.FileSystemAccessRule]::new(
                [System.Security.Principal.SecurityIdentifier]::new($sid),
                [System.Security.AccessControl.FileSystemRights]::ReadAndExecute,
                [System.Security.AccessControl.AccessControlType]::Allow
            )
            $acl.AddAccessRule($rule)
        }
        Set-Acl -LiteralPath $tapDll -AclObject $acl
    } catch {}
}

$destFull = [IO.Path]::GetFullPath($destination)
New-Item -Path 'HKCU:\Software\LiteWallpaper' -Force | Out-Null
Set-ItemProperty -LiteralPath 'HKCU:\Software\LiteWallpaper' -Name 'InstallPath' -Value $destFull

$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Lite Wallpaper'
New-Item -Path $uninstallKey -Force | Out-Null
Set-ItemProperty -LiteralPath $uninstallKey -Name 'DisplayName' -Value 'Lite Wallpaper'
Set-ItemProperty -LiteralPath $uninstallKey -Name 'DisplayVersion' -Value $manifest.version
Set-ItemProperty -LiteralPath $uninstallKey -Name 'InstallLocation' -Value $destFull
Set-ItemProperty -LiteralPath $uninstallKey -Name 'UninstallString' -Value ('"{0}"' -f (Join-Path $destFull 'Uninstall.cmd'))
Set-ItemProperty -LiteralPath $uninstallKey -Name 'DisplayIcon' -Value ($installedUi + ',0')
New-ItemProperty -LiteralPath $uninstallKey -Name 'NoModify' -Value 1 -PropertyType DWord -Force | Out-Null
New-ItemProperty -LiteralPath $uninstallKey -Name 'NoRepair' -Value 1 -PropertyType DWord -Force | Out-Null
$installedBytes = @($manifest.files | ForEach-Object { $_.bytes } | Measure-Object -Sum).Sum
if ($installedBytes -gt 0) {
    New-ItemProperty -LiteralPath $uninstallKey -Name 'EstimatedSize' -Value ([int]($installedBytes / 1KB)) -PropertyType DWord -Force | Out-Null
}
$identityFile = Join-Path $source 'build-identity.json'
if (Test-Path -LiteralPath $identityFile) {
    $identityInfo = Get-Content -LiteralPath $identityFile -Raw | ConvertFrom-Json
    if ($identityInfo.author -and $identityInfo.author -ne 'Not configured') {
        Set-ItemProperty -LiteralPath $uninstallKey -Name 'Publisher' -Value $identityInfo.author
    }
}

$shell = New-Object -ComObject WScript.Shell
$refreshTargets = [System.Collections.Generic.List[string]]::new()
$refreshTargets.Add($destFull)
$refreshTargets.Add($installedUi)
$refreshTargets.Add($old)
if (-not $NoStartMenuShortcut) {
    $shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Lite Wallpaper.lnk'
    $link = $shell.CreateShortcut($shortcut)
    $link.TargetPath = $installedUi
    $link.WorkingDirectory = $destFull
    $link.IconLocation = $installedUi + ',0'
    $link.Description = 'Lite Wallpaper native controls'
    $link.Save()
    $refreshTargets.Add($shortcut)
}
if ($DesktopShortcut) {
    $desktopLnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Lite Wallpaper.lnk'
    $dlink = $shell.CreateShortcut($desktopLnk)
    $dlink.TargetPath = $installedUi
    $dlink.WorkingDirectory = $destFull
    $dlink.IconLocation = $installedUi + ',0'
    $dlink.Description = 'Lite Wallpaper native controls'
    $dlink.Save()
    $refreshTargets.Add($desktopLnk)
}
try {
    [LiteInstallContext]::RefreshShellIcons($refreshTargets.ToArray())
} catch { }

Write-Host "Installed Lite Wallpaper in $destFull"
$welcomeState = Join-Path $env:LOCALAPPDATA 'LiteWallpaper\welcome-state.json'
if (Test-Path -LiteralPath $welcomeState) {
    Remove-Item -LiteralPath $welcomeState -Force -ErrorAction SilentlyContinue
}
if ($emptyStore) {
    $storeDir = Join-Path $env:LOCALAPPDATA 'LiteWallpaper'
    New-Item -ItemType Directory -Path $storeDir -Force | Out-Null
    $winBuild = [Environment]::OSVersion.Version.Build
    $isWin11 = $winBuild -ge 22000
    $initial = @{ schema = 1; defaults_version = 1; optimizer_preset = 'efficient'; path = ''; output = 'primary'; fit = 'fill'; drafts = @() }
    [IO.File]::WriteAllText($selectionFile, ($initial | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    $tbFile = Join-Path $storeDir 'taskbar.json'
    if (-not (Test-Path -LiteralPath $tbFile)) {
        $tbDefault = @{
            schema = 1; enabled = $true; style = 'clear'; opacity = 0; tint_rgb = 0;
            use_accent_color = $false; hide_border = $true; floating = $false;
            margin_x = 14; margin_y = 4; corner_radius = 0;
            maximized_style = 'same'; start_menu_style = 'same';
            all_monitors = $true; win11_xaml_tap = $true;
            rim_intensity = 50; adaptive_frost = $true; compact_height = $false
        }
        [IO.File]::WriteAllText($tbFile, ($tbDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
    $hudFile = Join-Path $storeDir 'taskbar-hud.json'
    if (-not (Test-Path -LiteralPath $hudFile)) {
        $hudDefault = @{
            schema = 1; enabled = $true;
            show_cpu = $true; show_ram = $true; show_gpu = $true; show_net = $true; show_ssd = $false;
            cpu_unit = 'pct'; ram_unit = 'pct'; gpu_unit = 'pct'; net_unit = 'bytes'; ssd_unit = 'speed';
            refresh_ms = 1000; compact = $false; avoid_widgets = $false;
            style_preset = 'minimal'; accent_theme = 'mono'; show_clock = $false; show_battery = $false
        }
        [IO.File]::WriteAllText($hudFile, ($hudDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
    $smFile = Join-Path $storeDir 'start-menu.json'
    if (-not (Test-Path -LiteralPath $smFile)) {
        $smDefault = @{
            schema = 1; enabled = $isWin11; style = 'glass'; opacity = 0;
            corner_radius = 28; size = 'compact'; hide_recommended = $true;
            hide_all_apps = $true; hide_search = $false; hide_footer = $false;
            win11_xaml_tap = $true; float_gap = 0
        }
        [IO.File]::WriteAllText($smFile, ($smDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
    $topBarFile = Join-Path $storeDir 'top-bar.json'
    if (-not (Test-Path -LiteralPath $topBarFile)) {
        $topBarDefault = @{
            schema = 1; enabled = $true; mode = 'notch'; surface = 'frame'; opacity = 78;
            all_monitors = $false; hide_in_fullscreen = $true;
            show_media = $true; media_only_when_playing = $true;
            show_brightness = $true; show_volume = $true; show_clock = $true;
            show_battery = $true; show_notifications = $true; show_quick_actions = $true;
            height_px = 29; mascot = 'eyes'; glow_theme = 'violet';
            scale_pct = 100; minimal_notch = $false; show_shelf = $true
        }
        [IO.File]::WriteAllText($topBarFile, ($topBarDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
    $cursorFile = Join-Path $storeDir 'cursor.json'
    if (-not (Test-Path -LiteralPath $cursorFile)) {
        $cursorDefault = @{
            schema = 1; enabled = $true; pack = 'sakura_petal'; size_px = 40;
            primary_rgb = 16777215; accent_rgb = 3725823; outline_width = 2;
            reactive_click_shapes = $true; click_ripple = $true; glow_pct = 45; cursor_trail = $false
        }
        [IO.File]::WriteAllText($cursorFile, ($cursorDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
    $lockFile = Join-Path $storeDir 'lock-screen.json'
    if (-not (Test-Path -LiteralPath $lockFile)) {
        $lockDefault = @{
            schema = 1; sync_os_lock_wallpaper = $true; sync_source = 'current';
            custom_path = ''; custom_poster = ''; live_standby_enabled = $true;
            idle_minutes = 0; hotkey = 'Ctrl+Alt+L'; lock_windows_on_wake = $false;
            all_monitors = $true; show_clock = $true; show_date = $true; show_weather = $true;
            show_media = $true; show_battery = $true; clock_style = 'editorial';
            clock_24h = $false; weather_city = ''; widget_surface = 'clear'; screensaver_mode = $false
        }
        [IO.File]::WriteAllText($lockFile, ($lockDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
    $setupFile = Join-Path $storeDir 'setup-recommendations.json'
    if (-not (Test-Path -LiteralPath $setupFile)) {
        $setupDefault = @{
            schema = 1; completed = $false;
            apply_taskbar = $true; apply_start_menu = $isWin11; auto_optimize_wallpapers = $true
        }
        [IO.File]::WriteAllText($setupFile, ($setupDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
    $wgtFile = Join-Path $storeDir 'widgets.json'
    if (-not (Test-Path -LiteralPath $wgtFile)) {
        $wgtDefault = @{
            schema = 1; enabled = $true; global_locked = $false;
            widgets = @(
                @{
                    uid = 'mond_clock_1'; kind = 'mond_clock'; x = 639; y = 28;
                    scale_pct = 126; surface = 'clear'; accent_rgb = 16119287;
                    opacity_pct = 0; text_mode = 'auto'; param = '24h';
                    locked = $true; enabled = $true; monitor = ''; visibility = 'always'
                }
            )
        }
        [IO.File]::WriteAllText($wgtFile, ($wgtDefault | ConvertTo-Json -Depth 8 -Compress), [Text.UTF8Encoding]::new($false))
    }
}
if ($startupEnabled) {
    Set-LiteStartupTask $old
} elseif ($StartWithWindows -ieq 'false') {
    Remove-LiteStartupTask ''
}

try {
    $storeDir = Join-Path $env:LOCALAPPDATA 'LiteWallpaper'
    New-Item -ItemType Directory -Path $storeDir -Force | Out-Null
    $prefs = @{
        schema = 1
        install_dir = $destFull
        start_menu_shortcut = (-not $NoStartMenuShortcut)
        desktop_shortcut = [bool]$DesktopShortcut
        startup_on_logon = [bool]$startupEnabled
        launch_after_install = (-not $NoLaunch)
    }
    [IO.File]::WriteAllText((Join-Path $storeDir 'install-prefs.json'), ($prefs | ConvertTo-Json -Compress), [Text.UTF8Encoding]::new($false))
} catch { }

$toolsActive = $false
foreach ($toolJson in @('taskbar.json', 'start-menu.json', 'taskbar-hud.json', 'top-bar.json', 'cursor.json', 'widgets.json', 'radial-wheel.json', 'lock-screen.json')) {
    $tp = Join-Path $env:LOCALAPPDATA ('LiteWallpaper\' + $toolJson)
    if (Test-Path -LiteralPath $tp) {
        try {
            $parsedTool = Get-Content -LiteralPath $tp -Raw | ConvertFrom-Json
            if ($toolJson -eq 'lock-screen.json') {
                if ($parsedTool.sync_os_lock_wallpaper -eq $true -or $parsedTool.live_standby_enabled -eq $true) {
                    $toolsActive = $true; break
                }
            } elseif ($parsedTool.enabled -eq $true) {
                $toolsActive = $true; break
            }
        } catch {}
    }
}
if ($wasActive -and (Test-Path $configFile)) {
    $saved = Get-Content -LiteralPath $configFile -Raw | ConvertFrom-Json
    $saved | Add-Member -NotePropertyName active -NotePropertyValue $true -Force
    $tmpConfig = "$configFile.$PID.pending"
    [IO.File]::WriteAllText($tmpConfig, ($saved | ConvertTo-Json -Depth 16 -Compress), [Text.UTF8Encoding]::new($false))
    Move-Item -LiteralPath $tmpConfig -Destination $configFile -Force
}
if (($wasActive -or $toolsActive) -and (Test-Path -LiteralPath $old)) {
    Start-Process -FilePath $old -ArgumentList '--autostart'
}
Write-Host 'Installation complete. Your library, settings and playlists were preserved.'
if (-not $NoLaunch) { Start-Process -FilePath $installedUi }
