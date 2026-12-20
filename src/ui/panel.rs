use std::rc::Rc;

use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, PathBuilder, Pixmap,
    PixmapPaint, Stroke, Transform,
};

use super::shape::round_rect;
use super::text::TextRenderer;
use super::theme;

#[derive(Clone)]
pub struct PanelItem {
    pub name: String,
    pub path: std::path::PathBuf,
    pub icon: Option<Rc<Pixmap>>,
}

pub struct PanelModel<'a> {
    pub title: &'a str,
    pub accent: (u8, u8, u8),
    pub items: &'a [PanelItem],
    pub hover_index: Option<usize>,
    pub scroll: f32,
    pub pin_mode: u8,
    pub settings_open: bool,
    pub grid: u32,
    pub editing: bool,
    pub edit_buffer: &'a str,
    pub edit_caret: usize,
    pub edit_select_all: bool,
    pub caret_visible: bool,
    pub drag_source: Option<usize>,
    pub drag_target: Option<usize>,
    pub drag_out_badge: Option<(&'a str, bool)>,
}

// --- Layout, mirrored from web/styles.css -----------------------------------
pub const HEADER_PAD_X: f32 = 14.0;
pub const HEADER_PAD_TOP: f32 = 12.0;
pub const HEADER_PAD_BOTTOM: f32 = 10.0;
pub const PIN_BADGE: f32 = 24.0;
pub const ICON_BTN: f32 = 28.0;
pub const HEADER_H: f32 = HEADER_PAD_TOP + PIN_BADGE + HEADER_PAD_BOTTOM;

pub const ITEMS_PAD: f32 = 12.0;
pub const ITEMS_PAD_BOTTOM: f32 = 14.0;
pub const GRID_COLS: usize = 4;
pub const GRID_GAP_X: f32 = 6.0;
pub const GRID_GAP_Y: f32 = 8.0;
pub const TILE_PAD_TOP: f32 = 9.0;
pub const TILE_PAD_BOTTOM: f32 = 8.0;
pub const TILE_GAP: f32 = 6.0;
pub const TILE_RADIUS: f32 = 13.0;
pub const ICON_WRAP: f32 = 44.0;
pub const ICON_SIZE: f32 = 42.0;
pub const NAME_SIZE: f32 = 13.0;
pub const NAME_LINE_H: f32 = 16.0;

pub const TILE_H: f32 =
    TILE_PAD_TOP + ICON_WRAP + TILE_GAP + NAME_LINE_H * 2.0 + TILE_PAD_BOTTOM;

pub const DRAWER_PAD_X: f32 = 14.0;
pub const DRAWER_PAD_TOP: f32 = 10.0;
pub const DRAWER_ROW_H: f32 = 26.0;
pub const DRAWER_GAP: f32 = 9.0;
pub const DRAWER_ROWS: f32 = 2.0;
pub const SEG_W: f32 = 96.0;
pub const DRAWER_H: f32 =
    DRAWER_PAD_TOP + DRAWER_ROWS * DRAWER_ROW_H + (DRAWER_ROWS - 1.0) * DRAWER_GAP + 12.0;

pub fn max_scroll(item_count: usize, settings_open: bool) -> f32 {
    let inset = theme::PANEL_INSET;
    let h = theme::EXPANDED_H as f32 - inset * 2.0;
    let mut body_top = inset + HEADER_H + 1.0;
    if settings_open {
        body_top += DRAWER_H;
    }
    let grid_top = body_top + ITEMS_PAD;
    let body_bottom = inset + h - ITEMS_PAD_BOTTOM;
    let visible_h = (body_bottom - grid_top).max(1.0);
    let rows = (item_count + GRID_COLS - 1) / GRID_COLS;
    if rows == 0 {
        return 0.0;
    }
    let content_h = rows as f32 * TILE_H + (rows.saturating_sub(1)) as f32 * GRID_GAP_Y;
    (content_h - visible_h).max(0.0)
}

