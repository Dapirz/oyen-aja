//! Prayer times: the place, the countdown, the adzan and the iqomah.

use super::*;

/// How long a prayer's or an iqomah's notice shows (as long as the adzan
/// plays when its recording does), as the other pop-ups: a few seconds.
const PRAYER_NOTICE_S: f64 = 10.0;

impl App {
    // ------------------------------------------------------------ prayer times

    /// Prayer times' files are in place: read its places, settle the place,
    /// and ask where the PC is when following the location.
    pub(super) fn prayer_ready(&mut self) {
        let a = &poni_core::addons::PRAYER_TIMES;
        let path = paths::addons_dir().join(a.id).join(a.tag).join("places.json");
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| PlaceList::parse(&t)) {
            Ok(list) => {
                pinfo!("prayer: {} places", list.places.len());
                self.st.prayer.places = Some(std::sync::Arc::new(list));
            }
            Err(e) => {
                pwarn!("prayer: can't read the places ({e})");
                return;
            }
        }
        self.resolve_prayer_place();
        if self.st.settings.prayer.follow_location {
            self.locate();
        }
    }

    /// Prayer times switched off: nothing plays, nothing is kept.
    pub(super) fn prayer_off(&mut self) {
        self.adzan.stop();
        self.st.prayer = PrayerState::default();
    }

    /// The place the times are for: the chosen one, or until there is one,
    /// the one the PC's time zone suggests. A place from the world list is
    /// kept as it is once settled; at start it comes from the lines settings
    /// keep of it (nothing online).
    pub(super) fn resolve_prayer_place(&mut self) {
        let Some(list) = self.st.prayer.places.clone() else { return };
        let chosen = match self.st.settings.prayer.place.as_deref() {
            Some(id) if self.st.prayer.place.as_ref().is_some_and(|p| p.id == id) => self.st.prayer.place.clone(),
            Some(id) => poni_core::prayer::find(&list, self.st.settings.prayer.world_place.as_deref(), id),
            None => None,
        };
        let suggested = chosen.is_none();
        let place = chosen.or_else(|| poni_core::prayer::suggested_place_id(self.utc_offset_min()).and_then(|id| list.find(id)).cloned());
        let changed = place.as_ref().map(|p| &p.id) != self.st.prayer.place.as_ref().map(|p| &p.id);
        self.st.prayer.place = place;
        self.st.prayer.suggested = suggested;
        if changed {
            pinfo!("prayer: times for {}", self.st.prayer.place.as_ref().map_or("no place", |p| p.id.as_str()));
            // A new place: prayer times that passed there don't ring now.
            self.st.prayer.handled_until = Some(self.st.prayer_now());
        }
    }

    /// The PC's UTC offset in minutes, from its clock.
    fn utc_offset_min(&self) -> i32 {
        let l = &self.st.local;
        let local = poni_core::datetime::days_from_civil(l.year, l.month, l.day) * 86_400 + l.hour as i64 * 3600 + l.minute as i64 * 60 + l.second as i64;
        (((local - self.st.unix) as f64 / 900.0).round() * 15.0) as i32
    }

    /// Ask Windows where the PC is (the answer: `AppEvent::Located`).
    pub(super) fn locate(&mut self) {
        if self.st.prayer.locate == Locate::Asking || self.selftest.is_some() {
            return;
        }
        self.st.prayer.locate = Locate::Asking;
        self.st.prayer.located_at = Some(self.st.unix);
        services::location::locate(self.sink.clone());
    }

    /// The nearest listed place becomes the place, while following the
    /// location (`pages::prayer::located`). The point is saved only with
    /// Exact location on.
    pub(super) fn on_located(&mut self, found: services::location::Located) {
        use services::location::Located;
        match found {
            Located::Denied => self.st.prayer.locate = Locate::Denied,
            Located::Unknown => self.st.prayer.locate = Locate::Unknown,
            // Kemenag's places, or the world's cities around it (looked up online).
            Located::At(lat, lng, metres) => pages::prayer::located(&mut self.st, lat, lng, metres),
        }
    }

    /// Each frame (and each minute): the prayer times that just came, and
    /// asking where the PC is again every 3 hours while following it.
    pub(super) fn prayer_tick(&mut self) {
        if !self.st.prayer_on() {
            return;
        }
        if self.st.settings.prayer.follow_location && self.st.prayer.located_at.is_none_or(|t| (self.st.unix - t).abs() >= 3 * 3600) {
            self.locate();
        }
        let Some(site) = self.st.prayer_site() else { return };
        let now = self.st.prayer_now();
        let Some(from) = self.st.prayer.handled_until else {
            self.st.prayer.handled_until = Some(now);
            return;
        };
        // The PC's clock was ahead and is right again: what's looked at goes on
        // from now, not once the clock reaches the old time.
        if now < from - 600 {
            self.st.prayer.handled_until = Some(now);
            return;
        }
        // Prayer times fall on whole minutes, so nothing can come between two
        // moments in the same minute: the schedule is looked at once a
        // minute, not every second the frame clock runs (audit I1).
        if now.div_euclid(60) <= from.div_euclid(60) {
            return;
        }
        self.st.prayer.handled_until = Some(now);
        for m in poni_core::prayer::prayers_between(&site, from, now) {
            match poni_core::prayer::due(m.at, now) {
                Due::Ring => self.prayer_moment(m, true),
                Due::Quiet => self.prayer_moment(m, false),
                Due::Skip => {}
            }
        }
        // Each iqomah as its countdown ends, as a prayer's time does.
        for (m, at) in poni_core::prayer::iqomahs_between(&site, from, now, &self.st.settings.prayer.iqomah_wait()) {
            match poni_core::prayer::due(at, now) {
                Due::Ring => self.iqomah_moment(m, at, true),
                Due::Quiet => self.iqomah_moment(m, at, false),
                Due::Skip => {}
            }
        }
        // Sunrise and the minutes before it: whole minutes too, so the minute
        // timer is the only wake they need.
        for (at, sunrise) in poni_core::prayer::syuruq_between(&site, from, now, self.st.settings.prayer.syuruq_before()) {
            match poni_core::prayer::due(at, now) {
                Due::Ring => self.syuruq_moment(at, sunrise, true),
                Due::Quiet => self.syuruq_moment(at, sunrise, false),
                Due::Skip => {}
            }
        }
    }

    /// Syuruq's reminder: Subuh ends soon (`at` before `sunrise`) or now. The
    /// soft chime only, never the adzan; quiet as an iqomah is.
    fn syuruq_moment(&mut self, at: i64, sunrise: i64, ring: bool) {
        let Some(site) = self.st.prayer_site() else { return };
        // Seen late, the minutes are those really left; none once the sun is up.
        let left = poni_core::prayer::minutes_until(self.st.prayer_now(), sunrise);
        if at < sunrise && left <= 0 {
            return;
        }
        let place = self.st.prayer.place.as_ref().map_or(String::new(), |p| p.label.clone());
        let quiet = !ring || self.fullscreen_hidden || self.st.settings.prayer.sound == PrayerSound::Silent;
        if !quiet {
            self.st.cmd(Command::Play(crate::commands::Sound::Chime));
        }
        let time = format!("{} \u{b7} {place}", site.hhmm(sunrise));
        let (title, subtitle) = if at < sunrise { (format!("Subuh ends in {left} min"), format!("Syuruq {time}")) } else { ("Syuruq".to_string(), time) };
        self.st.notify(Icon::Sun, self.st.accent, title, subtitle, PRAYER_NOTICE_S, Some(NoticeAction::OpenPage(PageKind::Prayer)));
        self.st.ui.glow_until = self.st.now + activities::GLOW_S;
        pinfo!("prayer: syuruq {}{}", site.hhmm(sunrise), if quiet { ", quietly" } else { "" });
    }

    /// An iqomah's time came (its countdown ended): the island says so with
    /// the tone, whichever sound the prayers have (the adzan isn't played
    /// again), unless that's Silent. Quiet when it's late or a full-screen app
    /// hides the island. A short iqomah can end while the adzan recording still
    /// plays: then it only goes in the log, so the tone doesn't play over the
    /// recording and its notice keeps the Stop button.
    fn iqomah_moment(&mut self, m: PrayerMoment, at: i64, ring: bool) {
        let Some(site) = self.st.prayer_site() else { return };
        if self.st.prayer.adzan {
            pinfo!("prayer: iqomah {} at {}, left unannounced while the adzan plays", m.prayer.name(), site.hhmm(at));
            return;
        }
        let place = self.st.prayer.place.as_ref().map_or(String::new(), |p| p.label.clone());
        let quiet = !ring || self.fullscreen_hidden || self.st.settings.prayer.sound == PrayerSound::Silent;
        if !quiet {
            self.st.cmd(Command::Play(crate::commands::Sound::Chime));
        }
        let title = pages::prayer::iqomah_title(m.prayer);
        let subtitle = format!("{} \u{b7} {place}", site.hhmm(at));
        self.st.notify(Icon::Moon, self.st.accent, title, subtitle, PRAYER_NOTICE_S, Some(NoticeAction::OpenPage(PageKind::Prayer)));
        self.st.ui.glow_until = self.st.now + activities::GLOW_S;
        pinfo!("prayer: iqomah {} at {}{}", m.prayer.name(), site.hhmm(at), if quiet { ", quietly" } else { "" });
    }

    /// A prayer's time came: the island says so and plays the chosen sound.
    /// Quiet when it's late (after a sleep) or a full-screen app hides the island.
    fn prayer_moment(&mut self, m: PrayerMoment, ring: bool) {
        let Some(site) = self.st.prayer_site() else { return };
        let place = self.st.prayer.place.as_ref().map_or(String::new(), |p| p.label.clone());
        let quiet = !ring || self.fullscreen_hidden;
        let sound = if quiet { PrayerSound::Silent } else { self.st.settings.prayer.sound };
        let mut adzan = false;
        match sound {
            // The recording isn't Subuh's adzan (no "ash-shalatu khairum minan naum"): Subuh gets the tone.
            PrayerSound::Adzan if m.prayer != Prayer::Subuh => {
                adzan = self.play_adzan();
                if !adzan {
                    self.st.cmd(Command::Play(crate::commands::Sound::Chime));
                }
            }
            PrayerSound::Adzan | PrayerSound::Tone => self.st.cmd(Command::Play(crate::commands::Sound::Chime)),
            PrayerSound::Silent => {}
        }
        let title = pages::prayer::moment_title(m.prayer);
        let subtitle = format!("{} \u{b7} {place}", site.hhmm(m.at));
        // While the adzan plays its notice stays, with its Stop (the notice
        // goes 4 s after it ends: `adzan_ended`).
        let secs = if adzan { 200.0 } else { PRAYER_NOTICE_S };
        self.st.notify(Icon::Moon, self.st.accent, title, subtitle, secs, Some(NoticeAction::OpenPage(PageKind::Prayer)));
        self.st.ui.glow_until = self.st.now + activities::GLOW_S;
        if adzan {
            self.st.set_notice_inline(InlineAction::StopAdzan);
            self.st.prayer.adzan_notice = self.st.notice.clone();
        }
        pinfo!("prayer: {} at {}{}", m.prayer.name(), site.hhmm(m.at), if quiet { ", quietly" } else { "" });
    }

    /// Start the adzan; music that plays pauses (and stays paused).
    fn play_adzan(&mut self) -> bool {
        let a = &poni_core::addons::PRAYER_TIMES;
        let path = paths::addons_dir().join(a.id).join(a.tag).join("adzan.m4a");
        match self.adzan.play(&path, &self.sink) {
            Ok(()) => {
                self.st.prayer.adzan = true;
                if self.st.settings.prayer.pause_music && self.st.media.as_ref().is_some_and(|m| m.is_playing()) {
                    self.st.media_cmd(MediaCmd::PlayPause);
                }
                true
            }
            Err(e) => {
                pwarn!("prayer: the adzan didn't play ({e}); the tone instead");
                false
            }
        }
    }

    /// OK on the countdown before a prayer: the closed island goes back to
    /// what it would show (the song and its sung line) until the prayer's
    /// time. Its moment still comes then: `prayer_tick` doesn't look at the
    /// countdown.
    pub(super) fn prayer_countdown_ok(&mut self) {
        self.refresh_time();
        if let (Some(m), Some(site)) = (self.st.prayer_countdown_ok(), self.st.prayer_site()) {
            pinfo!("prayer: countdown put away until {} at {}", m.prayer.name(), site.hhmm(m.at));
        }
    }

    pub(super) fn adzan_ended(&mut self) {
        self.adzan.stop();
        self.st.prayer.adzan = false;
        // The notice leaves soon after the adzan.
        let soon = self.st.now + 4.0;
        if let Some(n) = self.st.notice.as_mut().filter(|n| n.inline == Some(InlineAction::StopAdzan)) {
            n.until = n.until.min(soon);
        }
    }
}
