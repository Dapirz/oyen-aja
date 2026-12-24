//! Events from the services and commands from the pages.

use super::*;
use super::helper::power_note;

const MEDIA_WAIT_MS: u32 = 5000;
/// A reminder's "10 min".
const SNOOZE_MIN: i64 = 10;
/// The closed island's ping number changes at most this often: a round
/// trip on Wi-Fi wobbles every second, and each new number is a frame.
const PING_EVERY_S: f64 = 5.0;
/// How long the inline notice pill shows its check mark (seconds).
const INLINE_DONE_S: f64 = 0.6;

impl App {
    // ------------------------------------------------------------ events

    pub fn on_event(&mut self, ev: AppEvent) {
        // While a morph runs, time each event: a slow one is a stall's cause.
        if self.motion.is_some() {
            let (kind, t0) = (ev.kind(), clock::mono());
            self.on_event_inner(ev);
            self.note_handler(kind, 0, clock::mono() - t0);
        } else {
            self.on_event_inner(ev);
        }
    }

    fn on_event_inner(&mut self, ev: AppEvent) {
        let now = clock::mono();
        self.st.now = now;
        let media_before = matches!(ev, AppEvent::Media(_) | AppEvent::MediaTimeline { .. }).then(|| self.media_snapshot());
        let draws_itself = ev.draws_itself();
        // What the Settings window shows that a service reports.
        let shown = matches!(
            ev,
            AppEvent::Autostart(_) | AppEvent::Addon { .. } | AppEvent::Located(_) | AppEvent::Notify(_)
        );
        if let Some(w) = self.settings_win.as_mut().filter(|_| shown) {
            w.view.dirty = true;
        }
        match ev {
            AppEvent::FrontWindow(h) => {
                self.front_lock(HWND(h as *mut _));
                self.screen_front(HWND(h as *mut _));
            }
            AppEvent::Camera { on, app } => {
                if self.st.settings.hud_camera {
                    self.st.show_hud(HudKind::Camera { on, app }, 2.0);
                    self.sync_fullscreen_hud();
                    self.request_frame();
                }
            }
            AppEvent::InUse { device, any } => {
                // From a watcher the app has let go of: stale, its state was
                // already reset.
                let watched = match device {
                    services::camera::Device::Camera => self.camera.is_some(),
                    services::camera::Device::Microphone => self.mic_watch.is_some(),
                };
                if !watched {
                    return;
                }
                let was = match device {
                    services::camera::Device::Camera => std::mem::replace(&mut self.st.camera_in_use, any),
                    services::camera::Device::Microphone => std::mem::replace(&mut self.st.mic_in_use, any),
                };
                if was != any {
                    pinfo!("privacy: the {device:?} is {}", if any { "in use" } else { "free" });
                    if self.st.settings.privacy_dot {
                        self.request_frame();
                    }
                }
            }
            AppEvent::MicMute { muted, start } => {
                if self.mic_muted.replace(muted).is_some_and(|was| was != muted) && !start && self.st.settings.hud_mic {
                    self.st.show_hud(HudKind::Mic { muted }, 1.6);
                    self.sync_fullscreen_hud();
                    self.request_frame();
                }
            }
            AppEvent::MicToggled(muted) => self.mic_toggled(muted),
            AppEvent::ScreenIcon(key, img) => {
                self.st.screen_icons.insert(key, img);
                self.request_frame();
            }
            AppEvent::ClipboardText(t) => {
                // One copy answers for ours: a later one of the same words is
                // the person's own.
                if self.own_clip.take().as_deref() == Some(t.as_str()) {
                    // Written by Hihu.
                } else if self.st.clipboard_on() {
                    self.st.unix = clock::unix_now();
                    self.st.clip.prune(self.st.unix, self.st.settings.clipboard_keep_s);
                    self.st.clip.push(&t, self.st.unix);
                    self.st.ui.clip_flash = None;
                    self.request_frame();
                }
            }
            AppEvent::Ping(rtt) => {
                if self.pinger.is_some() {
                    let h = &mut self.st.ping_history;
                    if h.len() >= AppState::PING_HISTORY {
                        h.pop_front();
                    }
                    h.push_back(rtt);
                    // The number is the median of the last few echoes and
                    // changes at most every few seconds (each change is a
                    // frame); lost or back shows at once, and the graph,
                    // while it shows, gets a frame for every echo.
                    let steady = AppState::ping_steady(&self.st.ping_history);
                    let now = clock::mono();
                    let flips = self.st.ping.is_none_or(|shown| shown.is_none() != steady.is_none());
                    let due = now - self.ping_shown_at >= PING_EVERY_S && AppState::ping_moves(self.st.ping, steady);
                    if flips || due || self.st.ui.ping_graph {
                        if self.st.ping != Some(steady) {
                            self.ping_shown_at = now;
                        }
                        self.st.ping = Some(steady);
                        self.request_frame();
                    }
                }
            }
            AppEvent::NetSpeed(down, up) => {
                if self.net_meter.is_some() {
                    let before = self.st.net_speed_label();
                    self.st.net_speed = Some((down, up));
                    // A frame only when what it says changed.
                    if self.st.net_speed_label() != before {
                        self.request_frame();
                    }
                }
            }
            AppEvent::Backdrop => {
                if self.glass.on_backdrop(self.hwnd, &mut self.gfx) {
                    self.request_frame();
                }
            }
            AppEvent::Media(session) => {
                // A site's sound (WhatsApp Web's ping) over a song: the song stays.
                if let (Some(song), Some(s)) = (self.st.media.as_ref(), session.as_ref()) {
                    if song.holds_over(s) {
                        // A waiting app whose own media turned into a site's
                        // sound has nothing left to take over with.
                        if self.media_wait.as_ref().is_some_and(|(w, _)| w.app_id == s.app_id) {
                            self.media_wait = None;
                            unsafe {
                                let _ = KillTimer(self.hwnd, TIMER_MEDIA_WAIT);
                            }
                        }
                        return;
                    }
                    // Another app over a playing song waits a few seconds first.
                    let other = s.app_id != song.app_id && song.is_playing() && !song.is_blip();
                    if other && self.media_let.as_deref() != Some(s.app_id.as_str()) {
                        let since = self.media_wait.as_ref().filter(|(w, _)| w.app_id == s.app_id).map_or(now, |(_, t)| *t);
                        // A newcomer restarts the wait: it has to last the full time itself.
                        if self.media_wait.as_ref().map_or(true, |(w, _)| w.app_id != s.app_id) {
                            unsafe {
                                SetTimer(self.hwnd, TIMER_MEDIA_WAIT, MEDIA_WAIT_MS, None);
                            }
                        }
                        // A repeat of the same track (new metadata, a seek) keeps the art
                        // already sent for it: the worker sends it only once.
                        let mut s = s.clone();
                        if let Some((w, _)) = self.media_wait.as_ref().filter(|(w, _)| w.track_key == s.track_key && s.art.is_none()) {
                            s.art = w.art.clone();
                            s.art_color = w.art_color;
                        }
                        self.media_wait = Some((s, since));
                        return;
                    }
                }
                // Taken, or the song came back: nothing waits any more.
                self.media_let = None;
                if self.media_wait.take().is_some() {
                    unsafe {
                        let _ = KillTimer(self.hwnd, TIMER_MEDIA_WAIT);
                    }
                }
                let prev_key = self.st.media.as_ref().map(|m| m.track_key.clone());
                match session {
                    Some(mut s) => {
                        // Keep already-decoded art if the track didn't change.
                        if s.art.is_none() {
                            if let Some(prev) = &self.st.media {
                                if prev.track_key == s.track_key {
                                    s.art = prev.art.clone();
                                    s.art_color = prev.art_color;
                                }
                            }
                        }
                        let changed = prev_key.as_deref() != Some(s.track_key.as_str());
                        if changed {
                            self.st.lyrics = LyricsState { track_key: s.track_key.clone(), status: LyricsStatus::Idle, ..Default::default() };
                            // Nobody is there (locked, display off): no requests;
                            // `lyrics_catch_up` asks once when they come back.
                            if self.st.settings.lyrics && !s.title.is_empty() && !self.session_locked && !self.display_off {
                                if let Some(svc) = self.services.as_ref() {
                                    self.st.lyrics.status = LyricsStatus::Loading;
                                    svc.request_lyrics(&s);
                                }
                            }
                        }
                        self.st.media = Some(s);
                    }
                    None => {
                        self.st.media = None;
                        self.st.lyrics = LyricsState::default();
                    }
                }
            }
            AppEvent::MediaTimeline { track_key, timeline } => {
                let mut length_came = false;
                if let Some(m) = self.st.media.as_mut() {
                    if m.track_key == track_key {
                        length_came = !m.timeline.has_duration() && timeline.has_duration();
                        m.timeline = timeline;
                    }
                }
                if length_came {
                    self.lyrics_length_came();
                }
                // The session waiting to take over keeps its own copy up to date.
                if let Some((w, _)) = self.media_wait.as_mut() {
                    if w.track_key == track_key {
                        w.timeline = timeline;
                    }
                }
            }
            AppEvent::MediaArt { track_key, art } => {
                if let Some(m) = self.st.media.as_mut() {
                    if m.track_key == track_key {
                        m.art_color = art.as_ref().map(|a| a.accent_color());
                        m.art = art.clone();
                    }
                }
                // The worker sends the art once; the waiting session must not lose it.
                if let Some((w, _)) = self.media_wait.as_mut() {
                    if w.track_key == track_key {
                        w.art_color = art.as_ref().map(|a| a.accent_color());
                        w.art = art;
                    }
                }
            }
            AppEvent::Lyrics { track_key, result } => {
                if self.st.lyrics.track_key == track_key {
                    match result {
                        crate::events::LyricsResult::Found { lyrics, source, ruby, wants_ja_readings } => {
                            self.st.lyrics.status = LyricsStatus::Found;
                            self.st.lyrics.other_note.clear();
                            self.st.lyrics.lyrics = Some(lyrics);
                            self.st.lyrics.source = source;
                            self.st.lyrics.ruby = ruby;
                            self.st.lyrics.note_content();
                            self.st.lyrics.wants_ja_readings = wants_ja_readings;
                            // The first Japanese song whose kanji went unread
                            // switches Japanese readings on, as its switch in
                            // Add-ons would: it downloads once (3.8 MB) and
                            // the song is read again with romaji. Only people
                            // who play Japanese songs get it; switched off by
                            // hand, it stays off (the Music page still offers it).
                            if poni_core::addons::ja_switches_on(&self.st.settings, wants_ja_readings) {
                                pinfo!("lyrics: a Japanese song's kanji went unread; switching Japanese readings on");
                                self.st.settings.set_addon(poni_core::addons::JAPANESE_READINGS.id, true);
                                self.st.cmd(Command::SaveSettings);
                            }
                        }
                        crate::events::LyricsResult::Instrumental => self.st.lyrics.status = LyricsStatus::Instrumental,
                        crate::events::LyricsResult::NotFound => self.st.lyrics.status = LyricsStatus::NotFound,
                        crate::events::LyricsResult::Error(e) => self.st.lyrics.status = LyricsStatus::Error(e),
                        crate::events::LyricsResult::Kept(note) => self.st.lyrics.other_note = note,
                    }
                }
            }
            AppEvent::Volume { level, muted } => {
                let first = !self.st.volume.known;
                self.st.volume = crate::state::VolumeState { level, muted, known: true };
                // Headset buttons, media keys and other apps change it too:
                // Windows' own bar stays away for those as well.
                if !first {
                    self.hide_windows_osd();
                }
                if !first && self.st.settings.hud_volume {
                    self.st.show_hud(HudKind::Volume { level, muted }, 1.6);
                    self.sync_fullscreen_hud();
                }
            }
            AppEvent::Output { id, name, headphones, by_bluetooth, old_headphones, old_active, start } => {
                self.st.output_id = id;
                if !start {
                    let playing = self.st.media.as_ref().is_some_and(|m| m.is_playing());
                    if poni_core::output::unplug_pauses(self.st.settings.pause_on_unplug, old_headphones, old_active, playing) {
                        pinfo!("audio: the headphones went away; pausing");
                        // Now, not at the next frame: the speakers are sounding.
                        if let Some(svc) = self.services.as_ref() {
                            svc.media_cmd(MediaCmd::Pause, self.st.media.as_ref().map(|m| m.app_id.clone()));
                        }
                    }
                    // One pop-up for one headset: the Bluetooth one, which
                    // comes a few seconds later or is up already.
                    let bluetooth_up = self.st.hud.as_ref().is_some_and(|h| matches!(h.kind, HudKind::Bluetooth { .. }) && h.until > self.st.now);
                    let bluetooth_says = self.st.settings.hud_bluetooth && (by_bluetooth || bluetooth_up);
                    if self.st.settings.hud_output && !name.is_empty() && !bluetooth_says {
                        self.st.show_hud(HudKind::Output { name, headphones }, 2.0);
                        self.sync_fullscreen_hud();
                    }
                }
            }
            AppEvent::Power(p) => {
                let old = self.st.power;
                self.st.power = p;
                if p.on_ac != old.on_ac || p.saver != old.saver {
                    pinfo!("power: now {}", power_note(&p));
                }
                if p.saver != old.saver {
                    self.sync_ping();
                    self.sync_net_speed();
                }
                if self.st.settings.hud_power && p.has_battery {
                    if p.on_ac != old.on_ac {
                        self.st.show_hud(HudKind::Charging { percent: p.percent, plugged: p.on_ac }, 2.2);
                    } else if !p.on_ac && ((old.percent > 20 && p.percent <= 20) || (old.percent > 10 && p.percent <= 10)) {
                        self.st.show_hud(HudKind::LowBattery { percent: p.percent }, 4.0);
                    }
                }
                // Over a full-screen app the island comes for it now, not at
                // the next frame's look (half a second of the pop-up late).
                self.sync_fullscreen_hud();
            }
            AppEvent::Bluetooth { name, connected, battery, audio } => {
                if self.st.settings.hud_bluetooth {
                    self.st.show_hud(HudKind::Bluetooth { name, connected, battery, audio }, 2.6);
                    self.sync_fullscreen_hud();
                }
            }
            AppEvent::Fullscreen(on) => {
                let was = self.locked();
                self.fullscreen_on = on;
                // A full-screen window came or went: the front may be a picked
                // app now, whatever the foreground hook said last.
                if !self.st.settings.auto_lock_apps.is_empty() {
                    self.front_recheck();
                }
                self.apply_fullscreen(clock::mono());
                self.lock_changed(was);
            }
            AppEvent::Foreground => self.start_raises(),
            AppEvent::TopWindows(places) => {
                // The self-test puts its own window under the island.
                if self.selftest.is_none() {
                    self.top_windows = places;
                    self.request_frame();
                }
            }
            AppEvent::ShelfAdd(paths) if self.expanded && self.st.page == PageKind::Script && pages::script::take_drop(&mut self.st, &paths) => {
                // A text file dropped on the Script page becomes the script.
                self.drag_hover = false;
                self.st.drag_hover = false;
                self.request_frame();
            }
            AppEvent::ShelfAdd(paths) => {
                let n = self.st.store.shelf.add_paths(&paths, self.st.unix);
                for p in &paths {
                    self.st.cmds.push(Command::LoadThumb(p.clone()));
                }
                self.st.save();
                self.st.page = PageKind::Shelf;
                self.drag_hover = false;
                self.st.drag_hover = false;
                self.expand();
                pinfo!("shelf: {n} new item(s)");
            }
            AppEvent::DragHover(on) => {
                self.drag_hover = on;
                self.st.drag_hover = on;
                if on {
                    // The Script page takes a text file; everything else goes to the Shelf.
                    if !(self.expanded && self.st.page == PageKind::Script) {
                        self.st.page = PageKind::Shelf;
                    }
                    self.expand();
                } else {
                    self.maybe_schedule_collapse();
                }
            }
            AppEvent::ShelfThumb { path, image } => {
                self.st.shelf_thumbs.insert(path, image);
            }
            AppEvent::AppleMusic(status) => self.on_apple_music(status),
            AppEvent::Autostart(on) => self.st.ui.autostart = Some(on),
            AppEvent::Addon { id, status } => {
                // A late report from before a switch-off doesn't bring it back.
                if self.st.settings.addon_on(id) || status == AddonStatus::Off {
                    self.st.addons.insert(id, status);
                }
                if id == poni_core::addons::PRAYER_TIMES.id {
                    if status == AddonStatus::Ready && self.st.settings.addon_on(id) && self.st.prayer.places.is_none() {
                        self.prayer_ready();
                    } else if status == AddonStatus::Off {
                        self.prayer_off();
                    }
                }
                // Japanese readings arrived for the song that asked for them:
                // read it again (its lyrics come from the cache).
                if id == poni_core::addons::JAPANESE_READINGS.id && status == AddonStatus::Ready && self.st.lyrics.wants_ja_readings {
                    if let (Some(svc), Some(m)) = (self.services.as_ref(), self.st.media.as_ref()) {
                        if m.track_key == self.st.lyrics.track_key {
                            pinfo!("lyrics: Japanese readings are on this PC; reading the song again");
                            svc.request_lyrics(m);
                        }
                    }
                }
            }
            AppEvent::Located(found) => self.on_located(found),
            AppEvent::Cities { file, got } => pages::prayer::cities_came(&mut self.st, file, got),
            AppEvent::Notify(ev) => self.on_notify(ev),
            AppEvent::AdzanEnded => self.adzan_ended(),
        }
        if let Some(before) = media_before {
            self.after_media_change(before, now);
        }
        if !draws_itself {
            self.request_frame();
        }
    }

