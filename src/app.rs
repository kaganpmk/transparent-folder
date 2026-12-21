use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use tiny_skia::{BlendMode, FilterQuality, Pixmap, PixmapPaint, Transform};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId, WindowLevel};

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos,
    GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT,
};

use crate::dropfiles::{self, HookMode};
use crate::layered::LayeredSurface;
use crate::shell::desktop;
use crate::shell::icons::IconCache;
use crate::shell::launch;
use crate::state::{self, AppState, FolderData};
use crate::ui::panel::{self, PanelItem, PanelModel};
use crate::ui::text::TextRenderer;
use crate::ui::theme;
use crate::ui::tile::{self, TileModel};
use crate::wallpaper;

const TILE_ICON_COUNT: usize = 9;
const COLLAPSE_DELAY_MS: u64 = 200;
const DRAG_THRESHOLD: i32 = 6;
/// Padding around the collapsed tile inside its compact window so the drop shadow fits.
const TILE_PAD: i32 = 14;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Collapsed,
    Expanded,
}

struct Morph {
    start: Instant,
    duration: Duration,
    origin: (f32, f32),
    expanding: bool,
    base: Pixmap,
}

struct TileDrag {
    cursor_origin: (i32, i32),
    tile_origin: (i32, i32),
    moved: bool,
    recycle_rect: Option<(i32, i32, i32, i32)>,
    over_trash: bool,
}

struct ItemDrag {
    source_idx: usize,
    cursor_origin: (i32, i32),
    started: bool,
    target_idx: Option<usize>,
    dragged_out: bool,
    over_trash: bool,
    recycle_rect: Option<(i32, i32, i32, i32)>,
}

struct FolderWindow {
    window: Window,
    hwnd: HWND,
    surface: LayeredSurface,
    /// Reusable composition buffer sized to match `surface` (eliminates per-frame allocs).
    canvas: Pixmap,
    folder: FolderData,
    view: View,
    /// 0 = hover preview, 1 = pinned popup (closes on click away / Alt+Tab), 2 = locked to desktop.
    pin_mode: u8,
    hover: f32,
    hover_target: f32,
    hover_from: f32,
    hover_start: Instant,
    hover_open_at: Option<Instant>,
    collapse_at: Option<Instant>,
    morph: Option<Morph>,
    items: Vec<PanelItem>,
    tile_icons: Vec<Rc<Pixmap>>,
    custom_icon: Option<Rc<Pixmap>>,
    hover_index: Option<usize>,
    scroll: f32,
    needs_redraw: bool,
    drag: Option<TileDrag>,
    item_drag: Option<ItemDrag>,
    ignore_deactivate_until: Option<Instant>,
    settings_open: bool,
    editing: bool,
    edit_buffer: String,
    edit_caret: usize,
    edit_select_all: bool,
    caret_blink_start: Instant,
    /// Top-left of the collapsed tile in screen coordinates.
    tile_pos: (i32, i32),
    /// Current window top-left on screen.
    win_x: i32,
    win_y: i32,
    bg: Option<Rc<Pixmap>>,
    bg_key: (i32, i32, i32, i32),
    last_cursor: Option<(f32, f32)>,
}

pub struct LoadedItem {
    pub name: String,
    pub path: PathBuf,
    pub icon: Option<Pixmap>,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    IconsReady,
    FsChanged(String),
    FilesDropped(isize, Vec<PathBuf>),
    NewFolderRequest(i32, i32),
    Quit,
}

pub struct App {
    state: AppState,
    is_first_run: bool,
    ipc_window: Option<Window>,
    windows: HashMap<WindowId, FolderWindow>,
    hwnd_to_id: HashMap<isize, WindowId>,
    text: TextRenderer,
    started: Instant,
    own_pid: u32,
    tx: Sender<(String, Vec<LoadedItem>)>,
    rx: Receiver<(String, Vec<LoadedItem>)>,
    proxy: EventLoopProxy<AppEvent>,
    watchers: Vec<notify::RecommendedWatcher>,
    last_z_guard: Instant,
    last_rbutton_down: bool,
    last_desktop_rclick: Option<(i32, i32, Instant)>,
    pending_focus: Option<(WindowId, Instant)>,
    context_menu_open: bool,
    last_lbutton_down: bool,
    last_poll_cursor: (i32, i32),
}

