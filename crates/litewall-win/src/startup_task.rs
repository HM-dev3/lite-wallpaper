//! Interactive current-user logon task. No password, elevated principal or
//! helper process. The task is owned by its Source marker and current user.

use crate::error::{hr, require};
use crate::strings::{eq_ignore_case, to_utf8_lossy, to_wide};
use litewall_core::{Error, Result};
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows::Win32::Security::{LookupAccountNameW, LookupAccountSidW, PSID, SID_NAME_USE};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::TaskScheduler::{
    IAction, IExecAction, ILogonTrigger, IRegisteredTask, ITaskDefinition, ITaskFolder,
    ITaskService, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN,
    TASK_RUNLEVEL_LUA, TASK_TRIGGER_LOGON,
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
        let source_text = source.to_string();
        let source_matches = source_text == TASK_SOURCE
            || (source_text.trim().is_empty() && definition_exec_is_ours(&definition));
        Ok(source_matches && same_user(&owner.to_string(), &self.user))
    }
}

fn definition_exec_is_ours(definition: &ITaskDefinition) -> bool {
    let Ok(actions) = (unsafe { definition.Actions() }) else {
        return false;
    };
    let mut count = 0i32;
    if unsafe { actions.Count(&mut count) }.is_err() || count != 1 {
        return false;
    }
    let Ok(action) = (unsafe { actions.get_Item(1) }) else {
        return false;
    };
    let Ok(exec) = action.cast::<IExecAction>() else {
        return false;
    };
    let mut file = BSTR::new();
    let mut args = BSTR::new();
    if unsafe { exec.Path(&mut file) }.is_err()
        || unsafe { exec.Arguments(&mut args) }.is_err()
    {
        return false;
    }
    is_our_runtime_exec(&file.to_string(), &args.to_string())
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

fn lookup_sid_account(sid_str: &str) -> Option<String> {
    let wide = to_wide(sid_str.trim());
    let mut psid = PSID::default();
    if unsafe { ConvertStringSidToSidW(windows::core::PCWSTR(wide.as_ptr()), &mut psid) }.is_err()
        || psid.0.is_null()
    {
        return None;
    }
    struct SidGuard(PSID);
    impl Drop for SidGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = windows::Win32::Foundation::LocalFree(Some(
                    windows::Win32::Foundation::HLOCAL(self.0 .0),
                ));
            }
        }
    }
    let _guard = SidGuard(psid);
    let mut name_len = 0u32;
    let mut dom_len = 0u32;
    let mut kind = SID_NAME_USE::default();
    let _ = unsafe {
        LookupAccountSidW(
            windows::core::PCWSTR::null(),
            psid,
            None,
            &mut name_len,
            None,
            &mut dom_len,
            &mut kind,
        )
    };
    if name_len == 0 || name_len > 32768 || dom_len > 32768 {
        return None;
    }
    let mut name_buf = vec![0u16; name_len as usize + 1];
    let mut dom_buf = vec![0u16; dom_len as usize + 1];
    if unsafe {
        LookupAccountSidW(
            windows::core::PCWSTR::null(),
            psid,
            Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
            &mut name_len,
            Some(windows::core::PWSTR(dom_buf.as_mut_ptr())),
            &mut dom_len,
            &mut kind,
        )
    }
    .is_err()
    {
        return None;
    }
    let account = to_utf8_lossy(&name_buf[..name_len as usize]);
    let domain = to_utf8_lossy(&dom_buf[..dom_len as usize]);
    if account.is_empty() {
        None
    } else if domain.is_empty() {
        Some(account)
    } else {
        Some(format!("{domain}\\{account}"))
    }
}

fn is_current_user_name(name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    let Ok(user) = std::env::var("USERNAME") else {
        return false;
    };
    let user = user.trim();
    if user.is_empty() {
        return false;
    }
    if eq_ignore_case(name, user) || eq_ignore_case(name, &format!(".\\{user}")) {
        return true;
    }
    for var in ["USERDOMAIN", "COMPUTERNAME"] {
        if let Ok(prefix) = std::env::var(var) {
            let prefix = prefix.trim();
            if !prefix.is_empty() && eq_ignore_case(name, &format!("{prefix}\\{user}")) {
                return true;
            }
        }
    }
    false
}

