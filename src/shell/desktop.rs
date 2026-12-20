use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use windows::core::{w, Interface, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, ScreenToClient, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, IServiceProvider, CLSCTX_LOCAL_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellFolder, IShellWindows, SHChangeNotify, SHFileOperationW,
    ShellWindows, StrRetToBufW, CSIDL_DESKTOP, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI,
    FOF_SILENT, FO_DELETE, SHCNE_ASSOCCHANGED, SHCNE_CREATE, SHCNE_DELETE, SHCNE_UPDATEDIR,
    SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_IDLIST, SHCNF_PATHW, SHFILEOPSTRUCTW, SHGDN_NORMAL,
    SID_STopLevelBrowser, SVGIO_ALLVIEW, SVSI_POSITIONITEM, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, FindWindowExW, FindWindowW, GetAncestor, GetClassNameW,
    GetClientRect, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SetWindowPos, ShowWindow, WindowFromPoint, GA_ROOT, GWL_EXSTYLE, GW_HWNDPREV,
    HWND_NOTOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, SW_SHOWNOACTIVATE,
    WS_EX_TOPMOST,
};

/// Returns the window class name of `hwnd`.
pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Finds the top-level desktop window (`Progman` or `WorkerW`) that owns `SHELLDLL_DefView`.
pub fn find_desktop_host() -> Option<HWND> {
    unsafe {
        if let Ok(progman) = FindWindowW(w!("Progman"), None) {
            if !progman.0.is_null() {
                if let Ok(def) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
                    if !def.0.is_null() {
                        return Some(progman);
                    }
                }
            }
        }

        struct Ctx {
            host: HWND,
        }
        unsafe extern "system" fn enum_proc(top: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            if let Ok(def) = FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None) {
                if !def.0.is_null() {
                    ctx.host = top;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }

        let mut ctx = Ctx {
            host: HWND::default(),
        };
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
        if !ctx.host.0.is_null() {
            return Some(ctx.host);
        }

        if let Ok(progman) = FindWindowW(w!("Progman"), None) {
            if !progman.0.is_null() {
                return Some(progman);
            }
        }
        None
    }
}

/// Finds Explorer's desktop `SysListView32` ("FolderView").
pub fn find_desktop_listview() -> Option<HWND> {
    unsafe {
        if let Ok(progman) = FindWindowW(w!("Progman"), None) {
            if !progman.0.is_null() {
                if let Ok(def) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
                    if !def.0.is_null() {
                        if let Ok(lv) = FindWindowExW(Some(def), None, w!("SysListView32"), None) {
                            if !lv.0.is_null() {
                                return Some(lv);
                            }
                        }
                    }
                }
            }
        }

        struct Ctx {
            lv: HWND,
        }
        unsafe extern "system" fn enum_top(top: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            if let Ok(def) = FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None) {
                if !def.0.is_null() {
                    if let Ok(lv) = FindWindowExW(Some(def), None, w!("SysListView32"), None) {
                        if !lv.0.is_null() {
                            ctx.lv = lv;
                            return BOOL(0);
                        }
                    }
                }
            }
            BOOL(1)
        }
        let mut ctx = Ctx {
            lv: HWND::default(),
        };
        let _ = EnumWindows(Some(enum_top), LPARAM(&mut ctx as *mut Ctx as isize));
        if !ctx.lv.0.is_null() {
            return Some(ctx.lv);
        }

        if let Ok(progman) = FindWindowW(w!("Progman"), None) {
            if !progman.0.is_null() {
                unsafe extern "system" fn enum_child(child: HWND, lparam: LPARAM) -> BOOL {
                    let ctx = &mut *(lparam.0 as *mut Ctx);
                    if class_name(child) == "SHELLDLL_DefView" {
                        if let Ok(lv) = FindWindowExW(Some(child), None, w!("SysListView32"), None)
                        {
                            if !lv.0.is_null() {
                                ctx.lv = lv;
                                return BOOL(0);
                            }
                        }
                    }
                    BOOL(1)
                }
                let _ = EnumChildWindows(
                    Some(progman),
                    Some(enum_child),
                    LPARAM(&mut ctx as *mut Ctx as isize),
                );
                if !ctx.lv.0.is_null() {
                    return Some(ctx.lv);
                }
            }
        }

        None
    }
}

