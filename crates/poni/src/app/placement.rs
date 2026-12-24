//! The island's window on the screen: its size and spot, the monitor, dragging
//! along the top edge, staying on top and the tray icon.

use super::*;

/// Raises that follow a new foreground window, and their spacing.
const RAISE_REPEATS: u8 = 4;
const RAISE_INTERVAL_MS: u32 = 500;

/// The grow springs overshoot by about 3 %; the surface leaves 5 %.
pub(super) const OVERSHOOT: f32 = 1.05;
/// Step aside: an app window is at the top when its top edge is within this
/// many DIPs of the edge the island hangs from (a maximized window overhangs
/// it, a snapped one starts on it). One placed lower keeps its title and
/// tabs below the island, which covers a sliver of its frame at most.
pub(super) const TOP_BAND: f32 = 8.0;

impl App {
    /// Switch the renderer to `dpi` and size the window for that scale.
    pub(super) fn set_dpi(&mut self, dpi: u32) {
        self.gfx.set_dpi(dpi as f32);
        self.layout_surface();
    }

    /// Size and place the window once for the largest island (the widest,
    /// tallest expanded page plus spring overshoot). The island is drawn
    /// centred in it, so a morph never moves or resizes the window: the
    /// centre stays put and both edges glide at sub-pixel precision. Call at
    /// start and whenever the scale, the monitor or the expanded width changes.
    pub(super) fn layout_surface(&mut self) {
        let tallest = PageKind::ALL.iter().map(|p| pages::content_height(*p, &self.st)).fold(pages::TALLEST, f32::max);
        // Wide enough for the closed island's longest lyric line too, at its size setting.
        let closed = crate::pill::media::MAX_W * self.st.settings.island_scale_pct.max(100) as f32 / 100.0;
        self.layout_surface_for(self.st.settings.expanded_width.max(closed), pages::HEADER_H + tallest + pages::PAD);
        // The band Step aside watches follows the monitor and its scale.
        self.sync_top_watch();
    }

    /// Step aside on: have the full-screen watcher report the app windows
    /// at the top edge of the island's monitor, where the island hangs from
    /// (below a taskbar at the top). Off (always, since 0.2.6; the self-test
    /// still draws it): it looks at nothing, and nothing is under the island.
    pub(super) fn sync_top_watch(&mut self) {
        let m = &self.monitor;
        let px = (TOP_BAND * self.gfx.scale()).ceil() as i32;
        let band = self.st.settings.step_aside.then(|| RECT { left: m.rect.left, top: m.top(), right: m.rect.right, bottom: m.top() + px });
        if band.is_none() {
            self.top_windows.clear();
        }
        if let Some(s) = &self.services {
            s.watch_top(band);
        }
    }

    /// Lay the window out for an island body up to `body_w`×`body_h` DIPs.
    fn layout_surface_for(&mut self, body_w: f32, body_h: f32) {
        let s = self.gfx.scale();
        let mon_w = self.monitor.rect.right - self.monitor.rect.left;
        let (w, h) = surface_size(&self.island, body_w, body_h, s, mon_w);
        self.laid_floating = self.island.floating();
        self.place_surface(w, h);
    }

    /// Put the `w`×`h` px window at the top of the monitor: centred, or as
    /// near the spot the island was dragged to as the monitor allows. Past
    /// that the island goes the rest of the way inside the window
    /// (`place_island`).
    fn place_surface(&mut self, w: i32, h: i32) {
        let s = self.gfx.scale();
        let (left, mon_w) = (self.monitor.rect.left, self.monitor.rect.right - self.monitor.rect.left);
        self.laid_spot = self.st.settings.island_x;
        let (x, home) = match self.laid_spot {
            None => (left + (mon_w - w) / 2, w as f32 / 2.0 / s),
            Some(f) => {
                let at = left + (f * mon_w as f32).round() as i32;
                let x = spot::window_left(left, mon_w, w, at);
                (x, (at - x) as f32 / s)
            }
        };
        self.home_cx = home;
        let surface = Surface { x, y: self.monitor.top(), w, h };
        if surface != self.surface {
            self.surface = surface;
            self.prev_canvas_px = None;
            self.mask = None;
            if let Err(e) = self.gfx.set_surface(w, h) {
                pwarn!("window surface {w}x{h} failed: {e}");
            }
        }
        self.place_island();
    }