fn same_user(name: &str, expected: &str) -> bool {
    let name = name.trim();
    let expected = expected.trim();
    if name.is_empty() || expected.is_empty() {
        return false;
    }
    if eq_ignore_case(name, expected) {
        return true;
    }
    let expanded_dot = name.strip_prefix(".\\").and_then(|bare| {
        std::env::var("COMPUTERNAME")
            .ok()
            .or_else(|| std::env::var("USERDOMAIN").ok())
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .map(|p| format!("{p}\\{bare}"))
    });
    // Task Scheduler returns canonical or bare account names even when registered by SID.
    if lookup_sid(name).is_some_and(|sid| eq_ignore_case(&sid, expected)) {
        return true;
    }
    if let Some(ref qualified) = expanded_dot {
        if lookup_sid(qualified).is_some_and(|sid| eq_ignore_case(&sid, expected)) {
            return true;
        }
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
    if let Some(canonical) = lookup_sid_account(expected) {
        if eq_ignore_case(&canonical, name)
            || expanded_dot
                .as_deref()
                .is_some_and(|q| eq_ignore_case(&canonical, q))
            || (!name.contains('\\')
                && !name.contains('@')
                && canonical
                    .rsplit('\\')
                    .next()
                    .is_some_and(|bare| eq_ignore_case(bare, name)))
        {
            return true;
        }
    }
    is_current_user_name(name)
        && crate::ipc::task_user_sid().is_ok_and(|sid| eq_ignore_case(&sid, expected))
}

fn is_our_runtime_filename(name: &str) -> bool {
    eq_ignore_case(name, "LiteWallpaper.Runtime.exe")
        || eq_ignore_case(name, "LiteWallpaperRuntime.exe")
        || eq_ignore_case(name, "QuietWall.Runtime.exe")
        || eq_ignore_case(name, "quietwall-runtime.exe")
}

fn is_autostart_arg(args: &str) -> bool {
    eq_ignore_case(args.trim(), "--autostart")
}

fn clean_exec_path(path: &str) -> &str {
    let trimmed = path.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

fn is_our_runtime_exec(path: &str, args: &str) -> bool {
    let clean = clean_exec_path(path);
    let name = std::path::Path::new(clean)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    is_our_runtime_filename(&name) && is_autostart_arg(args)
}

fn same_exec_action(actual_path: &str, actual_args: &str, expected_path: &str) -> bool {
    eq_ignore_case(clean_exec_path(actual_path), clean_exec_path(expected_path))
        && is_autostart_arg(actual_args)
}

fn ours(command: &str) -> bool {
    let text = command.trim_end_matches([' ', '\t']);
    let suffix = " --autostart";
    if text.len() < suffix.len() {
        return false;
    }
    let split = text.len() - suffix.len();
    if !text.is_char_boundary(split) || !eq_ignore_case(&text[split..], suffix) {
        return false;
    }
    let stem = clean_exec_path(&text[..split]);
    let name = std::path::Path::new(stem)
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_default();
    is_our_runtime_filename(&name)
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
        same_exec_action(&file.to_string(), &arguments.to_string(), path),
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

fn is_task_scheduler_access_or_unavailable(err: &Error) -> bool {
    let lower = err.message().to_ascii_lowercase();
    [
        "2147942405", // 0x80070005 E_ACCESSDENIED
        "80070005",
        "2147943458", // 0x80070422 ERROR_SERVICE_DISABLED
        "80070422",
        "2147750677", // 0x80041315 SCHED_E_SERVICE_NOT_RUNNING
        "80041315",
        "2147944122", // 0x800706BA RPC_S_SERVER_UNAVAILABLE
        "800706ba",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn format_run_key_command(path: &str) -> String {
    format!("\"{}\" --autostart", clean_exec_path(path))
}

fn set_run_key_startup(path: &std::path::Path) -> Result<()> {
    let path_text = path.to_string_lossy().to_string();
    let command = format_run_key_command(&path_text);
    let run_key = to_wide(RUN_KEY);
    let value_name = to_wide(LEGACY_NAMES[0]);
    let wide_cmd = to_wide(&command);
    let bytes = unsafe {
        core::slice::from_raw_parts(wide_cmd.as_ptr() as *const u8, wide_cmd.len() * 2)
    };
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            windows::core::PCWSTR(run_key.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if status.0 != 0 {
        return Err(Error::new(format!(
            "open current-user Run key status={}",
            status.0
        )));
    }
    let write_status = unsafe {
        RegSetValueExW(
            hkey,
            windows::core::PCWSTR(value_name.as_ptr()),
            None,
            REG_SZ,
            Some(bytes),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if write_status.0 != 0 {
        return Err(Error::new(format!(
            "write current-user Run startup status={}",
            write_status.0
        )));
    }
    require(
        legacy_startup_enabled(),
        "verify current-user Run startup entry",
    )?;
    Ok(())
}

fn register_scheduled_task(path: &std::path::Path, priority: i32) -> Result<()> {
    let store = Store::new()?;
    let prior = store.task()?;
    if let Some(task) = &prior {
        require(
            store.owned(task)?,
            "Startup task name is owned by another user/application",
        )?;
    }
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
        unsafe { settings.SetPriority(priority) },
        "startup task priority",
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
    Ok(())
}

pub fn configure_startup_task(enabled: bool, runtime: &std::path::Path) -> Result<()> {
    if !enabled {
        let _ = legacy(true);
        let store = match Store::new() {
            Ok(store) => store,
            Err(err) if is_task_scheduler_access_or_unavailable(&err) => return Ok(()),
            Err(err) => return Err(err),
        };
        let prior = match store.task() {
            Ok(task) => task,
            Err(err) if is_task_scheduler_access_or_unavailable(&err) => return Ok(()),
            Err(err) => return Err(err),
        };
        if let Some(task) = &prior {
            require(
                store.owned(task)?,
                "Startup task name is owned by another user/application",
            )?;
            if let Err(error) = unsafe { store.folder.DeleteTask(&BSTR::from(TASK_NAME), 0) } {
                let code = error.code().0 as u32;
                if code != 0x8007_0002 && code != 0x8007_0003 {
                    let wrapped = Error::new(format!("disable startup task HRESULT={code}"));
                    if !is_task_scheduler_access_or_unavailable(&wrapped) {
                        return Err(wrapped);
                    }
                }
            }
        }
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
    match register_scheduled_task(&path, 4) {
        Ok(()) => {
            let _ = legacy(true);
            Ok(())
        }
        Err(err) if is_task_scheduler_access_or_unavailable(&err) => {
            match register_scheduled_task(&path, 7) {
                Ok(()) => {
                    let _ = legacy(true);
                    Ok(())
                }
                Err(retry_err) if is_task_scheduler_access_or_unavailable(&retry_err) => {
                    set_run_key_startup(&path)
                }
                Err(retry_err) => Err(retry_err),
            }
        }
        Err(err) => Err(err),
    }
}

pub fn task_name() -> &'static str {
    TASK_NAME
}

pub fn task_source() -> &'static str {
    TASK_SOURCE
}

#[cfg(test)]
mod tests {
    use super::{is_our_runtime_exec, ours, same_exec_action, same_user};

    #[test]
    fn same_exec_action_handles_quotes_spaces_and_case() {
        let path_with_space = r"C:\Program Files\Lite Wallpaper\LiteWallpaper.Runtime.exe";
        assert!(same_exec_action(
            path_with_space,
            "--autostart",
            path_with_space
        ));
        assert!(same_exec_action(
            &format!("\"{path_with_space}\""),
            " --AutoStart ",
            &path_with_space.to_ascii_lowercase()
        ));
        assert!(same_exec_action(
            r"C:\Program Files\LiteWallpaper\LiteWallpaper.Runtime.exe",
            "--autostart",
            r"c:\program files\litewallpaper\litewallpaper.runtime.exe"
        ));
        assert!(!same_exec_action(
            r"C:\Program Files\Other\Other.exe",
            "--autostart",
            path_with_space
        ));
        assert!(!same_exec_action(path_with_space, "--start", path_with_space));
    }

    #[test]
    fn is_our_runtime_exec_accepts_known_binaries_and_rejects_foreign() {
        for exe in [
            r"D:\LiteWallpaper\LiteWallpaper.Runtime.exe",
            r#""C:\Program Files\Lite Wallpaper\LiteWallpaperRuntime.exe""#,
            r"C:\Apps\QuietWall.Runtime.exe",
            r"C:\Apps\quietwall-runtime.exe",
        ] {
            assert!(is_our_runtime_exec(exe, "--autostart"), "expected {exe}");
            assert!(is_our_runtime_exec(exe, " --AutoStart "), "expected {exe}");
        }
        assert!(!is_our_runtime_exec(
            r"D:\LiteWallpaper\LiteWallpaper.Runtime.exe",
            "--start"
        ));
        assert!(!is_our_runtime_exec(
            r"C:\Windows\System32\cmd.exe",
            "--autostart"
        ));
    }

    #[test]
    fn ours_matches_legacy_run_commands_case_insensitively() {
        assert!(ours(
            r#""C:\Program Files\Lite Wallpaper\LiteWallpaper.Runtime.exe" --autostart"#
        ));
        assert!(ours(
            r"D:\LiteWallpaper\LiteWallpaperRuntime.exe --AutoStart  "
        ));
        assert!(ours(r#""D:\QuietWall\QuietWall.Runtime.exe" --autostart"#));
        assert!(!ours(r#""C:\Other\app.exe" --autostart"#));
        assert!(!ours(
            r#""D:\LiteWallpaper\LiteWallpaper.Runtime.exe" --start"#
        ));
    }

    #[test]
    fn same_user_accepts_sid_bare_username_and_domain_forms() {
        let sid = crate::ipc::task_user_sid().unwrap();
        assert!(same_user(&sid, &sid));
        assert!(same_user(&format!("  {}  ", sid.to_ascii_lowercase()), &sid));
        if let Some(canonical) = super::lookup_sid_account(&sid) {
            assert!(same_user(&canonical, &sid));
            assert!(same_user(&canonical.to_ascii_uppercase(), &sid));
            assert!(same_user(&format!("  {canonical}  "), &sid));
            if let Some(bare) = canonical.rsplit('\\').next() {
                assert!(same_user(bare, &sid));
                assert!(same_user(&format!(" {bare} "), &sid));
            }
        }
        if let Ok(user) = std::env::var("USERNAME") {
            let user = user.trim();
            if !user.is_empty() {
                assert!(same_user(user, &sid));
                assert!(same_user(&format!(".\\{user}"), &sid));
                assert!(same_user(&user.to_ascii_uppercase(), &sid));
                assert!(!same_user(user, "S-1-5-21-0-0-0-99999"));
                for var in ["USERDOMAIN", "COMPUTERNAME"] {
                    if let Ok(prefix) = std::env::var(var) {
                        let prefix = prefix.trim();
                        if !prefix.is_empty() {
                            assert!(same_user(&format!("{prefix}\\{user}"), &sid));
                        }
                    }
                }
            }
        }
        assert!(!same_user("NT AUTHORITY\\SYSTEM", &sid));
        assert!(!same_user("nonexistent_litewall_test_user_99999", &sid));
        assert!(!same_user("", &sid));
        assert!(!same_user("   ", &sid));
    }

    #[test]
    fn access_denied_and_scheduler_unavailable_errors_trigger_fallback() {
        for msg in [
            "register interactive startup task HRESULT=2147942405",
            "startup Task Scheduler connection HRESULT=0x80070005",
            "startup Task Scheduler HRESULT=2147943458",
            "startup task folder HRESULT=2147750677",
            "read startup task HRESULT=2147944122",
        ] {
            assert!(
                super::is_task_scheduler_access_or_unavailable(&litewall_core::Error::new(msg)),
                "expected fallback for: {msg}"
            );
        }
        for msg in [
            "Startup task name is owned by another user/application",
            "local installed startup runtime required",
            "startup runtime action mismatch",
        ] {
            assert!(
                !super::is_task_scheduler_access_or_unavailable(&litewall_core::Error::new(msg)),
                "must NOT fallback for: {msg}"
            );
        }
    }

    #[test]
    fn format_run_key_command_quotes_spaces_and_matches_ours() {
        let cmd = super::format_run_key_command(r"D:\file\LiteWallpaper\LiteWallpaper.Runtime.exe");
        assert_eq!(
            cmd,
            r#""D:\file\LiteWallpaper\LiteWallpaper.Runtime.exe" --autostart"#
        );
        assert!(ours(&cmd));
        let spaced = super::format_run_key_command(
            r#""C:\Program Files\Lite Wallpaper\LiteWallpaper.Runtime.exe""#,
        );
        assert_eq!(
            spaced,
            r#""C:\Program Files\Lite Wallpaper\LiteWallpaper.Runtime.exe" --autostart"#
        );
        assert!(ours(&spaced));
    }
}
