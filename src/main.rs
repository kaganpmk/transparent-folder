//! Transparent Folder — native Rust translucent glass desktop folders for Windows 11.
#![windows_subsystem = "windows"]

mod app;
mod autostart;
mod dropfiles;
mod i18n;
mod layered;
mod paths;
mod shell;
mod state;
mod ui;
mod wallpaper;

use std::path::PathBuf;
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, LPARAM, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetCursorPos, PostMessageW};

const EMBEDDED_ICO: &[u8] = include_bytes!("../assets/transparent-folder.ico");
const EXPLORER_CLSID: &str = "{7E4B2F91-8C3A-4D52-9B1E-3A6F4C8D2E10}";

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!(
            "PANIC: {info}\n{}",
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::write(paths::data_root().join("panic.log"), msg);
    }));

    let started = Instant::now();

    // Cleanly stop any running instance and remove all autostart / shell / Explorer registrations.
    // User files inside `%LocalAppData%\TransparentFolder\vault\` are never deleted.
    if std::env::args().any(|a| a == "--uninstall") {
        run_uninstall();
        return;
    }

    // Internal helper: renders a 1:1 pixel-accurate showcase image using the real
    // tile::render / panel::render engine and real Windows shell icons.
    if let Some(pos) = std::env::args().position(|a| a == "--render-showcase") {
        if let Some(out) = std::env::args().nth(pos + 1) {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let st = state::load();
            app::render_showcase(&st, std::path::Path::new(&out));
        }
        return;
    }

    // Right-click -> "Yeni -> Cam Klasör" / "Yeni cam klasör" notifies the running instance
    // immediately via WM_APP_NEW_FOLDER (zero latency, zero disk polling).
    if std::env::args().any(|a| a == "--new-folder") {
        let mut pt = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pt) };
        let sent = unsafe {
            match FindWindowW(None, w!("TransparentFolder")) {
                Ok(hwnd) if !hwnd.0.is_null() => PostMessageW(
                    Some(hwnd),
                    dropfiles::WM_APP_NEW_FOLDER,
                    WPARAM(pt.x as usize),
                    LPARAM(pt.y as isize),
                )
                .is_ok(),
                _ => false,
            }
        };
        if !sent {
            let _ = std::fs::write(
                paths::data_root().join("new-folder.request"),
                format!("{},{}", pt.x, pt.y),
            );
        }
        return;
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let mutex = unsafe {
        CreateMutexW(
            None,
            true,
            w!("Global\\TransparentFolder_SingleInstance_Mutex_v1"),
        )
    };
    if mutex.is_err() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }

    let ico_path = ensure_icon_file();
    ensure_context_menu(&ico_path);
    ensure_explorer_nav(&ico_path);

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }

    let state = state::load();

    if let Err(err) = app::run(state, started) {
        let _ = std::fs::write(
            paths::data_root().join("panic.log"),
            format!("event loop error: {err}"),
        );
    }
}

/// Ensures `%LocalAppData%\TransparentFolder\transparent-folder.ico` exists from the embedded bytes.
fn ensure_icon_file() -> PathBuf {
    let path = paths::data_root().join("transparent-folder.ico");
    let needs_write = std::fs::metadata(&path)
        .map(|m| m.len() != EMBEDDED_ICO.len() as u64)
        .unwrap_or(true);
    if needs_write {
        let _ = std::fs::write(&path, EMBEDDED_ICO);
    }
    path
}

fn reg_set_sz(path: &str, name: &str, value: &str, expand: bool) {
    let wp: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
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
    let wn: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let wv: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(wv.as_ptr() as *const u8, wv.len() * 2) };
    let _ = unsafe {
        RegSetValueExW(
            key,
            PCWSTR(wn.as_ptr()),
            None,
            if expand { REG_EXPAND_SZ } else { REG_SZ },
            Some(bytes),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
}

fn reg_set_dword(path: &str, name: &str, val: u32) {
    let wp: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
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
    let wn: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = val.to_le_bytes();
    let _ = unsafe { RegSetValueExW(key, PCWSTR(wn.as_ptr()), None, REG_DWORD, Some(&bytes)) };
    let _ = unsafe { RegCloseKey(key) };
}

fn reg_delete_value(path: &str, name: &str) {
    let wp: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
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
        let wn: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = unsafe { RegDeleteValueW(key, PCWSTR(wn.as_ptr())) };
        let _ = unsafe { RegCloseKey(key) };
    }
}

fn reg_delete_tree(path: &str) {
    let wp: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wp.as_ptr())) };
}