    /// The island's centre in the window this frame. In the middle, where
    /// it rests. Dragged towards an edge, moved in just enough to keep its
    /// outline (as wide as it is now) in the window: opening there, it
    /// grows away from the edge.
    pub(super) fn place_island(&mut self) {
        self.cx = match self.laid_spot {
            None => self.home_cx,
            Some(_) => spot::fit_centre(self.home_cx, self.surface.w as f32 / self.gfx.scale(), self.island.current().w, self.island.side_room()),
        };
    }

    /// The spot along the top edge changed since the window was laid out
    /// (a drag, the menu's Move island to the centre, Reload settings): lay
    /// it out there. Called every frame; a layout only on that change.
    pub(super) fn sync_spot(&mut self) {
        if self.st.settings.island_x != self.laid_spot {
            self.place_surface(self.surface.w, self.surface.h);
        }
    }

    /// Where a mouse message's point is on the screen, pixels across.
    pub(super) fn screen_x(&self, lp: LPARAM) -> i32 {
        let mut pt = POINT { x: (lp.0 & 0xffff) as u16 as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as u16 as i16 as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
        }
        pt.x
    }

    /// The pointer moved while pressing the closed island: once it has
    /// gone `spot::DRAG_SLOP` sideways, the island follows it along the top
    /// edge, as far as it stays on the screen, and back to the middle when
    /// it comes within `spot::SNAP` of it.
    pub(super) fn drag_island(&mut self, lp: LPARAM) {
        let Some(g) = self.grab else { return };
        // Locked in place (Settings, or the menu): the press stays a click.
        if self.st.settings.lock_position {
            return;
        }
        let s = self.gfx.scale();
        let dx = self.screen_x(lp) - g.from_px;
        if !g.moved {
            if (dx.abs() as f32) < spot::DRAG_SLOP * s {
                return;
            }
            pinfo!("island: dragged along the top edge");
            // No WM_SETCURSOR comes while the mouse is captured.
            unsafe {
                if let Ok(c) = LoadCursorW(None, IDC_SIZEWE) {
                    SetCursor(c);
                }
            }
        }
        self.grab = Some(Grab { moved: true, ..g });
        let mon_w = (self.monitor.rect.right - self.monitor.rect.left) as f32 / s;
        let centre = spot::fit_centre(g.centre + dx as f32 / s, mon_w, self.island.current().w, self.island.side_room());
        self.st.settings.island_x = spot::remember(centre, mon_w);
        self.sync_spot();
        self.request_frame();
    }

    /// A drag along the top edge ended: the island stays there (saved), and
    /// doesn't open under the pointer that just let go of it.
    pub(super) fn dropped_island(&mut self) {
        self.cancel_hover();
        match self.st.settings.island_x {
            Some(x) => pinfo!("island: moved to {:.0} % across the screen", x * 100.0),
            None => pinfo!("island: back in the middle"),
        }
        self.save_settings();
    }

    /// The island started or stopped floating since the window was laid out
    /// (a theme switch into or out of Pill, the self-test picking its theme
    /// after start, or the outline docking at the edge after rising back to
    /// it): lay the window out again for the new room, grown for the gap and
    /// the shadow or given back, so Classic and Glass keep exactly the
    /// window they start with and Pill gets its own. Called every frame
    /// after the island steps; a layout only on that change.
    pub(super) fn sync_room(&mut self) {
        let floats = self.island.floating();
        if floats != self.laid_floating {
            self.layout_surface();
            let (w, h) = (self.surface.w, self.surface.h);
            self.log_queue.push(format!("island {}; window {w}x{h}", if floats { "floats below the top edge" } else { "hangs from the top edge" }));
        }
    }

    /// The island no longer fits the window (a target beyond the laid-out
    /// size, with room for its overshoot, or an outline past it): grow it.
    pub(super) fn ensure_room(&mut self) {
        let g = self.island.current();
        let t = self.island.target();
        let (bw, bh) = ((t.w * OVERSHOOT).max(g.w), (t.h * OVERSHOOT).max(g.h));
        let s = self.gfx.scale();
        let need_w = ((bw + 2.0 * self.island.side_room()) * s).ceil() as i32;
        let need_h = ((bh + self.island.bottom_room() + self.island.top()) * s).ceil() as i32;
        if need_w > self.surface.w || need_h > self.surface.h {
            let tallest = PageKind::ALL.iter().map(|p| pages::content_height(*p, &self.st)).fold(pages::TALLEST, f32::max);
            let body_h = (pages::HEADER_H + tallest + pages::PAD).max(bh / OVERSHOOT * 1.1);
            pinfo!("island outgrew the window; growing it to fit {bw:.0}x{bh:.0} DIP");
            self.layout_surface_for(self.st.settings.expanded_width.max(bw / OVERSHOOT * 1.1), body_h);
        }
    }

