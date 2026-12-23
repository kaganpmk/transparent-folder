use windows::core::{Interface, BSTR, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, ITaskService, TaskScheduler, TASK_ACTION_EXEC,
    TASK_CREATE_OR_UPDATE, TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN,
    TASK_RUNLEVEL_LUA, TASK_TRIGGER_LOGON,
};
use windows::Win32::System::Variant::VARIANT;

const TASK_NAME: &str = "TransparentFolder";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "TransparentFolder";

/// Registers (or removes) instant-on-logon startup via the official Windows Task Scheduler
/// 2.0 COM API (`ITaskService`, zero child processes, zero temp XML files).
///
/// Unlike `HKCU\...\Run` — which Windows 11 Explorer deliberately stalls by 20–60 seconds
/// behind OneDrive/Steam/Discord/Edge — a `TASK_TRIGGER_LOGON` task with `PT0S` delay
/// launches the millisecond the user logs in. Falls back to `HKCU\...\Run` only if COM
/// Task Scheduler is unavailable or blocked by group policy.
pub fn apply(enabled: bool) {
    if enabled {
        register();
    } else {
        let _ = delete_task();
        delete_run_key();
    }
}

fn register() {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };

    // Never let a temporary or cargo target binary hijack the real autostart entry.
    let lower = exe.to_string_lossy().to_lowercase();
    if let Ok(tmp) = std::env::var("TEMP") {
        if lower.starts_with(&tmp.to_lowercase()) {
            return;
        }
    }
    if lower.contains("\\target\\") {
        return;
    }

    let exe_str = exe.display().to_string();
    if register_task(&exe_str).is_ok() {
        // Ensure HKCU\...\Run doesn't double-launch a second instance later.
        delete_run_key();
        return;
    }

    // Fallback if Task Scheduler is disabled by policy.
    register_run_key(&exe_str);
}

fn register_task(exe_str: &str) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let root = service.GetFolder(&BSTR::from("\\"))?;

        // Fast read-only check: skip writing if the task already points to this exact binary.
        if let Ok(existing) = root.GetTask(&BSTR::from(TASK_NAME)) {
            if let Ok(def) = existing.Definition() {
                if let Ok(actions) = def.Actions() {
                    if let Ok(act) = actions.get_Item(1) {
                        if let Ok(exec) = act.cast::<IExecAction>() {
                            let mut cur_path_bstr = BSTR::new();
                            let mut cur_args_bstr = BSTR::new();
                            let _ = exec.Path(&mut cur_path_bstr);
                            let _ = exec.Arguments(&mut cur_args_bstr);
                            let cur_path = String::from_utf16_lossy(&cur_path_bstr);
                            let cur_args = String::from_utf16_lossy(&cur_args_bstr);
                            if cur_path.eq_ignore_ascii_case(exe_str)
                                && cur_args.trim() == "--autostart"
                            {
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }

        let def = service.NewTask(0)?;

        if let Ok(reg_info) = def.RegistrationInfo() {
            let _ = reg_info.SetAuthor(&BSTR::from("Pamuk Tech"));
            let _ = reg_info.SetDescription(&BSTR::from(
                "Transparent Folder — instant logon launcher for glass desktop folders",
            ));
        }

        let user_id = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
            (Ok(d), Ok(u)) if !d.is_empty() && !u.is_empty() => format!("{d}\\{u}"),
            (_, Ok(u)) => u,
            _ => String::new(),
        };

        if let Ok(principal) = def.Principal() {
            if !user_id.is_empty() {
                let _ = principal.SetUserId(&BSTR::from(&user_id));
            }
            let _ = principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN);
            let _ = principal.SetRunLevel(TASK_RUNLEVEL_LUA);
        }

        if let Ok(settings) = def.Settings() {
            let _ = settings.SetEnabled(VARIANT_TRUE);
            let _ = settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE);
            let _ = settings.SetStopIfGoingOnBatteries(VARIANT_FALSE);
            let _ = settings.SetStartWhenAvailable(VARIANT_TRUE);
            let _ = settings.SetExecutionTimeLimit(&BSTR::from("PT0S"));
            let _ = settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW);
        }

        let triggers = def.Triggers()?;
        let trigger = triggers.Create(TASK_TRIGGER_LOGON)?;
        if let Ok(logon) = trigger.cast::<ILogonTrigger>() {
            let _ = logon.SetEnabled(VARIANT_TRUE);
            if !user_id.is_empty() {
                let _ = logon.SetUserId(&BSTR::from(&user_id));
            }
        }

        let actions = def.Actions()?;
        let action = actions.Create(TASK_ACTION_EXEC)?;
        let exec: IExecAction = action.cast()?;
        exec.SetPath(&BSTR::from(exe_str))?;
        exec.SetArguments(&BSTR::from("--autostart"))?;

        root.RegisterTaskDefinition(
            &BSTR::from(TASK_NAME),
            &def,
            TASK_CREATE_OR_UPDATE.0,
            &empty,
            &empty,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &empty,
        )?;
        Ok(())
    }
}

fn delete_task() -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let root = service.GetFolder(&BSTR::from("\\"))?;
        let _ = root.DeleteTask(&BSTR::from(TASK_NAME), 0);
        Ok(())
    }
}

fn register_run_key(exe_str: &str) {
    let desired = format!("\"{exe_str}\" --autostart");
    if read_run_key().as_deref() == Some(desired.as_str()) {
        return;
    }

    let wp: Vec<u16> = RUN_KEY.encode_utf16().chain(std::iter::once(0)).collect();
    let mut key = HKEY::default();
    if unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wp.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    } != ERROR_SUCCESS
    {
        return;
    }

    let wn: Vec<u16> = VALUE_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    let wv: Vec<u16> = desired.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(wv.as_ptr() as *const u8, wv.len() * 2) };
    let _ = unsafe { RegSetValueExW(key, PCWSTR(wn.as_ptr()), None, REG_SZ, Some(bytes)) };
    let _ = unsafe { RegCloseKey(key) };
}

fn read_run_key() -> Option<String> {
    let wp: Vec<u16> = RUN_KEY.encode_utf16().chain(std::iter::once(0)).collect();
    let mut key = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wp.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    } != ERROR_SUCCESS
    {
        return None;
    }

    let wn: Vec<u16> = VALUE_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = [0u16; 520];
    let mut byte_len = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wn.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let u16_len = (byte_len as usize) / 2;
    let slice = &buf[..u16_len.min(buf.len())];
    let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    Some(String::from_utf16_lossy(&slice[..nul]))
}

fn delete_run_key() {
    let wp: Vec<u16> = RUN_KEY.encode_utf16().chain(std::iter::once(0)).collect();
    let mut key = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wp.as_ptr()),
            None,
            KEY_WRITE,
            &mut key,
        )
    } == ERROR_SUCCESS
    {
        let wn: Vec<u16> = VALUE_NAME.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = unsafe { RegDeleteValueW(key, PCWSTR(wn.as_ptr())) };
        let _ = unsafe { RegCloseKey(key) };
    }
}
