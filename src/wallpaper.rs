use std::sync::OnceLock;

use tiny_skia::{BlendMode, FilterQuality, Pixmap, PixmapPaint, Transform};

const BLUR_SCALE: u32 = 10;

struct SmallWallpaper {
    pixmap: Pixmap,
    screen_w: u32,
    screen_h: u32,
}

static BLURRED: OnceLock<Option<SmallWallpaper>> = OnceLock::new();

/// Loads the Windows desktop wallpaper once and stores ONLY the 1/10-scale blurred image
/// (~100 KB RAM instead of ~8 MB full-screen RGBA). Cropping upscales on demand with
/// bilinear filtering, reproducing the exact frosted glass look at 1% of the memory cost.
pub fn warm() {
    let _ = BLURRED.get_or_init(load_and_blur_small);
}

fn load_and_blur_small() -> Option<SmallWallpaper> {
    let appdata = std::env::var("APPDATA").ok()?;
    let path = std::path::PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Themes")
        .join("TranscodedWallpaper");
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;

    let (sw, sh) = screen_size();
    let small_w = (sw / BLUR_SCALE).max(1);
    let small_h = (sh / BLUR_SCALE).max(1);

    // Resize directly using `image` crate (triangle filter) into the tiny blurred target
    // so we never allocate a full-screen 8 MB Pixmap at startup.
    let resized = img
        .resize_to_fill(small_w, small_h, image::imageops::FilterType::Triangle)
        .to_rgba8();

    let mut small = Pixmap::new(small_w, small_h)?;
    {
        let dst = small.data_mut();
        let raw = resized.as_raw();
        for i in 0..(small_w * small_h) as usize {
            let r = raw[i * 4] as u32;
            let g = raw[i * 4 + 1] as u32;
            let b = raw[i * 4 + 2] as u32;
            let a = raw[i * 4 + 3] as u32;
            dst[i * 4] = ((r * a) / 255) as u8;
            dst[i * 4 + 1] = ((g * a) / 255) as u8;
            dst[i * 4 + 2] = ((b * a) / 255) as u8;
            dst[i * 4 + 3] = a as u8;
        }
    }

    Some(SmallWallpaper {
        pixmap: small,
        screen_w: sw,
        screen_h: sh,
    })
}

pub fn screen_size() -> (u32, u32) {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(1) as u32;
        let h = GetSystemMetrics(SM_CYSCREEN).max(1) as u32;
        (w, h)
    }
}

/// Crops the frosted wallpaper to screen rectangle `(x, y, w, h)` directly from the
/// compact 1/10-scale texture.
pub fn crop(x: i32, y: i32, w: u32, h: u32) -> Option<Pixmap> {
    let wp = BLURRED.get_or_init(load_and_blur_small).as_ref()?;
    let mut out = Pixmap::new(w.max(1), h.max(1))?;
    let sx = wp.screen_w as f32 / wp.pixmap.width() as f32;
    let sy = wp.screen_h as f32 / wp.pixmap.height() as f32;
    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    let ts = Transform::from_scale(sx, sy).post_translate(-x as f32, -y as f32);
    out.draw_pixmap(0, 0, wp.pixmap.as_ref(), &paint, ts, None);
    Some(out)
}
