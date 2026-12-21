use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{
    DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, RemoveWindowSubclass,
    SetWindowSubclass, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, HWND_NOTOPMOST, HWND_TOPMOST, MSGFLT_ALLOW, SWP_NOZORDER,
    WINDOWPOS,
};

const WM_MOUSEACTIVATE: u32 = 0x0021;
const WM_WINDOWPOSCHANGING: u32 = 0x0046;
const WM_DROPFILES: u32 = 0x0233;
pub const WM_APP_NEW_FOLDER: u32 = 0x8001; // WM_APP + 1
pub const WM_APP_QUIT: u32 = 0x8002; // WM_APP + 2

const MA_NOACTIVATE: isize = 3;
const SUBCLASS_ID: usize = 0x5446;

#[derive(Clone, Copy, Debug)]
pub struct HookMode {
    /// Keep window strictly above the desktop and below all normal apps.
    pub desktop_pinned: bool,
    /// True for a `pin_mode == 2` desktop-locked expanded panel (must sit above collapsed tiles).
    pub locked_panel: bool,
    /// Return MA_NOACTIVATE on mouse clicks so foreground apps keep focus.
    pub no_activate: bool,
}

impl Default for HookMode {
    fn default() -> Self {
        Self {
            desktop_pinned: true,
            locked_panel: false,
            no_activate: true,
        }
    }
}

type DropHandler = Box<dyn Fn(isize, Vec<PathBuf>) + Send + Sync>;
type NewFolderHandler = Box<dyn Fn(i32, i32) + Send + Sync>;
type QuitHandler = Box<dyn Fn() + Send + Sync>;

fn modes() -> &'static Mutex<HashMap<isize, HookMode>> {
    static M: OnceLock<Mutex<HashMap<isize, HookMode>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

fn handler() -> &'static Mutex<Option<DropHandler>> {
    static H: OnceLock<Mutex<Option<DropHandler>>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(None))
}

fn new_folder_handler() -> &'static Mutex<Option<NewFolderHandler>> {
    static NH: OnceLock<Mutex<Option<NewFolderHandler>>> = OnceLock::new();
    NH.get_or_init(|| Mutex::new(None))
}

fn quit_handler() -> &'static Mutex<Option<QuitHandler>> {
    static QH: OnceLock<Mutex<Option<QuitHandler>>> = OnceLock::new();
    QH.get_or_init(|| Mutex::new(None))
}

pub fn set_new_folder_handler(cb: impl Fn(i32, i32) + Send + Sync + 'static) {
    let mut h = new_folder_handler().lock().unwrap();
    *h = Some(Box::new(cb));
}

pub fn set_quit_handler(cb: impl Fn() + Send + Sync + 'static) {
    let mut h = quit_handler().lock().unwrap();
    *h = Some(Box::new(cb));
}

pub fn set_mode(hwnd: HWND, mode: HookMode) {
    modes().lock().unwrap().insert(hwnd.0 as isize, mode);
}

/// Installs the Win32 subclass on the hidden IPC window (handles `WM_APP_NEW_FOLDER`
/// and `WM_APP_QUIT` without touching the global file-drop handler).
pub fn enable_ipc(hwnd: HWND) {
    modes().lock().unwrap().insert(
        hwnd.0 as isize,
        HookMode {
            desktop_pinned: false,
            locked_panel: false,
            no_activate: true,
        },
    );
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
    }
}

/// Installs the Win32 subclass on `hwnd`:
/// - `WM_DROPFILES` for dragging files into the folder
/// - `WM_WINDOWPOSCHANGING` to keep collapsed/desktop-locked windows below real apps
/// - `WM_MOUSEACTIVATE` to prevent stealing focus while collapsed or hover-previewing
/// - `WM_APP_NEW_FOLDER` for zero-latency IPC from `--new-folder`
pub fn enable(
    hwnd: HWND,
    on_drop: impl Fn(isize, Vec<PathBuf>) + Send + Sync + 'static,
) {
    {
        let mut h = handler().lock().unwrap();
        if h.is_none() {
            *h = Some(Box::new(on_drop));
        }
    }
    modes()
        .lock()
        .unwrap()
        .insert(hwnd.0 as isize, HookMode::default());

    unsafe {
        DragAcceptFiles(hwnd, true);
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_DROPFILES, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(hwnd, 0x0049, MSGFLT_ALLOW, None); // WM_COPYGLOBALDATA
        let _ = ChangeWindowMessageFilterEx(hwnd, 0x004A, MSGFLT_ALLOW, None); // WM_COPYDATA
        let _ = SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0);
    }
}

pub fn disable(hwnd: HWND) {
    modes().lock().unwrap().remove(&(hwnd.0 as isize));
    unsafe {
        let _ = RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID);
    }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_APP_NEW_FOLDER => {
            let x = wparam.0 as i32;
            let y = lparam.0 as i32;
            if let Some(cb) = new_folder_handler().lock().unwrap().as_ref() {
                cb(x, y);
            }
            return LRESULT(0);
        }
        WM_APP_QUIT => {
            if let Some(cb) = quit_handler().lock().unwrap().as_ref() {
                cb();
            }
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE => {
            let no_act = modes()
                .lock()
                .ok()
                .and_then(|m| m.get(&(hwnd.0 as isize)).map(|v| v.no_activate))
                .unwrap_or(false);
            if no_act {
                return LRESULT(MA_NOACTIVATE);
            }
        }
        WM_WINDOWPOSCHANGING => {
            let (desktop_pinned, is_locked_panel, any_locked_panel) = modes()
                .lock()
                .ok()
                .map(|m| {
                    let cur = m.get(&(hwnd.0 as isize)).copied().unwrap_or_default();
                    let other_locked = m
                        .iter()
                        .find(|(&k, v)| k != hwnd.0 as isize && v.locked_panel)
                        .map(|(&k, _)| HWND(k as *mut std::ffi::c_void));
                    (cur.desktop_pinned, cur.locked_panel, other_locked)
                })
                .unwrap_or((false, false, None));
            if desktop_pinned && lparam.0 != 0 {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                // Never override an explicit HWND_NOTOPMOST / HWND_TOPMOST band transition.
                if (wp.flags.0 & SWP_NOZORDER.0) == 0
                    && wp.hwndInsertAfter != HWND_NOTOPMOST
                    && wp.hwndInsertAfter != HWND_TOPMOST
                {
                    if !is_locked_panel {
                        // Collapsed tiles must ALWAYS sit behind any desktop-locked (pin_mode == 2) panel.
                        if let Some(locked_hwnd) = any_locked_panel {
                            wp.hwndInsertAfter = locked_hwnd;
                        } else if let Some(after) = crate::shell::desktop::desktop_insert_after(
                            hwnd,
                            std::process::id(),
                            true,
                        ) {
                            wp.hwndInsertAfter = after;
                        }
                    } else if let Some(after) =
                        crate::shell::desktop::desktop_insert_after(hwnd, std::process::id(), true)
                    {
                        wp.hwndInsertAfter = after;
                    }
                }
            }
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut std::ffi::c_void);
            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                let written = DragQueryFileW(hdrop, i, Some(&mut buf));
                if written > 0 {
                    buf.truncate(written as usize);
                    paths.push(PathBuf::from(String::from_utf16_lossy(&buf)));
                }
            }
            DragFinish(hdrop);

            if !paths.is_empty() {
                let key = hwnd.0 as isize;
                if let Some(cb) = handler().lock().unwrap().as_ref() {
                    cb(key, paths);
                }
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}
