//! The Settings window: open, paint and close it, apply what changed, and its
//! menus.

use super::*;

impl App {
    // ------------------------------------------------------------ the Settings window

    /// Advanced settings (the Settings page's last row, the menu's
    /// Advanced settings…): the island closes and the window opens, so the
    /// open island never sits over it.
    pub(super) fn show_settings(&mut self, deferred: &mut Vec<Deferred>) {
        self.collapse();
        // Settings > Notifications says what Windows allows now (it may have changed there).
        self.notify_cmd(NotifyCmd::Check);
        self.open_settings_window(None, deferred);
    }

    /// Open the Settings window on `section` (General when it opens), or
    /// bring it forward, on that section when one is given.
    pub(super) fn open_settings_window(&mut self, section: Option<Section>, deferred: &mut Vec<Deferred>) {
        self.retry_lock_hotkey();
        self.retry_mic_hotkey();
        match self.settings_win.as_mut() {
            Some(w) => {
                if let Some(s) = section {
                    w.view.show_section(s);
                }
                w.raise();
            }
            None => match SettingsWindow::new(self.monitor.work, self.gfx.dpi.round() as u32, section.unwrap_or(Section::General)) {
                Ok(w) => {
                    pinfo!("settings window: open");
                    self.settings_win = Some(w);
                    // Start with Windows is read off the UI thread; its answer draws the switch.
                    crate::autostart::report(self.sink.clone(), None);
                }
                Err(e) => {
                    pwarn!("settings window: couldn't open it ({e})");
                    return;
                }
            },
        }
        self.paint_settings(deferred);
        // The first frame shows the window and takes the keyboard: draw the
        // search field again now that it has it.
        if let Some(w) = self.settings_win.as_mut() {
            w.view.dirty = true;
        }
        self.paint_settings(deferred);
    }

    /// Close it: the window, its renderer and its pixels go.
    pub(super) fn close_settings_window(&mut self) {
        if self.settings_win.take().is_some() {
            self.st.ui.settings_search.clear();
            self.st.ui.import_armed_until = 0.0;
            pinfo!("settings window: closed");
        }
    }

    /// Draw the Settings window, run what its clicks asked for and draw it
    /// again with the result (a few times at most).
    fn paint_settings(&mut self, deferred: &mut Vec<Deferred>) {
        for _ in 0..4 {
            self.st.now = self.st.now.max(clock::mono());
            let now = self.st.now;
            let Some(w) = self.settings_win.as_mut() else { return };
            // Read, not remembered: the first activation comes while the window is still being made.
            self.st.ui.settings_keys = unsafe { GetForegroundWindow() } == w.hwnd;
            let out = w.paint(&mut self.st, now, None, false);
            if out.close {
                self.close_settings_window();
                return;
            }
            let ran = !self.st.cmds.is_empty();
            if ran {
                self.run_commands(deferred);
                self.request_frame();
            }
            let dirty = self.settings_win.as_ref().is_some_and(|w| w.view.dirty);
            if !(out.again || ran || dirty) {
                break;
            }
        }
        // A switch sliding, a highlight gliding: the next frames come from the
        // clock. And one sets the wake that takes Import's question back.
        if self.settings_moving() || self.st.ui.import_armed_until > 0.0 {
            self.request_frame();
        }
    }

    /// Draw the Settings window on this frame when something in it changed
    /// (all of it), or still glides (only what moves).
    pub(super) fn paint_settings_if_dirty(&mut self, deferred: &mut Vec<Deferred>) {
        let Some(w) = self.settings_win.as_ref() else { return };
        if w.view.dirty {
            self.paint_settings(deferred);
        } else if w.view.moving {
            self.st.now = self.st.now.max(clock::mono());
            let now = self.st.now;
            if let Some(w) = self.settings_win.as_mut() {
                let only = w.view.next_clip();
                let _ = w.paint(&mut self.st, now, only, false);
            }
        }
    }

    /// Something in the Settings window glides: the frame clock keeps
    /// ticking at the display's rate until it has arrived.
    pub(super) fn settings_moving(&self) -> bool {
        self.settings_win.as_ref().is_some_and(|w| w.view.moving)
    }