/// Registers the desktop right-click entry (both Windows 11 `ShellNew` and classic
/// `DesktopBackground\Shell`) with our custom glass folder icon.
fn ensure_context_menu(ico_path: &PathBuf) {
    let exe = std::env::current_exe().unwrap_or_default();
    let exe_s = exe.display().to_string();
    let cmd = format!("\"{exe_s}\" --new-folder");
    let icon_val = format!("{},0", ico_path.display());

    reg_set_sz(
        "Software\\Classes\\.tfolder",
        "",
        "TransparentFolder.CamFolder",
        false,
    );
    reg_set_sz(
        "Software\\Classes\\TransparentFolder.CamFolder",
        "",
        i18n::shell_new_name(),
        false,
    );
    reg_set_sz(
        "Software\\Classes\\TransparentFolder.CamFolder\\DefaultIcon",
        "",
        &icon_val,
        false,
    );

    // Ensure legacy NullFile is removed so Explorer never drops a .tfolder file.
    reg_delete_value("Software\\Classes\\.tfolder\\ShellNew", "NullFile");
    reg_set_sz("Software\\Classes\\.tfolder\\ShellNew", "Command", &cmd, false);

    for root in ["DesktopBackground", "Directory\\Background"] {
        let base = format!("Software\\Classes\\{root}\\Shell\\TransparentFolderNew");
        reg_set_sz(&base, "", i18n::context_menu_new(), false);
        reg_set_sz(&base, "Icon", &icon_val, false);
        reg_set_sz(&base, "Position", "Top", false);
        reg_set_sz(&format!("{base}\\command"), "", &cmd, false);
    }
}

/// Ensures the "Cam Klasörler" navigation node in Windows File Explorer's sidebar
/// points to `%LocalAppData%\TransparentFolder\vault` without appearing on the desktop.
fn ensure_explorer_nav(ico_path: &PathBuf) {
    let base = format!("Software\\Classes\\CLSID\\{EXPLORER_CLSID}");
    let vault = paths::vault_root().display().to_string();
    let icon_val = format!("{},0", ico_path.display());

    let sidebar_name = i18n::explorer_sidebar_name();
    reg_set_sz(&base, "", sidebar_name, false);
    reg_set_dword(&base, "System.IsPinnedToNameSpaceTree", 1);
    reg_set_dword(&base, "SortOrderIndex", 0x42);
    reg_set_sz(&format!("{base}\\DefaultIcon"), "", &icon_val, false);
    reg_set_sz(
        &format!("{base}\\InProcServer32"),
        "",
        "%SYSTEMROOT%\\system32\\shell32.dll",
        true,
    );
    reg_set_sz(
        &format!("{base}\\InProcServer32"),
        "ThreadingModel",
        "Apartment",
        false,
    );
    reg_set_sz(
        &format!("{base}\\Instance"),
        "CLSID",
        "{0E5AAE11-A475-4c5b-AB00-C66DE400274E}",
        false,
    );
    reg_set_dword(&format!("{base}\\Instance\\InitPropertyBag"), "Attributes", 0x11);
    reg_set_sz(
        &format!("{base}\\Instance\\InitPropertyBag"),
        "TargetFolderPath",
        &vault,
        false,
    );
    reg_set_dword(&format!("{base}\\ShellFolder"), "FolderValueFlags", 0x28);
    reg_set_dword(&format!("{base}\\ShellFolder"), "Attributes", 0xF080_004D);

    reg_set_sz(
        &format!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Desktop\\NameSpace\\{EXPLORER_CLSID}"
        ),
        "",
        sidebar_name,
        false,
    );
    reg_set_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\HideDesktopIcons\\NewStartPanel",
        EXPLORER_CLSID,
        1,
    );
}

fn run_uninstall() {
    // 1. Ask any running instance to exit cleanly.
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, w!("TransparentFolder")) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(Some(hwnd), dropfiles::WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(250));

    // 2. Remove logon scheduled task and any legacy Run entry.
    autostart::apply(false);
    reg_delete_value(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "TransparentFolder",
    );

    // 3. Remove right-click ShellNew, classic context menu, and Explorer sidebar registrations.
    reg_delete_tree("Software\\Classes\\.tfolder");
    reg_delete_tree("Software\\Classes\\.dfolder");
    reg_delete_tree("Software\\Classes\\TransparentFolder.CamFolder");
    reg_delete_tree("Software\\Classes\\TransparentFolder.GlassFolder");
    reg_delete_tree("Software\\Classes\\DesktopBackground\\Shell\\TransparentFolderNew");
    reg_delete_tree("Software\\Classes\\Directory\\Background\\Shell\\TransparentFolderNew");
    reg_delete_tree(&format!("Software\\Classes\\CLSID\\{EXPLORER_CLSID}"));
    reg_delete_tree(&format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Desktop\\NameSpace\\{EXPLORER_CLSID}"
    ));
    reg_delete_value(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\HideDesktopIcons\\NewStartPanel",
        EXPLORER_CLSID,
    );

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

pub fn trace(started: &Instant, label: &str) {
    if std::env::var("TF_TRACE").is_err() {
        return;
    }
    use std::io::Write;
    let path = paths::startup_log();
    let line = format!("{:>6} ms  {}\n", started.elapsed().as_millis(), label);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}
