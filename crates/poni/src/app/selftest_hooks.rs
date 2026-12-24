//! What the self-test reaches into the app with.

use super::*;
use super::placement::TOP_BAND;
use super::music::tinted;

impl App {
    // ------------------------------------------------------------ self-test hooks

    /// Self-test only: render as if the monitor had `dpi` (120 = 125 %, 144 = 150 %, 192 = 200 %).
    pub fn selftest_set_dpi(&mut self, dpi: u32) {
        let dpi = dpi.clamp(96, 480);
        self.monitor.dpi = dpi;
        self.set_dpi(dpi);
        self.request_frame();
    }

    pub fn selftest_set_expanded(&mut self, on: bool) {
        if on {
            self.expand();
        } else {
            self.collapse();
        }
    }

    /// Self-test: whether the island is open.
    pub fn selftest_expanded(&self) -> bool {
        self.expanded
    }

    /// Self-test: a maximized window across the top of the island's monitor
    /// (what the full-screen watcher reports for one), or no window there.
    pub fn selftest_window_under(&mut self, under: bool) {
        let m = &self.monitor;
        let px = (TOP_BAND * self.gfx.scale()).ceil() as i32;
        self.top_windows = if under { vec![[m.rect.left, m.top(), m.rect.right, m.top() + px]] } else { Vec::new() };
    }

    /// Self-test: what the closed island shows now, and whether it stepped aside.
    pub fn selftest_mode(&self) -> (Mode, bool) {
        (self.mode, self.st.aside)
    }

    /// At rest: outline settled, mode current, no page switch or outgoing fade.
    /// The Settings window is open.
    pub fn settings_window_open(&self) -> bool {
        self.settings_win.is_some()
    }

    /// The Settings window on `section`, light or dark, opened if it isn't:
    /// its pixels (premultiplied BGRA) and their size.
    pub fn selftest_settings_shot(&mut self, section: Section, light: bool) -> (i32, i32, Vec<u8>) {
        let mut deferred = Vec::new();
        if self.settings_win.is_none() {
            self.open_settings_window(Some(section), &mut deferred);
        }
        self.st.now = self.st.now.max(clock::mono());
        let now = self.st.now;
        let Some(w) = self.settings_win.as_mut() else { return (0, 0, Vec::new()) };
        w.view.show_section(section);
        w.view.input.mouse = None;
        w.set_light(light);
        let _ = w.paint(&mut self.st, now, None, true);
        w.take_capture()
    }

    pub fn selftest_close_settings(&mut self) {
        self.close_settings_window();
    }

