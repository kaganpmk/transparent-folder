use std::rc::Rc;

use tiny_skia::{
    Color, FillRule, FilterQuality, Mask, Paint, Pixmap, PixmapPaint, Stroke, Transform,
};

use super::shape::round_rect;
use super::text::TextRenderer;
use super::theme;

pub struct TileModel<'a> {
    pub label: &'a str,
    pub accent: (u8, u8, u8),
    pub icons: &'a [Rc<Pixmap>],
    pub grid: u32,
    pub hover: f32,
    pub custom_icon: Option<&'a Rc<Pixmap>>,
    pub over_trash: bool,
}

pub fn render(text: &TextRenderer, model: &TileModel, bg: Option<&Pixmap>) -> Pixmap {
    // No label -> no reserved label strip: the tile is just the box.
    let height = if model.label.trim().is_empty() {
        theme::COLLAPSED_H_NO_LABEL
    } else {
        theme::COLLAPSED_H
    };
    let mut pm = Pixmap::new(theme::COLLAPSED_W as u32, height as u32).expect("tile pixmap");

    let hover = model.hover.clamp(0.0, 1.0);
    let scale = if model.over_trash {
        0.88
    } else {
        theme::lerp(1.0, 1.045, hover)
    };
    let box_size = theme::BOX_SIZE * scale;
    let cx = theme::COLLAPSED_W as f32 / 2.0;
    let box_cy = theme::BOX_TOP + theme::BOX_SIZE / 2.0;
    let bx = cx - box_size / 2.0;
    let by = box_cy - box_size / 2.0;

    // box-shadow: 0 8px 22px rgba(0,0,0,0.45) — soft drop shadow under the glass.
    soft_shadow(
        &mut pm,
        bx,
        by,
        box_size,
        box_size,
        theme::BOX_RADIUS * scale,
        18.0,
        6.0,
        0.45,
    );

    if let Some(path) = round_rect(bx, by, box_size, box_size, theme::BOX_RADIUS * scale) {
        // Frosted wallpaper behind the glass.
        if let Some(bg) = bg {
            if let Some(mut mask) = Mask::new(pm.width(), pm.height()) {
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                let paint = PixmapPaint {
                    opacity: 1.0,
                    blend_mode: tiny_skia::BlendMode::SourceOver,
                    quality: FilterQuality::Bilinear,
                };
                pm.draw_pixmap(
                    bx.round() as i32,
                    by.round() as i32,
                    bg.as_ref(),
                    &paint,
                    Transform::identity(),
                    Some(&mask),
                );
            }
        }

        let mut paint = Paint::default();
        if model.over_trash {
            paint.set_color(Color::from_rgba8(64, 16, 20, 220));
        } else {
            paint.set_color(Color::from_rgba8(
                theme::SURFACE.0,
                theme::SURFACE.1,
                theme::SURFACE.2,
                (theme::SURFACE_ALPHA * 255.0) as u8,
            ));
        }
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);

        let (br, bgc, bb, ba) = if model.over_trash {
            (239, 68, 68, 0.92)
        } else if hover > 0.01 {
            (
                theme::lerp(theme::BORDER.0 as f32, model.accent.0 as f32, hover) as u8,
                theme::lerp(theme::BORDER.1 as f32, model.accent.1 as f32, hover) as u8,
                theme::lerp(theme::BORDER.2 as f32, model.accent.2 as f32, hover) as u8,
                theme::lerp(theme::BORDER_ALPHA, 0.55, hover),
            )
        } else {
            (
                theme::BORDER.0,
                theme::BORDER.1,
                theme::BORDER.2,
                theme::BORDER_ALPHA,
            )
        };
        let mut stroke = Stroke::default();
        stroke.width = if model.over_trash { 2.0 } else { 1.0 };
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(br, bgc, bb, (ba * 255.0) as u8));
        sp.anti_alias = true;
        pm.stroke_path(&path, &sp, &stroke, Transform::identity(), None);

        if !model.over_trash {
            // inset 0 1px 0 rgba(255,255,255,0.12) — top highlight.
            if let Some(hl) = round_rect(
                bx + 1.0,
                by + 1.0,
                box_size - 2.0,
                box_size - 2.0,
                (theme::BOX_RADIUS * scale) - 1.0,
            ) {
                let mut hp = Paint::default();
                hp.set_color(Color::from_rgba8(255, 255, 255, 30));
                hp.anti_alias = true;
                pm.stroke_path(&hl, &hp, &stroke, Transform::identity(), None);
            }

            // 0 0 0 1px rgba(var(--accent-rgb), 0.10) — faint accent halo.
            if let Some(ring) = round_rect(
                bx - 0.5,
                by - 0.5,
                box_size + 1.0,
                box_size + 1.0,
                (theme::BOX_RADIUS * scale) + 0.5,
            ) {
                let mut rp = Paint::default();
                rp.set_color(Color::from_rgba8(
                    model.accent.0,
                    model.accent.1,
                    model.accent.2,
                    26,
                ));
                rp.anti_alias = true;
                pm.stroke_path(&ring, &rp, &stroke, Transform::identity(), None);
            }
        }
    }

    let pad = 8.0 * scale;
    let inner = box_size - pad * 2.0;
    let inner_x = bx + pad;
    let inner_y = by + pad;

    if let Some(icon) = model.custom_icon {
        draw_icon(&mut pm, icon, inner_x, inner_y, inner, inner);
    } else if !model.icons.is_empty() {
        let cols = if model.grid >= 3 { 3 } else { 2 };
        let gap = if cols == 3 { theme::MINI_ICON_GAP } else { 6.0 } * scale;
        let cell = (inner - gap * (cols as f32 - 1.0)) / cols as f32;
        let max = cols * cols;
        for (i, icon) in model.icons.iter().take(max).enumerate() {
            let col = (i % cols) as f32;
            let row = (i / cols) as f32;
            let x = inner_x + col * (cell + gap);
            let y = inner_y + row * (cell + gap);
            draw_icon(&mut pm, icon, x, y, cell, cell);
        }
    } else {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(
            model.accent.0,
            model.accent.1,
            model.accent.2,
            46,
        ));
        paint.anti_alias = true;
        if let Some(path) = tiny_skia::PathBuilder::from_circle(
            inner_x + inner / 2.0,
            inner_y + inner / 2.0,
            inner * 0.18,
        ) {
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    if model.label.trim().is_empty() {
        return pm;
    }
    let label = text.ellipsize_w(
        model.label,
        theme::LABEL_SIZE,
        theme::COLLAPSED_W as f32 - 8.0,
        true,
    );
    let baseline = theme::BOX_TOP + theme::BOX_SIZE + 5.0 + theme::LABEL_SIZE;
    for (dx, dy, a) in [
        (0.0, 1.0, 0.55),
        (-1.0, 1.0, 0.35),
        (1.0, 1.0, 0.35),
        (0.0, 2.0, 0.30),
    ] {
        text.draw_centered_w(
            &mut pm,
            &label,
            dx,
            theme::COLLAPSED_W as f32 + dx,
            baseline + dy,
            theme::LABEL_SIZE,
            (0, 0, 0),
            a,
            true,
        );
    }
    let label_color = if model.over_trash {
        (252, 165, 165)
    } else {
        theme::TEXT_PRIMARY
    };
    text.draw_centered_w(
        &mut pm,
        &label,
        0.0,
        theme::COLLAPSED_W as f32,
        baseline,
        theme::LABEL_SIZE,
        label_color,
        1.0,
        true,
    );

    pm
}

