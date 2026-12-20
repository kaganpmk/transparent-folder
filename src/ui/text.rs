use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use tiny_skia::{Color, Pixmap};

pub struct TextRenderer {
    font: FontVec,
    /// Segoe UI Semibold — the CSS uses font-weight 500/600 for labels and titles,
    /// and the regular weight at 11 px reads as thin and blurry.
    bold: Option<FontVec>,
}

impl TextRenderer {
    pub fn new() -> Self {
        let font = load(&[
            "C:/Windows/Fonts/segoeui.ttf",
            "C:/Windows/Fonts/arial.ttf",
        ])
        .unwrap_or_else(empty_font);
        let bold = load(&[
            "C:/Windows/Fonts/seguisb.ttf",
            "C:/Windows/Fonts/segoeuib.ttf",
            "C:/Windows/Fonts/arialbd.ttf",
        ]);
        Self { font, bold }
    }

    fn pick(&self, bold: bool) -> &FontVec {
        if bold {
            self.bold.as_ref().unwrap_or(&self.font)
        } else {
            &self.font
        }
    }

    pub fn measure(&self, text: &str, size: f32) -> f32 {
        self.measure_w(text, size, false)
    }

    pub fn measure_w(&self, text: &str, size: f32, bold: bool) -> f32 {
        let font = self.pick(bold);
        let scaled = font.as_scaled(PxScale::from(size));
        let mut width = 0.0;
        let mut prev: Option<ab_glyph::GlyphId> = None;
        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                width += scaled.kern(p, id);
            }
            width += scaled.h_advance(id);
            prev = Some(id);
        }
        width
    }

    /// Draws `text` with its baseline at `baseline_y`, left edge at `x`.
    pub fn draw(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        baseline_y: f32,
        size: f32,
        color: (u8, u8, u8),
        alpha: f32,
    ) {
        self.draw_w(pixmap, text, x, baseline_y, size, color, alpha, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_w(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        baseline_y: f32,
        size: f32,
        color: (u8, u8, u8),
        alpha: f32,
        bold: bool,
    ) {
        let font = self.pick(bold);
        let scaled = font.as_scaled(PxScale::from(size));
        let mut caret = x;
        let mut prev: Option<ab_glyph::GlyphId> = None;
        let c = Color::from_rgba8(color.0, color.1, color.2, (alpha.clamp(0.0, 1.0) * 255.0) as u8);

        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                caret += scaled.kern(p, id);
            }
            let advance = scaled.h_advance(id);
            let glyph =
                id.with_scale_and_position(PxScale::from(size), ab_glyph::point(caret, baseline_y));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, coverage| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if px < 0 || py < 0 || px >= pixmap.width() as i32 || py >= pixmap.height() as i32
                    {
                        return;
                    }
                    blend_pixel(pixmap, px as u32, py as u32, c, coverage);
                });
            }
            caret += advance;
            prev = Some(id);
        }
    }

    /// Draws text centred horizontally inside `[x, x + width]`.
    pub fn draw_centered(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        width: f32,
        baseline_y: f32,
        size: f32,
        color: (u8, u8, u8),
        alpha: f32,
    ) {
        self.draw_centered_w(pixmap, text, x, width, baseline_y, size, color, alpha, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_centered_w(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        width: f32,
        baseline_y: f32,
        size: f32,
        color: (u8, u8, u8),
        alpha: f32,
        bold: bool,
    ) {
        let w = self.measure_w(text, size, bold);
        self.draw_w(
            pixmap,
            text,
            x + (width - w) / 2.0,
            baseline_y,
            size,
            color,
            alpha,
            bold,
        );
    }

    /// Truncates with an ellipsis so the result fits `max_width`.
    pub fn ellipsize(&self, text: &str, size: f32, max_width: f32) -> String {
        self.ellipsize_w(text, size, max_width, false)
    }

    pub fn ellipsize_w(&self, text: &str, size: f32, max_width: f32, bold: bool) -> String {
        if self.measure_w(text, size, bold) <= max_width {
            return text.to_string();
        }
        let ellipsis = "\u{2026}";
        let ell_w = self.measure_w(ellipsis, size, bold);
        let mut out = String::new();
        let mut width = 0.0;
        for ch in text.chars() {
            let w = self.measure_w(&ch.to_string(), size, bold);
            if width + w + ell_w > max_width {
                break;
            }
            out.push(ch);
            width += w;
        }
        out.push_str(ellipsis);
        out
    }
}

fn load(paths: &[&str]) -> Option<FontVec> {
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(font) = FontVec::try_from_vec(bytes) {
                return Some(font);
            }
        }
    }
    None
}

fn empty_font() -> FontVec {
    FontVec::try_from_vec(Vec::new()).unwrap_or_else(|_| unreachable!())
}

fn blend_pixel(pixmap: &mut Pixmap, x: u32, y: u32, color: Color, coverage: f32) {
    let idx = ((y * pixmap.width() + x) * 4) as usize;
    let data = pixmap.data_mut();
    if idx + 3 >= data.len() {
        return;
    }
    let a = (color.alpha() * coverage).clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    // Source-over with premultiplied destination (tiny-skia stores premultiplied RGBA).
    let sr = color.red() * a;
    let sg = color.green() * a;
    let sb = color.blue() * a;
    let dr = data[idx] as f32 / 255.0;
    let dg = data[idx + 1] as f32 / 255.0;
    let db = data[idx + 2] as f32 / 255.0;
    let da = data[idx + 3] as f32 / 255.0;

    let out_a = a + da * (1.0 - a);
    if out_a <= 0.0 {
        return;
    }
    let out_r = sr + dr * (1.0 - a);
    let out_g = sg + dg * (1.0 - a);
    let out_b = sb + db * (1.0 - a);

    data[idx] = (out_r * 255.0).clamp(0.0, 255.0) as u8;
    data[idx + 1] = (out_g * 255.0).clamp(0.0, 255.0) as u8;
    data[idx + 2] = (out_b * 255.0).clamp(0.0, 255.0) as u8;
    data[idx + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
}