/// Computes the correct `hwndInsertAfter` so a desktop widget sits directly ABOVE
/// the desktop (`Progman`/`WorkerW`) and strictly BELOW every normal application window.
pub fn desktop_insert_after(h: HWND, own_pid: u32, force: bool) -> Option<HWND> {
    let host = find_desktop_host()?;
    unsafe {
        let mut cur = GetWindow(host, GW_HWNDPREV).unwrap_or_default();
        let mut seen_self_before_app = false;
        let mut lowest_app = HWND::default();
        let mut guard = 0;

        while !cur.0.is_null() && guard < 512 {
            guard += 1;
            if cur == h {
                if lowest_app.0.is_null() {
                    seen_self_before_app = true;
                }
            } else if IsWindowVisible(cur).as_bool() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(cur, Some(&mut pid));
                if pid != own_pid {
                    let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                    let is_topmost = (ex & WS_EX_TOPMOST.0) != 0;
                    if !is_topmost {
                        let cls = class_name(cur);
                        if !matches!(
                            cls.as_str(),
                            "Progman" | "WorkerW" | "SHELLDLL_DefView" | "SysListView32"
                        ) {
                            lowest_app = cur;
                            break;
                        }
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDPREV).unwrap_or_default();
        }

        if !force && seen_self_before_app {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOPMOST.0) == 0 {
                return None;
            }
        }

        if !lowest_app.0.is_null() {
            Some(lowest_app)
        } else {
            Some(HWND_NOTOPMOST)
        }
    }
}

