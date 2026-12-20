// Visual constants mirrored from the original web/styles.css so the native
// renderer reproduces the same look.

pub const COLLAPSED_W: i32 = 104;
pub const COLLAPSED_H: i32 = 116;
/// Height when the folder has no name (box + hover scale & shadow headroom).
pub const COLLAPSED_H_NO_LABEL: i32 = 92;
pub const EXPANDED_W: i32 = 408;
pub const EXPANDED_H: i32 = 446;

pub const BOX_SIZE: f32 = 76.0;
pub const BOX_RADIUS: f32 = 20.0;
pub const BOX_TOP: f32 = 8.0;

pub const PANEL_RADIUS: f32 = 22.0;
pub const PANEL_INSET: f32 = 6.0;

// .folder-box  -> rgba(13, 15, 20, 0.78)
pub const SURFACE: (u8, u8, u8) = (13, 15, 20);
pub const SURFACE_ALPHA: f32 = 0.78;
// .expanded-view -> --glass-opacity: 0.90
pub const PANEL_ALPHA: f32 = 0.90;

pub const BORDER: (u8, u8, u8) = (255, 255, 255);
pub const BORDER_ALPHA: f32 = 0.14;
// .expanded-view border: rgba(255,255,255,0.11)
pub const PANEL_BORDER_ALPHA: f32 = 0.11;

pub const TEXT_PRIMARY: (u8, u8, u8) = (248, 250, 252);
pub const TEXT_SECONDARY: (u8, u8, u8) = (148, 163, 184);
pub const TEXT_MUTED: (u8, u8, u8) = (100, 116, 139);

pub const LABEL_SIZE: f32 = 14.0;
pub const ITEM_LABEL_SIZE: f32 = 10.5;
pub const HEADER_SIZE: f32 = 13.0;

pub const MINI_ICON_GAP: f32 = 4.0;
pub const MINI_ICON_RADIUS: f32 = 5.0;

pub const ITEM_CELL_W: f32 = 84.0;
pub const ITEM_CELL_H: f32 = 92.0;
pub const ITEM_ICON: f32 = 44.0;

// --- Animation, straight from styles.css -----------------------------------
// .expanded-view[data-state="expanded"]:
//   transform var(--anim-duration) cubic-bezier(0.16, 1.12, 0.3, 1)   (400ms)
//   opacity   calc(var(--anim-duration) * 0.72) ease                  (288ms)
// .expanded-view[data-state="collapsing"]:
//   transform calc(var(--anim-duration) * 0.78) cubic-bezier(0.4, 0, 0.2, 1)  (312ms)
//   opacity   calc(var(--anim-duration) * 0.68) ease                          (272ms)
// collapsed scale is 0.24, expanded scale is 1.
pub const MORPH_OPEN_MS: u64 = 400;
pub const MORPH_CLOSE_MS: u64 = 312;
pub const MORPH_OPEN_OPACITY_MS: u64 = 288;
pub const MORPH_CLOSE_OPACITY_MS: u64 = 272;
pub const MORPH_SCALE_FROM: f32 = 0.30;

// .collapsed-view[data-state="fading-out"]: opacity 120ms, transform 130ms to scale(0.84)
pub const TILE_FADE_MS: u64 = 130;
pub const TILE_FADE_SCALE: f32 = 0.84;

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` evaluated as y for a given x.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    // Solve for t where bezier_x(t) == x, then return bezier_y(t).
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    let mut t = x;
    for _ in 0..24 {
        let bx = bezier_axis(x1, x2, t);
        if (bx - x).abs() < 1e-5 {
            break;
        }
        if bx < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) * 0.5;
    }
    bezier_axis(y1, y2, t)
}

fn bezier_axis(p1: f32, p2: f32, t: f32) -> f32 {
    let mt = 1.0 - t;
    3.0 * mt * mt * t * p1 + 3.0 * mt * t * t * p2 + t * t * t
}

/// Opening curve: cubic-bezier(0.16, 1.06, 0.3, 1) — smooth slight overshoot.
pub fn ease_open(t: f32) -> f32 {
    cubic_bezier(0.16, 1.06, 0.3, 1.0, t)
}

/// Closing curve: cubic-bezier(0.4, 0, 0.2, 1).
pub fn ease_close(t: f32) -> f32 {
    cubic_bezier(0.4, 0.0, 0.2, 1.0, t)
}

/// CSS `ease` = cubic-bezier(0.25, 0.1, 0.25, 1).
pub fn ease_standard(t: f32) -> f32 {
    cubic_bezier(0.25, 0.1, 0.25, 1.0, t)
}
