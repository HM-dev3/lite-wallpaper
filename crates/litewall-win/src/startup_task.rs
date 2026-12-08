//! Interactive current-user logon task. No password, elevated principal or
//! helper process. The task is owned by its Source marker and current user.

use crate::error::{hr, require};
use crate::strings::{eq_ignore_case, to_utf8_lossy, to_wide};
use litewall_core::{Error, Result};
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::Security::{LookupAccountNameW, SID_NAME_USE};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ,
};
use windows::Win32::System::TaskScheduler::{
    IAction, IExecAction, ILogonTrigger, IRegisteredTask, ITaskFolder, ITaskService,
    TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_LUA,
    TASK_TRIGGER_LOGON,
};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};

const TASK_NAME: &str = "Lite Wallpaper Startup";
const TASK_SOURCE: &str = "LiteWallpaper/Startup/v1";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const LEGACY_NAMES: [&str; 3] = ["Lite Wallpaper", "LiteWallpaper", "QuietWall"];

struct Apartment {
    initialized: bool,
}

impl Apartment {
    fn new() -> Result<Self> {
        let result = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        if result.is_err() && result != windows::core::HRESULT(0x8001_0106u32 as i32) {
            return Err(Error::new("startup COM apartment"));
        }
        Ok(Self {
            initialized: result.is_ok(),
        })
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

struct Store {
    service: ITaskService,
    folder: ITaskFolder,
    user: String,
    _apartment: Apartment,
}

impl Store {
    fn new() -> Result<Self> {
        let apartment = Apartment::new()?;
        const CLSID_TASK_SCHEDULER: windows::core::GUID =
            windows::core::GUID::from_u128(0x0f87369f_a4e5_4cfc_bd3e_73e6154572dd);
        let service: ITaskService = hr(
            unsafe { CoCreateInstance(&CLSID_TASK_SCHEDULER, None, CLSCTX_INPROC_SERVER) },
            "startup Task Scheduler",
        )?;
        let empty = VARIANT::default();
        hr(
            unsafe { service.Connect(&empty, &empty, &empty, &empty) },
            "startup Task Scheduler connection",
        )?;
        let folder = hr(
            unsafe { service.GetFolder(&BSTR::from("\\")) },
            "startup task folder",
        )?;
        let user = crate::ipc::task_user_sid()?;
        Ok(Self {
            service,
            folder,
            user,
            _apartment: apartment,
        })
    }

    fn task(&self) -> Result<Option<IRegisteredTask>> {
        match unsafe { self.folder.GetTask(&BSTR::from(TASK_NAME)) } {
            Ok(task) => Ok(Some(task)),
            Err(error) => {
                let code = error.code().0 as u32;
                if code == 0x8007_0002 || code == 0x8007_0003 {
                    Ok(None)
                } else {
                    Err(Error::new(format!("read startup task HRESULT={code}")))
                }
            }
        }
    }

    fn owned(&self, task: &IRegisteredTask) -> Result<bool> {
        let definition = hr(unsafe { task.Definition() }, "startup definition")?;
        let registration = hr(
            unsafe { definition.RegistrationInfo() },
            "startup registration",
        )?;
        let mut source = BSTR::new();
        hr(
            unsafe { registration.Source(&mut source) },
            "startup ownership source",
        )?;
        let principal = hr(unsafe { definition.Principal() }, "startup principal")?;
        let mut owner = BSTR::new();
        hr(
            unsafe { principal.UserId(&mut owner) },
            "startup principal user",
        )?;
        Ok(source == TASK_SOURCE && same_user(&owner.to_string(), &self.user))
    }
}

fn lookup_sid(account: &str) -> Option<String> {
    let wide = to_wide(account);
    let mut sid_size = 0u32;
    let mut domain_chars = 0u32;
    let mut kind = SID_NAME_USE::default();
    let _ = unsafe {
        LookupAccountNameW(
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR(wide.as_ptr()),
            None,
            &mut sid_size,
            None,
            &mut domain_chars,
            &mut kind,
        )
    };
    if sid_size == 0 || sid_size > 68 || domain_chars > 32768 {
        return None;
    }
    let mut sid = vec![0u32; (sid_size as usize).div_ceil(4)];
    let mut domain = vec![0u16; domain_chars as usize + 1];
    if unsafe {
        LookupAccountNameW(
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR(wide.as_ptr()),
            Some(windows::Win32::Security::PSID(sid.as_mut_ptr() as *mut _)),
            &mut sid_size,
            Some(windows::core::PWSTR(domain.as_mut_ptr())),
            &mut domain_chars,
            &mut kind,
        )
    }
    .is_err()
    {
        return None;
    }
    let mut text = windows::core::PWSTR::null();
    if unsafe {
        windows::Win32::Security::Authorization::ConvertSidToStringSidW(
            windows::Win32::Security::PSID(sid.as_mut_ptr() as *mut _),
            &mut text,
        )
    }
    .is_err()
        || text.0.is_null()
    {
        return None;
    }
    let mut length = 0usize;
    while unsafe { *text.0.add(length) } != 0 {
        length += 1;
    }
    let value = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text.0, length) });
    unsafe {
        windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            text.0 as *mut _,
        )));
    }
    Some(value)
}

