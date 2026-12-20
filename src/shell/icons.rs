use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tiny_skia::{BlendMode, FilterQuality, Pixmap, PixmapPaint, Transform};
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};

use crate::paths;

/// Extracts shell icons and caches them as decoded pixmaps.
pub struct IconCache {
    mem: HashMap<String, Option<Rc<Pixmap>>>,
}

impl IconCache {
    pub fn new() -> Self {
        Self { mem: HashMap::new() }
    }

    pub fn get(&mut self, path: &Path, size: u32) -> Option<Rc<Pixmap>> {
        let key = format!("{}|{}", path.display(), size);
        if let Some(hit) = self.mem.get(&key) {
            return hit.clone();
        }
        let loaded = self.load_or_extract(path, size).map(Rc::new);
        self.mem.insert(key, loaded.clone());
        loaded
    }

    fn load_or_extract(&self, path: &Path, size: u32) -> Option<Pixmap> {
        let cache_path = cache_file_for(path, size);
        if let Some(pm) = read_png(&cache_path) {
            return Some(pm);
        }
        let pm = extract_shell_icon(path, size)?;
        write_png(&cache_path, &pm);
        Some(pm)
    }
}

fn cache_file_for(path: &Path, size: u32) -> PathBuf {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in path.to_string_lossy().as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    paths::icons_cache_dir().join(format!("{hash:016x}-{mtime}-{size}.png"))
}

fn read_png(path: &Path) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    Pixmap::decode_png(&bytes).ok()
}

fn write_png(path: &Path, pm: &Pixmap) {
    if let Ok(bytes) = pm.encode_png() {
        let _ = std::fs::write(path, bytes);
    }
}

fn extract_shell_icon(path: &Path, size: u32) -> Option<Pixmap> {
    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbitmap = factory
            .GetImage(
                SIZE { cx: size as i32, cy: size as i32 },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;

        let result = hbitmap_to_pixmap(hbitmap, size);
        let _ = DeleteObject(HGDIOBJ(hbitmap.0));
        result
    }
}

unsafe fn hbitmap_to_pixmap(hbitmap: HBITMAP, size: u32) -> Option<Pixmap> {
    let mut bmp = BITMAP::default();
    if GetObjectW(
        HGDIOBJ(hbitmap.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut _ as *mut c_void),
    ) == 0
    {
        return None;
    }

    let width = bmp.bmWidth.max(1) as u32;
    let height = bmp.bmHeight.max(1) as u32;

    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32), // top-down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut buf = vec![0u8; (width * height * 4) as usize];
    let screen = GetDC(None);
    let copied = GetDIBits(
        screen,
        hbitmap,
        0,
        height,
        Some(buf.as_mut_ptr() as *mut c_void),
        &mut info,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, screen);
    if copied == 0 {
        return None;
    }

    // BGRA -> premultiplied RGBA
    let mut pm = Pixmap::new(width, height)?;
    let dst = pm.data_mut();
    for i in 0..(width * height) as usize {
        let b = buf[i * 4] as u32;
        let g = buf[i * 4 + 1] as u32;
        let r = buf[i * 4 + 2] as u32;
        let a = buf[i * 4 + 3] as u32;
        dst[i * 4] = ((r * a) / 255) as u8;
        dst[i * 4 + 1] = ((g * a) / 255) as u8;
        dst[i * 4 + 2] = ((b * a) / 255) as u8;
        dst[i * 4 + 3] = a as u8;
    }

    if width != size || height != size {
        return scale_pixmap(&pm, size, size);
    }
    Some(pm)
}

pub fn scale_pixmap(src: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    let ts = Transform::from_scale(
        w as f32 / src.width() as f32,
        h as f32 / src.height() as f32,
    );
    out.draw_pixmap(0, 0, src.as_ref(), &paint, ts, None);
    Some(out)
}