    /// Draw the Settings window `n` times: whole (`only` None, as after a
    /// click) or only a part (as a frame of a glide): each frame's time to
    /// draw and show (ms), sorted.
    pub fn selftest_settings_frames(&mut self, n: usize, only: Option<Rect>) -> Vec<f64> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            self.st.now = self.st.now.max(clock::mono());
            let now = self.st.now;
            let Some(w) = self.settings_win.as_mut() else { break };
            let t = std::time::Instant::now();
            let _ = w.paint(&mut self.st, now, only, false);
            out.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        out.sort_by(|a, b| a.total_cmp(b));
        out
    }

    /// Film the Settings window as a person uses it (`settings_host::film`)
    /// on this monitor, at `hz`. Its clicks change a setting: it goes back
    /// as it was, unsaved, afterwards.
    pub fn selftest_settings_film(&mut self, hz: f64, on_frame: impl FnMut(usize, i32, i32, &[u8], Option<RECT>)) -> Option<settings_host::Film> {
        let (before, queued) = (self.st.settings.clone(), self.st.cmds.len());
        let film = settings_host::film(&mut self.st, self.monitor.work, self.gfx.dpi.round() as u32, hz, on_frame);
        self.st.settings = before;
        self.st.cmds.truncate(queued);
        self.st.now = clock::mono();
        film.inspect_err(|e| pwarn!("selftest: the Settings window's film couldn't open its windows ({e})")).ok()
    }

    /// The scale the Settings window draws at.
    pub fn selftest_settings_scale(&self) -> f32 {
        self.settings_win.as_ref().map_or(1.0, |w| w.scale())
    }

    /// Where its card is in its window (DIPs).
    pub fn selftest_settings_card(&self) -> Rect {
        self.settings_win.as_ref().map_or(settings_host::card_rect(crate::settings_window::CARD_H), |w| w.card())
    }

    pub fn selftest_settled(&self) -> bool {
        self.island.settled() && self.target_mode() == self.mode && self.page_anim.is_none() && self.outgoing.is_none() && !self.glass_moving
    }

    /// Self-test: the frame just drawn left the frame clock running, so
    /// something moves or asked for more frames (false = the app rests,
    /// drawing nothing until an event or a timer wakes it).
    pub fn selftest_frames_wanted(&self) -> bool {
        self.clock.active()
    }

    /// Self-test, Glass theme: `px` (BGRA, the window's size) is what's under
    /// the window, and Windows is in light (`app_light`) or dark mode.
    pub fn selftest_glass_backdrop(&mut self, px: Vec<u8>, w: i32, h: i32, app_light: bool) {
        self.glass.app_light = app_light;
        self.glass.inject(px, w, h, &mut self.gfx);
    }

    /// Self-test: a new scene starts (the glass takes its side at once).
    pub fn selftest_glass_reseed(&mut self) {
        self.glass.reseed();
    }

    /// Self-test: the lens strength, and whether the glass shows the backdrop.
    pub fn selftest_glass_switches(&mut self, lens: f32, use_copy: bool) {
        self.glass.lens = lens;
        self.glass.use_copy = use_copy;
    }

    /// Self-test: the last frame's glass came from the shader, the backdrop
    /// is on the GPU, and the look content was painted in.
    /// The island's fill for `ground` with the cover's shade as it is now.
    pub fn selftest_ground(&self, ground: Color) -> Color {
        tinted(ground, self.tint)
    }

    /// How much of the cover's shade shows now (0..=1).
    pub fn selftest_tint(&self) -> f32 {
        self.tint.1
    }

    pub fn selftest_glass_state(&self) -> (bool, bool, &'static poni_core::look::Look) {
        (self.gfx.glass_drew(), self.gfx.glass_has_copy(), self.gfx.look())
    }

    /// Self-test: the captured rectangle (surface pixels).
    pub fn selftest_capture_rect(&self) -> RECT {
        self.capture_rect
    }

    /// Self-test: frames are drawn by Microsoft's software rasterizer, not a GPU.
    pub fn selftest_software_gpu(&self) -> bool {
        self.gfx.software_gpu()
    }

    /// Render a frame right now (bypassing the clock) and return the pixels
    /// of the island's canvas (island, shoulders and hit margin) and where
    /// that canvas sits on screen.
    pub fn selftest_capture(&mut self) -> (i32, i32, Vec<u8>, (i32, i32)) {
        let mut d = Vec::new();
        self.capture_next = true;
        self.frame(&mut d, None);
        let r = self.capture_rect;
        (r.right - r.left, r.bottom - r.top, self.gfx.take_capture(), (self.surface.x + r.left, self.surface.y + r.top))
    }

    /// Let go of the drawing caches as a while after a close (`TIMER_REST`):
    /// text layouts kept before and after.
    pub fn selftest_rest(&mut self) -> (usize, usize) {
        let before = self.gfx.layouts_kept();
        self.gfx.rest();
        self.gfx.trim();
        (before, self.gfx.layouts_kept())
    }

    /// The window's screen rectangle as laid out (left, top, width, height).
    pub fn selftest_surface(&self) -> (i32, i32, i32, i32) {
        (self.surface.x, self.surface.y, self.surface.w, self.surface.h)
    }

    pub fn renderer(&self) -> &'static str {
        self.renderer_name()
    }

    pub fn selftest_hover(&mut self, p: Option<Point>) {
        self.input.mouse = p;
        self.hovering = p.is_some();
    }

    /// The middle of a widget drawn in the last frame, found by its id.
    pub fn selftest_hit_center(&self, id: crate::ui::WidgetId) -> Option<Point> {
        self.hits.iter().find(|h| h.id == id).map(|h| h.rect.center())
    }

    pub fn selftest_click(&mut self, p: Point) {
        self.input.mouse = Some(p);
        if let Some(h) = self.hit_at(p) {
            self.input.clicked = Some((h.id, MouseButton::Left));
        }
    }

    /// A press and release at `p` (DIPs) through the island's own mouse
    /// messages, for what acts at mouse-down (`selftest_click` only sets the
    /// click). Returns whether the island opened.
    pub fn selftest_press(&mut self, p: Point) -> bool {
        let s = self.gfx.scale();
        let (x, y) = ((p.x * s).round() as i32 & 0xffff, (p.y * s).round() as i32 & 0xffff);
        let lp = LPARAM(((y << 16) | x) as isize);
        // Nothing a left press defers (the right button's menu is what does).
        let mut deferred = Vec::new();
        self.handle_island(WM_LBUTTONDOWN, WPARAM(0), lp, &mut deferred);
        self.handle_island(WM_LBUTTONUP, WPARAM(0), lp, &mut deferred);
        self.expanded
    }

    /// A press on the island at `p` (DIPs), a move `dx` DIPs sideways and
    /// the release there, through the island's own mouse messages. Returns
    /// whether the island opened.
    pub fn selftest_drag(&mut self, p: Point, dx: f32) -> bool {
        let s = self.gfx.scale();
        let lp = |p: Point| LPARAM(((((p.y * s).round() as i32 & 0xffff) << 16) | ((p.x * s).round() as i32 & 0xffff)) as isize);
        let to = Point::new(p.x + dx, p.y);
        let mut deferred = Vec::new();
        self.handle_island(WM_LBUTTONDOWN, WPARAM(0), lp(p), &mut deferred);
        self.handle_island(WM_MOUSEMOVE, WPARAM(0x0001), lp(to), &mut deferred);
        self.handle_island(WM_LBUTTONUP, WPARAM(0), lp(to), &mut deferred);
        self.expanded
    }

    /// The left button goes down at `p` (window DIPs) and stays down.
    pub fn selftest_button_down(&mut self, p: Point) {
        let lp = self.selftest_lparam(p);
        self.handle_island(WM_LBUTTONDOWN, WPARAM(0), lp, &mut Vec::new());
    }

    /// The pointer moves to `p` with the left button down.
    pub fn selftest_move(&mut self, p: Point) {
        let lp = self.selftest_lparam(p);
        self.handle_island(WM_MOUSEMOVE, WPARAM(0x0001), lp, &mut Vec::new());
    }

    /// The left button comes up at `p`.
    pub fn selftest_button_up(&mut self, p: Point) {
        let lp = self.selftest_lparam(p);
        self.handle_island(WM_LBUTTONUP, WPARAM(0), lp, &mut Vec::new());
    }

    fn selftest_lparam(&self, p: Point) -> LPARAM {
        let s = self.gfx.scale();
        LPARAM(((((p.y * s).round() as i32 & 0xffff) << 16) | ((p.x * s).round() as i32 & 0xffff)) as isize)
    }

    /// The island's centre, DIPs from its monitor's left edge.
    pub fn selftest_island_centre(&self) -> f32 {
        (self.surface.x - self.monitor.rect.left) as f32 / self.gfx.scale() + self.cx
    }

    /// The island's monitor's width in DIPs.
    pub fn selftest_monitor_width(&self) -> f32 {
        (self.monitor.rect.right - self.monitor.rect.left) as f32 / self.gfx.scale()
    }

    /// Room the island keeps beside its body (shoulders and hit margin, or the pill's shadow).
    pub fn selftest_side_room(&self) -> f32 {
        self.island.side_room()
    }

    /// The island body in window DIPs (where clicks land).
    pub fn island_body(&self) -> Rect {
        self.island.body_rect_at(self.cx)
    }

    /// The island body relative to the last captured frame (DIPs).
    pub fn island_body_in_capture(&self) -> Rect {
        let s = self.gfx.scale();
        let r = self.capture_rect;
        self.island.body_rect_at(self.cx).offset(-(r.left as f32) / s, -(r.top as f32) / s)
    }

    pub fn scale(&self) -> f32 {
        self.gfx.scale()
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }
}