fn same_user(name: &str, expected: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    if eq_ignore_case(name, expected) {
        return true;
    }
    // Task Scheduler returns canonical or bare account names even when registered by SID.
    if lookup_sid(name).is_some_and(|sid| eq_ignore_case(&sid, expected)) {
        return true;
    }
    if !name.contains('\\') && !name.contains('@') {
        for var in ["USERDOMAIN", "COMPUTERNAME"] {
            if let Ok(prefix) = std::env::var(var) {
                let prefix = prefix.trim();
                if !prefix.is_empty() {
                    let qualified = format!("{prefix}\\{name}");
                    if lookup_sid(&qualified).is_some_and(|sid| eq_ignore_case(&sid, expected)) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn ours(command: &str) -> bool {
    let text = command.trim_end_matches([' ', '\t']);
    let Some(stem) = text.strip_suffix(" --autostart") else {
        return false;
    };
    let stem = if stem.len() > 1 && stem.starts_with('"') && stem.ends_with('"') {
        &stem[1..stem.len() - 1]
    } else {
        stem
    };
    let name = std::path::Path::new(stem)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    eq_ignore_case(&name, "LiteWallpaper.Runtime.exe")
        || eq_ignore_case(&name, "LiteWallpaperRuntime.exe")
        || eq_ignore_case(&name, "QuietWall.Runtime.exe")
        || eq_ignore_case(&name, "quietwall-runtime.exe")
}

fn legacy(remove: bool) -> bool {
    let run_key = to_wide(RUN_KEY);
    let mut found = false;
    let mut command = [0u16; 512];
    for name in LEGACY_NAMES {
        let wide_name = to_wide(name);
        let mut bytes = (command.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                windows::core::PCWSTR(run_key.as_ptr()),
                windows::core::PCWSTR(wide_name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(command.as_mut_ptr() as *mut core::ffi::c_void),
                Some(&mut bytes),
            )
        };
        if status.0 != 0 {
            continue;
        }
        let len = (bytes as usize / 2).min(command.len());
        let text = to_utf8_lossy(&command[..len]);
        if !ours(&text) {
            continue;
        }
        found = true;
        if remove {
            let _ = unsafe {
                RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    windows::core::PCWSTR(run_key.as_ptr()),
                    windows::core::PCWSTR(wide_name.as_ptr()),
                )
            };
        }
    }
    found
}

pub fn legacy_startup_enabled() -> bool {
    legacy(false)
}

pub fn task_startup_enabled() -> bool {
    let result = (|| -> Result<bool> {
        let store = Store::new()?;
        let Some(task) = store.task()? else {
            return Ok(false);
        };
        let owned = store.owned(&task)?;
        if !owned {
            return Ok(false);
        }
        Ok(unsafe { task.Enabled() }
            .map(|value| value.as_bool())
            .unwrap_or(false))
    })();
    result.unwrap_or(false)
}

struct OwnedVariant(VARIANT);

impl Drop for OwnedVariant {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Variant::VariantClear(&mut self.0);
        }
    }
}

fn variant_bstr(value: &BSTR) -> OwnedVariant {
    use windows::Win32::System::Variant::{VARIANT_0, VARIANT_0_0};
    let inner = VARIANT_0_0 {
        vt: VT_BSTR,
        wReserved1: 0,
        wReserved2: 0,
        wReserved3: 0,
        Anonymous: windows::Win32::System::Variant::VARIANT_0_0_0 {
            bstrVal: core::mem::ManuallyDrop::new(value.clone()),
        },
    };
    let mut outer = VARIANT_0::default();
    outer.Anonymous = core::mem::ManuallyDrop::new(inner);
    OwnedVariant(VARIANT { Anonymous: outer })
}

fn verify(store: &Store, task: &IRegisteredTask, path: &str) -> Result<()> {
    require(store.owned(task)?, "startup task ownership mismatch")?;
    require(
        unsafe { task.Enabled() }
            .map(|value| value.as_bool())
            .unwrap_or(false),
        "startup task disabled",
    )?;
    let definition = hr(unsafe { task.Definition() }, "verify startup definition")?;
    let principal = hr(
        unsafe { definition.Principal() },
        "verify startup principal",
    )?;
    let mut logon = windows::Win32::System::TaskScheduler::TASK_LOGON_TYPE::default();
    hr(
        unsafe { principal.LogonType(&mut logon) },
        "verify startup logon type",
    )?;
    let mut level = windows::Win32::System::TaskScheduler::TASK_RUNLEVEL_TYPE::default();
    hr(
        unsafe { principal.RunLevel(&mut level) },
        "verify startup privilege",
    )?;
    require(
        logon == TASK_LOGON_INTERACTIVE_TOKEN && level == TASK_RUNLEVEL_LUA,
        "startup requires unelevated interactive token",
    )?;
    let triggers = hr(unsafe { definition.Triggers() }, "verify startup triggers")?;
    let mut count = 0i32;
    hr(
        unsafe { triggers.Count(&mut count) },
        "verify trigger count",
    )?;
    require(count == 1, "single startup trigger required")?;
    let trigger = hr(unsafe { triggers.get_Item(1) }, "verify trigger")?;
    let login: ILogonTrigger = hr(trigger.cast(), "verify logon trigger")?;
    let mut delay = BSTR::new();
    let mut user = BSTR::new();
    hr(unsafe { login.Delay(&mut delay) }, "verify delay")?;
    hr(unsafe { login.UserId(&mut user) }, "verify trigger user")?;
    require(
        (delay.is_empty() || delay == "PT0S") && same_user(&user.to_string(), &store.user),
        "zero-delay current-user trigger required",
    )?;
    let actions = hr(unsafe { definition.Actions() }, "verify startup actions")?;
    hr(unsafe { actions.Count(&mut count) }, "verify action count")?;
    require(count == 1, "single runtime action required")?;
    let action: IAction = hr(unsafe { actions.get_Item(1) }, "verify startup action")?;
    let exec: IExecAction = hr(action.cast(), "verify executable action")?;
    let mut file = BSTR::new();
    let mut arguments = BSTR::new();
    hr(unsafe { exec.Path(&mut file) }, "verify runtime path")?;
    hr(
        unsafe { exec.Arguments(&mut arguments) },
        "verify runtime arguments",
    )?;
    require(
        eq_ignore_case(&file.to_string(), path) && arguments == "--autostart",
        "startup runtime action mismatch",
    )?;
    let settings = hr(unsafe { definition.Settings() }, "verify startup settings")?;
    let mut limit = BSTR::new();
    let mut battery = VARIANT_BOOL::default();
    let mut stop = VARIANT_BOOL::default();
    hr(
        unsafe { settings.ExecutionTimeLimit(&mut limit) },
        "verify execution limit",
    )?;
    hr(
        unsafe { settings.DisallowStartIfOnBatteries(&mut battery) },
        "verify startup battery setting",
    )?;
    hr(
        unsafe { settings.StopIfGoingOnBatteries(&mut stop) },
        "verify startup battery stop",
    )?;
    require(
        limit == "PT0S" && !battery.as_bool() && !stop.as_bool(),
        "runtime owns duration and power policy",
    )?;
    Ok(())
}

pub fn configure_startup_task(enabled: bool, runtime: &std::path::Path) -> Result<()> {
    let store = Store::new()?;
    let prior = store.task()?;
    if let Some(task) = &prior {
        require(
            store.owned(task)?,
            "Startup task name is owned by another user/application",
        )?;
    }
    if !enabled {
        if prior.is_some() {
            hr(
                unsafe { store.folder.DeleteTask(&BSTR::from(TASK_NAME), 0) },
                "disable startup task",
            )?;
        }
        let _ = legacy(true);
        return Ok(());
    }
    let path = std::path::absolute(runtime)
        .map_err(|error| Error::new(format!("startup path: {error}")))?;
    require(
        path.is_file()
            && !path.to_string_lossy().starts_with(r"\\")
            && !path.to_string_lossy().contains('"'),
        "local installed startup runtime required",
    )?;
    let definition = hr(
        unsafe { store.service.NewTask(0) },
        "create startup definition",
    )?;
    let registration = hr(
        unsafe { definition.RegistrationInfo() },
        "create startup registration",
    )?;
    hr(
        unsafe { registration.SetSource(&BSTR::from(TASK_SOURCE)) },
        "startup ownership",
    )?;
    hr(
        unsafe {
            registration.SetDescription(&BSTR::from(
                "Start the native wallpaper runtime at this user's logon; no UI or helper.",
            ))
        },
        "startup description",
    )?;
    let principal = hr(unsafe { definition.Principal() }, "startup principal")?;
    hr(
        unsafe { principal.SetUserId(&BSTR::from(store.user.clone())) },
        "startup user",
    )?;
    hr(
        unsafe { principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN) },
        "interactive startup",
    )?;
    hr(
        unsafe { principal.SetRunLevel(TASK_RUNLEVEL_LUA) },
        "unelevated startup",
    )?;
    let settings = hr(unsafe { definition.Settings() }, "startup settings")?;
    let yes = VARIANT_BOOL(-1);
    let no = VARIANT_BOOL(0);
    hr(unsafe { settings.SetEnabled(yes) }, "enable startup")?;
    hr(
        unsafe { settings.SetStartWhenAvailable(yes) },
        "startup availability",
    )?;
    hr(
        unsafe { settings.SetDisallowStartIfOnBatteries(no) },
        "startup on battery",
    )?;
    hr(
        unsafe { settings.SetStopIfGoingOnBatteries(no) },
        "runtime power ownership",
    )?;
    hr(
        unsafe { settings.SetRunOnlyIfIdle(no) },
        "startup without idle wait",
    )?;
    hr(
        unsafe { settings.SetRunOnlyIfNetworkAvailable(no) },
        "startup without network wait",
    )?;
    hr(
        unsafe { settings.SetExecutionTimeLimit(&BSTR::from("PT0S")) },
        "unlimited runtime lifetime",
    )?;
    hr(
        unsafe { settings.SetAllowHardTerminate(no) },
        "runtime graceful stop",
    )?;
    hr(
        unsafe {
            settings.SetMultipleInstances(
                windows::Win32::System::TaskScheduler::TASK_INSTANCES_IGNORE_NEW,
            )
        },
        "single task invocation",
    )?;
    hr(
        unsafe { settings.SetPriority(4) },
        "above normal startup priority",
    )?;
    let triggers = hr(unsafe { definition.Triggers() }, "startup triggers")?;
    let trigger = hr(
        unsafe { triggers.Create(TASK_TRIGGER_LOGON) },
        "startup logon trigger",
    )?;
    let login: ILogonTrigger = hr(trigger.cast(), "startup logon interface")?;
    hr(
        unsafe { login.SetUserId(&BSTR::from(store.user.clone())) },
        "startup trigger user",
    )?;
    hr(
        unsafe { login.SetDelay(&BSTR::from("PT0S")) },
        "zero startup delay",
    )?;
    let actions = hr(unsafe { definition.Actions() }, "startup actions")?;
    let action = hr(
        unsafe { actions.Create(TASK_ACTION_EXEC) },
        "startup executable action",
    )?;
    let exec: IExecAction = hr(action.cast(), "startup executable interface")?;
    let path_text = path.to_string_lossy().to_string();
    let parent = path
        .parent()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    hr(
        unsafe { exec.SetPath(&BSTR::from(path_text.clone())) },
        "startup runtime path",
    )?;
    hr(
        unsafe { exec.SetArguments(&BSTR::from("--autostart")) },
        "startup arguments",
    )?;
    hr(
        unsafe { exec.SetWorkingDirectory(&BSTR::from(parent)) },
        "startup working directory",
    )?;
    let user = variant_bstr(&BSTR::from(store.user.clone()));
    let empty = VARIANT::default();
    let registered = hr(
        unsafe {
            store.folder.RegisterTaskDefinition(
                &BSTR::from(TASK_NAME),
                &definition,
                TASK_CREATE_OR_UPDATE.0,
                &user.0,
                &empty,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &empty,
            )
        },
        "register interactive startup task",
    )?;
    verify(&store, &registered, &path_text)?;
    let _ = legacy(true);
    Ok(())
}

pub fn task_name() -> &'static str {
    TASK_NAME
}

pub fn task_source() -> &'static str {
    TASK_SOURCE
}

#[cfg(test)]
mod tests {
    use super::same_user;

    #[test]
    fn same_user_accepts_sid_bare_username_and_domain_forms() {
        let sid = crate::ipc::task_user_sid().unwrap();
        assert!(same_user(&sid, &sid));
        if let Ok(user) = std::env::var("USERNAME") {
            if !user.trim().is_empty() {
                assert!(same_user(&user, &sid));
                if let Ok(domain) = std::env::var("USERDOMAIN") {
                    if !domain.trim().is_empty() {
                        assert!(same_user(&format!("{domain}\\{user}"), &sid));
                    }
                }
            }
        }
        assert!(!same_user("nonexistent_litewall_test_user_99999", &sid));
        assert!(!same_user("", &sid));
    }
}