pub fn run(
    state: AppState,
    started: Instant,
    is_first_run: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();

    {
        let p = proxy.clone();
        dropfiles::set_new_folder_handler(move |x, y| {
            let _ = p.send_event(AppEvent::NewFolderRequest(x, y));
        });
    }
    {
        let p = proxy.clone();
        dropfiles::set_quit_handler(move || {
            let _ = p.send_event(AppEvent::Quit);
        });
    }

    let (tx, rx) = channel();
    let mut app = App {
        state,
        is_first_run,
        ipc_window: None,
        windows: HashMap::new(),
        hwnd_to_id: HashMap::new(),
        text: TextRenderer::new(),
        started,
        own_pid: std::process::id(),
        tx,
        rx,
        proxy,
        watchers: Vec::new(),
        last_z_guard: Instant::now(),
        last_rbutton_down: false,
        last_desktop_rclick: None,
        pending_focus: None,
        context_menu_open: false,
        last_lbutton_down: false,
        last_poll_cursor: (-1, -1),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

impl ApplicationHandler<AppEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.ipc_window.is_some() {
            return;
        }

        // Permanent hidden IPC window so `--new-folder` and `--uninstall` reach this
        // process instantaneously even when the user has 0 folders on the desktop.
        let ipc_attrs = Window::default_attributes()
            .with_title("TransparentFolder_IPC")
            .with_decorations(false)
            .with_skip_taskbar(true)
            .with_visible(false)
            .with_active(false)
            .with_inner_size(PhysicalSize::new(1, 1));
        if let Ok(ipc_win) = event_loop.create_window(ipc_attrs) {
            if let Some(h) = hwnd_of(&ipc_win) {
                dropfiles::enable_ipc(h);
            }
            self.ipc_window = Some(ipc_win);
        }

        // Load compact 1/10-scale blurred wallpaper (~100 KB RAM).
        wallpaper::warm();

        // On a brand-new installation (no folders.json yet), spawn one starter glass
        // folder in a clean spot so the user immediately sees the app working.
        if self.is_first_run && self.state.folders.is_empty() {
            let (wl, wt, wr, wb) = desktop::monitor_work_area_at(200, 200);
            let box_x_off = (theme::COLLAPSED_W - theme::BOX_SIZE as i32) / 2;
            let box_y_off = theme::BOX_TOP as i32;
            let vis_w = theme::BOX_SIZE as i32;
            let vis_h = visual_tile_h(true);
            let obstacles = self.collect_obstacles(None, (wl, wt, wr, wb));
            let (bx, by) = nearest_free_rect(
                wl + 140,
                wt + 120,
                vis_w,
                vis_h,
                &obstacles,
                wl + 4,
                wt + 4,
                wr - 4,
                wb - 4,
            );
            let starter_name = crate::i18n::shell_new_name().to_string();
            let dir = crate::paths::vault_root().join(&starter_name);
            let _ = std::fs::create_dir_all(&dir);
            let id = format!(
                "{:012x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1)
            );
            self.state.folders.push(FolderData {
                id,
                name: starter_name.clone(),
                storage_path: String::new(),
                storage_dir_name: starter_name,
                custom_icon_file: None,
                x: bx - box_x_off,
                y: by - box_y_off,
                accent_color: "#a9f1fe".to_string(),
                preview_grid: 2,
                item_order: Vec::new(),
            });
            state::save(&self.state);
        }

        let mut state_dirty = false;
        let folders = self.state.folders.clone();
        for mut folder in folders {
            let (wl, wt, wr, wb) = desktop::monitor_work_area_at(folder.x, folder.y);
            let th = if folder.display_name().is_empty() {
                theme::COLLAPSED_H_NO_LABEL
            } else {
                theme::COLLAPSED_H
            };
            let cx = folder.x.clamp(wl, (wr - theme::COLLAPSED_W).max(wl));
            let cy = folder.y.clamp(wt, (wb - th).max(wt));
            if cx != folder.x || cy != folder.y {
                folder.x = cx;
                folder.y = cy;
                for f in self.state.folders.iter_mut() {
                    if f.id == folder.id {
                        f.x = cx;
                        f.y = cy;
                    }
                }
                state_dirty = true;
            }
            if let Some(fw) = self.create_window(event_loop, folder) {
                let id = fw.window.id();
                self.hwnd_to_id.insert(fw.hwnd.0 as isize, id);
                self.windows.insert(id, fw);
            }
        }
        if state_dirty {
            state::save(&self.state);
        }
        crate::trace(&self.started, "all-forms-shown");

        let auto = self.state.auto_start;
        std::thread::spawn(move || crate::autostart::apply(auto));

        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in &ids {
            self.redraw(*id);
        }
        // Park every tile strictly above the desktop, below all real apps.
        for id in &ids {
            if let Some(fw) = self.windows.get(id) {
                desktop::ensure_above_desktop(fw.hwnd, self.own_pid, true);
            }
        }
        crate::trace(&self.started, "first-paint");

        self.spawn_icon_loader();
        self.start_watchers();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::HoveredFile(_) => {
                if let Some(fw) = self.windows.get_mut(&id) {
                    if fw.view == View::Collapsed {
                        fw.hover_from = fw.hover;
                        fw.hover_start = Instant::now();
                        fw.hover_target = 1.0;
                        fw.needs_redraw = true;
                    }
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(fw) = self.windows.get_mut(&id) {
                    if fw.view == View::Collapsed {
                        fw.hover_from = fw.hover;
                        fw.hover_start = Instant::now();
                        fw.hover_target = 0.0;
                        fw.needs_redraw = true;
                    }
                }
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(folder_id) = self.windows.get(&id).map(|w| w.folder.id.clone()) {
                    self.move_into_folder(&folder_id, vec![path]);
                }
            }
            WindowEvent::CloseRequested => {
                if let Some(fw) = self.windows.remove(&id) {
                    self.hwnd_to_id.remove(&(fw.hwnd.0 as isize));
                    dropfiles::disable(fw.hwnd);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed {
                    return;
                }
                let Some(fw) = self.windows.get_mut(&id) else {
                    return;
                };
                if !fw.editing {
                    if matches!(event.logical_key, Key::Named(NamedKey::Escape))
                        && fw.view == View::Expanded
                        && fw.pin_mode != 2
                    {
                        self.collapse(id);
                    }
                    return;
                }

                let ctrl = (unsafe { GetAsyncKeyState(0x11) } as u16 & 0x8000) != 0;
                let alt = (unsafe { GetAsyncKeyState(0x12) } as u16 & 0x8000) != 0;
                // On Turkish keyboards AltGr reports both Ctrl and Alt simultaneously.
                let pure_ctrl = ctrl && !alt;
                let mut commit = false;
                let mut cancel = false;
                let mut chars: Vec<char> = fw.edit_buffer.chars().collect();
                fw.edit_caret = fw.edit_caret.min(chars.len());
                fw.caret_blink_start = Instant::now();

                match &event.logical_key {
                    Key::Named(NamedKey::Enter) => commit = true,
                    Key::Named(NamedKey::Escape) => cancel = true,
                    Key::Named(NamedKey::Backspace) => {
                        if fw.edit_select_all {
                            chars.clear();
                            fw.edit_caret = 0;
                        } else if fw.edit_caret > 0 {
                            if pure_ctrl {
                                let mut i = fw.edit_caret;
                                while i > 0 && chars[i - 1].is_whitespace() {
                                    i -= 1;
                                }
                                while i > 0 && !chars[i - 1].is_whitespace() {
                                    i -= 1;
                                }
                                chars.drain(i..fw.edit_caret);
                                fw.edit_caret = i;
                            } else {
                                chars.remove(fw.edit_caret - 1);
                                fw.edit_caret -= 1;
                            }
                        }
                        fw.edit_select_all = false;
                    }
                    Key::Named(NamedKey::Delete) => {
                        if fw.edit_select_all {
                            chars.clear();
                            fw.edit_caret = 0;
                        } else if fw.edit_caret < chars.len() {
                            chars.remove(fw.edit_caret);
                        }
                        fw.edit_select_all = false;
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        fw.edit_caret = fw.edit_caret.saturating_sub(1);
                        fw.edit_select_all = false;
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        fw.edit_caret = (fw.edit_caret + 1).min(chars.len());
                        fw.edit_select_all = false;
                    }
                    Key::Named(NamedKey::Home) => {
                        fw.edit_caret = 0;
                        fw.edit_select_all = false;
                    }
                    Key::Named(NamedKey::End) => {
                        fw.edit_caret = chars.len();
                        fw.edit_select_all = false;
                    }
                    Key::Character(c) if pure_ctrl && (c.eq_ignore_ascii_case("a")) => {
                        fw.edit_select_all = true;
                    }
                    _ => {
                        if !pure_ctrl {
                            let text_str: Option<&str> = event.text.as_deref().or_else(|| {
                                if let Key::Character(c) = &event.logical_key {
                                    Some(c.as_str())
                                } else {
                                    None
                                }
                            });
                            if let Some(t) = text_str {
                                let mut inserted = false;
                                for ch in t.chars() {
                                    if !ch.is_control() && chars.len() < 32 {
                                        if fw.edit_select_all {
                                            chars.clear();
                                            fw.edit_caret = 0;
                                            fw.edit_select_all = false;
                                        }
                                        chars.insert(fw.edit_caret, ch);
                                        fw.edit_caret += 1;
                                        inserted = true;
                                    }
                                }
                                let _ = inserted;
                            }
                        }
                    }
                }

                fw.edit_buffer = chars.into_iter().collect();
                fw.needs_redraw = true;

                if commit {
                    self.finish_editing(id, true);
                } else if cancel {
                    self.finish_editing(id, false);
                } else {
                    self.redraw(id);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(fw) = self.windows.get_mut(&id) {
                    if fw.view == View::Expanded {
                        let dy = match delta {
                            MouseScrollDelta::LineDelta(_, y) => -y * 36.0,
                            MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                        };
                        let max_sc = panel::max_scroll(fw.items.len(), fw.settings_open);
                        let next = (fw.scroll + dy).clamp(0.0, max_sc);
                        if (next - fw.scroll).abs() > 0.5 {
                            fw.scroll = next;
                            fw.needs_redraw = true;
                        }
                    }
                }
                if self.windows.get(&id).map(|w| w.needs_redraw).unwrap_or(false) {
                    self.redraw(id);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                let mut changed = false;
                if let Some(fw) = self.windows.get_mut(&id) {
                    if fw.hover_index.is_some() {
                        fw.hover_index = None;
                        fw.needs_redraw = true;
                        changed = true;
                    }
                }
                if changed {
                    self.redraw(id);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let mut changed = false;
                if let Some(fw) = self.windows.get_mut(&id) {
                    fw.last_cursor = Some((position.x as f32, position.y as f32));
                    if fw.view == View::Expanded && fw.item_drag.is_none() {
                        let idx = hit_test_panel(fw, position.x as f32, position.y as f32);
                        if idx != fw.hover_index {
                            fw.hover_index = idx;
                            fw.needs_redraw = true;
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.redraw(id);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let mut cycle_pin = false;
                let mut toggle_settings = false;
                let mut drawer_hit: Option<DrawerHit> = None;
                let mut start_edit = false;
                let mut stop_edit_commit = false;
                let mut pin_now = false;
                let mut start_item_drag: Option<usize> = None;
                let mut clicked_locked_panel = false;

                let (sx, sy) = cursor_pos();
                if let Some(fw) = self.windows.get_mut(&id) {
                    let local_x = (sx - fw.win_x) as f32;
                    let local_y = (sy - fw.win_y) as f32;
                    fw.last_cursor = Some((local_x, local_y));

                    match fw.view {
                        View::Collapsed => {
                            if !over_tile(fw, local_x, local_y) {
                                return;
                            }
                            fw.drag = Some(TileDrag {
                                cursor_origin: (sx, sy),
                                tile_origin: fw.tile_pos,
                                moved: false,
                                recycle_rect: desktop::get_recycle_bin_rect(),
                                over_trash: false,
                            });
                            fw.hover_open_at = None;
                        }
                        View::Expanded => {
                            if fw.pin_mode == 2 {
                                clicked_locked_panel = true;
                            }
                            match hit_header(local_x, local_y) {
                                Some(HeaderHit::Pin) => {
                                    if fw.editing {
                                        stop_edit_commit = true;
                                    }
                                    cycle_pin = true;
                                }
                                Some(HeaderHit::Settings) => {
                                    if fw.editing {
                                        stop_edit_commit = true;
                                    }
                                    toggle_settings = true;
                                }
                                Some(HeaderHit::Title) => {
                                    start_edit = true;
                                }
                                None => {
                                    if fw.editing {
                                        stop_edit_commit = true;
                                    }
                                    if fw.settings_open {
                                        drawer_hit = hit_drawer(local_x, local_y);
                                    }
                                    if drawer_hit.is_none() {
                                        let idx = hit_test_panel(fw, local_x, local_y);
                                        if let Some(idx) = idx {
                                            start_item_drag = Some(idx);
                                        } else if fw.pin_mode == 0 {
                                            pin_now = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if stop_edit_commit {
                    self.finish_editing(id, true);
                }

                if cycle_pin {
                    self.cycle_pin_mode(id);
                } else if toggle_settings {
                    if let Some(fw) = self.windows.get_mut(&id) {
                        fw.settings_open = !fw.settings_open;
                        let max_sc = panel::max_scroll(fw.items.len(), fw.settings_open);
                        fw.scroll = fw.scroll.min(max_sc);
                        fw.needs_redraw = true;
                    }
                    if self.windows.get(&id).map(|w| w.pin_mode == 0).unwrap_or(false) {
                        self.promote_to_pinned(id, false);
                    }
                    self.redraw(id);
                } else if start_edit {
                    self.start_editing(id, false);
                } else if let Some(hit) = drawer_hit {
                    self.handle_drawer_hit(id, hit);
                } else if let Some(idx) = start_item_drag {
                    let rb = desktop::get_recycle_bin_rect();
                    if let Some(fw) = self.windows.get_mut(&id) {
                        fw.item_drag = Some(ItemDrag {
                            source_idx: idx,
                            cursor_origin: (sx, sy),
                            started: false,
                            target_idx: None,
                            dragged_out: false,
                            over_trash: false,
                            recycle_rect: rb,
                        });
                    }
                } else if pin_now {
                    self.promote_to_pinned(id, true);
                }
                if clicked_locked_panel {
                    self.sync_desktop_z_order(true);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.finish_active_drags(Some(id));
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let (sx, sy) = cursor_pos();
                let mut action = RightClickAction::None;
                if let Some(fw) = self.windows.get(&id) {
                    let local_x = (sx - fw.win_x) as f32;
                    let local_y = (sy - fw.win_y) as f32;
                    match fw.view {
                        View::Collapsed => {
                            if over_tile(fw, local_x, local_y) {
                                action = RightClickAction::OpenSettings;
                            }
                        }
                        View::Expanded => {
                            if let Some(idx) = hit_test_panel(fw, local_x, local_y) {
                                if let Some(item) = fw.items.get(idx) {
                                    action = RightClickAction::ItemMenu(fw.hwnd, item.path.clone(), fw.folder.id.clone());
                                }
                            } else if fw.pin_mode != 2 {
                                action = RightClickAction::Collapse;
                            }
                        }
                    }
                }

                match action {
                    RightClickAction::OpenSettings => {
                        self.expand(id, true);
                        if let Some(fw) = self.windows.get_mut(&id) {
                            fw.settings_open = true;
                            fw.needs_redraw = true;
                        }
                        self.redraw(id);
                    }
                    RightClickAction::ItemMenu(hwnd, path, folder_id) => {
                        if self.windows.get(&id).map(|w| w.pin_mode == 0).unwrap_or(false) {
                            self.promote_to_pinned(id, false);
                        }
                        self.context_menu_open = true;
                        let ran = crate::shell::context_menu::show_for_path(hwnd, &path, sx, sy);
                        self.context_menu_open = false;
                        if let Some(fw) = self.windows.get_mut(&id) {
                            fw.ignore_deactivate_until =
                                Some(Instant::now() + Duration::from_millis(350));
                        }
                        if ran {
                            self.reload_folder(&folder_id);
                        }
                    }
                    RightClickAction::Collapse => {
                        self.collapse(id);
                    }
                    RightClickAction::None => {}
                }
            }
            _ => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::IconsReady => self.drain_icons(),
            AppEvent::FsChanged(folder_id) => self.reload_folder(&folder_id),
            AppEvent::FilesDropped(raw_hwnd, paths) => {
                if let Some(&wid) = self.hwnd_to_id.get(&raw_hwnd) {
                    if let Some(folder_id) = self.windows.get(&wid).map(|w| w.folder.id.clone()) {
                        self.move_into_folder(&folder_id, paths);
                    }
                }
            }
            AppEvent::NewFolderRequest(x, y) => {
                // Prefer the exact desktop position where the user right-clicked
                // within the last 12 seconds over the context-menu click position.
                let at = match self.last_desktop_rclick.take() {
                    Some((rx, ry, when)) if when.elapsed() <= Duration::from_secs(12) => (rx, ry),
                    _ => (x, y),
                };
                self.create_folder(event_loop, Some(at));
            }
            AppEvent::Quit => {
                event_loop.exit();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.drain_icons();

        // Fallback file check only if WM_APP_NEW_FOLDER wasn't used (checked infrequently).
        if self.last_z_guard.elapsed() >= Duration::from_millis(1200) {
            let req = crate::paths::data_root().join("new-folder.request");
            if req.exists() {
                let text = std::fs::read_to_string(&req).unwrap_or_default();
                let _ = std::fs::remove_file(&req);
                let at = text
                    .trim()
                    .split_once(',')
                    .and_then(|(a, b)| Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?)))
                    .or_else(|| Some(cursor_pos()));
                let at = match self.last_desktop_rclick.take() {
                    Some((rx, ry, when)) if when.elapsed() <= Duration::from_secs(12) => {
                        Some((rx, ry))
                    }
                    _ => at,
                };
                self.create_folder(event_loop, at);
            }
        }

        let now = Instant::now();
        let (cx, cy) = cursor_pos();
        let lbutton_down = (unsafe { GetAsyncKeyState(0x01) } as u16 & 0x8000) != 0;
        let rbutton_down = (unsafe { GetAsyncKeyState(0x02) } as u16 & 0x8000) != 0;

        // Track where the user right-clicks on the bare desktop so "Yeni -> Cam Klasör"
        // spawns right at the click spot instead of where the submenu item happened to be.
        if rbutton_down && !self.last_rbutton_down && desktop::is_point_on_desktop(cx, cy) {
            self.last_desktop_rclick = Some((cx, cy, now));
        }
        self.last_rbutton_down = rbutton_down;

        // Delayed focus re-assertion for newly created / renamed folders (beats Explorer
        // reclaiming focus when its context menu closes).
        if let Some((fid, at)) = self.pending_focus {
            if now >= at {
                self.pending_focus = None;
                if let Some(fw) = self.windows.get(&fid) {
                    if fw.editing && fw.view == View::Expanded {
                        let h = fw.hwnd;
                        unsafe {
                            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                            if (ex & WS_EX_NOACTIVATE.0 as isize) != 0 {
                                SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
                                let _ = SetWindowPos(
                                    h,
                                    None,
                                    0,
                                    0,
                                    0,
                                    0,
                                    SWP_NOMOVE
                                        | SWP_NOSIZE
                                        | SWP_NOZORDER
                                        | SWP_NOACTIVATE
                                        | SWP_FRAMECHANGED,
                                );
                            }
                            force_foreground(h);
                            let _ = SetFocus(Some(h));
                        }
                    }
                }
            }
        }

        // ---- Active tile drag / item drag polling (60 fps smooth, never loses mouse-up) ----
        let has_active_drag = self
            .windows
            .values()
            .any(|w| w.drag.is_some() || w.item_drag.is_some());

        if has_active_drag {
            if !lbutton_down {
                self.finish_active_drags(None);
            } else {
                self.update_active_drags(cx, cy);
            }
        }

        // ---- Win+D & Z-order guard (lightweight, every 1500 ms) ----
        if self.last_z_guard.elapsed() >= Duration::from_millis(1500) {
            self.last_z_guard = now;
            if !has_active_drag && !self.context_menu_open {
                self.sync_desktop_z_order(false);
            }
        }

        // ---- Deterministic hover & click-away state machine ----
        let mut any_open_panel = false;
        let mut any_editing = false;
        if !has_active_drag && !self.context_menu_open {
            let hover_delay = self.state.hover_delay_ms.max(60) as u64;

            let mut open_panels: Vec<(WindowId, i32, i32, u8)> = Vec::new();
            let mut hovered_tile: Option<WindowId> = None;
            let mut best_dist = i64::MAX;

            for (id, fw) in self.windows.iter() {
                if fw.editing {
                    any_editing = true;
                }
                if fw.view == View::Expanded {
                    any_open_panel = true;
                    open_panels.push((*id, fw.win_x, fw.win_y, fw.pin_mode));
                } else {
                    let (tx, ty) = fw.tile_pos;
                    let th = tile_h(fw);
                    if cx >= tx && cx < tx + theme::COLLAPSED_W && cy >= ty && cy < ty + th {
                        let d = (cx as i64 - (tx + theme::COLLAPSED_W / 2) as i64).pow(2)
                            + (cy as i64 - (ty + th / 2) as i64).pow(2);
                        if d < best_dist {
                            best_dist = d;
                            hovered_tile = Some(*id);
                        }
                    }
                }
            }

            // Only allow hover if the tile point is actually unobstructed by any real app window!
            // This means tiles remain visible & interactive even when another window is focused
            // elsewhere on screen, while never triggering through an overlapping app window.
            if hovered_tile.is_some() && !desktop::is_point_unobstructed(cx, cy, self.own_pid) {
                hovered_tile = None;
            }

            let cursor_in_any_panel = open_panels.iter().any(|(_, px, py, _)| {
                cx >= *px
                    && cx < *px + theme::EXPANDED_W
                    && cy >= *py
                    && cy < *py + theme::EXPANDED_H
            });

            // Hover-preview (pin_mode == 0) panel closes 200 ms after pointer leaves.
            for (pid, px, py, pin) in &open_panels {
                let inside = cx >= *px
                    && cx < *px + theme::EXPANDED_W
                    && cy >= *py
                    && cy < *py + theme::EXPANDED_H;
                if let Some(fw) = self.windows.get_mut(pid) {
                    if inside {
                        fw.collapse_at = None;
                    } else if *pin == 0 && fw.morph.is_none() && fw.collapse_at.is_none() {
                        fw.collapse_at = Some(now + Duration::from_millis(COLLAPSE_DELAY_MS));
                    }
                }
            }

            // Update hover animations & open timers for collapsed tiles.
            for (id, fw) in self.windows.iter_mut() {
                if fw.view != View::Collapsed {
                    continue;
                }
                let is_hovered = hovered_tile == Some(*id) && !cursor_in_any_panel;
                let want = if is_hovered { 1.0 } else { 0.0 };
                if (fw.hover_target - want).abs() > 0.001 {
                    fw.hover_from = fw.hover;
                    fw.hover_start = now;
                    fw.hover_target = want;
                }
                if is_hovered && fw.drag.is_none() {
                    if fw.hover_open_at.is_none() {
                        fw.hover_open_at = Some(now + Duration::from_millis(hover_delay));
                    }
                } else {
                    fw.hover_open_at = None;
                }
            }

            // Pin mode 1 ("sabit") closes when clicking outside the panel or switching to
            // another application (respecting ignore_deactivate_until grace period).
            let lbutton_just_pressed = lbutton_down && !self.last_lbutton_down;
            let fg = unsafe { GetForegroundWindow() };
            let fg_is_ours = !fg.0.is_null() && self.hwnd_to_id.contains_key(&(fg.0 as isize));

            let mut close_pinned: Vec<WindowId> = Vec::new();
            for (pid, px, py, pin) in &open_panels {
                if *pin != 1 {
                    continue;
                }
                let Some(fw) = self.windows.get(pid) else {
                    continue;
                };
                if fw.morph.is_some() {
                    continue;
                }
                if let Some(until) = fw.ignore_deactivate_until {
                    if now < until {
                        continue;
                    }
                }
                let inside = cx >= *px
                    && cx < *px + theme::EXPANDED_W
                    && cy >= *py
                    && cy < *py + theme::EXPANDED_H;

                let clicked_outside = lbutton_just_pressed && !inside;
                let lost_focus_to_other_app = !fg_is_ours && !inside && !fg.0.is_null();

                if clicked_outside || lost_focus_to_other_app {
                    close_pinned.push(*pid);
                }
            }
            for pid in close_pinned {
                if self.windows.get(&pid).map(|w| w.editing).unwrap_or(false) {
                    self.finish_editing(pid, true);
                }
                self.collapse(pid);
            }
        }
        self.last_lbutton_down = lbutton_down;

        // ---- Expand / Collapse deadlines ----
        let mut to_expand: Vec<WindowId> = Vec::new();
        let mut to_collapse: Vec<WindowId> = Vec::new();
        let mut next_deadline: Option<Instant> = None;

        if let Some((_, at)) = self.pending_focus {
            next_deadline = earliest(next_deadline, at);
        }

        for (id, fw) in self.windows.iter() {
            if let Some(at) = fw.hover_open_at {
                if now >= at {
                    to_expand.push(*id);
                } else {
                    next_deadline = earliest(next_deadline, at);
                }
            }
            if let Some(at) = fw.collapse_at {
                if now >= at {
                    to_collapse.push(*id);
                } else {
                    next_deadline = earliest(next_deadline, at);
                }
            }
        }

        for id in to_expand {
            if let Some(fw) = self.windows.get_mut(&id) {
                fw.hover_open_at = None;
            }
            self.expand(id, false);
        }
        for id in to_collapse {
            if let Some(fw) = self.windows.get_mut(&id) {
                fw.collapse_at = None;
            }
            self.collapse(id);
        }

        // ---- Advance morph & hover & caret blink animations ----
        let mut animating = has_active_drag;
        let mut finished: Vec<WindowId> = Vec::new();
        for (id, fw) in self.windows.iter_mut() {
            if let Some(m) = &fw.morph {
                let elapsed = m.start.elapsed();
                if elapsed >= m.duration {
                    if m.expanding {
                        fw.morph = None;
                        fw.needs_redraw = true;
                    } else {
                        finished.push(*id);
                    }
                } else {
                    fw.needs_redraw = true;
                    animating = true;
                    next_deadline = earliest(next_deadline, m.start + m.duration);
                }
            }
            if (fw.hover_target - fw.hover).abs() > 0.0005 {
                let t = (fw.hover_start.elapsed().as_secs_f32() / 0.16).clamp(0.0, 1.0);
                let e = theme::ease_open(t);
                let v = theme::lerp(fw.hover_from, fw.hover_target, e);
                if (v - fw.hover).abs() > 0.0005 {
                    fw.hover = v;
                    fw.needs_redraw = true;
                }
                if t < 1.0 {
                    animating = true;
                } else {
                    fw.hover = fw.hover_target;
                    fw.needs_redraw = true;
                }
            }
            if fw.editing && fw.view == View::Expanded {
                // Caret blinks every 530 ms.
                let phase_ms = fw.caret_blink_start.elapsed().as_millis() % 1060;
                let next_flip = if phase_ms < 530 {
                    530 - phase_ms
                } else {
                    1060 - phase_ms
                };
                next_deadline = earliest(
                    next_deadline,
                    now + Duration::from_millis((next_flip as u64).max(20)),
                );
                fw.needs_redraw = true;
            }
        }

        for id in finished {
            self.finish_collapse(id);
        }

        let dirty: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, w)| w.needs_redraw)
            .map(|(id, _)| *id)
            .collect();
        for id in dirty {
            self.redraw(id);
        }

        // ---- Adaptive low-CPU sleep scheduling ----
        let cursor_moved = (cx, cy) != self.last_poll_cursor;
        self.last_poll_cursor = (cx, cy);

        if animating {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(16),
            ));
        } else {
            let idle_ms = if any_open_panel || any_editing {
                33
            } else if cursor_moved {
                50
            } else {
                120
            };
            let target = earliest(
                next_deadline,
                Instant::now() + Duration::from_millis(idle_ms),
            )
            .unwrap();
            event_loop.set_control_flow(ControlFlow::WaitUntil(target));
        }
    }
}

enum RightClickAction {
    None,
    OpenSettings,
    ItemMenu(HWND, PathBuf, String),
    Collapse,
}

fn earliest(current: Option<Instant>, candidate: Instant) -> Option<Instant> {
    Some(match current {
        Some(c) if c <= candidate => c,
        _ => candidate,
    })
}

impl App {
    fn update_active_drags(&mut self, cx: i32, cy: i32) {
        let ids: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, w)| w.drag.is_some() || w.item_drag.is_some())
            .map(|(id, _)| *id)
            .collect();

        for id in ids {
            let mut redraw_needed = false;
            if let Some(fw) = self.windows.get_mut(&id) {
                if let Some(drag) = fw.drag.as_mut() {
                    let dx = cx - drag.cursor_origin.0;
                    let dy = cy - drag.cursor_origin.1;
                    if !drag.moved && (dx.abs() > DRAG_THRESHOLD || dy.abs() > DRAG_THRESHOLD) {
                        drag.moved = true;
                    }
                    if drag.moved {
                        // Completely free movement while dragging (even over other tiles or monitors).
                        let new_tx = drag.tile_origin.0 + dx;
                        let new_ty = drag.tile_origin.1 + dy;
                        let new_wx = new_tx - TILE_PAD;
                        let new_wy = new_ty - TILE_PAD;
                        if new_wx != fw.win_x || new_wy != fw.win_y {
                            fw.tile_pos = (new_tx, new_ty);
                            fw.win_x = new_wx;
                            fw.win_y = new_wy;
                            fw.window
                                .set_outer_position(PhysicalPosition::new(new_wx, new_wy));
                        }
                        let over = drag
                            .recycle_rect
                            .map(|r| desktop::rect_contains(r, cx, cy))
                            .unwrap_or(false);
                        if over != drag.over_trash {
                            drag.over_trash = over;
                            fw.needs_redraw = true;
                            redraw_needed = true;
                        }
                    }
                } else if let Some(mut idrag) = fw.item_drag.take() {
                    let dx = cx - idrag.cursor_origin.0;
                    let dy = cy - idrag.cursor_origin.1;
                    if !idrag.started && (dx.abs() > DRAG_THRESHOLD || dy.abs() > DRAG_THRESHOLD) {
                        idrag.started = true;
                        redraw_needed = true;
                    }
                    if idrag.started {
                        let lx = (cx - fw.win_x) as f32;
                        let ly = (cy - fw.win_y) as f32;
                        let margin = 6.0;
                        let outside = lx < margin
                            || ly < margin
                            || lx > theme::EXPANDED_W as f32 - margin
                            || ly > theme::EXPANDED_H as f32 - margin;
                        let over_trash = outside
                            && idrag
                                .recycle_rect
                                .map(|r| desktop::rect_contains(r, cx, cy))
                                .unwrap_or(false);
                        let target = if outside {
                            None
                        } else {
                            hit_test_panel(fw, lx, ly)
                        };
                        if outside != idrag.dragged_out
                            || over_trash != idrag.over_trash
                            || target != idrag.target_idx
                        {
                            idrag.dragged_out = outside;
                            idrag.over_trash = over_trash;
                            idrag.target_idx = target;
                            redraw_needed = true;
                        }
                    }
                    fw.item_drag = Some(idrag);
                    if redraw_needed {
                        fw.needs_redraw = true;
                    }
                }
            }
            if redraw_needed {
                self.redraw(id);
            }
        }
    }

    fn finish_active_drags(&mut self, filter_id: Option<WindowId>) {
        let (cx, cy) = cursor_pos();
        let ids: Vec<WindowId> = match filter_id {
            Some(id) => vec![id],
            None => self.windows.keys().copied().collect(),
        };

        for id in ids {
            let mut tile_drag_done: Option<TileDrag> = None;
            let mut item_drag_done: Option<ItemDrag> = None;
            if let Some(fw) = self.windows.get_mut(&id) {
                tile_drag_done = fw.drag.take();
                item_drag_done = fw.item_drag.take();
            }

            if let Some(drag) = tile_drag_done {
                if drag.moved {
                    let drop_trash = drag.over_trash
                        || drag
                            .recycle_rect
                            .map(|r| desktop::rect_contains(r, cx, cy))
                            .unwrap_or(false);
                    if drop_trash {
                        self.delete_folder(id, true);
                    } else {
                        self.snap_and_persist_tile(id);
                    }
                } else if self
                    .windows
                    .get(&id)
                    .map(|w| w.view == View::Collapsed)
                    .unwrap_or(false)
                {
                    self.expand(id, true);
                }
            }

            if let Some(idrag) = item_drag_done {
                self.finish_item_drag(id, idrag, cx, cy);
            }
        }
    }

    fn snap_and_persist_tile(&mut self, id: WindowId) {
        let Some((raw_x, raw_y, has_label)) = self
            .windows
            .get(&id)
            .map(|fw| (fw.tile_pos.0, fw.tile_pos.1, !fw.folder.display_name().is_empty()))
        else {
            return;
        };

        let box_x_off = (theme::COLLAPSED_W - theme::BOX_SIZE as i32) / 2;
        let box_y_off = theme::BOX_TOP as i32;
        let vis_w = theme::BOX_SIZE as i32;
        let vis_h = visual_tile_h(has_label);

        let raw_bx = raw_x + box_x_off;
        let raw_by = raw_y + box_y_off;
        let (wl, wt, wr, wb) = desktop::monitor_work_area_at(raw_bx + vis_w / 2, raw_by + vis_h / 2);

        let obstacles = self.collect_obstacles(Some(id), (wl, wt, wr, wb));
        let (bx, by) = nearest_free_rect(
            raw_bx,
            raw_by,
            vis_w,
            vis_h,
            &obstacles,
            wl + 4,
            wt + 4,
            wr - 4,
            wb - 4,
        );
        let tx = bx - box_x_off;
        let ty = by - box_y_off;

        if let Some(fw) = self.windows.get_mut(&id) {
            let nx = tx - TILE_PAD;
            let ny = ty - TILE_PAD;
            fw.tile_pos = (tx, ty);
            fw.win_x = nx;
            fw.win_y = ny;
            fw.bg = None;
            fw.window.set_outer_position(PhysicalPosition::new(nx, ny));
            fw.needs_redraw = true;
        }
        self.sync_desktop_z_order(true);
        self.persist_position(id, tx, ty);
        self.redraw(id);
    }

    fn finish_item_drag(&mut self, id: WindowId, idrag: ItemDrag, cx: i32, cy: i32) {
        let Some(fw) = self.windows.get(&id) else {
            return;
        };
        let Some(item) = fw.items.get(idrag.source_idx).cloned() else {
            return;
        };
        let folder_id = fw.folder.id.clone();
        let pin_mode = fw.pin_mode;

        if !idrag.started {
            // Plain click -> launch the item.
            launch::open(&item.path);
            if pin_mode == 0 {
                self.collapse(id);
            }
            return;
        }

        if idrag.dragged_out {
            let over_trash = idrag.over_trash
                || idrag
                    .recycle_rect
                    .map(|r| desktop::rect_contains(r, cx, cy))
                    .unwrap_or(false);
            let file_name = item
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();

            if over_trash {
                if desktop::send_to_recycle_bin(&item.path) {
                    self.remove_item_from_order(&folder_id, &file_name);
                    self.reload_folder(&folder_id);
                }
            } else if let Some(moved) = desktop::move_item_to_desktop(&item.path) {
                self.remove_item_from_order(&folder_id, &file_name);
                if let Some(moved_name) = moved.file_name() {
                    desktop::position_desktop_item_async(
                        moved_name.to_string_lossy().to_string(),
                        cx,
                        cy,
                    );
                }
                self.reload_folder(&folder_id);
            }
            if let Some(fw) = self.windows.get_mut(&id) {
                fw.needs_redraw = true;
            }
            self.redraw(id);
            return;
        }

        // Reorder inside the folder.
        if let Some(dst) = idrag.target_idx {
            if dst != idrag.source_idx {
                if let Some(fw) = self.windows.get_mut(&id) {
                    if idrag.source_idx < fw.items.len() && dst < fw.items.len() {
                        let moved = fw.items.remove(idrag.source_idx);
                        fw.items.insert(dst, moved);
                        fw.tile_icons = fw
                            .items
                            .iter()
                            .take(TILE_ICON_COUNT)
                            .filter_map(|i| i.icon.clone())
                            .collect();
                        let new_order: Vec<String> = fw
                            .items
                            .iter()
                            .filter_map(|i| {
                                i.path.file_name().map(|n| n.to_string_lossy().to_string())
                            })
                            .collect();
                        fw.folder.item_order = new_order.clone();
                        for f in self.state.folders.iter_mut() {
                            if f.id == folder_id {
                                f.item_order = new_order.clone();
                            }
                        }
                        state::save(&self.state);
                        fw.needs_redraw = true;
                    }
                }
                self.redraw(id);
                return;
            }
        }

        if let Some(fw) = self.windows.get_mut(&id) {
            fw.needs_redraw = true;
        }
        self.redraw(id);
    }

    fn remove_item_from_order(&mut self, folder_id: &str, file_name: &str) {
        for f in self.state.folders.iter_mut() {
            if f.id == folder_id {
                f.item_order.retain(|n| n != file_name);
            }
        }
        for fw in self.windows.values_mut() {
            if fw.folder.id == folder_id {
                fw.folder.item_order.retain(|n| n != file_name);
            }
        }
        state::save(&self.state);
    }

    fn handle_drawer_hit(&mut self, id: WindowId, hit: DrawerHit) {
        match hit {
            DrawerHit::Grid2 | DrawerHit::Grid3 => {
                let grid = if hit == DrawerHit::Grid3 { 3 } else { 2 };
                if let Some(fw) = self.windows.get_mut(&id) {
                    fw.folder.preview_grid = grid;
                    let fid = fw.folder.id.clone();
                    for f in self.state.folders.iter_mut() {
                        if f.id == fid {
                            f.preview_grid = grid;
                        }
                    }
                    fw.needs_redraw = true;
                }
                state::save(&self.state);
                self.redraw(id);
            }
            DrawerHit::OpenExplorer => {
                if let Some(fw) = self.windows.get(&id) {
                    let dir = fw.folder.storage_dir();
                    let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                }
            }
            DrawerHit::Delete => {
                self.delete_folder(id, false);
            }
        }
    }

    fn start_editing(&mut self, id: WindowId, clear_buffer: bool) {
        self.promote_to_pinned(id, true);
        if let Some(fw) = self.windows.get_mut(&id) {
            fw.editing = true;
            if clear_buffer {
                fw.edit_buffer.clear();
                fw.edit_caret = 0;
                fw.edit_select_all = false;
            } else {
                fw.edit_buffer = fw.folder.display_name().to_string();
                fw.edit_caret = fw.edit_buffer.chars().count();
                fw.edit_select_all = !fw.edit_buffer.is_empty();
            }
            fw.caret_blink_start = Instant::now();
            fw.ignore_deactivate_until = Some(Instant::now() + Duration::from_millis(500));
            fw.needs_redraw = true;
            let h = fw.hwnd;
            unsafe {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                if (ex & WS_EX_NOACTIVATE.0 as isize) != 0 {
                    SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
                    let _ = SetWindowPos(
                        h,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE
                            | SWP_FRAMECHANGED,
                    );
                }
                force_foreground(h);
                let _ = SetFocus(Some(h));
            }
        }
        self.pending_focus = Some((id, Instant::now() + Duration::from_millis(60)));
        self.redraw(id);
    }

    fn finish_editing(&mut self, id: WindowId, commit: bool) {
        let mut renamed = false;
        if let Some(fw) = self.windows.get_mut(&id) {
            if !fw.editing {
                return;
            }
            if commit {
                let name = fw.edit_buffer.trim().to_string();
                let old_dir = fw.folder.storage_dir();
                let mut new_dir_name = fw.folder.storage_dir_name.clone();

                // Keep the vault directory name synchronized with the folder title so
                // Explorer's "Cam Klasörler" sidebar always shows the real name.
                if fw.folder.storage_path.trim().is_empty() {
                    let base = sanitize_dir_name(if name.is_empty() {
                        crate::i18n::unnamed()
                    } else {
                        &name
                    });
                    if !base.eq_ignore_ascii_case(&fw.folder.storage_dir_name) {
                        let candidate = unique_vault_dir_name(&base, &fw.folder.id, &self.state.folders);
                        let new_dir = crate::paths::vault_root().join(&candidate);
                        if old_dir.exists() && std::fs::rename(&old_dir, &new_dir).is_ok() {
                            new_dir_name = candidate;
                            renamed = true;
                        } else if !old_dir.exists() {
                            let _ = std::fs::create_dir_all(&new_dir);
                            new_dir_name = candidate;
                            renamed = true;
                        }
                    }
                }

                fw.folder.name = name.clone();
                fw.folder.storage_dir_name = new_dir_name.clone();
                let fid = fw.folder.id.clone();
                for f in self.state.folders.iter_mut() {
                    if f.id == fid {
                        f.name = name.clone();
                        f.storage_dir_name = new_dir_name.clone();
                    }
                }
                state::save(&self.state);
            }
            fw.editing = false;
            fw.edit_select_all = false;
            fw.needs_redraw = true;
        }
        if renamed {
            self.watchers.clear();
            self.start_watchers();
        }
        self.redraw(id);
    }

    /// Promotes an expanded hover-preview (pin_mode 0) to interactive pinned mode (pin_mode 1)
    /// and gives it keyboard focus.
    fn promote_to_pinned(&mut self, id: WindowId, focus: bool) {
        if let Some(fw) = self.windows.get_mut(&id) {
            if fw.view != View::Expanded {
                return;
            }
            if fw.pin_mode == 0 {
                fw.pin_mode = 1;
            }
            fw.collapse_at = None;
            fw.ignore_deactivate_until = Some(Instant::now() + Duration::from_millis(450));
            dropfiles::set_mode(
                fw.hwnd,
                HookMode {
                    desktop_pinned: fw.pin_mode == 2,
                    locked_panel: fw.pin_mode == 2,
                    no_activate: false,
                },
            );
            set_no_activate(fw.hwnd, false);
            if focus {
                force_foreground(fw.hwnd);
                unsafe {
                    let _ = SetFocus(Some(fw.hwnd));
                }
            }
            fw.needs_redraw = true;
        }
        self.redraw(id);
    }

    /// Removes a cam folder.
    /// - `send_to_recycle_bin = true`: dragged to Recycle Bin -> sends its directory to Recycle Bin.
    /// - `send_to_recycle_bin = false`: deleted from Settings -> if stored in `vault`, restores items
    ///   to Desktop first; if already pointing at a Desktop folder, keeps files safe on Desktop.
    fn delete_folder(&mut self, id: WindowId, send_to_recycle_bin: bool) {
        let Some(fw) = self.windows.remove(&id) else {
            return;
        };
        self.hwnd_to_id.remove(&(fw.hwnd.0 as isize));
        dropfiles::disable(fw.hwnd);

        let dir = fw.folder.storage_dir();
        let fid = fw.folder.id.clone();
        let in_vault = fw.folder.storage_path.trim().is_empty();

        if send_to_recycle_bin {
            if dir.exists() {
                desktop::send_to_recycle_bin(&dir);
            }
        } else if in_vault && dir.exists() {
            let folder_label = if !fw.folder.display_name().is_empty() {
                fw.folder.display_name().to_string()
            } else if !fw.folder.storage_dir_name.is_empty() {
                fw.folder.storage_dir_name.clone()
            } else {
                crate::i18n::unnamed().to_string()
            };
            let has_items = std::fs::read_dir(&dir)
                .ok()
                .and_then(|mut rd| rd.next())
                .is_some();
            if has_items {
                if let Ok(desktop_root) = std::env::var("USERPROFILE") {
                    let target = PathBuf::from(desktop_root)
                        .join("Desktop")
                        .join(&folder_label);
                    let _ = std::fs::create_dir_all(&target);
                    if let Ok(entries) = std::fs::read_dir(&dir) {
                        for e in entries.flatten() {
                            let src = e.path();
                            let dst = target.join(e.file_name());
                            let _ = std::fs::rename(&src, &dst);
                        }
                    }
                }
            }
            let _ = std::fs::remove_dir(&dir);
        }

        self.state.folders.retain(|f| f.id != fid);
        state::save(&self.state);
        drop(fw);
    }

    fn create_folder(&mut self, event_loop: &ActiveEventLoop, at: Option<(i32, i32)>) {
        let mut n = 1;
        let prefix = crate::i18n::default_folder_prefix();
        let storage_name = loop {
            let candidate = if n == 1 {
                prefix.to_string()
            } else {
                format!("{prefix} ({n})")
            };
            let exists_state = self
                .state
                .folders
                .iter()
                .any(|f| f.storage_dir_name == candidate);
            let exists_disk = crate::paths::vault_root().join(&candidate).exists();
            if !exists_state && !exists_disk {
                break candidate;
            }
            n += 1;
        };

        let dir = crate::paths::vault_root().join(&storage_name);
        let _ = std::fs::create_dir_all(&dir);

        let (raw_cx, raw_cy) = at.unwrap_or_else(cursor_pos);
        let (wl, wt, wr, wb) = desktop::monitor_work_area_at(raw_cx, raw_cy);
        let box_x_off = (theme::COLLAPSED_W - theme::BOX_SIZE as i32) / 2;
        let box_y_off = theme::BOX_TOP as i32;
        let vis_w = theme::BOX_SIZE as i32;
        let vis_h = visual_tile_h(false);
        let desired_bx = raw_cx - vis_w / 2;
        let desired_by = raw_cy - vis_h / 2;
        let obstacles = self.collect_obstacles(None, (wl, wt, wr, wb));
        let (bx, by) = nearest_free_rect(
            desired_bx,
            desired_by,
            vis_w,
            vis_h,
            &obstacles,
            wl + 4,
            wt + 4,
            wr - 4,
            wb - 4,
        );
        let x = bx - box_x_off;
        let y = by - box_y_off;

        let id = format!(
            "{:012x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        );

        let folder = FolderData {
            id,
            name: String::new(),
            storage_path: String::new(),
            storage_dir_name: storage_name,
            custom_icon_file: None,
            x,
            y,
            accent_color: "#a9f1fe".to_string(),
            preview_grid: 2,
            item_order: Vec::new(),
        };

        self.state.folders.push(folder.clone());
        state::save(&self.state);

        if let Some(fw) = self.create_window(event_loop, folder) {
            let wid = fw.window.id();
            self.hwnd_to_id.insert(fw.hwnd.0 as isize, wid);
            self.windows.insert(wid, fw);
            self.redraw(wid);
            // Open immediately with an empty, focused name input (set editing before
            // expand so the opening morph already renders the focused title box).
            if let Some(fw) = self.windows.get_mut(&wid) {
                fw.editing = true;
                fw.edit_buffer.clear();
                fw.edit_caret = 0;
                fw.edit_select_all = false;
                fw.caret_blink_start = Instant::now();
            }
            self.expand(wid, true);
            self.start_editing(wid, true);
        }
    }

    fn collect_obstacles(
        &self,
        exclude: Option<WindowId>,
        work_area: (i32, i32, i32, i32),
    ) -> Vec<(i32, i32, i32, i32)> {
        let box_x_off = (theme::COLLAPSED_W - theme::BOX_SIZE as i32) / 2;
        let box_y_off = theme::BOX_TOP as i32;
        let vis_w = theme::BOX_SIZE as i32;
        let mut obs: Vec<(i32, i32, i32, i32)> = Vec::new();
        for (oid, ow) in self.windows.iter() {
            if Some(*oid) == exclude {
                continue;
            }
            let has_label = !ow.folder.display_name().is_empty();
            obs.push((
                ow.tile_pos.0 + box_x_off,
                ow.tile_pos.1 + box_y_off,
                vis_w,
                visual_tile_h(has_label),
            ));
        }

        // Also avoid overlapping visible native Windows desktop icons on the same monitor.
        let (wl, wt, wr, wb) = work_area;
        for (_name, ix, iy) in desktop::get_desktop_icons() {
            if ix >= wl - 64 && ix <= wr + 64 && iy >= wt - 64 && iy <= wb + 64 {
                obs.push((ix, iy, 74, 84));
            }
        }
        obs
    }

    /// Enforces the strict desktop z-order hierarchy and overlap click-through:
    /// `[pin_mode 0/1 topmost panels] > [Normal Apps] > [pin_mode == 2 locked panels] > [collapsed tiles] > [Desktop/Progman]`.
    fn sync_desktop_z_order(&self, force: bool) {
        let expanded_rects: Vec<(i32, i32, i32, i32)> = self
            .windows
            .values()
            .filter(|w| w.view == View::Expanded)
            .map(|w| (w.win_x, w.win_y, w.win_x + theme::EXPANDED_W, w.win_y + theme::EXPANDED_H))
            .collect();

        let locked_hwnds: Vec<HWND> = self
            .windows
            .values()
            .filter(|w| w.view == View::Expanded && w.pin_mode == 2)
            .map(|w| w.hwnd)
            .collect();

        // 0. Strip any stray WS_EX_TOPMOST from collapsed tiles and locked panels FIRST —
        //    Windows ignores SetWindowPos behind a non-topmost anchor while WS_EX_TOPMOST is set!
        for fw in self.windows.values() {
            let should_be_non_topmost = fw.view == View::Collapsed
                || (fw.view == View::Expanded && fw.pin_mode == 2);
            if should_be_non_topmost {
                unsafe {
                    let ex = GetWindowLongPtrW(fw.hwnd, GWL_EXSTYLE) as u32;
                    if (ex & WS_EX_TOPMOST.0) != 0 {
                        let _ = SetWindowPos(
                            fw.hwnd,
                            Some(HWND_NOTOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
        }

        // 1. Place locked panels (pin_mode == 2) directly below normal apps, above desktop.
        for &lh in &locked_hwnds {
            desktop::ensure_above_desktop(lh, self.own_pid, force);
        }

        // 2. Chain every collapsed tile strictly BEHIND the locked panel(s) (if any),
        //    and toggle WS_EX_TRANSPARENT on collapsed tiles overlapped by any expanded panel.
        let mut prev_anchor = locked_hwnds.last().copied();
        for fw in self.windows.values() {
            if fw.view != View::Collapsed {
                continue;
            }
            let (tx, ty) = fw.tile_pos;
            let th = tile_h(fw);
            let overlapped = expanded_rects.iter().any(|&(l, t, r, b)| {
                tx < r && tx + theme::COLLAPSED_W > l && ty < b && ty + th > t
            });
            set_click_through(fw.hwnd, overlapped);

            if let Some(anchor) = prev_anchor {
                unsafe {
                    let _ = SetWindowPos(
                        fw.hwnd,
                        Some(anchor),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                prev_anchor = Some(fw.hwnd);
            } else {
                desktop::ensure_above_desktop(fw.hwnd, self.own_pid, force);
            }
        }

        // 3. Re-assert active topmost panels (pin_mode 0/1, not currently closing).
        for fw in self.windows.values() {
            let closing = fw.morph.as_ref().map(|m| !m.expanding).unwrap_or(false);
            if fw.view == View::Expanded && fw.pin_mode != 2 && !closing {
                set_topmost(fw.hwnd, true);
            }
        }
    }

    fn create_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        folder: FolderData,
    ) -> Option<FolderWindow> {
        let th = if folder.display_name().is_empty() {
            theme::COLLAPSED_H_NO_LABEL
        } else {
            theme::COLLAPSED_H
        };
        let win_w = theme::COLLAPSED_W + TILE_PAD * 2;
        let win_h = th + TILE_PAD * 2;
        let win_x = folder.x - TILE_PAD;
        let win_y = folder.y - TILE_PAD;

        let attrs = Window::default_attributes()
            .with_title("TransparentFolder")
            .with_decorations(false)
            .with_resizable(true)
            .with_active(false)
            .with_skip_taskbar(true)
            .with_visible(false)
            .with_window_level(WindowLevel::Normal)
            .with_inner_size(PhysicalSize::new(win_w as u32, win_h as u32))
            .with_position(PhysicalPosition::new(win_x, win_y));

        let window = event_loop.create_window(attrs).ok()?;
        let hwnd = hwnd_of(&window)?;

        window.set_visible(true);

        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{
                GWL_STYLE, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
            };
            let st = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let clean_st = st
                & !(WS_THICKFRAME.0 as isize
                    | WS_CAPTION.0 as isize
                    | WS_MINIMIZEBOX.0 as isize
                    | WS_MAXIMIZEBOX.0 as isize);
            SetWindowLongPtrW(hwnd, GWL_STYLE, clean_st);

            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex | WS_EX_LAYERED.0 as isize
                    | WS_EX_TOOLWINDOW.0 as isize
                    | WS_EX_NOACTIVATE.0 as isize,
            );
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        let surface = LayeredSurface::new(hwnd, win_w, win_h)?;
        let canvas = Pixmap::new(win_w as u32, win_h as u32)?;
        let custom_icon = load_custom_icon(&folder);
        let tile_pos = (folder.x, folder.y);

        {
            let proxy = self.proxy.clone();
            dropfiles::enable(hwnd, move |raw_hwnd, paths| {
                let _ = proxy.send_event(AppEvent::FilesDropped(raw_hwnd, paths));
            });
        }

        Some(FolderWindow {
            window,
            hwnd,
            surface,
            canvas,
            folder,
            view: View::Collapsed,
            pin_mode: 0,
            hover: 0.0,
            hover_target: 0.0,
            hover_from: 0.0,
            hover_start: Instant::now(),
            hover_open_at: None,
            collapse_at: None,
            morph: None,
            items: Vec::new(),
            tile_icons: Vec::new(),
            custom_icon,
            hover_index: None,
            scroll: 0.0,
            needs_redraw: true,
            drag: None,
            item_drag: None,
            ignore_deactivate_until: None,
            settings_open: false,
            editing: false,
            edit_buffer: String::new(),
            edit_caret: 0,
            edit_select_all: false,
            caret_blink_start: Instant::now(),
            tile_pos,
            win_x,
            win_y,
            bg: None,
            bg_key: (0, 0, 0, 0),
            last_cursor: None,
        })
    }

    fn expand(&mut self, id: WindowId, pinned: bool) {
        let Some(mut fw) = self.windows.remove(&id) else {
            return;
        };
        if fw.view == View::Expanded {
            if pinned && fw.pin_mode == 0 {
                self.windows.insert(id, fw);
                self.promote_to_pinned(id, true);
            } else {
                self.windows.insert(id, fw);
            }
            return;
        }

        // Only one non-desktop-locked folder open at a time.
        let others: Vec<WindowId> = self
            .windows
            .iter()
            .filter(|(_, w)| w.view == View::Expanded && w.pin_mode != 2)
            .map(|(oid, _)| *oid)
            .collect();
        for oid in others {
            if self.windows.get(&oid).map(|w| w.editing).unwrap_or(false) {
                self.finish_editing(oid, true);
            }
            self.collapse(oid);
        }

        let (tx, ty) = fw.tile_pos;
        let th = tile_h(&fw);
        let (px, py) = panel_origin(tx, ty);

        fw.view = View::Expanded;
        fw.pin_mode = if pinned { 1 } else { 0 };
        fw.hover_index = None;
        fw.collapse_at = None;
        fw.hover_open_at = None;
        fw.scroll = 0.0;
        fw.win_x = px;
        fw.win_y = py;
        fw.bg = None;
        fw.ignore_deactivate_until = if pinned {
            Some(Instant::now() + Duration::from_millis(450))
        } else {
            None
        };

        // Resize layered surface & reusable canvas to exact panel dimensions, and
        // immediately present a fully transparent frame BEFORE moving/resizing the HWND
        // so Windows never flashes the old collapsed tile at the top-left of the new rect.
        fw.surface.resize(theme::EXPANDED_W, theme::EXPANDED_H);
        if fw.canvas.width() as i32 != theme::EXPANDED_W
            || fw.canvas.height() as i32 != theme::EXPANDED_H
        {
            fw.canvas = Pixmap::new(theme::EXPANDED_W as u32, theme::EXPANDED_H as u32)
                .expect("panel canvas");
        }
        fw.canvas.fill(tiny_skia::Color::TRANSPARENT);

        // Morph grows out of the collapsed tile's centre relative to the panel.
        let origin_x = ((tx + theme::COLLAPSED_W / 2) - px)
            .clamp(24, theme::EXPANDED_W - 24) as f32;
        let origin_y = ((ty + th / 2) - py)
            .clamp(24, theme::EXPANDED_H - 24) as f32;

        let base = self.render_expanded(&mut fw);
        let anim_ms = self.state.animation_duration_ms.clamp(240, 650) as u64;
        fw.morph = Some(Morph {
            start: Instant::now(),
            duration: Duration::from_millis(anim_ms),
            origin: (origin_x, origin_y),
            expanding: true,
            base,
        });
        fw.needs_redraw = true;

        dropfiles::set_mode(
            fw.hwnd,
            HookMode {
                desktop_pinned: false,
                locked_panel: false,
                no_activate: !pinned,
            },
        );
        set_click_through(fw.hwnd, false);
        set_no_activate(fw.hwnd, !pinned);
        // Clear old pixels first, then resize+position atomically with zero jump.
        fw.surface.present_at(&fw.canvas, Some((px, py)));
        unsafe {
            let _ = SetWindowPos(
                fw.hwnd,
                Some(HWND_TOPMOST),
                px,
                py,
                theme::EXPANDED_W,
                theme::EXPANDED_H,
                SWP_NOACTIVATE,
            );
        }
        if pinned {
            force_foreground(fw.hwnd);
        }

        self.windows.insert(id, fw);
        self.sync_desktop_z_order(true);
        self.redraw(id);
    }

    fn collapse(&mut self, id: WindowId) {
        let Some(mut fw) = self.windows.remove(&id) else {
            return;
        };
        if fw.view == View::Collapsed || fw.pin_mode == 2 {
            self.windows.insert(id, fw);
            return;
        }
        if fw.morph.as_ref().map(|m| !m.expanding).unwrap_or(false) {
            self.windows.insert(id, fw);
            return;
        }

        let (tx, ty) = fw.tile_pos;
        let th = tile_h(&fw);
        let origin_x = ((tx + theme::COLLAPSED_W / 2) - fw.win_x)
            .clamp(24, theme::EXPANDED_W - 24) as f32;
        let origin_y = ((ty + th / 2) - fw.win_y)
            .clamp(24, theme::EXPANDED_H - 24) as f32;

        let base = self.render_expanded(&mut fw);
        let anim_ms = (self.state.animation_duration_ms.clamp(240, 650) as f32 * 0.78) as u64;
        fw.morph = Some(Morph {
            start: Instant::now(),
            duration: Duration::from_millis(anim_ms.max(100)),
            origin: (origin_x, origin_y),
            expanding: false,
            base,
        });
        fw.pin_mode = 0;
        fw.collapse_at = None;
        fw.hover_index = None;
        fw.settings_open = false;
        fw.editing = false;
        fw.item_drag = None;
        fw.needs_redraw = true;

        // Drop topmost immediately when collapsing so a closing panel can never linger
        // on top of a newly opened or locked panel.
        set_no_activate(fw.hwnd, true);
        set_topmost(fw.hwnd, false);

        self.windows.insert(id, fw);
        self.redraw(id);
    }

    fn finish_collapse(&mut self, id: WindowId) {
        let Some(mut fw) = self.windows.remove(&id) else {
            return;
        };
        fw.morph = None;
        fw.view = View::Collapsed;
        fw.hover = 0.0;
        fw.hover_target = 0.0;
        fw.bg = None;

        // Shrink back to compact tile window (~70 KB DIB instead of 720 KB).
        let th = tile_h(&fw);
        let win_w = theme::COLLAPSED_W + TILE_PAD * 2;
        let win_h = th + TILE_PAD * 2;
        let win_x = fw.tile_pos.0 - TILE_PAD;
        let win_y = fw.tile_pos.1 - TILE_PAD;
        fw.win_x = win_x;
        fw.win_y = win_y;
        fw.surface.resize(win_w, win_h);
        if fw.canvas.width() as i32 != win_w || fw.canvas.height() as i32 != win_h {
            fw.canvas = Pixmap::new(win_w as u32, win_h as u32).expect("tile canvas");
        }
        fw.needs_redraw = true;

        // Drop topmost band BEFORE enabling desktop_pinned so WM_WINDOWPOSCHANGING
        // never interferes with Windows clearing WS_EX_TOPMOST.
        dropfiles::set_mode(
            fw.hwnd,
            HookMode {
                desktop_pinned: false,
                locked_panel: false,
                no_activate: true,
            },
        );
        set_no_activate(fw.hwnd, true);
        // Clear surface before shrinking HWND so no stale panel corner flashes.
        fw.canvas.fill(tiny_skia::Color::TRANSPARENT);
        fw.surface.present_at(&fw.canvas, Some((win_x, win_y)));
        unsafe {
            let _ = SetWindowPos(
                fw.hwnd,
                Some(HWND_NOTOPMOST),
                win_x,
                win_y,
                win_w,
                win_h,
                SWP_NOACTIVATE,
            );
        }
        dropfiles::set_mode(
            fw.hwnd,
            HookMode {
                desktop_pinned: true,
                locked_panel: false,
                no_activate: true,
            },
        );

        self.windows.insert(id, fw);
        self.sync_desktop_z_order(true);
        self.redraw(id);

        // If another panel is currently open, re-assert it on top so no collapsing tile
        // can ever sit above the newly opened panel.
        for other in self.windows.values() {
            if other.view == View::Expanded && other.pin_mode != 2 {
                set_topmost(other.hwnd, true);
            }
        }
    }

    fn cycle_pin_mode(&mut self, id: WindowId) {
        let mut need_desktop_sync = false;
        if let Some(fw) = self.windows.get_mut(&id) {
            fw.pin_mode = match fw.pin_mode {
                0 => 1,
                1 => 2,
                _ => 0,
            };
            fw.collapse_at = None;
            match fw.pin_mode {
                0 => {
                    dropfiles::set_mode(
                        fw.hwnd,
                        HookMode {
                            desktop_pinned: false,
                            locked_panel: false,
                            no_activate: true,
                        },
                    );
                    set_no_activate(fw.hwnd, true);
                    set_topmost(fw.hwnd, true);
                }
                1 => {
                    fw.ignore_deactivate_until =
                        Some(Instant::now() + Duration::from_millis(450));
                    dropfiles::set_mode(
                        fw.hwnd,
                        HookMode {
                            desktop_pinned: false,
                            locked_panel: false,
                            no_activate: false,
                        },
                    );
                    set_no_activate(fw.hwnd, false);
                    set_topmost(fw.hwnd, true);
                    force_foreground(fw.hwnd);
                }
                _ => {
                    // Mode 2: locked to desktop (behind normal apps, strictly above collapsed tiles).
                    dropfiles::set_mode(
                        fw.hwnd,
                        HookMode {
                            desktop_pinned: false,
                            locked_panel: false,
                            no_activate: false,
                        },
                    );
                    set_no_activate(fw.hwnd, false);
                    set_topmost(fw.hwnd, false);
                    dropfiles::set_mode(
                        fw.hwnd,
                        HookMode {
                            desktop_pinned: true,
                            locked_panel: true,
                            no_activate: false,
                        },
                    );
                    need_desktop_sync = true;
                }
            }
            fw.needs_redraw = true;
        }
        if need_desktop_sync {
            self.sync_desktop_z_order(true);
        }
        self.redraw(id);
    }

    fn persist_position(&mut self, id: WindowId, tx: i32, ty: i32) {
        if let Some(fw) = self.windows.get_mut(&id) {
            fw.folder.x = tx;
            fw.folder.y = ty;
            fw.tile_pos = (tx, ty);
            let folder_id = fw.folder.id.clone();
            for f in self.state.folders.iter_mut() {
                if f.id == folder_id {
                    f.x = tx;
                    f.y = ty;
                }
            }
        }
        state::save(&self.state);
    }

    fn render_collapsed(&self, fw: &mut FolderWindow) {
        let th = tile_h(fw);
        let win_w = theme::COLLAPSED_W + TILE_PAD * 2;
        let win_h = th + TILE_PAD * 2;
        if fw.surface.size() != (win_w, win_h) {
            fw.surface.resize(win_w, win_h);
            unsafe {
                let _ = SetWindowPos(
                    fw.hwnd,
                    None,
                    fw.win_x,
                    fw.win_y,
                    win_w,
                    win_h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        if fw.canvas.width() as i32 != win_w || fw.canvas.height() as i32 != win_h {
            fw.canvas = Pixmap::new(win_w as u32, win_h as u32).expect("tile canvas");
        }
        fw.canvas.fill(tiny_skia::Color::TRANSPARENT);

        ensure_bg(fw);
        let over_trash = fw.drag.as_ref().map(|d| d.over_trash).unwrap_or(false);
        let model = TileModel {
            label: fw.folder.display_name(),
            accent: fw.folder.accent_rgb(),
            icons: &fw.tile_icons,
            grid: fw.folder.preview_grid,
            hover: fw.hover,
            custom_icon: fw.custom_icon.as_ref(),
            over_trash,
        };
        let tile_pm = tile::render(&self.text, &model, fw.bg.as_deref());
        let paint = PixmapPaint {
            opacity: 1.0,
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Nearest,
        };
        fw.canvas.draw_pixmap(
            TILE_PAD,
            TILE_PAD,
            tile_pm.as_ref(),
            &paint,
            Transform::identity(),
            None,
        );
    }

    fn render_expanded(&self, fw: &mut FolderWindow) -> Pixmap {
        ensure_bg(fw);
        let caret_visible = if fw.editing {
            (fw.caret_blink_start.elapsed().as_millis() % 1060) < 530
        } else {
            false
        };
        let (drag_source, drag_target, drag_out_badge) = match &fw.item_drag {
            Some(d) if d.started => {
                let badge = if d.dragged_out {
                    if d.over_trash {
                        Some((crate::i18n::drag_to_trash(), true))
                    } else {
                        Some((crate::i18n::drag_to_desktop(), false))
                    }
                } else {
                    None
                };
                (Some(d.source_idx), d.target_idx, badge)
            }
            _ => (None, None, None),
        };

        let model = PanelModel {
            title: fw.folder.display_name(),
            accent: fw.folder.accent_rgb(),
            items: &fw.items,
            hover_index: fw.hover_index,
            scroll: fw.scroll,
            pin_mode: fw.pin_mode,
            settings_open: fw.settings_open,
            grid: fw.folder.preview_grid,
            editing: fw.editing,
            edit_buffer: &fw.edit_buffer,
            edit_caret: fw.edit_caret,
            edit_select_all: fw.edit_select_all,
            caret_visible,
            drag_source,
            drag_target,
            drag_out_badge,
        };
        panel::render(&self.text, &model, fw.bg.as_deref())
    }

    fn redraw(&mut self, id: WindowId) {
        let Some(mut fw) = self.windows.remove(&id) else {
            return;
        };
        fw.needs_redraw = false;

        let pos = Some((fw.win_x, fw.win_y));

        if let Some(m) = &fw.morph {
            let elapsed = m.start.elapsed().as_secs_f32();
            let dur = m.duration.as_secs_f32().max(0.05);
            let t = (elapsed / dur).clamp(0.0, 1.0);
            let (scale, alpha) = if m.expanding {
                let e = theme::ease_open(t);
                let ot = (elapsed / (dur * 0.72)).clamp(0.0, 1.0);
                (
                    theme::lerp(theme::MORPH_SCALE_FROM, 1.0, e),
                    theme::ease_standard(ot),
                )
            } else {
                let e = theme::ease_close(t);
                let ot = (elapsed / (dur * 0.68)).clamp(0.0, 1.0);
                (
                    theme::lerp(1.0, theme::MORPH_SCALE_FROM, e),
                    1.0 - theme::ease_standard(ot),
                )
            };

            fw.canvas.fill(tiny_skia::Color::TRANSPARENT);
            let paint = PixmapPaint {
                opacity: alpha,
                blend_mode: BlendMode::SourceOver,
                quality: FilterQuality::Bilinear,
            };
            let ts = Transform::from_translate(m.origin.0, m.origin.1)
                .pre_scale(scale, scale)
                .pre_translate(-m.origin.0, -m.origin.1);
            fw.canvas
                .draw_pixmap(0, 0, m.base.as_ref(), &paint, ts, None);
            fw.surface.present_at(&fw.canvas, pos);
        } else {
            match fw.view {
                View::Collapsed => {
                    self.render_collapsed(&mut fw);
                    fw.surface.present_at(&fw.canvas, pos);
                }
                View::Expanded => {
                    let pm = self.render_expanded(&mut fw);
                    fw.surface.present_at(&pm, pos);
                }
            }
        }

        self.windows.insert(id, fw);
    }

    fn drain_icons(&mut self) {
        let mut dirty_ids: Vec<WindowId> = Vec::new();
        while let Ok((folder_id, loaded)) = self.rx.try_recv() {
            for (wid, fw) in self.windows.iter_mut() {
                if fw.folder.id != folder_id {
                    continue;
                }
                fw.items = loaded
                    .iter()
                    .map(|i| PanelItem {
                        name: i.name.clone(),
                        path: i.path.clone(),
                        icon: i.icon.as_ref().map(|p| Rc::new(p.clone())),
                    })
                    .collect();
                fw.tile_icons = fw
                    .items
                    .iter()
                    .take(TILE_ICON_COUNT)
                    .filter_map(|i| i.icon.clone())
                    .collect();
                fw.needs_redraw = true;
                dirty_ids.push(*wid);
            }
        }
        if !dirty_ids.is_empty() {
            crate::trace(&self.started, "icons-loaded");
            for id in dirty_ids {
                self.redraw(id);
            }
        }
    }

    fn spawn_icon_loader(&self) {
        let folders = self.state.folders.clone();
        let tx = self.tx.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                );
            }
            let mut icons = IconCache::new();
            for folder in folders {
                let items = load_items(&folder, &mut icons);
                if tx.send((folder.id.clone(), items)).is_err() {
                    break;
                }
                let _ = proxy.send_event(AppEvent::IconsReady);
            }
        });
    }

    fn start_watchers(&mut self) {
        for folder in self.state.folders.clone() {
            let dir = folder.storage_dir();
            if !dir.exists() {
                continue;
            }
            let proxy = self.proxy.clone();
            let folder_id = folder.id.clone();
            let mut watcher = match notify::recommended_watcher(
                move |res: Result<notify::Event, notify::Error>| {
                    if res.is_ok() {
                        let _ = proxy.send_event(AppEvent::FsChanged(folder_id.clone()));
                    }
                },
            ) {
                Ok(w) => w,
                Err(_) => continue,
            };
            if notify::Watcher::watch(&mut watcher, &dir, notify::RecursiveMode::NonRecursive)
                .is_ok()
            {
                self.watchers.push(watcher);
            }
        }
    }

    fn reload_folder(&mut self, folder_id: &str) {
        let folder = match self.state.folders.iter().find(|f| f.id == folder_id) {
            Some(f) => f.clone(),
            None => return,
        };
        let tx = self.tx.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                );
            }
            let mut icons = IconCache::new();
            let items = load_items(&folder, &mut icons);
            if tx.send((folder.id.clone(), items)).is_ok() {
                let _ = proxy.send_event(AppEvent::IconsReady);
            }
        });
    }

    fn move_into_folder(&mut self, folder_id: &str, paths: Vec<PathBuf>) {
        let folder = match self.state.folders.iter().find(|f| f.id == folder_id) {
            Some(f) => f.clone(),
            None => return,
        };
        let dest_dir = folder.storage_dir();
        let _ = std::fs::create_dir_all(&dest_dir);

        for src in paths {
            let Some(name) = src.file_name().map(|n| n.to_os_string()) else {
                continue;
            };
            let mut target = dest_dir.join(&name);
            if target == src {
                continue;
            }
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
                    let p = dest_dir.join(candidate);
                    if !p.exists() {
                        target = p;
                        break;
                    }
                }
            }
            let moved = if std::fs::rename(&src, &target).is_ok() {
                true
            } else if src.is_file() && std::fs::copy(&src, &target).is_ok() {
                let _ = std::fs::remove_file(&src);
                true
            } else {
                false
            };
            if moved {
                use windows::core::HSTRING;
                use windows::Win32::UI::Shell::{
                    SHChangeNotify, SHCNE_DELETE, SHCNE_UPDATEDIR, SHCNF_FLUSHNOWAIT, SHCNF_PATHW,
                };
                let h_src = HSTRING::from(src.as_os_str());
                unsafe {
                    SHChangeNotify(
                        SHCNE_DELETE,
                        SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                        Some(h_src.as_ptr() as *const std::ffi::c_void),
                        None,
                    );
                    if let Some(parent) = src.parent() {
                        let h_par = HSTRING::from(parent.as_os_str());
                        SHChangeNotify(
                            SHCNE_UPDATEDIR,
                            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                            Some(h_par.as_ptr() as *const std::ffi::c_void),
                            None,
                        );
                    }
                }
            }
        }
        self.reload_folder(folder_id);
    }
}

fn ensure_bg(fw: &mut FolderWindow) {
    let key = match fw.view {
        View::Collapsed => (
            fw.tile_pos.0 + ((theme::COLLAPSED_W as f32 - theme::BOX_SIZE) / 2.0) as i32,
            fw.tile_pos.1 + theme::BOX_TOP as i32,
            theme::BOX_SIZE as i32,
            theme::BOX_SIZE as i32,
        ),
        View::Expanded => (
            fw.win_x + theme::PANEL_INSET as i32,
            fw.win_y + theme::PANEL_INSET as i32,
            (theme::EXPANDED_W as f32 - theme::PANEL_INSET * 2.0) as i32,
            (theme::EXPANDED_H as f32 - theme::PANEL_INSET * 2.0) as i32,
        ),
    };
    if fw.bg_key == key && fw.bg.is_some() {
        return;
    }
    fw.bg = wallpaper::crop(key.0, key.1, key.2 as u32, key.3 as u32).map(Rc::new);
    fw.bg_key = key;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HeaderHit {
    Pin,
    Title,
    Settings,
}

fn hit_header(x: f32, y: f32) -> Option<HeaderHit> {
    let inset = theme::PANEL_INSET;
    let w = theme::EXPANDED_W as f32 - inset * 2.0;
    let top = inset + panel::HEADER_PAD_TOP;
    if y < top - 4.0 || y > top + panel::PIN_BADGE + 4.0 {
        return None;
    }
    let px = inset + panel::HEADER_PAD_X;
    if x >= px - 2.0 && x <= px + panel::PIN_BADGE + 2.0 {
        return Some(HeaderHit::Pin);
    }
    let actions_w = panel::ICON_BTN;
    let pill_right = inset + w - panel::HEADER_PAD_X - actions_w - 8.0;
    if x > px + panel::PIN_BADGE + 2.0 && x < pill_right - 34.0 {
        return Some(HeaderHit::Title);
    }
    let bx = inset + w - panel::HEADER_PAD_X - actions_w;
    if x >= bx - 2.0 && x <= bx + actions_w + 2.0 {
        return Some(HeaderHit::Settings);
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DrawerHit {
    Grid2,
    Grid3,
    OpenExplorer,
    Delete,
}

fn hit_drawer(x: f32, y: f32) -> Option<DrawerHit> {
    let inset = theme::PANEL_INSET;
    let w = theme::EXPANDED_W as f32 - inset * 2.0;
    let top = inset + panel::HEADER_H + 1.0;

    // Row 1: 2x2 / 3x3
    let y1 = top + panel::DRAWER_PAD_TOP;
    if y >= y1 && y <= y1 + 24.0 {
        let seg_x = inset + w - panel::DRAWER_PAD_X - panel::SEG_W;
        if x >= seg_x + 2.0 && x <= seg_x + 46.0 {
            return Some(DrawerHit::Grid2);
        }
        if x >= seg_x + 48.0 && x <= seg_x + 94.0 {
            return Some(DrawerHit::Grid3);
        }
    }

    // Row 2: Explorer / Delete
    let y2 = y1 + panel::DRAWER_ROW_H + panel::DRAWER_GAP;
    if y >= y2 && y <= y2 + 24.0 {
        let x0 = inset + panel::DRAWER_PAD_X;
        if x >= x0 && x <= x0 + 118.0 {
            return Some(DrawerHit::OpenExplorer);
        }
        let dx = inset + w - panel::DRAWER_PAD_X - 96.0;
        if x >= dx && x <= dx + 96.0 {
            return Some(DrawerHit::Delete);
        }
    }
    None
}

fn hit_test_panel(fw: &FolderWindow, x: f32, y: f32) -> Option<usize> {
    let inset = theme::PANEL_INSET;
    let w = theme::EXPANDED_W as f32 - inset * 2.0;
    let h = theme::EXPANDED_H as f32 - inset * 2.0;
    let mut body_top = inset + panel::HEADER_H + 1.0;
    if fw.settings_open {
        body_top += panel::DRAWER_H;
    }
    let grid_top = body_top + panel::ITEMS_PAD;
    let body_bottom = inset + h - panel::ITEMS_PAD_BOTTOM;
    let grid_left = inset + panel::ITEMS_PAD;
    let grid_w = w - panel::ITEMS_PAD * 2.0;
    let cols = panel::GRID_COLS;
    let cell_w = (grid_w - panel::GRID_GAP_X * (cols as f32 - 1.0)) / cols as f32;
    let cell_h = panel::TILE_H + panel::GRID_GAP_Y;

    if x < grid_left || x > grid_left + grid_w || y < grid_top || y > body_bottom {
        return None;
    }
    let col = ((x - grid_left) / (cell_w + panel::GRID_GAP_X)).floor() as usize;
    let row = ((y - grid_top + fw.scroll) / cell_h).floor() as usize;
    if col >= cols {
        return None;
    }
    let idx = row * cols + col;
    if idx < fw.items.len() {
        Some(idx)
    } else {
        None
    }
}

fn load_custom_icon(folder: &FolderData) -> Option<Rc<Pixmap>> {
    let file = folder.custom_icon_file.as_ref()?;
    if file.trim().is_empty() {
        return None;
    }
    let path = crate::paths::custom_icons_dir().join(file);
    let bytes = std::fs::read(path).ok()?;
    Pixmap::decode_png(&bytes).ok().map(Rc::new)
}

fn set_click_through(hwnd: HWND, enabled: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if enabled {
            ex | WS_EX_TRANSPARENT.0 as isize
        } else {
            ex & !(WS_EX_TRANSPARENT.0 as isize)
        };
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }
}

fn set_no_activate(hwnd: HWND, enabled: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if enabled {
            ex | WS_EX_NOACTIVATE.0 as isize
        } else {
            ex & !(WS_EX_NOACTIVATE.0 as isize)
        };
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

fn set_topmost(hwnd: HWND, topmost: bool) {
    unsafe {
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn panel_origin(tx: i32, ty: i32) -> (i32, i32) {
    let (wl, wt, wr, wb) = desktop::monitor_work_area_at(tx + theme::COLLAPSED_W / 2, ty + 40);
    let max_x = (wr - theme::EXPANDED_W).max(wl);
    let max_y = (wb - theme::EXPANDED_H).max(wt);
    (tx.clamp(wl, max_x), ty.clamp(wt, max_y))
}

fn over_tile(fw: &FolderWindow, local_x: f32, local_y: f32) -> bool {
    let pad = TILE_PAD as f32;
    local_x >= pad
        && local_x < pad + theme::COLLAPSED_W as f32
        && local_y >= pad
        && local_y < pad + tile_h(fw) as f32
}

fn force_foreground(h: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, GetWindowThreadProcessId, SetForegroundWindow,
        ASFW_ANY,
    };
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, Some(&mut pid))
        } else {
            0
        };
        let my_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != my_tid;
        if attached {
            let _ = AttachThreadInput(my_tid, fg_tid, true);
        }
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
        if attached {
            let _ = AttachThreadInput(my_tid, fg_tid, false);
        }
    }
}

/// Finds the closest valid position `(x, y)` inside `[wl, wt, wr, wb]` (Euclidean distance)
/// such that the rectangle `(x, y, w, h)` does not overlap any obstacle `(ox, oy, ow, oh)`
/// (with a small gap so tiles never visually touch/stack on each other).
fn nearest_free_rect(
    tx: i32,
    ty: i32,
    w: i32,
    h: i32,
    obstacles: &[(i32, i32, i32, i32)],
    wl: i32,
    wt: i32,
    wr: i32,
    wb: i32,
) -> (i32, i32) {
    let gap = 10;
    let max_x = (wr - w).max(wl);
    let max_y = (wb - h).max(wt);
    let cx = tx.clamp(wl, max_x);
    let cy = ty.clamp(wt, max_y);

    let is_free = |x: i32, y: i32| -> bool {
        !obstacles.iter().any(|&(ox, oy, ow, oh)| {
            x < ox + ow + gap && x + w + gap > ox && y < oy + oh + gap && y + h + gap > oy
        })
    };

    if is_free(cx, cy) {
        return (cx, cy);
    }

    let mut best: Option<(i64, i32, i32)> = None;
    let consider = |best: &mut Option<(i64, i32, i32)>, x: i32, y: i32| {
        let x = x.clamp(wl, max_x);
        let y = y.clamp(wt, max_y);
        if is_free(x, y) {
            let d = (x as i64 - cx as i64).pow(2) + (y as i64 - cy as i64).pow(2);
            if best.map(|(bd, _, _)| d < bd).unwrap_or(true) {
                *best = Some((d, x, y));
            }
        }
    };

    // 1. Exact edge-adjacent candidates around every obstacle (gives tight, exact snapping).
    for &(ox, oy, ow, oh) in obstacles {
        let left_x = ox - w - gap;
        let right_x = ox + ow + gap;
        let top_y = oy - h - gap;
        let bot_y = oy + oh + gap;
        consider(&mut best, left_x, cy);
        consider(&mut best, right_x, cy);
        consider(&mut best, cx, top_y);
        consider(&mut best, cx, bot_y);
        consider(&mut best, left_x, top_y);
        consider(&mut best, right_x, top_y);
        consider(&mut best, left_x, bot_y);
        consider(&mut best, right_x, bot_y);
    }

    // 2. Expanding ring search (dense 12 px grid) so we always find the true closest spot
    // even in tightly packed clusters of tiles.
    let step = 12;
    for ring in 1..80 {
        let r = ring * step;
        if let Some((bd, _, _)) = best {
            if (r as i64) * (r as i64) > bd {
                break;
            }
        }
        for dx in (-r..=r).step_by(step as usize) {
            consider(&mut best, cx + dx, cy - r);
            consider(&mut best, cx + dx, cy + r);
        }
        for dy in ((-r + step)..=(r - step)).step_by(step as usize) {
            consider(&mut best, cx - r, cy + dy);
            consider(&mut best, cx + r, cy + dy);
        }
    }

    if let Some((_, x, y)) = best {
        (x, y)
    } else {
        (cx, cy)
    }
}

fn visual_tile_h(has_label: bool) -> i32 {
    if has_label {
        theme::BOX_SIZE as i32 + 26
    } else {
        theme::BOX_SIZE as i32
    }
}

fn tile_h(fw: &FolderWindow) -> i32 {
    if fw.folder.display_name().is_empty() {
        theme::COLLAPSED_H_NO_LABEL
    } else {
        theme::COLLAPSED_H
    }
}

fn cursor_pos() -> (i32, i32) {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return (-1, -1);
    }
    (pt.x, pt.y)
}

fn hwnd_of(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut std::ffi::c_void)),
        _ => None,
    }
}

fn display_name(path: &PathBuf) -> String {
    let raw = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut name = raw.clone();
    let lower = raw.to_lowercase();
    for ext in [
        ".lnk", ".url", ".exe", ".ini", ".bat", ".cmd", ".ps1", ".vbs", ".msi",
    ] {
        if lower.ends_with(ext) {
            name = raw[..raw.len() - ext.len()].to_string();
            break;
        }
    }
    for suffix in [" - Kısayol", " - Shortcut"] {
        if name.ends_with(suffix) {
            name = name[..name.len() - suffix.len()].to_string();
            break;
        }
    }
    name.trim().to_string()
}

fn sanitize_dir_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        crate::i18n::unnamed().to_string()
    } else {
        trimmed.to_string()
    }
}

fn unique_vault_dir_name(base: &str, self_id: &str, folders: &[FolderData]) -> String {
    let mut n = 1usize;
    loop {
        let candidate = if n == 1 {
            base.to_string()
        } else {
            format!("{base} ({n})")
        };
        let used_in_state = folders
            .iter()
            .any(|f| f.id != self_id && f.storage_dir_name.eq_ignore_ascii_case(&candidate));
        let exists_on_disk = crate::paths::vault_root().join(&candidate).exists();
        if !used_in_state && !exists_on_disk {
            return candidate;
        }
        n += 1;
    }
}

fn load_items(folder: &FolderData, icons: &mut IconCache) -> Vec<LoadedItem> {
    let dir = folder.storage_dir();
    let mut paths: Vec<PathBuf> = match std::fs::read_dir(&dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
        Err(_) => Vec::new(),
    };

    paths.sort_by(|a, b| {
        let an = a
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let bn = b
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let ai = folder.item_order.iter().position(|o| o == &an);
        let bi = folder.item_order.iter().position(|o| o == &bn);
        match (ai, bi) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => an.to_lowercase().cmp(&bn.to_lowercase()),
        }
    });

    paths
        .into_iter()
        .map(|path| {
            let name = display_name(&path);
            let icon = icons.get(&path, 64).map(|rc| (*rc).clone());
            LoadedItem { name, path, icon }
        })
        .collect()
}

/// Renders a 1:1 pixel-authentic 1280x720 showcase PNG using the real Windows wallpaper,
/// real extracted shell icons, and the exact `tile::render` / `panel::render` code paths.
pub fn render_showcase(state: &AppState, out_path: &std::path::Path) {
    let w = 1280u32;
    let h = 720u32;
    let mut canvas = Pixmap::new(w, h).expect("showcase canvas");
    canvas.fill(tiny_skia::Color::from_rgba8(10, 14, 22, 255));

    // 1. Draw the real Windows desktop wallpaper at full sharpness.
    if let Ok(appdata) = std::env::var("APPDATA") {
        let wp_path = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Themes")
            .join("TranscodedWallpaper");
        if let Ok(bytes) = std::fs::read(wp_path) {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img
                    .resize_to_fill(w, h, image::imageops::FilterType::CatmullRom)
                    .to_rgba8();
                let dst = canvas.data_mut();
                let raw = rgba.as_raw();
                for i in 0..(w * h) as usize {
                    dst[i * 4] = raw[i * 4];
                    dst[i * 4 + 1] = raw[i * 4 + 1];
                    dst[i * 4 + 2] = raw[i * 4 + 2];
                    dst[i * 4 + 3] = 255;
                }
            }
        }
    }

    // Build a 1/10-scale frosted blur copy of this exact 1280x720 wallpaper so glass
    // tiles and panel sample the exact pixels underneath them.
    let blur_small = {
        let sw = (w / 10).max(1);
        let sh = (h / 10).max(1);
        let mut s = Pixmap::new(sw, sh).expect("blur small");
        let paint = PixmapPaint {
            opacity: 1.0,
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Bilinear,
        };
        let ts = Transform::from_scale(sw as f32 / w as f32, sh as f32 / h as f32);
        s.draw_pixmap(0, 0, canvas.as_ref(), &paint, ts, None);
        s
    };
    let crop_blur = |x: i32, y: i32, cw: u32, ch: u32| -> Option<Pixmap> {
        let mut out = Pixmap::new(cw.max(1), ch.max(1))?;
        let sx = w as f32 / blur_small.width() as f32;
        let sy = h as f32 / blur_small.height() as f32;
        let paint = PixmapPaint {
            opacity: 1.0,
            blend_mode: BlendMode::SourceOver,
            quality: FilterQuality::Bilinear,
        };
        let ts = Transform::from_scale(sx, sy).post_translate(-x as f32, -y as f32);
        out.draw_pixmap(0, 0, blur_small.as_ref(), &paint, ts, None);
        Some(out)
    };

    let text = TextRenderer::new();
    let mut icon_cache = IconCache::new();
    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Nearest,
    };

    // Load items for each real folder.
    let mut loaded_folders: Vec<(FolderData, Vec<PanelItem>, Vec<Rc<Pixmap>>, Option<Rc<Pixmap>>)> =
        Vec::new();
    for f in &state.folders {
        let raw_items = load_items(f, &mut icon_cache);
        let items: Vec<PanelItem> = raw_items
            .into_iter()
            .map(|i| PanelItem {
                name: i.name,
                path: i.path,
                icon: i.icon.map(Rc::new),
            })
            .collect();
        let tile_icons: Vec<Rc<Pixmap>> = items
            .iter()
            .take(TILE_ICON_COUNT)
            .filter_map(|i| i.icon.clone())
            .collect();
        let custom_icon = load_custom_icon(f);
        loaded_folders.push((f.clone(), items, tile_icons, custom_icon));
    }

    // Pick the expanded folder ("Oyunlar" if present, else the one with most items).
    let expanded_idx = loaded_folders
        .iter()
        .position(|(f, _, _, _)| f.name.eq_ignore_ascii_case("Oyunlar"))
        .or_else(|| {
            loaded_folders
                .iter()
                .enumerate()
                .max_by_key(|(_, (_, items, _, _))| items.len())
                .map(|(i, _)| i)
        });

    // 2. Render up to 4 real collapsed tiles neatly on the left side.
    let tile_slots: [(i32, i32, f32); 4] = [
        (170, 148, 0.0),
        (276, 148, 0.0),
        (170, 276, 1.0), // subtle hover glow preview
        (276, 276, 0.0),
    ];
    let mut slot_i = 0usize;
    for (idx, (f, items, tile_icons, custom_icon)) in loaded_folders.iter().enumerate() {
        if Some(idx) == expanded_idx || items.is_empty() || slot_i >= tile_slots.len() {
            continue;
        }
        let (tx, ty, hover) = tile_slots[slot_i];
        slot_i += 1;
        let bx = tx + ((theme::COLLAPSED_W as f32 - theme::BOX_SIZE) / 2.0) as i32;
        let by = ty + theme::BOX_TOP as i32;
        let bg = crop_blur(bx, by, theme::BOX_SIZE as u32, theme::BOX_SIZE as u32);
        let model = TileModel {
            label: f.display_name(),
            accent: f.accent_rgb(),
            icons: tile_icons,
            grid: f.preview_grid,
            hover,
            custom_icon: custom_icon.as_ref(),
            over_trash: false,
        };
        let pm = tile::render(&text, &model, bg.as_ref());
        canvas.draw_pixmap(tx, ty, pm.as_ref(), &paint, Transform::identity(), None);
    }

    // 3. Render the real expanded panel on the center-right.
    if let Some(idx) = expanded_idx {
        let (f, items, _, _) = &loaded_folders[idx];
        let px = 540i32;
        let py = 136i32;
        let inset = theme::PANEL_INSET as i32;
        let pw = (theme::EXPANDED_W - inset * 2) as u32;
        let ph = (theme::EXPANDED_H - inset * 2) as u32;
        let bg = crop_blur(px + inset, py + inset, pw, ph);
        let model = PanelModel {
            title: f.display_name(),
            accent: f.accent_rgb(),
            items,
            hover_index: if items.len() > 1 { Some(1) } else { None },
            scroll: 0.0,
            pin_mode: 2,
            settings_open: false,
            grid: f.preview_grid,
            editing: false,
            edit_buffer: "",
            edit_caret: 0,
            edit_select_all: false,
            caret_visible: false,
            drag_source: None,
            drag_target: None,
            drag_out_badge: None,
        };
        let pm = panel::render(&text, &model, bg.as_ref());
        canvas.draw_pixmap(px, py, pm.as_ref(), &paint, Transform::identity(), None);
    }

    let _ = canvas.save_png(out_path);
}
