use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "TransparentFolder";

/// Registers (or removes) the standard per-user `HKCU\...\Run` startup entry.
///
/// Using the native Win32 Registry API directly (and skipping writes when the value
/// already matches) avoids spawning `schtasks.exe` with temp XML files, which can
/// trigger false-positive behavioral alerts on unsigned open-source binaries.
pub fn apply(enabled: bool) {
    if enabled {
        register();
    } else {
        delete();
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

    let desired = format!("\"{}\" --autostart", exe.display());
    if read_current().as_deref() == Some(desired.as_str()) {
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

fn read_current() -> Option<String> {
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

fn delete() {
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