pub fn render(text: &TextRenderer, model: &PanelModel, bg: Option<&Pixmap>) -> Pixmap {
    let mut pm =
        Pixmap::new(theme::EXPANDED_W as u32, theme::EXPANDED_H as u32).expect("panel pixmap");

    let inset = theme::PANEL_INSET;
    let w = theme::EXPANDED_W as f32 - inset * 2.0;
    let h = theme::EXPANDED_H as f32 - inset * 2.0;

    super::tile::soft_shadow(&mut pm, inset, inset, w, h, theme::PANEL_RADIUS, 28.0, 12.0, 0.55);

    if let Some(path) = round_rect(inset, inset, w, h, theme::PANEL_RADIUS) {
        if let Some(bg) = bg {
            if let Some(mut mask) = Mask::new(pm.width(), pm.height()) {
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                let paint = PixmapPaint {
                    opacity: 1.0,
                    blend_mode: tiny_skia::BlendMode::SourceOver,
                    quality: FilterQuality::Bilinear,
                };
                pm.draw_pixmap(
                    inset as i32,
                    inset as i32,
                    bg.as_ref(),
                    &paint,
                    Transform::identity(),
                    Some(&mask),
                );
            }
        }

        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(
            theme::SURFACE.0,
            theme::SURFACE.1,
            theme::SURFACE.2,
            (theme::PANEL_ALPHA * 255.0) as u8,
        ));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);

        let mut stroke = Stroke::default();
        stroke.width = 1.0;
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(
            theme::BORDER.0,
            theme::BORDER.1,
            theme::BORDER.2,
            (theme::PANEL_BORDER_ALPHA * 255.0) as u8,
        ));
        sp.anti_alias = true;
        pm.stroke_path(&path, &sp, &stroke, Transform::identity(), None);

        // Top subtle highlight
        if let Some(hl) = round_rect(
            inset + 1.0,
            inset + 1.0,
            w - 2.0,
            h - 2.0,
            theme::PANEL_RADIUS - 1.0,
        ) {
            let mut hp = Paint::default();
            hp.set_color(Color::from_rgba8(255, 255, 255, 26));
            hp.anti_alias = true;
            pm.stroke_path(&hl, &hp, &stroke, Transform::identity(), None);
        }

        // Accent hairline halo
        if let Some(ring) = round_rect(
            inset - 0.5,
            inset - 0.5,
            w + 1.0,
            h + 1.0,
            theme::PANEL_RADIUS + 0.5,
        ) {
            let mut rp = Paint::default();
            rp.set_color(Color::from_rgba8(
                model.accent.0,
                model.accent.1,
                model.accent.2,
                36,
            ));
            rp.anti_alias = true;
            pm.stroke_path(&ring, &rp, &stroke, Transform::identity(), None);
        }
    }

    let left = inset;
    let top = inset;

    // ---------------- header ----------------
    let mut x = left + HEADER_PAD_X;
    let cy = top + HEADER_PAD_TOP + PIN_BADGE / 2.0;

    draw_pin_badge(&mut pm, x, top + HEADER_PAD_TOP, model.pin_mode, model.accent);
    x += PIN_BADGE + 7.0;

    let actions_w = ICON_BTN;
    let pill_right = left + w - HEADER_PAD_X - actions_w - 8.0;
    let count = format!("{}", model.items.len());
    let pill_w = text.measure(&count, 11.0) + 14.0;
    let pill_x = pill_right - pill_w;

    let title_max = (pill_x - 8.0 - x).max(24.0);
    if model.editing {
        // Draw focus box behind title text
        if let Some(path) = round_rect(x - 5.0, cy - 12.0, title_max + 8.0, 24.0, 7.0) {
            let mut fp = Paint::default();
            fp.set_color(Color::from_rgba8(255, 255, 255, 18));
            fp.anti_alias = true;
            pm.fill_path(&path, &fp, FillRule::Winding, Transform::identity(), None);
            let mut st = Stroke::default();
            st.width = 1.0;
            let mut sp = Paint::default();
            sp.set_color(Color::from_rgba8(
                model.accent.0,
                model.accent.1,
                model.accent.2,
                160,
            ));
            sp.anti_alias = true;
            pm.stroke_path(&path, &sp, &st, Transform::identity(), None);
        }

        if model.edit_buffer.is_empty() {
            text.draw_w(
                &mut pm,
                crate::i18n::title_placeholder(),
                x,
                cy + 5.5,
                15.0,
                theme::TEXT_MUTED,
                0.85,
                false,
            );
            if model.caret_visible {
                if let Some(path) = round_rect(x, cy - 7.5, 1.6, 15.0, 0.8) {
                    let mut cp = Paint::default();
                    cp.set_color(Color::from_rgba8(
                        model.accent.0,
                        model.accent.1,
                        model.accent.2,
                        240,
                    ));
                    cp.anti_alias = true;
                    pm.fill_path(&path, &cp, FillRule::Winding, Transform::identity(), None);
                }
            }
        } else {
            let display = text.ellipsize_w(model.edit_buffer, 16.0, title_max, true);
            if model.edit_select_all {
                let sw = text.measure_w(&display, 16.0, true).min(title_max);
                if let Some(path) = round_rect(x - 1.0, cy - 9.0, sw + 2.0, 18.0, 4.0) {
                    let mut sel = Paint::default();
                    sel.set_color(Color::from_rgba8(
                        model.accent.0,
                        model.accent.1,
                        model.accent.2,
                        72,
                    ));
                    sel.anti_alias = true;
                    pm.fill_path(&path, &sel, FillRule::Winding, Transform::identity(), None);
                }
            }
            text.draw_w(&mut pm, &display, x, cy + 5.5, 16.0, (241, 245, 249), 1.0, true);
            if model.caret_visible && !model.edit_select_all {
                let prefix: String = model.edit_buffer.chars().take(model.edit_caret).collect();
                let cx_caret = (x + text.measure_w(&prefix, 16.0, true)).min(x + title_max);
                if let Some(path) = round_rect(cx_caret + 0.5, cy - 7.5, 1.6, 15.0, 0.8) {
                    let mut cp = Paint::default();
                    cp.set_color(Color::from_rgba8(
                        model.accent.0,
                        model.accent.1,
                        model.accent.2,
                        240,
                    ));
                    cp.anti_alias = true;
                    pm.fill_path(&path, &cp, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
    } else if model.title.is_empty() {
        text.draw_w(
            &mut pm,
            crate::i18n::unnamed(),
            x,
            cy + 5.5,
            16.0,
            theme::TEXT_MUTED,
            0.75,
            true,
        );
    } else {
        let title = text.ellipsize_w(model.title, 16.0, title_max, true);
        text.draw_w(&mut pm, &title, x, cy + 5.5, 16.0, (241, 245, 249), 1.0, true);
    }

    // count pill
    if let Some(path) = round_rect(pill_x, cy - 9.0, pill_w, 18.0, 9.0) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(
            model.accent.0,
            model.accent.1,
            model.accent.2,
            31,
        ));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        let mut st = Stroke::default();
        st.width = 1.0;
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(
            model.accent.0,
            model.accent.1,
            model.accent.2,
            61,
        ));
        sp.anti_alias = true;
        pm.stroke_path(&path, &sp, &st, Transform::identity(), None);
    }
    text.draw_centered(&mut pm, &count, pill_x, pill_w, cy + 4.0, 11.0, model.accent, 1.0);

    // header action button: settings gear only
    let bx = left + w - HEADER_PAD_X - actions_w;
    draw_settings_button(
        &mut pm,
        bx,
        cy - ICON_BTN / 2.0,
        model.accent,
        model.settings_open,
    );

    // border-bottom
    let mut line = Paint::default();
    line.set_color(Color::from_rgba8(255, 255, 255, 18));
    line.anti_alias = true;
    if let Some(path) = round_rect(left + 1.0, top + HEADER_H, w - 2.0, 1.0, 0.5) {
        pm.fill_path(&path, &line, FillRule::Winding, Transform::identity(), None);
    }

    let mut body_top = top + HEADER_H + 1.0;

    // ---------------- settings drawer ----------------
    if model.settings_open {
        draw_drawer(&mut pm, text, model, left, body_top, w);
        body_top += DRAWER_H;
    }

    // ---------------- items grid (clipped cleanly to panel body) ----------------
    let grid_left = left + ITEMS_PAD;
    let grid_w = w - ITEMS_PAD * 2.0;
    let cell_w = (grid_w - GRID_GAP_X * (GRID_COLS as f32 - 1.0)) / GRID_COLS as f32;
    let body_bottom = top + h - ITEMS_PAD_BOTTOM;
    let grid_top = body_top + ITEMS_PAD;

    if model.items.is_empty() {
        text.draw_centered(
            &mut pm,
            crate::i18n::empty_hint(),
            grid_left,
            grid_w,
            grid_top + 60.0,
            12.0,
            theme::TEXT_MUTED,
            1.0,
        );
    } else if let Some(mut grid_layer) = Pixmap::new(pm.width(), pm.height()) {
        for (i, item) in model.items.iter().enumerate() {
            let col = i % GRID_COLS;
            let row = i / GRID_COLS;
            let tx = grid_left + col as f32 * (cell_w + GRID_GAP_X);
            let ty = grid_top + row as f32 * (TILE_H + GRID_GAP_Y) - model.scroll;
            if ty + TILE_H < body_top || ty > body_bottom {
                continue;
            }

            let is_drag_src = model.drag_source == Some(i);
            let is_drag_dst = model.drag_target == Some(i) && !is_drag_src;

            if is_drag_dst {
                if let Some(path) = round_rect(tx, ty, cell_w, TILE_H, TILE_RADIUS) {
                    let mut hp = Paint::default();
                    hp.set_color(Color::from_rgba8(
                        model.accent.0,
                        model.accent.1,
                        model.accent.2,
                        36,
                    ));
                    hp.anti_alias = true;
                    grid_layer.fill_path(&path, &hp, FillRule::Winding, Transform::identity(), None);
                    let mut st = Stroke::default();
                    st.width = 1.6;
                    let mut sp = Paint::default();
                    sp.set_color(Color::from_rgba8(
                        model.accent.0,
                        model.accent.1,
                        model.accent.2,
                        200,
                    ));
                    sp.anti_alias = true;
                    grid_layer.stroke_path(&path, &sp, &st, Transform::identity(), None);
                }
            } else if model.hover_index == Some(i) && model.drag_source.is_none() {
                if let Some(path) = round_rect(tx, ty, cell_w, TILE_H, TILE_RADIUS) {
                    let mut hp = Paint::default();
                    hp.set_color(Color::from_rgba8(255, 255, 255, 18));
                    hp.anti_alias = true;
                    grid_layer.fill_path(&path, &hp, FillRule::Winding, Transform::identity(), None);
                    let mut st = Stroke::default();
                    st.width = 1.0;
                    let mut sp = Paint::default();
                    sp.set_color(Color::from_rgba8(
                        model.accent.0,
                        model.accent.1,
                        model.accent.2,
                        77,
                    ));
                    sp.anti_alias = true;
                    grid_layer.stroke_path(&path, &sp, &st, Transform::identity(), None);
                }
            }

            let item_alpha = if is_drag_src { 0.35 } else { 1.0 };
            let icon_x = tx + (cell_w - ICON_WRAP) / 2.0;
            let icon_y = ty + TILE_PAD_TOP;
            if let Some(icon) = &item.icon {
                let sx = ICON_SIZE / icon.width() as f32;
                let sy = ICON_SIZE / icon.height() as f32;
                let paint = PixmapPaint {
                    opacity: item_alpha,
                    blend_mode: tiny_skia::BlendMode::SourceOver,
                    quality: FilterQuality::Bilinear,
                };
                let ts = Transform::from_scale(sx, sy).post_translate(
                    icon_x + (ICON_WRAP - ICON_SIZE) / 2.0,
                    icon_y + (ICON_WRAP - ICON_SIZE) / 2.0,
                );
                grid_layer.draw_pixmap(0, 0, icon.as_ref().as_ref(), &paint, ts, None);
            } else if let Some(path) = round_rect(icon_x + 2.0, icon_y + 2.0, 40.0, 40.0, 11.0) {
                let mut fp = Paint::default();
                fp.set_color(Color::from_rgba8(
                    model.accent.0,
                    model.accent.1,
                    model.accent.2,
                    (38.0 * item_alpha) as u8,
                ));
                fp.anti_alias = true;
                grid_layer.fill_path(&path, &fp, FillRule::Winding, Transform::identity(), None);
            }

            let name_y = icon_y + ICON_WRAP + TILE_GAP;
            let lines = wrap_two_lines(text, &item.name, NAME_SIZE, cell_w - 8.0);
            for (li, ln) in lines.iter().enumerate() {
                let line_y = name_y + NAME_LINE_H * (li as f32 + 0.85);
                text.draw_centered_w(
                    &mut grid_layer,
                    ln,
                    tx + 4.0,
                    cell_w - 8.0,
                    line_y,
                    NAME_SIZE,
                    theme::TEXT_PRIMARY,
                    item_alpha,
                    true,
                );
            }
        }

        // Clip grid layer strictly to [body_top, body_bottom] inside the panel border.
        let clip_h = (body_bottom - body_top).max(1.0);
        if let (Some(mut clip_mask), Some(clip_path)) = (
            Mask::new(pm.width(), pm.height()),
            round_rect(left + 2.0, body_top, w - 4.0, clip_h, 6.0),
        ) {
            clip_mask.fill_path(&clip_path, FillRule::Winding, true, Transform::identity());
            let paint = PixmapPaint {
                opacity: 1.0,
                blend_mode: tiny_skia::BlendMode::SourceOver,
                quality: FilterQuality::Nearest,
            };
            pm.draw_pixmap(
                0,
                0,
                grid_layer.as_ref(),
                &paint,
                Transform::identity(),
                Some(&clip_mask),
            );
        }
    }

    // Subtle scrollbar when content overflows
    let max_sc = max_scroll(model.items.len(), model.settings_open);
    if max_sc > 0.5 {
        let track_h = (body_bottom - grid_top).max(16.0);
        let thumb_h = (track_h * (track_h / (track_h + max_sc))).clamp(24.0, track_h);
        let ratio = (model.scroll / max_sc).clamp(0.0, 1.0);
        let thumb_y = grid_top + ratio * (track_h - thumb_h);
        if let Some(path) = round_rect(left + w - 6.0, thumb_y, 3.0, thumb_h, 1.5) {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(255, 255, 255, 64));
            p.anti_alias = true;
            pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    // Drag-out floating status pill at bottom of panel
    if let Some((badge_text, danger)) = model.drag_out_badge {
        let bw = (text.measure_w(badge_text, 12.0, true) + 24.0).min(w - 28.0);
        let bx = left + (w - bw) / 2.0;
        let by = top + h - 36.0;
        if let Some(path) = round_rect(bx, by, bw, 24.0, 12.0) {
            let mut p = Paint::default();
            if danger {
                p.set_color(Color::from_rgba8(153, 27, 27, 235));
            } else {
                p.set_color(Color::from_rgba8(15, 23, 42, 235));
            }
            p.anti_alias = true;
            pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            let mut st = Stroke::default();
            st.width = 1.0;
            let mut sp = Paint::default();
            if danger {
                sp.set_color(Color::from_rgba8(248, 113, 113, 220));
            } else {
                sp.set_color(Color::from_rgba8(
                    model.accent.0,
                    model.accent.1,
                    model.accent.2,
                    180,
                ));
            }
            sp.anti_alias = true;
            pm.stroke_path(&path, &sp, &st, Transform::identity(), None);
        }
        text.draw_centered_w(
            &mut pm,
            badge_text,
            bx,
            bw,
            by + 16.0,
            12.0,
            if danger { (254, 226, 226) } else { model.accent },
            1.0,
            true,
        );
    }

    pm
}

fn wrap_two_lines(text: &TextRenderer, s: &str, size: f32, max_w: f32) -> Vec<String> {
    if text.measure_w(s, size, true) <= max_w {
        return vec![s.to_string()];
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.len() > 1 {
        let mut best: Option<(f32, String, String)> = None;
        for i in 1..words.len() {
            let a = words[..i].join(" ");
            let b = words[i..].join(" ");
            let wa = text.measure_w(&a, size, true);
            let wb = text.measure_w(&b, size, true);
            if wa <= max_w && wb <= max_w {
                let score = (wa - wb).abs();
                if best.as_ref().map(|(s0, _, _)| score < *s0).unwrap_or(true) {
                    best = Some((score, a, b));
                }
            }
        }
        if let Some((_, a, b)) = best {
            return vec![a, b];
        }
    }
    vec![text.ellipsize_w(s, size, max_w, true)]
}

fn draw_pin_badge(pm: &mut Pixmap, x: f32, y: f32, pin_mode: u8, accent: (u8, u8, u8)) {
    let (bg, border, ink) = match pin_mode {
        0 => (
            Color::from_rgba8(255, 255, 255, 10),
            Color::from_rgba8(255, 255, 255, 26),
            Color::from_rgba8(100, 116, 139, 255),
        ),
        1 => (
            Color::from_rgba8(accent.0, accent.1, accent.2, 36),
            Color::from_rgba8(accent.0, accent.1, accent.2, 115),
            Color::from_rgba8(accent.0, accent.1, accent.2, 255),
        ),
        _ => (
            Color::from_rgba8(accent.0, accent.1, accent.2, 255),
            Color::from_rgba8(accent.0, accent.1, accent.2, 255),
            Color::from_rgba8(9, 11, 16, 255),
        ),
    };

    if let Some(path) = round_rect(x, y, PIN_BADGE, PIN_BADGE, 7.0) {
        let mut p = Paint::default();
        p.set_color(bg);
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        let mut st = Stroke::default();
        st.width = 1.0;
        let mut sp = Paint::default();
        sp.set_color(border);
        sp.anti_alias = true;
        pm.stroke_path(&path, &sp, &st, Transform::identity(), None);
    }

    // Original C# SVG pin glyph (viewBox 0 0 16 16, 13x13 centred in 24x24 badge):
    //   M5.5 2.5 h5 l-.8 4 2.3 2 v1 H4 v-1 l2.3-2 -.8-4 Z
    //   M8 9.5 v4
    let scale = 13.0 / 16.0;
    let ox = x + (PIN_BADGE - 13.0) / 2.0;
    let oy = y + (PIN_BADGE - 13.0) / 2.0;
    let pt = |vx: f32, vy: f32| (ox + vx * scale, oy + vy * scale);

    let mut gp = Paint::default();
    gp.set_color(ink);
    gp.anti_alias = true;
    let st = Stroke {
        width: 1.45,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };

    let mut pb = PathBuilder::new();
    let (p0x, p0y) = pt(5.5, 2.5);
    pb.move_to(p0x, p0y);
    for (vx, vy) in [
        (10.5, 2.5),
        (9.7, 6.5),
        (12.0, 8.5),
        (12.0, 9.5),
        (4.0, 9.5),
        (4.0, 8.5),
        (6.3, 6.5),
    ] {
        let (px, py) = pt(vx, vy);
        pb.line_to(px, py);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        pm.stroke_path(&path, &gp, &st, Transform::identity(), None);
    }

    let mut needle = PathBuilder::new();
    let (n0x, n0y) = pt(8.0, 9.5);
    let (n1x, n1y) = pt(8.0, 13.5);
    needle.move_to(n0x, n0y);
    needle.line_to(n1x, n1y);
    if let Some(path) = needle.finish() {
        pm.stroke_path(&path, &gp, &st, Transform::identity(), None);
    }
}

fn draw_settings_button(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    accent: (u8, u8, u8),
    active: bool,
) {
    if active {
        if let Some(path) = round_rect(x, y, ICON_BTN, ICON_BTN, 8.0) {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(accent.0, accent.1, accent.2, 31));
            p.anti_alias = true;
            pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }
    let ink = if active {
        Color::from_rgba8(accent.0, accent.1, accent.2, 255)
    } else {
        Color::from_rgba8(148, 163, 184, 255)
    };
    let mut gp = Paint::default();
    gp.set_color(ink);
    gp.anti_alias = true;
    let st = Stroke {
        width: 1.45,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };

    // Original C# SVG 6-tooth gear (viewBox 0 0 16 16, 15x15 centred in 28x28 button).
    let scale = 15.0 / 16.0;
    let ox = x + (ICON_BTN - 15.0) / 2.0;
    let oy = y + (ICON_BTN - 15.0) / 2.0;
    let pt = |vx: f32, vy: f32| (ox + vx * scale, oy + vy * scale);

    let (cx, cy) = pt(8.0, 8.0);
    if let Some(path) = PathBuilder::from_circle(cx, cy, 2.2 * scale) {
        pm.stroke_path(&path, &gp, &st, Transform::identity(), None);
    }

    // 6-tooth gear outline traced smoothly around center (8, 8).
    let verts: [(f32, f32); 24] = [
        (13.12, 7.10),
        (14.50, 6.02),
        (13.20, 3.77),
        (11.54, 4.31),
        (9.98, 3.41),
        (9.65, 1.70),
        (7.05, 1.70),
        (6.72, 3.41),
        (5.16, 4.31),
        (3.50, 3.77),
        (2.20, 6.02),
        (3.58, 7.10),
        (3.58, 8.90),
        (2.20, 9.98),
        (3.50, 12.23),
        (5.16, 11.69),
        (6.72, 12.59),
        (7.05, 14.30),
        (9.65, 14.30),
        (9.98, 12.59),
        (11.54, 11.69),
        (13.20, 12.23),
        (14.50, 9.98),
        (13.12, 8.90),
    ];
    let mut pb = PathBuilder::new();
    let (s0x, s0y) = pt(verts[0].0, verts[0].1);
    pb.move_to(s0x, s0y);
    for &(vx, vy) in &verts[1..] {
        let (px, py) = pt(vx, vy);
        pb.line_to(px, py);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        pm.stroke_path(&path, &gp, &st, Transform::identity(), None);
    }
}

fn draw_drawer(
    pm: &mut Pixmap,
    text: &TextRenderer,
    model: &PanelModel,
    left: f32,
    top: f32,
    w: f32,
) {
    if let Some(path) = round_rect(left + 1.0, top, w - 2.0, DRAWER_H, 0.0) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(8, 10, 14, 184));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }

    let x0 = left + DRAWER_PAD_X;

    // Row 1: ÖNİZLEME / PREVIEW + 2x2 / 3x3
    let y1 = top + DRAWER_PAD_TOP;
    text.draw(pm, crate::i18n::preview_label(), x0, y1 + 15.0, 10.5, theme::TEXT_SECONDARY, 1.0);
    let seg_x = left + w - DRAWER_PAD_X - SEG_W;
    if let Some(path) = round_rect(seg_x, y1, SEG_W, 24.0, 8.0) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(255, 255, 255, 13));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }
    for (i, label) in ["2×2", "3×3"].iter().enumerate() {
        let active = (i == 0 && model.grid < 3) || (i == 1 && model.grid >= 3);
        let bx = seg_x + 2.0 + i as f32 * 46.0;
        if active {
            if let Some(path) = round_rect(bx, y1 + 2.0, 44.0, 20.0, 6.0) {
                let mut p = Paint::default();
                p.set_color(Color::from_rgba8(
                    model.accent.0,
                    model.accent.1,
                    model.accent.2,
                    46,
                ));
                p.anti_alias = true;
                pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            }
        }
        text.draw_centered(
            pm,
            label,
            bx,
            44.0,
            y1 + 16.0,
            11.0,
            if active { model.accent } else { theme::TEXT_SECONDARY },
            1.0,
        );
    }

    // Row 2: Explorer'da Aç / Klasörü Sil (localized)
    let y2 = y1 + DRAWER_ROW_H + DRAWER_GAP;
    draw_ghost_button(pm, text, x0, y2, 118.0, crate::i18n::open_in_explorer(), theme::TEXT_PRIMARY);
    draw_ghost_button(
        pm,
        text,
        left + w - DRAWER_PAD_X - 96.0,
        y2,
        96.0,
        crate::i18n::delete_folder(),
        (239, 68, 68),
    );
}

fn draw_ghost_button(
    pm: &mut Pixmap,
    text: &TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    color: (u8, u8, u8),
) {
    if let Some(path) = round_rect(x, y, w, 24.0, 8.0) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(255, 255, 255, 13));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        let mut st = Stroke::default();
        st.width = 1.0;
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(255, 255, 255, 23));
        sp.anti_alias = true;
        pm.stroke_path(&path, &sp, &st, Transform::identity(), None);
    }
    text.draw_centered(pm, label, x, w, y + 16.0, 11.5, color, 1.0);
}