    /// Run a notice's inline action in place (the island stays collapsed),
    /// then show a check mark in the pill briefly before the notice leaves.
    pub(super) fn run_inline_action(&mut self, a: InlineAction) {
        self.refresh_time();
        if a == InlineAction::Open {
            // Another app's notification: that app opens and the notice goes.
            if let Some(Notice { action: Some(NoticeAction::OpenApp(app, id)), .. }) = self.st.notice.take() {
                shell::open_notification(&app, id);
            }
            return;
        }
        if a == InlineAction::StopAdzan {
            self.adzan.stop();
            self.st.prayer.adzan = false;
        }
        if a == InlineAction::Hide {
            // Gone at once, the way a notice leaves when its time is up.
            if let Some(n) = self.st.notice.as_mut() {
                n.until = self.st.now;
            }
            return;
        }
        let st = &mut self.st;
        // Already done: the check mark is showing.
        if st.notice.as_ref().is_none_or(|n| n.icon == Icon::Check) {
            return;
        }
        if a == InlineAction::ShowAmount {
            // The sum and sender take the subtitle's place for a few seconds; the
            // pill turns into a check (activities.rs inline_done).
            let until = st.now + crate::state::SHOWN_S;
            if let Some(n) = st.notice.as_mut() {
                if let Some(text) = n.reveal.take() {
                    n.subtitle = text;
                    n.until = n.until.max(until);
                }
            }
            return;
        }
        match a {
            InlineAction::StartFocus => st.pomodoro.start(st.now),
            InlineAction::TaskDone(id) => {
                // Checked on the Tasks page meanwhile, it isn't due any more:
                // checking it again would open it, or skip its next day.
                let t = st.local;
                let now = poni_core::datetime::days_from_civil(t.year, t.month, t.day) * 1440 + i64::from(t.hour) * 60 + i64::from(t.minute);
                if st.store.tasks.tasks.iter().any(|t| t.id == id && t.reminded_by(now)) {
                    st.store.tasks.toggle(id, st.unix);
                    st.save();
                }
            }
            InlineAction::Snooze => {
                if let Some(n) = st.notice.as_ref() {
                    let t = st.local;
                    let now = poni_core::datetime::days_from_civil(t.year, t.month, t.day) * 1440 + i64::from(t.hour) * 60 + i64::from(t.minute);
                    let task = n.inline.and_then(|i| if let InlineAction::TaskDone(id) = i { Some(id) } else { None });
                    self.snoozed.push((now + SNOOZE_MIN, n.title.clone(), n.subtitle.clone(), task, self.reminded));
                }
            }
            InlineAction::ShowAmount | InlineAction::StopAdzan | InlineAction::Hide | InlineAction::Open => {}
        }
        if matches!(a, InlineAction::Snooze | InlineAction::TaskDone(_)) {
            self.agenda_schedule();
        }
        let st = &mut self.st;
        let until = st.now + INLINE_DONE_S;
        if let Some(n) = st.notice.as_mut() {
            n.icon = Icon::Check;
            n.until = until;
        }
        pinfo!("notice: inline action {a:?} done");
    }