    /// Add the tray icon; Explorer can be busy at logon, so retry a few times.
    pub(super) fn try_add_tray(&mut self) {
        if self.tray.is_some() {
            return;
        }
        match Tray::add(self.helper) {
            Ok(t) => {
                self.tray = Some(t);
                self.tray_retries = 0;
            }
            Err(e) => {
                self.tray_retries += 1;
                if self.tray_retries <= 15 {
                    pwarn!("tray icon failed ({e}); retry {} in 2 s", self.tray_retries);
                    unsafe {
                        SetTimer(self.hwnd, TIMER_TRAY, 2000, None);
                    }
                } else {
                    pwarn!("tray icon failed ({e}); giving up");
                }
            }
        }
    }

    /// Puts the island back on top after another window came forward. Apps
    /// often make themselves topmost just after they take the focus, with no
    /// event of their own, so a few more checks follow over the next two
    /// seconds. (Exclusive full-screen still covers every window.)
    pub(super) fn start_raises(&mut self) {
        if !self.shown || self.fullscreen_hidden {
            return;
        }
        self.raise_if_covered();
        self.raises_left = RAISE_REPEATS;
        unsafe {
            SetTimer(self.hwnd, TIMER_RAISE, RAISE_INTERVAL_MS, None);
        }
    }

    /// Raises the island when a window sits above it or it lost its topmost
    /// style, and logs each culprit once.
    pub(super) fn raise_if_covered(&mut self) {
        let topmost = unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0;
        let above = services::fullscreen::window_above(self.hwnd);
        if topmost && above.is_none() {
            return;
        }
        let key = if topmost { above.clone().unwrap_or_default() } else { String::new() };
        if self.covered_by.insert(key) {
            match (&above, topmost) {
                (_, false) => pinfo!("island lost its topmost style; raised again"),
                (Some(class), true) => pinfo!("island covered by a {class} window; raised again"),
                (None, true) => {}
            }
        }
        self.raise_topmost();
    }

    /// Top of the topmost band, without taking the focus.
    fn raise_topmost(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    pub(super) fn set_noactivate(&self, on: bool) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let flag = WS_EX_NOACTIVATE.0 as isize;
            let new = if on { ex | flag } else { ex & !flag };
            if new != ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new);
            }
        }
    }

    pub(super) fn refresh_monitor(&mut self) {
        let m = match self.st.settings.monitor {
            MonitorChoice::Cursor => {
                window::monitor_info(windows::Win32::Graphics::Gdi::HMONITOR(self.monitor.handle as *mut core::ffi::c_void))
                    .unwrap_or_else(|| window::pick_monitor(MonitorChoice::Primary))
            }
            c => window::pick_monitor(c),
        };
        if m != self.monitor {
            pinfo!("monitor: {:?} dpi {}", m.rect, m.dpi);
            self.monitor = m;
            self.set_dpi(m.dpi);
            self.layout_surface();
        }
        // The refresh rate may have changed too (60 <-> 144 Hz).
        self.clock.set_monitor(m.handle);
        self.request_frame();
    }
}

/// The window's size in pixels for an island body up to `body_w`×`body_h`
/// DIPs at `scale`, on a monitor `mon_w` pixels wide: room for the spring's
/// overshoot, and the island's own room around the body (Classic: the
/// shoulders and hit margin; floating: the gap above, the shadow's room
/// beside and below).
pub(super) fn surface_size(island: &Island, body_w: f32, body_h: f32, scale: f32, mon_w: i32) -> (i32, i32) {
    let mut w = ((body_w * OVERSHOOT + 2.0 * island.side_room()) * scale).ceil() as i32;
    // An even margin on both sides puts the centre on the monitor's centre.
    if (mon_w - w) % 2 != 0 {
        w += 1;
    }
    // The gap the island rests at, not where an outline sliding into or out
    // of it is now: the window never resizes during that motion.
    let top = if island.floating() { pill::TOP_GAP } else { 0.0 };
    let h = ((body_h * OVERSHOOT + island.bottom_room() + top) * scale).ceil() as i32;
    (w, h)
}