/// Ensures a collapsed tile or desktop-locked panel is visible (even after Win+D) and
/// parked directly above the desktop, below all real application windows.
pub fn ensure_above_desktop(h: HWND, own_pid: u32, force: bool) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if !IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOPMOST.0) != 0 {
            let _ = SetWindowPos(
                h,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        if let Some(after) = desktop_insert_after(h, own_pid, force) {
            let _ = SetWindowPos(
                h,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

/// Returns true if the screen point `(x, y)` is NOT covered by any other application's window.
pub fn is_point_unobstructed(x: i32, y: i32, own_pid: u32) -> bool {
    unsafe {
        let hit = WindowFromPoint(POINT { x, y });
        if hit.0.is_null() {
            return true;
        }
        let root = GetAncestor(hit, GA_ROOT);
        let target = if root.0.is_null() { hit } else { root };

        let mut pid = 0u32;
        GetWindowThreadProcessId(target, Some(&mut pid));
        if pid == own_pid {
            return true;
        }

        let cls = class_name(target);
        matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "SHELLDLL_DefView" | "SysListView32"
        )
    }
}

/// Returns true if `(x, y)` is directly over the Windows desktop surface.
pub fn is_point_on_desktop(x: i32, y: i32) -> bool {
    unsafe {
        let hit = WindowFromPoint(POINT { x, y });
        if hit.0.is_null() {
            return false;
        }
        let cls_hit = class_name(hit);
        if matches!(
            cls_hit.as_str(),
            "SysListView32" | "SHELLDLL_DefView" | "Progman" | "WorkerW"
        ) {
            return true;
        }
        let root = GetAncestor(hit, GA_ROOT);
        if !root.0.is_null() {
            let cls_root = class_name(root);
            return matches!(cls_root.as_str(), "Progman" | "WorkerW");
        }
        false
    }
}

/// Returns the working area `(left, top, right, bottom)` of the monitor containing `(x, y)`.
pub fn monitor_work_area_at(x: i32, y: i32) -> (i32, i32, i32, i32) {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let r = mi.rcWork;
            return (r.left, r.top, r.right, r.bottom);
        }
    }
    let (sw, sh) = crate::wallpaper::screen_size();
    (0, 0, sw as i32, sh as i32)
}

/// Obtains the official Windows Shell COM `IFolderView` and `IShellFolder` for the Desktop
/// without any cross-process memory APIs (`OpenProcess`/`VirtualAllocEx`/`WriteProcessMemory`).
unsafe fn desktop_folder_view() -> Option<(IFolderView, IShellFolder)> {
    let shell_windows: IShellWindows =
        CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
    let mut hwnd_out = 0i32;
    let loc = VARIANT::from(CSIDL_DESKTOP as i32);
    let empty = VARIANT::default();
    let disp = shell_windows
        .FindWindowSW(&loc, &empty, SWC_DESKTOP, &mut hwnd_out, SWFO_NEEDDISPATCH)
        .ok()?;
    let sp: IServiceProvider = disp.cast().ok()?;
    let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
    let view = browser.QueryActiveShellView().ok()?;
    let folder_view: IFolderView = view.cast().ok()?;
    let folder: IShellFolder = folder_view.GetFolder().ok()?;
    Some((folder_view, folder))
}

/// Reads all visible desktop icon names and screen-space top-left positions via official COM `IFolderView`.
pub fn get_desktop_icons() -> Vec<(String, i32, i32)> {
    let mut out = Vec::new();
    let lv = find_desktop_listview();

    unsafe {
        let Some((folder_view, folder)) = desktop_folder_view() else {
            return out;
        };
        let Ok(count) = folder_view.ItemCount(SVGIO_ALLVIEW) else {
            return out;
        };
        if count <= 0 || count > 512 {
            return out;
        }

        let mut name_buf = [0u16; 260];
        for i in 0..count {
            let Ok(pidl) = folder_view.Item(i) else {
                continue;
            };
            if pidl.is_null() {
                continue;
            }

            if let Ok(mut pt) = folder_view.GetItemPosition(pidl) {
                if let Some(lv_hwnd) = lv {
                    let _ = ClientToScreen(lv_hwnd, &mut pt);
                }
                let mut name = String::new();
                let mut strret = STRRET::default();
                if folder
                    .GetDisplayNameOf(pidl, SHGDN_NORMAL, &mut strret)
                    .is_ok()
                {
                    if StrRetToBufW(&mut strret, Some(pidl), &mut name_buf).is_ok() {
                        let nul = name_buf
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(name_buf.len());
                        name = String::from_utf16_lossy(&name_buf[..nul]);
                    }
                }
                out.push((name, pt.x, pt.y));
            }
            CoTaskMemFree(Some(pidl as *const c_void));
        }
    }

    out
}

/// Returns the padded screen rectangle `(left, top, right, bottom)` of the Windows Recycle Bin
/// icon on the desktop, if found.
pub fn get_recycle_bin_rect() -> Option<(i32, i32, i32, i32)> {
    for (name, x, y) in get_desktop_icons() {
        let lower = name.to_lowercase();
        if lower == "geri dönüşüm kutusu"
            || lower == "recycle bin"
            || lower.contains("geri dönüşüm")
            || lower.contains("recycle bin")
        {
            return Some((x - 16, y - 16, x - 16 + 112, y - 16 + 112));
        }
    }
    None
}

pub fn rect_contains(r: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}

/// Sends a file or directory to the Windows Recycle Bin silently (supports Undo).
pub fn send_to_recycle_bin(path: &Path) -> bool {
    let mut wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().collect();
    wide.push(0);
    wide.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        fAnyOperationsAborted: BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };

    let rc = unsafe { SHFileOperationW(&mut op) };
    let ok = rc == 0 && !op.fAnyOperationsAborted.as_bool();
    if ok {
        let hpath = HSTRING::from(path.as_os_str());
        unsafe {
            SHChangeNotify(
                SHCNE_DELETE,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                Some(hpath.as_ptr() as *const c_void),
                None,
            );
        }
    }
    ok
}

