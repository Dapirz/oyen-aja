//! Music: the cover's shade, Apple Music's token, lyrics and the player.

use super::*;

/// The cover's shade eases in or out over this long (a new song's colour
/// too), so the island's black never jumps.
const TINT_S: f32 = 0.45;
/// How much of the cover's colour goes into the black at most: enough to
/// see, dark enough that white words stay as readable as on black.
const TINT_MIX: f32 = 0.24;

/// `ground` with `tint`'s share of the cover's colour (its own alpha kept:
/// Smoke stays as see-through as it is).
pub(super) fn tinted(ground: Color, tint: (Color, f32)) -> Color {
    let (c, k) = tint;
    if k <= 0.0 {
        return ground;
    }
    let k = k * TINT_MIX;
    Color::rgba(ground.r + (c.r - ground.r) * k, ground.g + (c.g - ground.g) * k, ground.b + (c.b - ground.b) * k, ground.a)
}

impl App {
    /// Ease the cover's shade toward what `mode` shows: the song's cover
    /// colour while the song is on the closed island (Classic, Smoke and
    /// Pill: Glass is the screen behind, Diorama its picture). True while it
    /// still moves, for one more frame.
    pub(super) fn step_tint(&mut self, mode: Mode, dt: f32) -> bool {
        let theme = self.st.settings.theme;
        let fits = self.st.settings.cover_tint && !matches!(theme, poni_core::settings::Theme::Glass | poni_core::settings::Theme::Diorama);
        let want = self.st.media.as_ref().and_then(|m| m.art_color).filter(|_| fits && activities::song_shows(&mode, &self.st));
        let (mut c, mut k) = self.tint;
        let step = dt / TINT_S;
        match want {
            // A new song's colour: the old one blends into it as it shows.
            Some(w) => {
                if k <= 0.0 {
                    c = w;
                } else if c != w {
                    let t = (step * 1.5).min(1.0);
                    c = Color::rgba(c.r + (w.r - c.r) * t, c.g + (w.g - c.g) * t, c.b + (w.b - c.b) * t, 1.0);
                    if (c.r - w.r).abs() + (c.g - w.g).abs() + (c.b - w.b).abs() < 0.01 {
                        c = w;
                    }
                }
                k = (k + step).min(1.0);
            }
            None => k = (k - step).max(0.0),
        }
        let moving = (c, k) != self.tint;
        self.tint = (c, k);
        moving
    }

    /// Save the Apple Music token copied from the browser (sealed with DPAPI)
    /// and take it off the clipboard.
    pub(super) fn use_apple_music_token(&mut self) {
        let text = services::clipboard::read_text(self.hwnd).unwrap_or_default();
        let Some(token) = poni_core::applemusic::clean_user_token(&text) else {
            self.st.notify(Icon::Lyrics, palette::ORANGE, "No Apple Music token copied", "Copy media-user-token first", 6.0, None);
            return;
        };
        if let Err(e) = services::secret::save(&paths::apple_music_token_path(), &token) {
            pwarn!("apple music: cannot save the token ({e})");
            self.st.notify(Icon::Lyrics, palette::ORANGE, "Couldn't save the token", "Details in hihu.log", 5.0, None);
            return;
        }
        pinfo!("apple music: token saved");
        self.st.clip.forget(&token);
        self.own_clip = Some(String::new());
        services::clipboard::set_text(self.helper, "");
        if let Some(s) = self.services.as_ref() {
            s.apple_music_token_changed();
        }
        self.refetch_lyrics();
        self.st.notify(Icon::Lyrics, palette::BLUE, "Checking the Apple Music token", "One moment", 4.0, None);
    }

    pub(super) fn forget_apple_music_token(&mut self) {
        if let Err(e) = services::secret::delete(&paths::apple_music_token_path()) {
            pwarn!("apple music: cannot remove the token ({e})");
            self.st.notify(Icon::Lyrics, palette::ORANGE, "Couldn't remove the token", "Details in hihu.log", 5.0, None);
            return;
        }
        pinfo!("apple music: token removed");
        if let Some(s) = self.services.as_ref() {
            s.apple_music_token_changed();
        }
        self.refetch_lyrics();
        self.st.notify(Icon::Lyrics, palette::BLUE, "Apple Music lyrics off", "Lyrics from LRCLIB only", 4.0, None);
    }