    pub(super) fn handle_settings_window(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, deferred: &mut Vec<Deferred>) -> Option<LRESULT> {
        let w = self.settings_win.as_mut().filter(|w| w.hwnd == hwnd)?;
        let xy = |lp: LPARAM| ((lp.0 & 0xffff) as u16 as i16 as i32, ((lp.0 >> 16) & 0xffff) as u16 as i16 as i32);
        match msg {
            // The search field shows whether typing reaches it.
            WM_ACTIVATE => {
                w.view.dirty = true;
                self.paint_settings(deferred);
                None
            }
            WM_NCHITTEST => {
                // Empty parts of the card move the window; the shadow takes nothing.
                let (x, y) = xy(lp);
                let p = w.mouse_dip(x - w.at.0, y - w.at.1);
                let hit = if !w.card().contains(p) {
                    HTNOWHERE
                } else if w.drags_at(p) {
                    HTCAPTION
                } else {
                    HTCLIENT
                };
                Some(LRESULT(hit as isize))
            }
            // A double-click on an empty part doesn't maximize it.
            WM_NCLBUTTONDBLCLK => Some(LRESULT(0)),
            WM_MOUSEMOVE => {
                let (x, y) = xy(lp);
                let p = w.mouse_dip(x, y);
                if !w.tracking {
                    w.tracking = true;
                    unsafe {
                        let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }
                // Drawn again only when what's under the pointer changes.
                if w.view.hover(p) {
                    self.paint_settings(deferred);
                }
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                w.tracking = false;
                w.view.leave();
                self.paint_settings(deferred);
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(lp);
                let p = w.mouse_dip(x, y);
                w.view.press(p);
                unsafe {
                    SetCapture(hwnd);
                }
                self.paint_settings(deferred);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let (x, y) = xy(lp);
                let p = w.mouse_dip(x, y);
                w.view.release(p);
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.paint_settings(deferred);
                Some(LRESULT(0))
            }
            // Another window took the mouse mid-press (Alt+Tab while a tab is
            // dragged): the button's release won't come here.
            WM_CAPTURECHANGED => {
                if w.view.input.down {
                    w.view.input.down = false;
                    w.view.input.pressed_id = None;
                    w.view.dirty = true;
                    self.paint_settings(deferred);
                }
                None
            }
            WM_MOUSEWHEEL => {
                let raw = ((wp.0 >> 16) & 0xffff) as u16 as i16 as i32;
                let delta = raw as f32 / WHEEL_DELTA as f32;
                let (x, y) = xy(lp);
                let p = w.mouse_dip(x - w.at.0, y - w.at.1);
                // Whole notches glide; a precision touchpad's small steps follow the fingers.
                if raw % WHEEL_DELTA as i32 == 0 {
                    w.view.wheel(p, delta);
                } else {
                    w.view.scroll_by(p, delta * crate::settings_window::WHEEL_STEP);
                }
                self.paint_settings(deferred);
                Some(LRESULT(0))
            }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
                let kind = w.view.input.mouse.map_or(CursorKind::Arrow, |p| w.view.cursor_at(p));
                unsafe {
                    let id = match kind {
                        CursorKind::Arrow => IDC_ARROW,
                        CursorKind::Hand => IDC_HAND,
                        CursorKind::Text => IDC_IBEAM,
                    };
                    if let Ok(c) = LoadCursorW(None, id) {
                        SetCursor(c);
                    }
                }
                Some(LRESULT(1))
            }
            // Windows switched between light and dark: the window follows.
            WM_SETTINGCHANGE => {
                w.refresh_mode();
                self.paint_settings(deferred);
                None
            }
            WM_KEYDOWN => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                let search = &mut self.st.ui.settings_search;
                if wp.0 == VK_ESCAPE.0 as usize && !search.is_empty() {
                    // Escape clears a search first, then closes.
                    search.clear();
                    w.view.dirty = true;
                    self.paint_settings(deferred);
                } else if wp.0 == VK_ESCAPE.0 as usize || (ctrl && wp.0 == b'W' as usize) {
                    self.close_settings_window();
                } else if wp.0 == VK_BACK.0 as usize && search.pop().is_some() {
                    w.view.dirty = true;
                    self.paint_settings(deferred);
                }
                Some(LRESULT(0))
            }
            WM_CHAR => {
                // Typing searches the settings.
                if let Some(c) = char::from_u32(wp.0 as u32).filter(|c| !c.is_control()) {
                    if self.st.ui.settings_search.chars().count() < 40 {
                        self.st.ui.settings_search.push(c);
                        w.view.dirty = true;
                        self.paint_settings(deferred);
                    }
                }
                Some(LRESULT(0))
            }
            WM_CLOSE => {
                self.close_settings_window();
                Some(LRESULT(0))
            }
            WM_MOVE => {
                w.at = xy(lp);
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                // Dragged onto a display with another scale: Windows' place for it, drawn at that scale.
                if let Some(r) = unsafe { (lp.0 as *const RECT).as_ref() } {
                    w.at = (r.left, r.top);
                }
                w.set_dpi((wp.0 & 0xffff) as u32);
                self.paint_settings(deferred);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    /// Apply side effects of a settings change (from the menu, a reload or a page).
    pub(super) fn settings_changed(&mut self, before: &Settings) {
        let now = &self.st.settings;
        if before.theme != now.theme {
            self.st.accent = theme_accent(now.theme);
        }
        if before.hide_in_fullscreen != now.hide_in_fullscreen {
            // Apply at once: show the island over the full-screen app, or hide it.
            self.on_event(AppEvent::Fullscreen(self.fullscreen_on));
        }
        if before.step_aside != self.st.settings.step_aside && self.selftest.is_none() {
            // Step aside starts or stops watching the top of the screen.
            self.sync_top_watch();
        }
        let now = &self.st.settings;
        if !before.lyrics && now.lyrics {
            if let Some(m) = self.st.media.clone() {
                let stale = self.st.lyrics.track_key != m.track_key || self.st.lyrics.status == LyricsStatus::Idle;
                if stale && !m.title.is_empty() {
                    if let Some(svc) = self.services.as_ref() {
                        self.st.lyrics = LyricsState { track_key: m.track_key.clone(), status: LyricsStatus::Loading, ..Default::default() };
                        svc.request_lyrics(&m);
                    }
                }
            }
        }
        self.st.pomodoro.cfg = self.st.settings.pomodoro.clone();
        // Prayer times: off stops it at once; a new place or point, or following the location again.
        let prayer_id = poni_core::addons::PRAYER_TIMES.id;
        if before.addon_on(prayer_id) && !self.st.settings.addon_on(prayer_id) {
            self.prayer_off();
        }
        if before.prayer.place != self.st.settings.prayer.place {
            self.resolve_prayer_place();
        }
        let p = &self.st.settings.prayer;
        let follows = !before.prayer.follow_location && p.follow_location;
        // Exact location switched on while following: the point is asked for.
        let exact = !before.prayer.exact && p.exact && p.follow_location;
        // The point the times are for moved: times already past there don't ring.
        if (before.prayer.exact, before.prayer.point) != (p.exact, p.point) {
            self.st.prayer.handled_until = Some(self.st.prayer_now());
        }
        if (follows || exact) && self.st.prayer_on() {
            self.locate();
        }
        // An add-on switched on downloads its files; off deletes them.
        for a in poni_core::addons::ALL {
            let on = self.st.settings.addon_on(a.id);
            if before.addon_on(a.id) != on {
                pinfo!("add-ons: {} switched {}", a.id, if on { "on" } else { "off" });
                self.st.addons.insert(a.id, if !on { AddonStatus::Off } else if a.downloads() { AddonStatus::Checking } else { AddonStatus::Ready });
                if let Some(s) = self.services.as_ref() {
                    s.set_addon(a.id, on);
                }
            }
        }
        // Screen time switched on: its days back and it counts; off: it
        // stops, and the days go.
        let screen_id = poni_core::addons::SCREEN_TIME.id;
        let screen_on = self.st.settings.addon_on(screen_id);
        if before.addon_on(screen_id) != screen_on && self.selftest.is_none() {
            if screen_on {
                self.screentime_on();
            } else {
                self.screentime_off();
            }
        }
        // Ping or Net speed switched on or off.
        if self.selftest.is_none() {
            self.sync_ping();
            self.sync_net_speed();
        }
        // Clipboard history switched on: its history back and its listener
        // on; off: nothing watches, and the history goes. Its size and its
        // time apply at once.
        let clip_id = poni_core::addons::CLIPBOARD.id;
        let clip_on = self.st.settings.addon_on(clip_id);
        if before.addon_on(clip_id) != clip_on && self.selftest.is_none() {
            if clip_on {
                self.clipboard_on();
            } else {
                self.clipboard_off();
            }
        }
        if before.clipboard_max != self.st.settings.clipboard_max {
            self.st.clip.set_cap(self.st.settings.clipboard_max as usize);
        }
        if before.clipboard_keep_s != self.st.settings.clipboard_keep_s {
            self.st.clip.prune(self.st.unix, self.st.settings.clipboard_keep_s);
            self.clip_schedule();
        }
        // Focus switched off: no timer keeps running without its page.
        let focus_id = poni_core::addons::FOCUS.id;
        if before.addon_on(focus_id) && !self.st.settings.addon_on(focus_id) {
            self.st.pomodoro.reset_all();
        }
        // Script reader switched off: a reading under way ends.
        let script_id = poni_core::addons::SCRIPT_READER.id;
        if before.addon_on(script_id) && !self.st.settings.addon_on(script_id) {
            self.st.script = Default::default();
        }
        // Notifications switched on on the Add-ons page: listen, Windows'
        // question first; off: stop.
        let notify_was = before.addon_on(poni_core::addons::NOTIFICATIONS.id);
        if self.st.notify_can && notify_was != self.st.notifications_on() && self.selftest.is_none() {
            if self.st.notifications_on() {
                self.start_notify(true);
            } else {
                self.stop_notify();
            }
        }
        // Windows' brightness pop-up: back when it's no longer kept away.
        let osd = |s: &Settings| (s.hud_brightness || s.hud_volume) && s.hud_hide_windows_brightness;
        if osd(before) && !osd(&self.st.settings) && self.selftest.is_none() {
            services::osd::restore();
        }
        // The keys the pop-ups answer.
        let s = &self.st.settings;
        if (before.hud_volume, before.hud_volume_keys, before.hud_locks, before.hud_language, before.hud_camera, before.privacy_dot) != (s.hud_volume, s.hud_volume_keys, s.hud_locks, s.hud_language, s.hud_camera, s.privacy_dot) && self.selftest.is_none() {
            self.sync_keys();
        }
        if (before.lock_shortcut, before.lock_key) != (self.st.settings.lock_shortcut, self.st.settings.lock_key) && self.selftest.is_none() {
            self.sync_lock_hotkey();
        }
        if (before.mic_shortcut, before.mic_key) != (self.st.settings.mic_shortcut, self.st.settings.mic_key) && self.selftest.is_none() {
            self.sync_mic_hotkey();
        }
        // The island's own lock: a full-screen app in front, or a picked app.
        if (before.auto_lock_fullscreen, &before.auto_lock_apps) != (self.st.settings.auto_lock_fullscreen, &self.st.settings.auto_lock_apps) {
            // Locked or not under the settings from before the change.
            let was = self.locked_under(before);
            if self.st.settings.auto_lock_apps.is_empty() {
                self.front_locks = false;
                self.front_key.clear();
            } else if before.auto_lock_apps != self.st.settings.auto_lock_apps {
                self.front_recheck();
            }
            self.sync_front_reports();
            self.lock_changed(was);
        }
        // Which apps show (Every app, a switch), or Hide Windows' pop-ups.
        if before.notifications.every_app != self.st.settings.notifications.every_app
            || before.notifications.hide_banners != self.st.settings.notifications.hide_banners
            || before.notifications.apps != self.st.settings.notifications.apps
        {
            self.sync_banners();
        }
        // The display the island hangs on, or its width when open (the
        // Settings window has both).
        if before.monitor != self.st.settings.monitor {
            self.monitor = window::pick_monitor(self.st.settings.monitor);
            self.set_dpi(self.monitor.dpi);
            self.refresh_monitor();
        } else if before.expanded_width != self.st.settings.expanded_width || before.island_scale_pct != self.st.settings.island_scale_pct {
            self.layout_surface();
        }
        if let Some(w) = self.settings_win.as_mut() {
            w.view.dirty = true;
        }
    }

    /// One of the Settings window's menus: its window, what each row sets,
    /// and the rows (their words, ticked or not).
    #[allow(clippy::type_complexity)]
    pub(super) fn pick_choices(&self, what: Pick) -> Option<(HWND, Vec<Picked>, Vec<(String, bool)>)> {
        let owner = self.settings_win.as_ref().map(|w| w.hwnd)?;
        let s = &self.st.settings;
        let (choices, labels) = match what {
            // The apps with a window open now, and those picked already.
            Pick::LockApps => {
                let own = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
                let mut apps: Vec<poni_core::settings::LockApp> = s.auto_lock_apps.clone();
                for f in crate::screentime::running_apps(own) {
                    if !apps.iter().any(|c| c.key == f.key) {
                        apps.push(poni_core::settings::LockApp { key: f.key, name: f.name });
                    }
                }
                let mut labels: Vec<(String, bool)> = apps.iter().map(|c| (c.name.clone(), s.auto_lock_apps.iter().any(|a| a.key == c.key))).collect();
                if labels.is_empty() {
                    labels.push(("No apps open: open the game first".into(), false));
                }
                (apps.into_iter().map(Picked::LockApp).collect(), labels)
            }
            // Settings > Island > Lock shortcut: the combinations to choose from.
            Pick::LockKey => (
                LockKey::ALL.iter().map(|k| Picked::LockKey(*k)).collect(),
                LockKey::ALL.iter().map(|k| (k.label().to_string(), *k == s.lock_key)).collect(),
            ),
            // Settings > Pop-ups > Mute shortcut, the same way.
            Pick::MicKey => (
                MicKey::ALL.iter().map(|k| Picked::MicKey(*k)).collect(),
                MicKey::ALL.iter().map(|k| (k.label().to_string(), *k == s.mic_key)).collect(),
            ),
            // Settings > Tabs > Opens on: the last open tab, or one of the tabs.
            Pick::StartPage => {
                let pages = crate::settings_window::start_pages(&self.st);
                let mut choices = vec![Picked::StartPage(None)];
                let mut labels = vec![("Last open tab".to_string(), s.remember_page)];
                choices.extend(pages.iter().map(|p| Picked::StartPage(Some(*p))));
                labels.extend(pages.iter().map(|p| (p.title().to_string(), !s.remember_page && p.key() == s.start_page)));
                (choices, labels)
            }
        };
        Some((owner, choices, labels))
    }

    /// A row of one of those menus was picked (None: the menu just closed).
    pub(super) fn picked(&mut self, choice: Option<Picked>) {
        if let Some(c) = choice {
            let before = self.st.settings.clone();
            let s = &mut self.st.settings;
            match c {
                Picked::LockApp(c) => {
                    let list = &mut s.auto_lock_apps;
                    match list.iter().position(|a| a.key == c.key) {
                        Some(i) => {
                            list.remove(i);
                        }
                        None => list.push(c),
                    }
                    pinfo!("lock: {} app(s) lock the island", list.len());
                }
                Picked::LockKey(k) => s.lock_key = k,
                Picked::MicKey(k) => s.mic_key = k,
                Picked::StartPage(Some(p)) => {
                    s.remember_page = false;
                    s.start_page = p.key().to_string();
                }
                Picked::StartPage(None) => s.remember_page = true,
            }
            self.settings_changed(&before);
            self.save_settings();
        }
        if let Some(w) = self.settings_win.as_mut() {
            w.view.dirty = true;
        }
        self.request_frame();
    }

    /// Out of screenshots, recordings and screen shares while Show in
    /// screenshots is off (each frame; Windows is told only on a change).
    pub(super) fn sync_capture_setting(&mut self) {
        let hide = !self.st.settings.show_in_capture && self.selftest.is_none();
        if self.capture_hidden == Some(hide) {
            return;
        }
        let ok = !hide || window::windows_build().is_some_and(|b| b >= crate::glass::EXCLUDE_FROM_CAPTURE_BUILD);
        let ok = ok && window::exclude_from_capture(self.hwnd, window::CaptureOwner::Setting, hide);
        pinfo!("capture: {}", match (hide, ok) {
            (false, _) => "the island shows in screenshots",
            (true, true) => "the island is left out of screenshots",
            (true, false) => "Windows can't leave the island out of screenshots",
        });
        self.capture_hidden = Some(hide);
    }
}
