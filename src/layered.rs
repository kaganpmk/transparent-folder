use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

/// A per-pixel-alpha window surface backed by a 32bpp DIB section.
pub struct LayeredSurface {
    hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl LayeredSurface {
    pub fn new(hwnd: HWND, width: i32, height: i32) -> Option<Self> {
        let width = width.max(1);
        let height = height.max(1);
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if mem_dc.is_invalid() {
                return None;
            }

            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };

            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = match CreateDIBSection(Some(mem_dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(b) => b,
                Err(_) => {
                    let _ = DeleteDC(mem_dc);
                    return None;
                }
            };
            let old_bitmap = SelectObject(mem_dc, HGDIOBJ(dib.0));

            Some(Self {
                hwnd,
                mem_dc,
                dib,
                old_bitmap,
                bits: bits as *mut u8,
                width,
                height,
            })
        }
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn resize(&mut self, width: i32, height: i32) -> bool {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return true;
        }
        let hwnd = self.hwnd;
        match Self::new(hwnd, width, height) {
            Some(fresh) => {
                *self = fresh;
                true
            }
            None => false,
        }
    }

    pub fn present(&self, pixmap: &Pixmap) {
        self.present_at(pixmap, None);
    }

    /// Presents `pixmap` to the layered window, optionally updating its screen position
    /// atomically in the same `UpdateLayeredWindow` call (zero flicker on resize/move).
    pub fn present_at(&self, pixmap: &Pixmap, dst_pos: Option<(i32, i32)>) {
        if pixmap.width() as i32 != self.width || pixmap.height() as i32 != self.height {
            return;
        }
        let len = (self.width * self.height * 4) as usize;
        unsafe {
            // tiny-skia produces premultiplied RGBA; Win32 32bpp DIB expects premultiplied BGRA.
            let src = pixmap.data();
            let dst = std::slice::from_raw_parts_mut(self.bits, len);
            let n = len / 4;
            let s32 = src.as_ptr() as *const u32;
            let d32 = dst.as_mut_ptr() as *mut u32;
            for i in 0..n {
                let v = *s32.add(i);
                *d32.add(i) = (v & 0xFF00_FF00)
                    | ((v & 0x00FF_0000) >> 16)
                    | ((v & 0x0000_00FF) << 16);
            }

            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let dst_pt = dst_pos.map(|(x, y)| POINT { x, y });
            let blend = BLENDFUNCTION {
                BlendOp: 0, // AC_SRC_OVER
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1, // AC_SRC_ALPHA
            };
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                dst_pt.as_ref().map(|p| p as *const POINT),
                Some(&size),
                Some(self.mem_dc),
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.old_bitmap);
            let _ = DeleteObject(HGDIOBJ(self.dib.0));
            let _ = DeleteDC(self.mem_dc);
        }
    }
}
