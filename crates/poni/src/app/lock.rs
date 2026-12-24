//! Full-screen apps and the island lock: by hand, by its shortcut or by itself.

use super::*;

/// A picked app back in front this soon after it left keeps Ctrl+Alt+I's
/// unlock: an overlay or an IME took the front for a moment.
const UNLOCK_GRACE_S: f64 = 2.0;

impl App {
    /// Over a full-screen app the island hides when the setting says Hide.
    /// Then nothing covers the app, and Windows sends its frames straight to
    /// the screen.
    fn fullscreen_hides(&self) -> bool {
        let s = &self.st.settings;
        // A pop-up shows over it for its moment, when set to.
        let hud = s.hud_over_fullscreen && self.st.hud.is_some();
        self.fullscreen_on && s.hide_in_fullscreen && !hud
    }

    /// A pop-up came or went while a full-screen app is in front: the
    /// island shows for it, then hides again.
    pub(super) fn sync_fullscreen_hud(&mut self) {
        if self.fullscreen_on && self.fullscreen_hides() != self.fullscreen_hidden {
            self.apply_fullscreen(self.st.now);
        }
    }

    /// Shows or hides the island for what is in front now.
    pub(super) fn apply_fullscreen(&mut self, now: f64) {
        let hide = self.fullscreen_hides();
        if hide != self.fullscreen_hidden {
            self.fullscreen_hidden = hide;
            // Ping and Net speed rest while the island is hidden.
            self.sync_ping();
            self.sync_net_speed();
            // Hidden with no pop-ups over it: the volume keys go to Windows, whose flyout shows.
            services::keys::set_passing(hide && !self.st.settings.hud_over_fullscreen);
            unsafe {
                let _ = ShowWindow(self.hwnd, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            self.gfx.set_shown(!hide);
            if hide {
                self.collapse();
                self.cancel_hover();
                unsafe {
                    let _ = KillTimer(self.hwnd, TIMER_COLLAPSE);
                }
                self.hovering = false;
                self.input.mouse = None;
            }
            pinfo!("fullscreen app {}: island {}", if self.fullscreen_on { "in front" } else { "gone" }, if hide { "hidden" } else { "shown" });
            // Notices held back wait for the full-screen app to leave.
            if !hide && !self.fullscreen_on {
                self.show_held_notice(now);
            }
        }
        if !hide {
            // A borderless game or a browser in F11 may have taken the
            // top of the topmost band, and an island shown again after
            // a full-screen app is not raised by showing it.
            self.start_raises();
        }
    }

    /// The lock combination is Hihu's while Settings > Island says so.
    pub(super) fn sync_lock_hotkey(&mut self) {
        let want = self.st.settings.lock_shortcut.then_some(self.st.settings.lock_key);
        if want.is_none() {
            self.lock_hotkey_failed = false;
        }
        if want == self.lock_hotkey {
            return;
        }
        unsafe {
            if self.lock_hotkey.take().is_some() {
                let _ = UnregisterHotKey(self.helper, HOTKEY_LOCK);
            }
            if let Some(k) = want {
                let mut mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                if k.shift() {
                    mods |= MOD_SHIFT;
                }
                match RegisterHotKey(self.helper, HOTKEY_LOCK, mods, k.vk()) {
                    Ok(()) => {
                        self.lock_hotkey = Some(k);
                        if std::mem::take(&mut self.lock_hotkey_failed) {
                            pinfo!("lock: {} is Hihu's now", k.label());
                        }
                    }
                    Err(e) => {
                        if !std::mem::replace(&mut self.lock_hotkey_failed, true) {
                            pwarn!("lock: {} is taken by another app ({e})", k.label());
                        }
                    }
                }
            }
        }
    }

    /// Another try for the lock combination when it was taken at start: at
    /// moments that happen anyway (the island opens, Settings opens), never
    /// on a timer.
    pub(super) fn retry_lock_hotkey(&mut self) {
        if self.st.settings.lock_shortcut && self.lock_hotkey.is_none() && self.selftest.is_none() {
            self.sync_lock_hotkey();
        }
    }

    /// Lock the island or unlock it. Locked, it closes, doesn't open on the
    /// pointer, and its hit mask is empty, so every click goes to what's
    /// under it; a pop-up says which, over a full-screen app too.
    pub(super) fn toggle_lock(&mut self) {
        let was = self.locked();
        if self.auto_lock_on() {
            // Locked by itself: unlocked until that app leaves; unlocked so,
            // locked again.
            self.island_locked = false;
            self.auto_unlocked = was;
            self.unlocked_app = if was && self.front_locks { self.front_key.clone() } else { String::new() };
            self.unlock_left = None;
        } else {
            self.island_locked = !was;
        }
        let locked = self.locked();
        if locked {
            self.st.pinned = false;
            self.cancel_hover();
            self.collapse();
        }
        pinfo!("island: {}", if locked { "locked" } else { "unlocked" });
        self.st.show_hud(HudKind::Lock { key: "Island lock", on: locked }, 1.4);
        self.sync_fullscreen_hud();
        self.request_frame();
    }

    /// The island locks by itself now: a full-screen app is in front (Lock
    /// in full-screen apps), or one of the picked apps (Lock in these apps).
    fn auto_lock_on(&self) -> bool {
        self.auto_lock_under(&self.st.settings)
    }

    fn auto_lock_under(&self, s: &Settings) -> bool {
        (s.auto_lock_fullscreen && self.fullscreen_on) || self.front_locks
    }

    /// [`Self::locked`] as it was under settings `s` (the ones from before a
    /// change), with what's in front now.
    pub(super) fn locked_under(&self, s: &Settings) -> bool {
        self.island_locked || (self.auto_lock_under(s) && !self.auto_unlocked)
    }

    /// The island is locked: by Ctrl+Alt+I or the tray, or by itself
    /// ([`Self::auto_lock_on`]) unless Ctrl+Alt+I unlocked it there.
    pub(super) fn locked(&self) -> bool {
        self.island_locked || (self.auto_lock_on() && !self.auto_unlocked)
    }

    /// After what locks the island by itself changed (`was`: locked before):
    /// Ctrl+Alt+I's unlock ends with the app it was for, and a newly locked
    /// island closes and lets clicks through, quietly (no pop-up over a game).
    pub(super) fn lock_changed(&mut self, was: bool) {
        if !self.auto_lock_on() {
            self.auto_unlocked = false;
        }
        let now = self.locked();
        if now == was {
            return;
        }
        if now {
            self.st.pinned = false;
            self.cancel_hover();
            self.collapse();
        }
        pinfo!("island: {} by itself", if now { "locked" } else { "unlocked" });
        self.request_frame();
    }

    /// Another window came to the front: whether it's one of the apps that
    /// lock the island. Hihu's own windows (the island, Settings) change
    /// nothing.
    pub(super) fn front_lock(&mut self, hwnd: HWND) {
        if self.st.settings.auto_lock_apps.is_empty() {
            return;
        }
        let Some(hit) = self.front_hit(hwnd) else { return };
        let was = self.locked();
        if hit != self.front_locks {
            let now = clock::mono();
            if !hit && self.auto_unlocked && self.front_locks {
                self.unlock_left = Some((self.unlocked_app.clone(), now));
            }
            self.front_locks = hit;
            self.note_front();
            // A picked app left: Ctrl+Alt+I's unlock was for it...
            self.auto_unlocked &= hit;
            // ...unless it is back a moment later.
            if hit {
                if let Some((app, at)) = self.unlock_left.take() {
                    if app == self.front_key && now - at < UNLOCK_GRACE_S {
                        self.auto_unlocked = true;
                    }
                }
            }
        } else if hit && self.auto_unlocked && !self.unlocked_app.is_empty() && self.front_key != self.unlocked_app {
            // Another picked app: the unlock was for the one before.
            self.auto_unlocked = false;
        } else {
            return;
        }
        self.lock_changed(was);
    }

    /// Whether window `hwnd` is one of the picked apps; None for Hihu's own
    /// windows, which change nothing. An app that can't be identified
    /// counts as not picked.
    fn front_hit(&mut self, hwnd: HWND) -> Option<bool> {
        use crate::screentime::Key;
        let own = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
        match crate::screentime::key_of(hwnd, own) {
            Key::Skip => None,
            Key::Unknown => {
                self.front_key.clear();
                Some(false)
            }
            Key::App(k) => {
                let hit = self.st.settings.auto_lock_apps.iter().any(|a| a.key == k);
                self.front_key = k;
                Some(hit)
            }
        }
    }

    /// The picked apps changed (still some): judge what's in front again
    /// now, so unchecking the app in front unlocks and checking it locks.
    /// With Hihu's own window in front (Settings), the last app that was.
    pub(super) fn front_recheck(&mut self) {
        let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        let before = self.front_locks;
        self.front_locks = match self.front_hit(fg) {
            Some(hit) => hit,
            None => !self.front_key.is_empty() && self.st.settings.auto_lock_apps.iter().any(|a| a.key == self.front_key),
        };
        // Ctrl+Alt+I's unlock is left alone here: under a full-screen app
        // that isn't picked `front_locks` is false, and clearing it would
        // lock the island again at the next pointer or event.
        // `lock_changed` ends it once nothing locks.
        if self.front_locks != before {
            self.note_front();
        }
    }

    /// Log which app in front turned the lock in picked apps on or off, so a
    /// lock that doesn't come can be traced to the app Hihu saw.
    fn note_front(&self) {
        let app = if self.front_key.is_empty() { "an app that can't be identified" } else { self.front_key.as_str() };
        pinfo!("lock in apps: {} ({app} in front)", if self.front_locks { "on" } else { "off" });
    }

    /// The foreground hook says which window came to the front while
    /// Screen time counts or an app is picked to lock the island.
    pub(super) fn sync_front_reports(&self) {
        services::fullscreen::report_foreground(self.screen.is_some() || !self.st.settings.auto_lock_apps.is_empty());
    }
}
