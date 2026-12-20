use std::path::Path;

use windows::core::{Interface, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IShellFolder, SHBindToParent, SHParseDisplayName, CMINVOKECOMMANDINFOEX,
    CMF_EXPLORE, CMF_NORMAL, CMIC_MASK_PTINVOKE,
};

const CMIC_MASK_UNICODE: u32 = 0x0000_4000;
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, PostMessageW, SetForegroundWindow, TrackPopupMenuEx,
    SW_SHOWNORMAL, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL,
};

/// Shows the native Windows Explorer context menu for `path` at `(screen_x, screen_y)`
/// and invokes whichever command the user selects.
pub fn show_for_path(owner: HWND, path: &Path, screen_x: i32, screen_y: i32) -> bool {
    let wide = HSTRING::from(path.as_os_str());
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let mut sfgao = 0u32;
        if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, Some(&mut sfgao)).is_err()
            || pidl.is_null()
        {
            return false;
        }

        let mut child_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let parent_res: windows::core::Result<IShellFolder> =
            SHBindToParent(pidl, Some(&mut child_pidl));

        let ok = if let Ok(parent) = parent_res {
            if !child_pidl.is_null() {
                let child_arr = [child_pidl as *const ITEMIDLIST];
                let cm_res: windows::core::Result<IContextMenu> =
                    parent.GetUIObjectOf(owner, &child_arr, None);

                if let Ok(cm) = cm_res {
                    if let Ok(hmenu) = CreatePopupMenu() {
                        let q = cm.QueryContextMenu(
                            hmenu,
                            0,
                            1,
                            0x7FFF,
                            CMF_NORMAL | CMF_EXPLORE,
                        );
                        let ran = if q.is_ok() {
                            let _ = SetForegroundWindow(owner);
                            let cmd = TrackPopupMenuEx(
                                hmenu,
                                (TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD).0,
                                screen_x,
                                screen_y,
                                owner,
                                None,
                            );
                            let _ = PostMessageW(Some(owner), WM_NULL, Default::default(), Default::default());
                            if cmd.0 > 0 {
                                let id = (cmd.0 - 1) as usize;
                                let ici = CMINVOKECOMMANDINFOEX {
                                    cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                                    fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                                    hwnd: owner,
                                    lpVerb: PCSTR(id as *const u8),
                                    lpVerbW: PCWSTR(id as *const u16),
                                    nShow: SW_SHOWNORMAL.0,
                                    ptInvoke: POINT {
                                        x: screen_x,
                                        y: screen_y,
                                    },
                                    ..Default::default()
                                };
                                cm.InvokeCommand(&ici as *const CMINVOKECOMMANDINFOEX as *const _)
                                    .is_ok()
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        let _ = DestroyMenu(hmenu);
                        ran
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };

        // Free PIDL via CoTaskMemFree.
        windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const std::ffi::c_void));
        let _ = IContextMenu::IID;
        ok
    }
}
