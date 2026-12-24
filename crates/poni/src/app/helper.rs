//! The helper window's messages: the tray, hotkeys, power and session changes,
//! and what the timers and the right-click menu do.

use super::*;
use super::clipboard::CLIP_FAILED;

const WM_WTSSESSION_CHANGE_: u32 = 0x02B1;
const WTS_SESSION_LOCK_: usize = 7;
const WTS_SESSION_UNLOCK_: usize = 8;

/// Steps for copying the Apple Music token (README).
const APPLE_MUSIC_HELP_URL: &str = "https://github.com/Dapirz/oyen-aja#apple-music-lyrics";

impl App {
    pub(super) fn handle_helper(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, deferred: &mut Vec<Deferred>) -> Option<LRESULT> {
        // The pop-ups shown from here end some seconds after now, not after
        // the last frame (minutes ago on a resting island).
        self.st.now = clock::mono();
        if msg == self.taskbar_created_msg && msg != 0 {
            if let Some(t) = self.tray.take() {
                t.remove();
            }
            self.tray_retries = 0;
            self.try_add_tray();
            if let Some(s) = self.services.as_ref() {
                s.on_taskbar_created();
            }
            // A restarted Explorer puts its taskbar at the top of the topmost band.
            self.start_raises();
            return Some(LRESULT(0));
        }
        match msg {
            services::keys::WM_APP_KEY => {
                self.on_key(wp.0, lp.0 != 0);
                Some(LRESULT(0))
            }
            WM_APP_TRAY => {
                let ev = (lp.0 & 0xffff) as u32;
                match ev {
                    WM_LBUTTONUP => {
                        if self.expanded {
                            self.collapse();
                        } else {
                            self.expand();
                        }
                        self.request_frame();
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        let mut pt = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        deferred.push(Deferred::Menu(pt));
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_APP_APPBAR => {
                if let Some(s) = self.services.as_ref() {
                    if let Some(fs) = s.on_appbar_message(wp, lp, self.monitor.handle) {
                        self.on_event(AppEvent::Fullscreen(fs));
                    }
                }
                Some(LRESULT(0))
            }
            WM_POWERBROADCAST => {
                if let Some(pct) = services::power::brightness_change(wp, lp) {
                    self.hide_windows_osd();
                    let was = self.brightness.replace(pct);
                    // Plugging in or out changes the brightness too: the
                    // charger's pop-up stays.
                    let charging = self.st.hud.as_ref().is_some_and(|h| matches!(h.kind, HudKind::Charging { .. }) && h.until > self.st.now);
                    if was.is_some_and(|w| w != pct) && self.st.settings.hud_brightness && !charging {
                        self.st.show_hud(HudKind::Brightness { percent: pct }, 1.6);
                        self.sync_fullscreen_hud();
                        self.request_frame();
                    }
                    return Some(LRESULT(1));
                }
                if let Some(on) = services::power::display_state_change(wp, lp) {
                    self.display_off = !on;
                    if on {
                        services::keys::reinstall();
                    }
                    self.screen_presence();
                    self.lyrics_catch_up();
                    self.catch_up();
                }
                let p = services::power::query();
                self.on_event(AppEvent::Power(p));
                self.request_frame();
                Some(LRESULT(1))
            }
            WM_WTSSESSION_CHANGE_ => {
                match wp.0 {
                    WTS_SESSION_LOCK_ => self.session_locked = true,
                    WTS_SESSION_UNLOCK_ => {
                        self.session_locked = false;
                        self.gfx.retry_gpu();
                        services::keys::reinstall();
                    }
                    _ => {}
                }
                self.screen_presence();
                self.lyrics_catch_up();
                self.catch_up();
                self.request_frame();
                Some(LRESULT(0))
            }
            WM_HOTKEY if wp.0 == HOTKEY_LOCK as usize => {
                self.st.now = clock::mono();
                self.toggle_lock();
                Some(LRESULT(0))
            }
            WM_HOTKEY if wp.0 == HOTKEY_MIC as usize => {
                self.st.now = clock::mono();
                self.toggle_mic();
                Some(LRESULT(0))
            }
            WM_HOTKEY if wp.0 == HOTKEY_SCRIPT as usize => {
                self.st.now = clock::mono();
                pages::script::toggle(&mut self.st);
                self.request_frame();
                Some(LRESULT(0))
            }
            WM_QUERYENDSESSION => Some(LRESULT(1)),
            WM_ENDSESSION => {
                self.save_now();
                self.save_settings();
                self.flush_clipboard();
                // Windows shuts down or signs out: what Hihu took from it goes
                // back now (its banners, its volume and brightness bar), as Quit does.
                if wp.0 != 0 && self.selftest.is_none() {
                    self.banners.set(&Default::default());
                    if self.st.settings.hud_hide_windows_brightness {
                        services::osd::restore();
                    }
                }
                Some(LRESULT(0))
            }
            WM_TIMECHANGE => {
                self.catch_up();
                None
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                self.refresh_monitor();
                None
            }
            _ => None,
        }
    }

    pub(super) fn on_timer(&mut self, id: usize) {
        self.st.now = clock::mono();
        match id {
            TIMER_HOVER => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_HOVER);
                }
                if !self.hovering || self.expanded || self.grab.is_some() {
                    self.hover_arm = None;
                } else if self.mode == Mode::Notice && self.st.notice.as_ref().is_some_and(|n| n.inline.is_some()) {
                    // A notice with an inline pill stays put under a resting
                    // pointer so the pill can be clicked (a click on the rest
                    // of the notice still opens its page). The dwell stays
                    // armed: the next movement restarts it.
                } else if self.input.mouse.and_then(|p| self.hit_at(p)).is_some_and(|h| h.id == wid(activities::PRAYER_OK_ID)) {
                    // So does the prayer countdown under a pointer resting on
                    // its OK (resting on the rest of it still opens).
                } else if self.st.ui.ping_graph {
                    // And the ping under a resting pointer: its graph shows
                    // instead (a click still opens).
                } else if self.input.mouse.and_then(|p| self.hit_at(p)).is_some_and(|h| h.id == wid(pill::diorama::BALL_ID)) {
                    // And Diorama's resting pill under a pointer resting on its
                    // glass ball, which is there to be slid.
                } else {
                    self.expand();
                }
            }
            TIMER_SCREEN => self.screen_check(),
            TIMER_CLIP_EXPIRE => {
                self.st.unix = clock::unix_now();
                self.st.clip.prune(self.st.unix, self.st.settings.clipboard_keep_s);
                self.clip_schedule();
                self.request_frame();
            }
            TIMER_REST => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_REST);
                }
                // An open island clears the timer: this is a closed one.
                if std::mem::take(&mut self.rested) {
                    self.gfx.trim();
                } else {
                    self.gfx.rest();
                    self.rested = true;
                    unsafe { SetTimer(self.hwnd, TIMER_REST, REST_TRIM_MS, None) };
                }
            }
            TIMER_AGENDA => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_AGENDA);
                }
                self.agenda_remind();
            }
            TIMER_MEDIA_WAIT => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_MEDIA_WAIT);
                }
                // It lasted: it's what plays now.
                if let Some((s, _)) = self.media_wait.take() {
                    self.media_let = Some(s.app_id.clone());
                    self.on_event(AppEvent::Media(Some(s)));
                }
            }
            TIMER_OSD => {
                self.osd_looks = self.osd_looks.saturating_sub(1);
                services::osd::hide();
                if self.osd_looks == 0 {
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_OSD);
                    }
                }
            }
            TIMER_LANGUAGE => {
                self.language_looks = self.language_looks.saturating_sub(1);
                let found = services::keys::language();
                let changed = match (&found, self.keyboard_layout) {
                    (Some((hkl, _)), Some(was)) => *hkl != was,
                    _ => false,
                };
                if let Some((hkl, name)) = found {
                    self.keyboard_layout = Some(hkl);
                    if changed && self.st.settings.hud_language {
                        self.st.show_hud(HudKind::Language { name }, 1.6);
                        self.sync_fullscreen_hud();
                        self.request_frame();
                    }
                }
                if changed || self.language_looks == 0 {
                    self.language_looks = 0;
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_LANGUAGE);
                    }
                }
            }
            TIMER_MAKE_WAY => {
                // Back once the pointer left, the island opened (pushed up to
                // the top edge), or the setting went off.
                if !self.making_way || self.expanded || !self.st.settings.make_way || !self.pointer_near_rest() {
                    self.stop_making_way();
                }
            }
            TIMER_RAISE => {
                self.raises_left = self.raises_left.saturating_sub(1);
                if self.shown && !self.fullscreen_hidden {
                    self.raise_if_covered();
                } else {
                    self.raises_left = 0;
                }
                if self.raises_left == 0 {
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_RAISE);
                    }
                }
            }
            TIMER_COLLAPSE => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_COLLAPSE);
                }
                if self.free_to_collapse() {
                    self.collapse();
                }
            }
            TIMER_WAKE => unsafe {
                let _ = KillTimer(self.hwnd, TIMER_WAKE);
            },
            TIMER_SAVE => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_SAVE);
                }
                self.save_now();
            }
            TIMER_MINUTE => {
                self.schedule_minute_timer();
                // A clipboard save that failed is tried again, once a minute at most.
                if CLIP_FAILED.swap(false, Ordering::SeqCst) {
                    self.clip_saved = u64::MAX;
                    self.request_frame();
                }
            }
            TIMER_TRAY => {
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_TRAY);
                }
                self.try_add_tray();
            }
            TIMER_SELFTEST => {
                if let Some(mut t) = self.selftest.take() {
                    let done = t.step(self);
                    if let Some(code) = done {
                        unsafe {
                            let _ = KillTimer(self.hwnd, TIMER_SELFTEST);
                        }
                        self.quit(code);
                    }
                    self.selftest = Some(t);
                }
            }
            _ => {}
        }
        self.request_frame();
    }

    pub(super) fn on_menu(&mut self, cmd: tray::MenuCmd) {
        use tray::MenuCmd::*;
        let before = self.st.settings.clone();
        match cmd {
            TogglePinned => self.st.pinned = !self.st.pinned,
            ToggleLock => self.toggle_lock(),
            ShowSettings => self.show_settings(&mut Vec::new()),
            ToggleAutostart => {
                let on = crate::autostart::is_enabled();
                if let Err(e) = crate::autostart::set_enabled(!on) {
                    pwarn!("autostart toggle failed: {e}");
                }
                // The Settings page's switch follows.
                crate::autostart::report(self.sink.clone(), None);
            }
            AppleMusicToken => self.use_apple_music_token(),
            AppleMusicHelp => shell::open(APPLE_MUSIC_HELP_URL),
            AppleMusicForget => self.forget_apple_music_token(),
            Quit => {
                self.quit(0);
                return;
            }
        }
        self.settings_changed(&before);
        self.save_settings();
        self.request_frame();
    }
}

/// "on AC, battery saver off" for the log.
pub(super) fn power_note(p: &PowerState) -> String {
    let source = match (p.has_battery, p.on_ac) {
        (false, _) => "no battery, on AC",
        (true, true) => "on AC",
        (true, false) => "on battery",
    };
    format!("{source}, battery saver {}", if p.saver { "on" } else { "off" })
}
