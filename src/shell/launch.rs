use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Opens a file, shortcut or folder with its default handler.
pub fn open(path: &Path) {
    let target = HSTRING::from(path.as_os_str());
    unsafe {
        ShellExecuteW(None, &HSTRING::from("open"), &target, None, None, SW_SHOWNORMAL);
    }
}

/// Reveals a path in File Explorer.
pub fn reveal(path: &Path) {
    let arg = format!("/select,\"{}\"", path.display());
    unsafe {
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from("explorer.exe"),
            &HSTRING::from(arg),
            None,
            SW_SHOWNORMAL,
        );
    }
}
