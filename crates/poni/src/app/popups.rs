//! What the pop-ups and the closed island's extras need: keys, Windows' own
//! pop-up, the microphone, ping, net speed and the Script page's reading.

use super::*;

const LANGUAGE_WAIT_MS: u32 = 300;
/// Looks after the keys before giving up (Windows can take a moment).
const LANGUAGE_LOOKS: u8 = 3;
const OSD_EVERY_MS: u32 = 120;
const OSD_LOOKS: u8 = 8;

impl App {
    /// The ping's graph shows once the pointer at `p` comes onto the ping
    /// on the closed island, and stays while it's still on the island (the
    /// island grows with it, so the ping may move from under the pointer).
    pub(super) fn sync_ping_graph(&mut self, p: Option<Point>) {
        let on_ping = p.and_then(|p| self.hit_at(p)).is_some_and(|h| h.id == wid(activities::PING_ID));
        let on = !self.expanded && self.st.ping_on() && p.is_some() && (on_ping || self.st.ui.ping_graph);
        if on != self.st.ui.ping_graph {
            self.st.ui.ping_graph = on;
            self.request_frame();
        }
    }

    /// The mute combination is Hihu's while Settings > Pop-ups says so.
    pub(super) fn sync_mic_hotkey(&mut self) {
        let want = self.st.settings.mic_shortcut.then_some(self.st.settings.mic_key);
        if want.is_none() {
            self.mic_hotkey_failed = false;
        }
        if want == self.mic_hotkey {
            return;
        }
        unsafe {
            if self.mic_hotkey.take().is_some() {
                let _ = UnregisterHotKey(self.helper, HOTKEY_MIC);
            }
            if let Some(k) = want {
                let mut mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                if k.shift() {
                    mods |= MOD_SHIFT;
                }
                match RegisterHotKey(self.helper, HOTKEY_MIC, mods, k.vk()) {
                    Ok(()) => {
                        self.mic_hotkey = Some(k);
                        if std::mem::take(&mut self.mic_hotkey_failed) {
                            pinfo!("mic: {} is Hihu's now", k.label());
                        }
                    }
                    Err(e) => {
                        if !std::mem::replace(&mut self.mic_hotkey_failed, true) {
                            pwarn!("mic: {} is taken by another app ({e})", k.label());
                        }
                    }
                }
            }
        }
    }

    /// As [`Self::retry_lock_hotkey`].
    pub(super) fn retry_mic_hotkey(&mut self) {
        if self.st.settings.mic_shortcut && self.mic_hotkey.is_none() && self.selftest.is_none() {
            self.sync_mic_hotkey();
        }
    }

    /// The mute shortcut was pressed: the audio thread does it and answers
    /// with `AppEvent::MicToggled`; without that thread it is done here.
    pub(super) fn toggle_mic(&mut self) {
        if !self.services.as_ref().is_some_and(|s| s.toggle_mic()) {
            let muted = services::audio::toggle_mic();
            self.mic_toggled(muted);
        }
    }

    /// What the mute shortcut did, shown even with the microphone pop-up off:
    /// someone who pressed it has to know. The watcher reports the same change
    /// too; its pop-up is this one, so there is never a second.
    pub(super) fn mic_toggled(&mut self, muted: Option<bool>) {
        let kind = match muted {
            Some(muted) => {
                self.mic_muted = Some(muted);
                HudKind::Mic { muted }
            }
            None => HudKind::NoMic,
        };
        self.st.show_hud(kind, 1.6);
        self.sync_fullscreen_hud();
        self.request_frame();
    }

    /// Alt+Shift+S belongs to Poni only while the Script page can read.
    pub(super) fn set_script_hotkey(&mut self, on: bool) {
        if on == self.script_hotkey {
            return;
        }
        unsafe {
            if on {
                match RegisterHotKey(self.helper, HOTKEY_SCRIPT, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, u32::from(b'S')) {
                    Ok(()) => self.script_hotkey = true,
                    Err(e) => pwarn!("script: Alt+Shift+S is taken ({e})"),
                }
            } else {
                let _ = UnregisterHotKey(self.helper, HOTKEY_SCRIPT);
                self.script_hotkey = false;
            }
        }
    }

    /// The Script page: a reading pauses while its page isn't on screen, the
    /// island may close once nothing holds it, and the shortcut is Poni's
    /// only while there's a script to read on the page.
    pub(super) fn script_tick(&mut self) {
        let shown = self.expanded && self.st.page == PageKind::Script && !self.session_locked && !self.display_off && !self.fullscreen_hidden;
        self.script_shown = shown;
        if !shown && self.st.script.playing() {
            self.st.script.pause(self.st.now);
        }
        let held = self.st.script_holds_island();
        if self.script_held && !held {
            self.maybe_schedule_collapse();
        }
        self.script_held = held;
        let can_read = self.st.page == PageKind::Script && !self.st.store.script.is_empty() && (self.expanded || self.st.script.active);
        self.set_script_hotkey(can_read && self.selftest.is_none());
    }