/// Approximates a CSS box-shadow: draw the shape into a 1/4-scale pixmap and let
/// bilinear upscaling do the blur.
pub fn soft_shadow(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    blur: f32,
    dy: f32,
    alpha: f32,
) {
    let pad = blur;
    let bw = (w + pad * 2.0).ceil().max(1.0) as u32;
    let bh = (h + pad * 2.0).ceil().max(1.0) as u32;
    let f = 4u32;
    let sw = (bw / f).max(1);
    let sh = (bh / f).max(1);
    let Some(mut small) = Pixmap::new(sw, sh) else {
        return;
    };
    let s = 1.0 / f as f32;
    if let Some(path) = round_rect(pad * s, pad * s, w * s, h * s, radius * s) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(0, 0, 0, (alpha * 255.0) as u8));
        p.anti_alias = true;
        small.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }
    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: tiny_skia::BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    let ts = Transform::from_scale(f as f32, f as f32).post_translate(x - pad, y - pad + dy);
    pm.draw_pixmap(0, 0, small.as_ref(), &paint, ts, None);
}

fn draw_icon(pm: &mut Pixmap, icon: &Pixmap, x: f32, y: f32, w: f32, h: f32) {
    let sx = w / icon.width() as f32;
    let sy = h / icon.height() as f32;
    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: tiny_skia::BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    let ts = Transform::from_scale(sx, sy).post_translate(x, y);
    pm.draw_pixmap(0, 0, icon.as_ref(), &paint, ts, None);
}