/// Moves an item out of a folder onto the Windows Desktop and notifies the shell.
pub fn move_item_to_desktop(src: &Path) -> Option<PathBuf> {
    let userprofile = std::env::var("USERPROFILE").ok()?;
    let desktop = PathBuf::from(userprofile).join("Desktop");
    let orig_name = src.file_name()?.to_os_string();
    let mut target = desktop.join(&orig_name);

    if target.exists() {
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = src.extension().map(|e| e.to_string_lossy().to_string());
        for n in 2..1000 {
            let candidate = match &ext {
                Some(e) => format!("{stem} ({n}).{e}"),
                None => format!("{stem} ({n})"),
            };
            let p = desktop.join(candidate);
            if !p.exists() {
                target = p;
                break;
            }
        }
    }

    if std::fs::rename(src, &target).is_err() {
        if src.is_file() {
            std::fs::copy(src, &target).ok()?;
            let _ = std::fs::remove_file(src);
        } else {
            return None;
        }
    }

    let h_target = HSTRING::from(target.as_os_str());
    let h_desktop = HSTRING::from(desktop.as_os_str());
    unsafe {
        SHChangeNotify(
            SHCNE_CREATE,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            Some(h_target.as_ptr() as *const c_void),
            None,
        );
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            Some(h_target.as_ptr() as *const c_void),
            None,
        );
        SHChangeNotify(
            SHCNE_UPDATEDIR,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            Some(h_desktop.as_ptr() as *const c_void),
            None,
        );
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }

    Some(target)
}

/// Positions a newly moved desktop icon at `(screen_x, screen_y)` using official COM `IFolderView`.
pub fn position_desktop_item_async(file_name: String, screen_x: i32, screen_y: i32) {
    let stem = Path::new(&file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let full_lower = file_name.to_lowercase();

    thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut name_buf = [0u16; 260];
        for _ in 0..15 {
            thread::sleep(Duration::from_millis(60));
            let Some(lv) = find_desktop_listview() else {
                continue;
            };
            unsafe {
                let Some((folder_view, folder)) = desktop_folder_view() else {
                    continue;
                };
                let Ok(count) = folder_view.ItemCount(SVGIO_ALLVIEW) else {
                    continue;
                };
                for i in 0..count {
                    let Ok(pidl) = folder_view.Item(i) else {
                        continue;
                    };
                    if pidl.is_null() {
                        continue;
                    }
                    let mut matched = false;
                    let mut strret = STRRET::default();
                    if folder
                        .GetDisplayNameOf(pidl, SHGDN_NORMAL, &mut strret)
                        .is_ok()
                    {
                        if StrRetToBufW(&mut strret, Some(pidl), &mut name_buf).is_ok() {
                            let nul = name_buf
                                .iter()
                                .position(|&c| c == 0)
                                .unwrap_or(name_buf.len());
                            let n = String::from_utf16_lossy(&name_buf[..nul]).to_lowercase();
                            if n == full_lower || n == stem {
                                matched = true;
                            }
                        }
                    }
                    if matched {
                        let mut pt = POINT {
                            x: screen_x,
                            y: screen_y,
                        };
                        let _ = ScreenToClient(lv, &mut pt);
                        let mut rc = RECT::default();
                        let _ = GetClientRect(lv, &mut rc);
                        pt.x = (pt.x - 36).clamp(0, (rc.right - 72).max(0));
                        pt.y = (pt.y - 36).clamp(0, (rc.bottom - 72).max(0));
                        let pidl_arr: [*const ITEMIDLIST; 1] = [pidl as *const ITEMIDLIST];
                        let _ = folder_view.SelectAndPositionItems(
                            1,
                            pidl_arr.as_ptr(),
                            Some(&pt),
                            SVSI_POSITIONITEM.0 as u32,
                        );
                        CoTaskMemFree(Some(pidl as *const c_void));
                        return;
                    }
                    CoTaskMemFree(Some(pidl as *const c_void));
                }
            }
        }
    });
}