    /// The Ping add-on pings while it's on and someone can see the island
    /// (not while the session is locked, the display is off or a full-screen
    /// app hides the island) and battery saver is off; otherwise
    /// its thread goes, and the island shows no time until the next echo.
    pub(super) fn sync_ping(&mut self) {
        let want = self.st.ping_on() && self.network_addons_run();
        if want && self.pinger.is_none() {
            match services::ping::Pinger::start(self.sink.clone()) {
                Ok(p) => {
                    pinfo!("ping: pinging 8.8.8.8 every second");
                    self.pinger = Some(p);
                }
                Err(e) => pwarn!("ping: no thread to ping on: {e}"),
            }
        } else if !want && self.pinger.take().is_some() {
            pinfo!("ping: stopped");
            self.st.ping = None;
            self.st.ping_history.clear();
            self.request_frame();
        }
    }

    /// What Ping and Net speed need besides being switched on: someone can
    /// see the island (the session isn't locked, the display is on, no
    /// full-screen app has hidden it) and battery saver is off.
    fn network_addons_run(&self) -> bool {
        !self.session_locked && !self.display_off && !self.fullscreen_hidden && !self.st.power.saver && self.selftest.is_none()
    }

    /// The Net speed add-on's thread runs while it's on and someone can
    /// see the island, as the ping's does.
    pub(super) fn sync_net_speed(&mut self) {
        let want = self.st.net_speed_on() && self.network_addons_run();
        if want && self.net_meter.is_none() {
            match services::netspeed::NetMeter::start(self.sink.clone()) {
                Ok(m) => {
                    pinfo!("netspeed: reading the adapters every second");
                    self.net_meter = Some(m);
                }
                Err(e) => pwarn!("netspeed: no thread to read on: {e}"),
            }
        } else if !want && self.net_meter.take().is_some() {
            pinfo!("netspeed: stopped");
            self.st.net_speed = None;
            self.request_frame();
        }
    }

    /// Out of screen shares and recordings while the Script page shows, and
    /// until the island has closed over it.
    pub(super) fn sync_script_capture(&mut self, on: bool) {
        if on == self.script_excluded {
            return;
        }
        self.script_excluded = on;
        if !on {
            window::exclude_from_capture(self.hwnd, window::CaptureOwner::Script, false);
            return;
        }
        let ok = window::windows_build().is_some_and(|b| b >= crate::glass::EXCLUDE_FROM_CAPTURE_BUILD)
            && window::exclude_from_capture(self.hwnd, window::CaptureOwner::Script, true);
        if self.st.script_hidden != Some(ok) {
            pinfo!("script: {}", if ok { "left out of screen capture" } else { "Windows can't leave the island out of screen capture" });
        }
        self.st.script_hidden = Some(ok);
    }

    /// Windows' brightness pop-up out of sight, now and a few times in the
    /// second after, while the island shows brightness and it's set to.
    pub(super) fn hide_windows_osd(&mut self) {
        let s = &self.st.settings;
        if !((s.hud_brightness || s.hud_volume) && s.hud_hide_windows_brightness) || self.selftest.is_some() {
            return;
        }
        services::osd::hide();
        self.osd_looks = OSD_LOOKS;
        unsafe {
            SetTimer(self.hwnd, TIMER_OSD, OSD_EVERY_MS, None);
        }
    }

    /// The keyboard hook for the pop-ups' keys: there while one of them is
    /// on; the camera's watcher, while its pop-up or the privacy dot is;
    /// the microphone's, while the dot is.
    pub(super) fn sync_keys(&mut self) {
        use services::camera::{Camera, Device};
        let (cam, mic) = (self.st.settings.hud_camera || self.st.settings.privacy_dot, self.st.settings.privacy_dot);
        if cam != self.camera.is_some() {
            self.camera = if cam { Camera::start(self.sink.clone(), Device::Camera) } else { None };
            self.st.camera_in_use = false;
        }
        if mic != self.mic_watch.is_some() {
            self.mic_watch = if mic { Camera::start(self.sink.clone(), Device::Microphone) } else { None };
            self.st.mic_in_use = false;
        }
        let s = &self.st.settings;
        // Without its own volume pop-up the island leaves the keys, and the
        // pop-up, to Windows.
        services::keys::set(self.helper, s.hud_volume && s.hud_volume_keys, s.hud_locks, s.hud_language);
        if s.hud_language && self.keyboard_layout.is_none() {
            self.keyboard_layout = services::keys::language().map(|l| l.0);
        }
    }

    /// A key from the hook: a volume key to act on, a lock key just
    /// pressed (`on`: on now), or a language switch to look at in a moment.
    pub(super) fn on_key(&mut self, vk: usize, on: bool) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CAPITAL, VK_NUMLOCK, VK_SCROLL};
        if vk == services::keys::LANGUAGE {
            // The island's window: its timers are the ones the app hears.
            self.language_looks = LANGUAGE_LOOKS;
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_LANGUAGE, LANGUAGE_WAIT_MS, None);
            }
            return;
        }
        let key = match vk as u16 {
            v if v == VK_CAPITAL.0 => "Caps Lock",
            v if v == VK_NUMLOCK.0 => "Num Lock",
            v if v == VK_SCROLL.0 => "Scroll Lock",
            v => {
                match self.services.as_ref() {
                    Some(s) => s.volume_key(v),
                    None => services::audio::volume_key(v),
                }
                return;
            }
        };
        if self.st.settings.hud_locks {
            self.st.show_hud(HudKind::Lock { key, on }, 1.2);
            self.sync_fullscreen_hud();
            self.request_frame();
        }
    }
}