    pub(super) fn on_apple_music(&mut self, status: AppleMusicStatus) {
        let (color, title, subtitle) = match status {
            AppleMusicStatus::Accepted => (palette::GREEN, "Apple Music lyrics on", "LRCLIB fills in the rest"),
            AppleMusicStatus::Rejected => (palette::ORANGE, "Apple Music token not accepted", "Copy a fresh one from music.apple.com"),
            AppleMusicStatus::Unreachable => (palette::ORANGE, "Can't reach Apple Music", "Token saved; trying again later"),
            AppleMusicStatus::NoAccess => (palette::ORANGE, "No lyrics from Apple Music", "They need an Apple Music subscription"),
        };
        self.st.notify(Icon::Lyrics, color, title, subtitle, 6.0, None);
    }

    /// Someone is back (unlock, display on): ask for the lyrics of a track
    /// that changed while nobody was there. Nothing else sets Idle with a
    /// title and the setting on, so one request per track at most.
    pub(super) fn lyrics_catch_up(&mut self) {
        if !self.st.settings.lyrics || self.session_locked || self.display_off {
            return;
        }
        let Some(m) = self.st.media.clone().filter(|m| !m.title.is_empty()) else { return };
        if self.st.lyrics.track_key != m.track_key || self.st.lyrics.status != LyricsStatus::Idle {
            return;
        }
        if let Some(svc) = self.services.as_ref() {
            self.st.lyrics.status = LyricsStatus::Loading;
            svc.request_lyrics(&m);
        }
    }

    /// The player reported the song's length after the lyrics were asked for
    /// (it said 0 first): the LRCLIB timing check ran without it, so synced
    /// lyrics may be showing for a different recording. Ask once more per
    /// track; the entry is cached, so this is a read, and a "Wrong lyrics?"
    /// pick stays what it is. Apple Music and unsynced lyrics need no check.
    pub(super) fn lyrics_length_came(&mut self) {
        if !self.st.settings.lyrics || self.session_locked || self.display_off {
            return;
        }
        let Some(m) = self.st.media.clone() else { return };
        let l = &self.st.lyrics;
        let synced = l.lyrics.as_ref().is_some_and(|x| x.synced);
        if l.track_key != m.track_key || l.status != LyricsStatus::Found || l.source != crate::services::lyrics::SOURCE || !synced || l.dur_rechecked {
            return;
        }
        if let Some(svc) = self.services.as_ref() {
            self.st.lyrics.dur_rechecked = true;
            svc.request_lyrics(&m);
        }
    }

    /// Look up the current track's lyrics again (the sources changed).
    fn refetch_lyrics(&mut self) {
        if !self.st.settings.lyrics {
            return;
        }
        let Some(m) = self.st.media.clone().filter(|m| !m.title.is_empty()) else { return };
        if let Some(svc) = self.services.as_ref() {
            self.st.lyrics = LyricsState { track_key: m.track_key.clone(), status: LyricsStatus::Loading, ..Default::default() };
            svc.request_lyrics(&m);
        }
    }

    /// (player, track, playing) of the current media session.
    pub(super) fn media_snapshot(&self) -> Option<(String, String, bool)> {
        self.st.media.as_ref().map(|m| (m.app_id.clone(), m.track_key.clone(), m.is_playing()))
    }

    /// Track the pause grace period and the title peek after a media update.
    pub(super) fn after_media_change(&mut self, before: Option<(String, String, bool)>, now: f64) {
        let Some(m) = self.st.media.as_ref() else {
            self.st.media_paused_at = None;
            return;
        };
        let playing = m.is_playing();
        let same_player = before.as_ref().is_some_and(|b| b.0 == m.app_id);
        let new_track = before.as_ref().is_none_or(|b| b.1 != m.track_key);
        if playing {
            self.st.media_paused_at = None;
        } else if !same_player {
            // A different (or first) session that isn't playing: no grace.
            self.st.media_paused_at = None;
        } else if before.as_ref().is_some_and(|b| b.2) {
            // Playing -> paused: the pill lingers for a while.
            self.st.media_paused_at = Some(now);
        }
        // A new track starting while collapsed: show its title for a moment.
        if playing && new_track && !self.expanded {
            self.st.ui.peek_until = now + 3.0;
        }
    }

    /// The Music page's cover was clicked: the playing app comes to the front
    /// and the island closes. An app with no window (in the tray) is started
    /// the way Start would, only when the Apps folder knows its id; else
    /// nothing happens.
    pub(super) fn open_player(&mut self, app_id: &str, title: &str) {
        if let Some(w) = crate::player::window(app_id, title) {
            crate::player::bring_up(w);
        } else if shell::app_known(app_id) {
            shell::open_notification(app_id, 0);
        } else {
            pinfo!("media: no window to open for {app_id}");
            return;
        }
        self.collapse();
    }
}