    /// An edit started with Today's pencil ends unsaved: otherwise the next
    /// title typed there would overwrite that event or task (audit F1).
    pub(super) fn leave_today_edit(&mut self) {
        if self.st.ui.cal_editing.is_some() {
            self.st.ui.end_cal_edit();
            self.st.ui.cal_input.clear();
        }
    }

    fn set_page(&mut self, p: PageKind) {
        if p != self.st.page {
            self.leave_today_edit();
            self.st.page = p;
            // Settings is never where the island opens next time.
            if p != PageKind::Settings {
                self.st.store.last_page = p.key().to_string();
                unsafe {
                    SetTimer(self.hwnd, TIMER_SAVE, 800, None);
                }
            } else {
                crate::autostart::report(self.sink.clone(), None);
            }
            if self.text_focus {
                self.blur_text();
            }
            if p == PageKind::Notifications {
                // Looked at: the badge goes.
                self.st.recent_unseen = 0;
            }
        }
    }

    pub(super) fn run_commands(&mut self, deferred: &mut Vec<Deferred>) {
        let cmds = std::mem::take(&mut self.st.cmds);
        for c in cmds {
            match c {
                Command::ScreenIcons(list) => self.screen_icons(list),
                Command::CopyText(t) => {
                    self.own_clip = services::clipboard::set_text(self.helper, &t).then_some(t);
                }
                Command::Media(m) => {
                    if let Some(s) = self.services.as_ref() {
                        // To the player on the island, not whatever Windows follows meanwhile.
                        s.media_cmd(m.clone(), self.st.media.as_ref().map(|x| x.app_id.clone()));
                    }
                    // Optimistic UI for play/pause.
                    if m == MediaCmd::PlayPause {
                        if let Some(ms) = self.st.media.as_mut() {
                            let now = self.st.now;
                            let pos = ms.timeline.position_at(now);
                            ms.timeline.position_s = pos;
                            ms.timeline.sampled_at = now;
                            ms.timeline.playing = !ms.timeline.playing;
                            // The player's confirmation will match this, so
                            // start (or end) the pause grace period here.
                            self.st.media_paused_at = (!ms.timeline.playing).then_some(now);
                        }
                    }
                }
                Command::OpenPath(p) => shell::open(&p),
                Command::RevealPath(p) => shell::reveal(&p),
                Command::DragOut(paths) => deferred.push(Deferred::DragOut(paths)),
                Command::LoadThumb(p) => {
                    if !self.st.shelf_thumbs.contains_key(&p) {
                        self.st.shelf_thumbs.insert(p.clone(), None);
                        services::imaging::load_thumb_async(p, self.sink.clone());
                    }
                }
                Command::BlurText => self.blur_text(),
                Command::ScriptPaste => {
                    // Read here, not through the text field path: that one drops line breaks.
                    let text = services::clipboard::read_text(self.hwnd).map(|t| poni_core::script::clean(&t)).filter(|t| !t.is_empty());
                    match text {
                        Some(text) => pages::script::set_text(&mut self.st, text),
                        None => pages::script::note(&mut self.st, "Copy your script first"),
                    }
                }
                Command::SaveSettings => {
                    let before = self.applied_settings.clone();
                    self.settings_changed(&before);
                    self.save_settings();
                }
                Command::OpenSettings => self.show_settings(deferred),
                Command::SaveStore => {
                    unsafe {
                        SetTimer(self.hwnd, TIMER_SAVE, 800, None);
                    }
                    // An event added or gone: the next reminder may have moved.
                    self.agenda_schedule();
                }
                Command::SetPage(p) => self.set_page(p),
                Command::SetPinned(b) => {
                    self.st.pinned = b;
                    if !b {
                        self.maybe_schedule_collapse();
                    }
                }
                Command::Play(s) => services::sound::play(s),
                Command::OpenUrl(u) => shell::open(&u),
                Command::OtherLyrics => {
                    let m = self.st.media.clone().filter(|m| m.track_key == self.st.lyrics.track_key);
                    if let (Some(m), Some(svc)) = (m, self.services.as_ref()) {
                        // One look at a time.
                        if self.st.lyrics.other_note != pages::media::OTHER_LOOKING {
                            self.st.lyrics.other_note = pages::media::OTHER_LOOKING.into();
                            svc.other_lyrics(&m);
                        }
                    }
                }
                Command::SetAutostart(on) => {
                    self.st.ui.autostart = Some(on);
                    crate::autostart::report(self.sink.clone(), Some(on));
                }
                // The self-test's pictures use the files it seeds (none from the website).
                Command::GetCities(file) => {
                    if self.selftest.is_none() {
                        services::cities::fetch(file, self.sink.clone());
                    }
                }
                Command::Notify(c) => self.notify_cmd(c),
                Command::PickLockApps => deferred.push(Deferred::Pick(Pick::LockApps)),
                Command::PickLockKey => deferred.push(Deferred::Pick(Pick::LockKey)),
                Command::PickStartPage => deferred.push(Deferred::Pick(Pick::StartPage)),
                Command::PickMicKey => deferred.push(Deferred::Pick(Pick::MicKey)),
                Command::OpenPlayer { app_id, title } => self.open_player(&app_id, &title),
                Command::BackupExport => self.backup_export(),
                Command::BackupImport => self.backup_import(),
                Command::OpenApp(app, id) => {
                    shell::open_notification(&app, id);
                    self.collapse();
                }
                Command::Menu(c) => self.on_menu(c),
            }
        }
    }
}
