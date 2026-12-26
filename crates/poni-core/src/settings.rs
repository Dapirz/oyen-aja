//! User settings, stored as JSON next to the data store.

use crate::pomodoro::PomodoroConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdleStyle {
    /// Small pill with a clock and battery ring.
    Clock,
    /// Small blank pill (like a MacBook notch).
    Minimal,
    /// A friendly pair of blinking eyes.
    Eyes,
    /// Nothing visible until the cursor reaches the top edge.
    Hidden,
    /// A wider pill like a status bar: the date and time, the volume and
    /// the battery (the Pill theme; the other themes show the clock).
    Status,
}

/// How the island looks. Pages and live activities work the same in every theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// The plain black island. Files from before the fork dropped the Oyen
    /// theme (`"oyen"`) open as Classic.
    #[default]
    #[serde(alias = "oyen")]
    Classic,
    /// Smoke: Classic's island in translucent black, what's behind it
    /// showing through, with its own music layout (the art, the time and
    /// the bars over the line being sung and the song's progress).
    Smoke,
    /// Liquid glass: the island bends, frosts and tints what's under it.
    Glass,
    /// Pill: the island floats a little below the top edge as a black
    /// capsule, with its own layouts: the time and battery at rest, the song
    /// while music plays, a rounded card when it opens.
    Pill,
    /// Diorama: the Pill theme's floating island, and at rest a small
    /// window onto a pixel-art place that keeps the day's hours: a house, a
    /// tree, the sun and the moon on their way across, and a glass ball
    /// that rolls from the house to the tree when night falls
    /// (`crates/studio-diorama`). Everything else is Pill's.
    Diorama,
}

/// The keys that lock the island (Settings > Island). All hold Ctrl and Alt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LockKey {
    #[serde(rename = "ctrl_alt_shift_i")]
    CtrlAltShiftI,
    #[serde(rename = "ctrl_alt_shift_l")]
    CtrlAltShiftL,
    #[serde(rename = "ctrl_alt_f12")]
    CtrlAltF12,
    /// Ctrl+Alt+I, and what a value this version doesn't know reads as
    /// (`other` has to be the last variant).
    #[default]
    #[serde(other, rename = "ctrl_alt_i")]
    CtrlAltI,
}

impl LockKey {
    pub const ALL: [LockKey; 4] = [LockKey::CtrlAltI, LockKey::CtrlAltShiftI, LockKey::CtrlAltShiftL, LockKey::CtrlAltF12];

    /// As written on screen.
    pub fn label(self) -> &'static str {
        match self {
            LockKey::CtrlAltI => "Ctrl+Alt+I",
            LockKey::CtrlAltShiftI => "Ctrl+Alt+Shift+I",
            LockKey::CtrlAltShiftL => "Ctrl+Alt+Shift+L",
            LockKey::CtrlAltF12 => "Ctrl+Alt+F12",
        }
    }

    /// Whether Shift is held with Ctrl and Alt.
    pub fn shift(self) -> bool {
        matches!(self, LockKey::CtrlAltShiftI | LockKey::CtrlAltShiftL)
    }

    /// The Windows virtual-key code of the last key.
    pub fn vk(self) -> u32 {
        match self {
            LockKey::CtrlAltI | LockKey::CtrlAltShiftI => 0x49,
            LockKey::CtrlAltShiftL => 0x4C,
            LockKey::CtrlAltF12 => 0x7B,
        }
    }
}

/// The keys that mute the microphone (Settings > Pop-ups). All hold Ctrl and
/// Alt, and none is one the island's lock or the script reader can take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MicKey {
    #[serde(rename = "ctrl_alt_shift_m")]
    CtrlAltShiftM,
    #[serde(rename = "ctrl_alt_f11")]
    CtrlAltF11,
    /// Ctrl+Alt+M, and what a value this version doesn't know reads as
    /// (`other` has to be the last variant).
    #[default]
    #[serde(other, rename = "ctrl_alt_m")]
    CtrlAltM,
}

impl MicKey {
    pub const ALL: [MicKey; 3] = [MicKey::CtrlAltM, MicKey::CtrlAltShiftM, MicKey::CtrlAltF11];

    /// As written on screen.
    pub fn label(self) -> &'static str {
        match self {
            MicKey::CtrlAltM => "Ctrl+Alt+M",
            MicKey::CtrlAltShiftM => "Ctrl+Alt+Shift+M",
            MicKey::CtrlAltF11 => "Ctrl+Alt+F11",
        }
    }

    /// Whether Shift is held with Ctrl and Alt.
    pub fn shift(self) -> bool {
        self == MicKey::CtrlAltShiftM
    }

    /// The Windows virtual-key code of the last key.
    pub fn vk(self) -> u32 {
        match self {
            MicKey::CtrlAltM | MicKey::CtrlAltShiftM => 0x4D,
            MicKey::CtrlAltF11 => 0x7A,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorChoice {
    Primary,
    /// The monitor under the cursor when Poni starts.
    Cursor,
}

/// Bumped when defaults change in a way existing files should pick up.
pub const SETTINGS_VERSION: u32 = 7;

fn version_zero() -> u32 {
    0
}

/// An app that locks the island while it's in front (Settings > Island >
/// Lock in these apps): its program's file name, lowercase ("game.exe"),
/// and the name it gives itself, for the menu.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LockApp {
    pub key: String,
    pub name: String,
}

/// How many audio outputs keep a lyrics shift of their own.
pub const DEVICE_OFFSETS: usize = 16;

/// One audio output's lyrics shift (`Settings::lyrics_device_offsets`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceOffset {
    /// Windows' endpoint id.
    pub id: String,
    pub ms: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Missing in files written before versioning (treated as 0).
    #[serde(default = "version_zero")]
    pub settings_version: u32,
    pub theme: Theme,
    pub idle_style: IdleStyle,
    pub use_24h: bool,
    /// Delay before hover expands the island.
    pub hover_delay_ms: u32,
    /// Grace period after the cursor leaves before collapsing (0 = the
    /// island starts closing on the next frame).
    pub collapse_delay_ms: u32,
    /// Width of the expanded island in DIPs (bigger = roomier pages).
    pub expanded_width: f32,
    pub hide_in_fullscreen: bool,
    /// Step aside over maximized windows: the resting island turned into the
    /// Hidden look's invisible strip while an app window reached the top of
    /// the screen under it. 0.2.4 and 0.2.5 did it by default and it read as
    /// the island vanishing, so it's gone from the menu and Settings and
    /// always off (`sanitized`); the Hidden idle look is the way to keep the
    /// top edge clear. The key stays so files from those versions still load.
    pub step_aside: bool,
    pub monitor: MonitorChoice,
    /// Where the island sits along the top edge once dragged there: its
    /// centre as a share of the monitor's width (0 the left edge, 1 the
    /// right), kept on screen ([`crate::spot`]). None: the middle.
    pub island_x: Option<f32>,
    /// Pressing the closed island and moving sideways doesn't drag it: it
    /// stays where it is (a game's clicks near the top edge moved it). The
    /// Position row in Settings still moves it.
    pub lock_position: bool,
    /// Ctrl+Alt+I locks the island and unlocks it: locked, it doesn't open
    /// and every click goes through it (a game's clicks near the top edge).
    pub lock_shortcut: bool,
    /// The combination that shortcut is (Ctrl+Alt+I unless picked).
    #[serde(default)]
    pub lock_key: LockKey,
    /// The island locks by itself while a full-screen app (a game, a
    /// video) is in front, and unlocks when it leaves.
    pub auto_lock_fullscreen: bool,
    /// The island locks by itself while one of these apps is in front,
    /// full-screen or not (a game in a borderless window).
    pub auto_lock_apps: Vec<LockApp>,
    /// The closed island's size, everything on it with it, in percent of
    /// its own (80..=150). The open island keeps `expanded_width`.
    pub island_scale_pct: u32,
    /// How opaque the Smoke theme's black is while the island is closed,
    /// in percent (30..=95). Open, it is at least 82 % so pages read.
    pub smoke_opacity_pct: u32,
    /// Make way for the pointer: the closed island steps aside (flat into
    /// the top edge, see-through to clicks) when the pointer comes onto it,
    /// so a browser's tabs under it can be clicked, and opens only when the
    /// pointer is pushed up to the top edge. Back once the pointer leaves.
    pub make_way: bool,
    pub show_media_activity: bool,
    /// Frames a second for the closed island while music plays (the
    /// equalizer, the sung line): 0 = every refresh of the display, else the
    /// nearest whole share of its rate (60 on a 144 Hz display is every
    /// second refresh, 72 fps). Lower costs less CPU. 15..=240 when not 0.
    pub music_fps: u32,
    /// The Smoke theme's closed music island shows how far the song has
    /// played along its bottom.
    pub music_progress: bool,
    /// The closed music island in two rows (art, the time and the bars over
    /// the line being sung) in Classic, Smoke and Glass; off, one row.
    pub music_two_rows: bool,
    /// The closed island takes a dark shade of the song's cover while the
    /// song shows on it (Classic, Smoke, Pill).
    pub cover_tint: bool,
    /// The time in the middle of the two-row music island.
    pub music_clock: bool,
    /// The Clipboard add-on: how many entries it keeps (pinned ones aside,
    /// 5..=500) and for how long (seconds; None: until removed or pushed out).
    pub clipboard_max: u32,
    pub clipboard_keep_s: Option<u32>,
    /// Today's calendar: the Hijri months on it; Ramadan mode (Imsak and
    /// Berbuka on the countdown, the fasting days on the calendar); the
    /// Tasks add-on's tasks due on a day. All off: the red dates, their
    /// countdown and your events only.
    pub cal_hijri: bool,
    pub ramadan_mode: bool,
    pub cal_tasks: bool,
    /// A song without synced lyrics keeps its title on the closed island
    /// for as long as it plays (true), or shows it only for the moment a
    /// new track starts (false). Where the theme shows the song there
    /// (Smoke, Pill); Classic only ever shows it for that moment.
    pub song_title_stays: bool,
    /// How long (seconds) the closed island keeps showing a paused song
    /// before it rests as if nothing played: 0 at once, `None` for as long
    /// as the song stays paused. At most an hour.
    pub paused_linger_s: Option<u32>,
    /// Pause the song when the headphones it plays through go away, so it
    /// doesn't carry on through the speakers.
    pub pause_on_unplug: bool,
    /// The sung line on the closed island: its size (DIPs, 11..=18; 13 is
    /// the body text's) and whether it's bold (semibold) or regular.
    pub lyrics_size: u32,
    pub lyrics_bold: bool,
    pub lyrics: bool,
    /// Romanized "pronunciation" line under Japanese, Korean and Chinese lyrics.
    pub lyrics_pronunciation: bool,
    /// Shift synced lyrics: positive shows each line earlier (ms).
    pub lyrics_offset_ms: i32,
    /// A further shift for one audio output (some headphones lag), added to
    /// `lyrics_offset_ms` while Windows plays through it. Changed last, kept
    /// last; at most [`DEVICE_OFFSETS`], none at zero.
    pub lyrics_device_offsets: Vec<DeviceOffset>,
    pub hud_volume: bool,
    pub hud_power: bool,
    pub hud_bluetooth: bool,
    /// A pop-up naming the audio output when Windows switches to another.
    pub hud_output: bool,
    /// The volume keys change the volume through the island (2 % a press),
    /// so Windows' own volume flyout stays away.
    pub hud_volume_keys: bool,
    /// Pop-ups for Caps Lock, Num Lock and Scroll Lock, the keyboard's
    /// language when it switches, and the screen's brightness.
    pub hud_locks: bool,
    pub hud_language: bool,
    pub hud_brightness: bool,
    /// A pop-up when the microphone is muted or back on.
    pub hud_mic: bool,
    /// A global shortcut mutes the default microphone and unmutes it (off
    /// unless switched on: other apps lose the combination).
    pub mic_shortcut: bool,
    /// The combination that shortcut is (Ctrl+Alt+M unless picked).
    pub mic_key: MicKey,
    /// A pop-up when an app turns the camera on, and when it goes off.
    pub hud_camera: bool,
    /// A dot on the closed island while an app uses the camera (green) or
    /// the microphone (orange), as a phone shows.
    pub privacy_dot: bool,
    /// The closed island opens only when clicked, not when the pointer
    /// rests on it (as Poni does).
    pub open_on_click: bool,
    /// While the island hides for a full-screen game or video, its pop-ups
    /// still show for their moment (and the volume keys stay taken over).
    pub hud_over_fullscreen: bool,
    /// Windows' own brightness pop-up is kept out of sight while the
    /// island shows brightness (experimental: Windows' window for it).
    pub hud_hide_windows_brightness: bool,
    pub sounds: bool,
    /// The island shows in screenshots, screen recordings and screen
    /// sharing. Off, Windows leaves it out (as it always does while the
    /// Glass theme or the Script page needs it out).
    pub show_in_capture: bool,
    /// Page shown first when expanding ("media", "today", "shelf", "tasks", "focus").
    pub start_page: String,
    /// Remember the last page instead of `start_page`.
    pub remember_page: bool,
    /// Tabs taken off the header's row in Settings, by page key: Music,
    /// Today, Shelf, Tasks and Focus can go, and Notifications, which is off
    /// while its key is here. Keys this version doesn't know are kept, so a
    /// newer Studio's choices survive a save.
    pub hidden_tabs: Vec<String>,
    /// The tab row's order, as arranged in Settings > Tabs (page keys);
    /// pages not in it follow in their own order. Empty: the app's order.
    pub tab_order: Vec<String>,
    pub pomodoro: PomodoroConfig,
    /// Add-ons switched on, by id (`poni_core::addons`). Ids this version
    /// doesn't know are kept, so a newer Poni's choices survive a save.
    pub addons: BTreeMap<String, bool>,
    /// The Prayer times add-on's choices.
    pub prayer: PrayerSettings,
    /// Notifications' choices: which apps the island shows, and
    /// whether who it's from and the message show at once.
    pub notifications: crate::notifications::NotificationSettings,
}

/// What plays when a prayer's time comes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrayerSound {
    /// The adzan recording (Subuh plays the tone: the recording isn't Subuh's adzan).
    Adzan,
    /// A short system tone.
    #[default]
    Tone,
    Silent,
}

/// Whose prayer times and Hijri dates the add-on follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrayerFollow {
    /// Kemenag RI: its times, and the government's Hijri calendar (MABIMS, isbat).
    #[default]
    Kemenag,
    /// Muhammadiyah: Majelis Tarjih's times (Subuh at 18°) for Indonesian
    /// places, and the Kalender Hijriah Global Tunggal (KHGT) everywhere.
    Muhammadiyah,
}

impl PrayerFollow {
    pub fn calendar(self) -> crate::hijri::Calendar {
        match self {
            PrayerFollow::Kemenag => crate::hijri::Calendar::Kemenag,
            PrayerFollow::Muhammadiyah => crate::hijri::Calendar::Khgt,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrayerSettings {
    /// The place the times are for: its id in the add-on's place list, or
    /// "w:lat,lng" for a city abroad. None until one is found or picked.
    pub place: Option<String>,
    /// That city abroad as its own few lines (`prayer::World::excerpt`): its
    /// name, country, point and clock, so its times need nothing online.
    pub world_place: Option<String>,
    /// Let Windows' location pick the nearest place, and pick again when the
    /// PC moves. Picking a place by hand turns this off.
    pub follow_location: bool,
    /// Work the times out at the person's own point (`point`) instead of the
    /// place's reference point. The name, clock, method and angles stay the
    /// place's either way.
    pub exact: bool,
    /// That point (latitude, longitude, degrees). It belongs to the chosen
    /// `place`: a place taken without a point clears it. Kept while `exact`
    /// is off, so switching it on again brings it back.
    #[serde(deserialize_with = "point_or_none")]
    pub point: Option<(f64, f64)>,
    pub sound: PrayerSound,
    /// Minutes before each prayer the island counts down (0 = no countdown).
    pub remind_before_min: u32,
    /// Minutes from each prayer's adzan to its iqomah, counted down on the
    /// closed island, in `prayer::Prayer::ALL`'s order (0 = none).
    pub iqomah_min: [u32; 5],
    /// Count down to Dzuhur's iqomah on Fridays too (off: Jumat has none).
    pub iqomah_friday: bool,
    /// Say when Subuh's time ends, at sunrise (Syuruq).
    pub syuruq: bool,
    /// And this many minutes before it (0 = only at sunrise).
    pub syuruq_before_min: u32,
    /// Pause music that is playing when the adzan starts (it stays paused).
    pub pause_music: bool,
    /// Kemenag's times and calendar, or Muhammadiyah's.
    pub follow: PrayerFollow,
}

/// A `point` that isn't two numbers reads as none, so the rest of the prayer
/// settings stay (the lenient loader would put all of them back).
fn point_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<(f64, f64)>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(match value.as_array().map(Vec::as_slice) {
        Some([lat, lng]) => lat.as_f64().zip(lng.as_f64()),
        _ => None,
    })
}

impl PrayerSettings {
    /// The person's own point while Exact location is on, if it is one.
    pub fn exact_point(&self) -> Option<(f64, f64)> {
        self.point.filter(|&(lat, lng)| self.exact && crate::prayer::world::on_earth(lat, lng))
    }

    /// Each prayer's wait for its iqomah, as `prayer` counts it.
    pub fn iqomah_wait(&self) -> crate::prayer::IqomahWait {
        crate::prayer::IqomahWait { minutes: self.iqomah_min, friday: self.iqomah_friday }
    }

    /// Syuruq's minutes before sunrise, None while the reminder is off.
    pub fn syuruq_before(&self) -> Option<u32> {
        self.syuruq.then_some(self.syuruq_before_min)
    }
}

impl Default for PrayerSettings {
    fn default() -> Self {
        Self {
            place: None,
            world_place: None,
            follow_location: true,
            exact: false,
            point: None,
            sound: PrayerSound::Tone,
            remind_before_min: 10,
            iqomah_min: [10; 5],
            iqomah_friday: false,
            syuruq: false,
            syuruq_before_min: 10,
            pause_music: true,
            follow: PrayerFollow::Kemenag,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            settings_version: SETTINGS_VERSION,
            theme: Theme::Classic,
            idle_style: IdleStyle::Clock,
            use_24h: true,
            hover_delay_ms: 220,
            collapse_delay_ms: 0,
            expanded_width: 620.0,
            hide_in_fullscreen: true,
            step_aside: false,
            monitor: MonitorChoice::Primary,
            island_x: None,
            lock_position: false,
            lock_shortcut: true,
            lock_key: LockKey::default(),
            auto_lock_fullscreen: false,
            auto_lock_apps: Vec::new(),
            island_scale_pct: 100,
            smoke_opacity_pct: 55,
            make_way: false,
            show_media_activity: true,
            music_fps: 60,
            music_progress: true,
            music_two_rows: true,
            cover_tint: true,
            music_clock: true,
            clipboard_max: 25,
            clipboard_keep_s: Some(86_400),
            cal_hijri: false,
            ramadan_mode: false,
            cal_tasks: false,
            song_title_stays: true,
            paused_linger_s: Some(30),
            pause_on_unplug: true,
            lyrics_size: 13,
            lyrics_bold: true,
            lyrics: true,
            lyrics_pronunciation: true,
            lyrics_offset_ms: 0,
            lyrics_device_offsets: Vec::new(),
            hud_volume: true,
            hud_power: true,
            hud_bluetooth: true,
            hud_output: true,
            hud_volume_keys: true,
            hud_locks: true,
            hud_language: true,
            hud_brightness: true,
            hud_mic: true,
            mic_shortcut: false,
            mic_key: MicKey::default(),
            hud_camera: true,
            privacy_dot: false,
            open_on_click: false,
            hud_over_fullscreen: true,
            hud_hide_windows_brightness: true,
            sounds: true,
            show_in_capture: true,
            start_page: "media".into(),
            remember_page: true,
            hidden_tabs: Vec::new(),
            tab_order: Vec::new(),
            pomodoro: PomodoroConfig::default(),
            addons: BTreeMap::new(),
            prayer: PrayerSettings::default(),
            notifications: crate::notifications::NotificationSettings::default(),
        }
    }
}

impl Settings {
    /// Is the add-on `id` switched on?
    pub fn addon_on(&self, id: &str) -> bool {
        self.addons.get(id).copied().unwrap_or_else(|| crate::addons::Addon::find(id).is_some_and(|a| a.on_by_default))
    }

    pub fn set_addon(&mut self, id: &str, on: bool) {
        self.addons.insert(id.to_string(), on);
    }

    /// Has the person never switched the add-on `id` on or off? An add-on
    /// that switches itself on when first needed (Japanese readings) does so
    /// only then: one switched off by hand stays off.
    pub fn addon_unset(&self, id: &str) -> bool {
        !self.addons.contains_key(id)
    }

    /// The lyrics shift kept for the audio output `id` (ms, 0: none).
    pub fn device_offset_ms(&self, id: &str) -> i32 {
        self.lyrics_device_offsets.iter().find(|d| d.id == id).map_or(0, |d| d.ms)
    }

    /// Keeps `ms` for the output `id`; zero forgets it, and past
    /// [`DEVICE_OFFSETS`] the one changed longest ago goes.
    pub fn set_device_offset_ms(&mut self, id: &str, ms: i32) {
        let list = &mut self.lyrics_device_offsets;
        list.retain(|d| d.id != id);
        if ms != 0 && !id.is_empty() {
            list.push(DeviceOffset { id: id.to_string(), ms: ms.clamp(-5000, 5000) });
        }
        let over = list.len().saturating_sub(DEVICE_OFFSETS);
        list.drain(..over);
    }

    /// Clamp values a user may have hand-edited into nonsense.
    pub fn sanitized(mut self) -> Self {
        // Only untouched old defaults move.
        // v2: hover opens after a 220 ms dwell (140 ms caught pointers on
        // their way to browser tabs).
        if self.settings_version < 2 && self.hover_delay_ms == 140 {
            self.hover_delay_ms = 220;
        }
        // v3: the island closes as soon as the pointer leaves it (the old
        // 380 ms grace read as lag; coming back while it closes reopens it).
        if self.settings_version < 3 && self.collapse_delay_ms == 380 {
            self.collapse_delay_ms = 0;
        }
        // v4: Clipboard history became an add-on, off by default (it left the
        // app after 0.2.8, and its old `clipboard_history` key is dropped on
        // the next save). A Clipboard start page opens Music.
        if self.settings_version < 4 && self.start_page == "clipboard" {
            self.start_page = "media".into();
        }
        // v5: Notifications left the add-ons (it's on wherever Windows lets the
        // copy read notifications, and its chip in Settings' tabs row switches
        // it off). One switched off by hand as an add-on stays off, as a hidden
        // tab. Its old key stays in the file, unread, as keys this version
        // doesn't know do.
        if self.settings_version < 5 && self.addons.get("notifications") == Some(&false) && !self.hidden_tabs.iter().any(|k| k == "notifications") {
            self.hidden_tabs.push("notifications".into());
        }
        // v6: Tasks, Focus and Notifications became add-ons (built in, on by
        // default), so every feature switch is on the Add-ons page. A tab
        // hidden before is that add-on switched off.
        if self.settings_version < 6 {
            // The old add-on key (before 0.2.24), unread since: only the
            // hidden tab says Notifications is off.
            self.addons.remove("notifications");
            for key in ["tasks", "focus", "notifications"] {
                if let Some(i) = self.hidden_tabs.iter().position(|k| k == key) {
                    self.hidden_tabs.remove(i);
                    self.addons.insert(key.to_string(), false);
                }
            }
        }
        // v7: Clipboard history is an add-on again (off by default). Files
        // from the 0.2.7/0.2.8 add-on may still say "clipboard": that key
        // went unread since and doesn't switch it on.
        if self.settings_version < 7 {
            self.addons.remove("clipboard");
        }
        self.settings_version = self.settings_version.max(SETTINGS_VERSION);
        // Step aside is no longer offered: the island stays over maximized windows.
        self.step_aside = false;
        self.hover_delay_ms = self.hover_delay_ms.min(2000);
        self.lyrics_offset_ms = self.lyrics_offset_ms.clamp(-5000, 5000);
        for d in &mut self.lyrics_device_offsets {
            d.ms = d.ms.clamp(-5000, 5000);
        }
        self.lyrics_device_offsets.retain(|d| d.ms != 0 && !d.id.is_empty());
        let over = self.lyrics_device_offsets.len().saturating_sub(DEVICE_OFFSETS);
        self.lyrics_device_offsets.drain(..over);
        self.lyrics_size = self.lyrics_size.clamp(11, 18);
        self.clipboard_max = self.clipboard_max.clamp(5, 500);
        self.clipboard_keep_s = self.clipboard_keep_s.map(|s| s.clamp(60, 365 * 86_400));
        self.island_scale_pct = self.island_scale_pct.clamp(80, 150);
        self.smoke_opacity_pct = self.smoke_opacity_pct.clamp(30, 95);
        self.paused_linger_s = self.paused_linger_s.map(|s| s.min(3600));
        if self.music_fps != 0 {
            self.music_fps = self.music_fps.clamp(15, 240);
        }
        self.collapse_delay_ms = self.collapse_delay_ms.min(5000);
        if !self.expanded_width.is_finite() {
            self.expanded_width = 620.0;
        }
        self.expanded_width = self.expanded_width.clamp(480.0, 900.0);
        self.island_x = self.island_x.filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 1.0));
        let p = &mut self.pomodoro;
        p.focus_min = p.focus_min.clamp(1, 180);
        p.short_break_min = p.short_break_min.clamp(1, 60);
        p.long_break_min = p.long_break_min.clamp(1, 120);
        p.long_every = p.long_every.min(12);
        self.prayer.remind_before_min = self.prayer.remind_before_min.min(60);
        // The point goes with its place, and only one on the Earth is one.
        if self.prayer.place.is_none() || self.prayer.point.is_some_and(|(lat, lng)| !crate::prayer::world::on_earth(lat, lng)) {
            self.prayer.point = None;
        }
        self.prayer.syuruq_before_min = self.prayer.syuruq_before_min.min(60);
        for m in &mut self.prayer.iqomah_min {
            *m = (*m).min(60);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_audio_output_keeps_its_own_lyrics_shift() {
        let mut s = Settings::default();
        assert_eq!(s.device_offset_ms("a"), 0);
        s.set_device_offset_ms("a", -200);
        s.set_device_offset_ms("b", 9000);
        assert_eq!((s.device_offset_ms("a"), s.device_offset_ms("b"), s.device_offset_ms("c")), (-200, 5000, 0));
        // Back to zero, or with no output known: nothing is kept.
        s.set_device_offset_ms("a", 0);
        s.set_device_offset_ms("", 100);
        assert_eq!(s.lyrics_device_offsets.len(), 1);
        // The one changed longest ago makes room.
        for i in 0..DEVICE_OFFSETS {
            s.set_device_offset_ms(&format!("d{i}"), 100);
        }
        assert_eq!((s.lyrics_device_offsets.len(), s.device_offset_ms("b"), s.device_offset_ms("d0")), (DEVICE_OFFSETS, 0, 100));
        // A hand-edited file is put in order.
        let s: Settings = serde_json::from_str(r#"{"lyrics_device_offsets":[{"id":"a","ms":0},{"id":"b","ms":-90000},{"ms":5}]}"#).unwrap();
        let s = s.sanitized();
        assert_eq!(s.lyrics_device_offsets, vec![DeviceOffset { id: "b".into(), ms: -5000 }]);
        assert!(s.hud_output && s.pause_on_unplug);
    }

    #[test]
    fn the_mic_shortcut_is_off_and_never_a_lock_combination() {
        let old: Settings = serde_json::from_str(r#"{"hud_mic":true}"#).unwrap();
        assert!(!old.mic_shortcut);
        assert_eq!(old.mic_key, MicKey::CtrlAltM);
        for k in MicKey::ALL {
            let back: MicKey = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
            assert_eq!(back, k);
            // Windows gives a combination to one registration only.
            assert!(LockKey::ALL.iter().all(|l| (l.shift(), l.vk()) != (k.shift(), k.vk())), "{}", k.label());
            // Alt+Shift+S is the script reader's; these all hold Ctrl.
            assert!(k.label().starts_with("Ctrl+Alt+"));
        }
        let odd: Settings = serde_json::from_str(r#"{"mic_key":"win_m"}"#).unwrap();
        assert_eq!(odd.mic_key, MicKey::CtrlAltM);
    }

    #[test]
    fn partial_json_fills_defaults() {
        // An old file's "water" block (from the old Water page) is ignored.
        let s: Settings = serde_json::from_str(r#"{"idle_style":"eyes","water":{"goal_ml":1500}}"#).unwrap();
        assert_eq!(s.idle_style, IdleStyle::Eyes);
        assert_eq!(s.pomodoro.focus_min, 25);
    }

    #[test]
    fn lock_key_defaults_round_trips_and_ignores_unknown() {
        let old: Settings = serde_json::from_str(r#"{"lock_shortcut":true}"#).unwrap();
        assert_eq!(old.lock_key, LockKey::CtrlAltI);
        for k in LockKey::ALL {
            let mut s = Settings::default();
            s.lock_key = k;
            let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(back.lock_key, k);
        }
        let odd: Settings = serde_json::from_str(r#"{"lock_key":"ctrl_win_q"}"#).unwrap();
        assert_eq!(odd.lock_key, LockKey::CtrlAltI);
        assert_eq!(LockKey::CtrlAltF12.label(), "Ctrl+Alt+F12");
    }

    #[test]
    fn addons_are_off_until_switched_on_and_unknown_ones_survive() {
        let mut s = Settings::default();
        assert!(!s.addon_on("sholat"));
        s.set_addon("sholat", true);
        assert!(s.addon_on("sholat"));
        // A newer Poni's add-on stays in the file when this one saves it.
        let s: Settings = serde_json::from_str(r#"{"addons":{"sholat":true,"future":true}}"#).unwrap();
        assert!(s.addon_on("sholat"));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.addon_on("future"));
        // Files from before add-ons have none on.
        let old: Settings = serde_json::from_str(r#"{"settings_version":3}"#).unwrap();
        assert!(old.addons.is_empty());
    }

    #[test]
    fn an_addon_switched_off_by_hand_is_no_longer_unset() {
        let mut s = Settings::default();
        assert!(s.addon_unset("ja"));
        s.set_addon("ja", true);
        assert!(!s.addon_unset("ja"));
        s.set_addon("ja", false);
        assert!(!s.addon_unset("ja"), "off by hand: the person's word, kept");
        assert!(!s.addon_on("ja"));
        // It survives a save and a load.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!back.addon_unset("ja"));
    }

    #[test]
    fn prayer_defaults_follow_location_with_a_tone_ten_minutes_before() {
        let p = Settings::default().prayer;
        assert_eq!((p.place, p.follow_location, p.sound, p.remind_before_min, p.pause_music), (None, true, PrayerSound::Tone, 10, true));
        let s: Settings = serde_json::from_str(r#"{"prayer":{"place":"jakarta","sound":"adzan","remind_before_min":600}}"#).unwrap();
        let s = s.sanitized();
        assert_eq!((s.prayer.place.as_deref(), s.prayer.sound, s.prayer.remind_before_min), (Some("jakarta"), PrayerSound::Adzan, 60));
        assert!(s.prayer.follow_location);
        assert_eq!(s.prayer.follow, PrayerFollow::Kemenag, "settings from before the choice follow Kemenag");
        assert_eq!(s.prayer.iqomah_min, [10; 5], "settings from before iqomah wait ten minutes");
        let m: Settings = serde_json::from_str(r#"{"prayer":{"follow":"muhammadiyah"}}"#).unwrap();
        assert_eq!(m.prayer.follow, PrayerFollow::Muhammadiyah);
        assert!(serde_json::to_string(&m).unwrap().contains(r#""follow":"muhammadiyah""#));
    }

    #[test]
    fn exact_location_is_off_until_switched_on_and_its_point_goes_with_the_place() {
        let p = Settings::default().prayer;
        assert_eq!((p.exact, p.point), (false, None));
        let old: Settings = serde_json::from_str(r#"{"prayer":{"place":"jakarta"}}"#).unwrap();
        assert_eq!((old.prayer.exact, old.prayer.point), (false, None), "settings from before it read as before");

        let text = r#"{"prayer":{"place":"jakarta","exact":true,"point":[-6.1754,106.8272]}}"#;
        let s: Settings = serde_json::from_str(text).unwrap();
        let s = s.sanitized();
        assert_eq!(s.prayer.exact_point(), Some((-6.1754, 106.8272)));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.prayer, s.prayer);
        // Off, the point is kept and not used.
        let mut off = s.clone();
        off.prayer.exact = false;
        assert_eq!((off.sanitized().prayer.point, back.prayer.point), (Some((-6.1754, 106.8272)), Some((-6.1754, 106.8272))));

        // A point that isn't one goes alone: the other choices stay.
        for bad in [r#""here""#, "true", "7", "[1]", "[1,2,3]", r#"["a","b"]"#, "{}", "null", "[95.0,10.0]", "[1.0,200.0]"] {
            let text = format!(r#"{{"prayer":{{"place":"jakarta","exact":true,"sound":"adzan","point":{bad}}}}}"#);
            let s: Settings = serde_json::from_str::<Settings>(&text).unwrap().sanitized();
            assert_eq!((s.prayer.point, s.prayer.exact_point()), (None, None), "{bad}");
            assert_eq!((s.prayer.place.as_deref(), s.prayer.exact, s.prayer.sound), (Some("jakarta"), true, PrayerSound::Adzan), "{bad}");
        }
        // Without a place there's nothing for a point to belong to.
        let s: Settings = serde_json::from_str(r#"{"prayer":{"exact":true,"point":[-6.1754,106.8272]}}"#).unwrap();
        assert_eq!(s.sanitized().prayer.point, None);
    }

    #[test]
    fn theme_defaults_to_classic() {
        // Files written before themes existed keep the black island.
        let s: Settings = serde_json::from_str(r#"{"idle_style":"eyes"}"#).unwrap();
        assert_eq!(s.theme, Theme::Classic);
        let s: Settings = serde_json::from_str(r#"{"theme":"oyen"}"#).unwrap();
        assert_eq!(s.theme, Theme::Classic, "the Oyen theme is gone; its files open as Classic");
        let s: Settings = serde_json::from_str(r#"{"theme":"glass"}"#).unwrap();
        assert_eq!(s.theme, Theme::Glass);
        let s: Settings = serde_json::from_str(r#"{"theme":"pill"}"#).unwrap();
        assert_eq!(s.theme, Theme::Pill);
        let s: Settings = serde_json::from_str(r#"{"theme":"diorama"}"#).unwrap();
        assert_eq!(s.theme, Theme::Diorama);
    }

    #[test]
    fn every_theme_is_written_by_its_name_and_read_back() {
        // No `_` arm: a theme added to the enum stops this compiling until
        // it has its name here, and then the loop below asks for it.
        let name = |t: Theme| match t {
            Theme::Classic => "classic",
            Theme::Smoke => "smoke",
            Theme::Glass => "glass",
            Theme::Pill => "pill",
            Theme::Diorama => "diorama",
        };
        for theme in [Theme::Classic, Theme::Smoke, Theme::Glass, Theme::Pill, Theme::Diorama] {
            let s = Settings { theme, ..Settings::default() };
            let j = serde_json::to_string(&s).unwrap();
            assert!(j.contains(&format!(r#""theme":"{}""#, name(theme))), "{theme:?}: {j}");
            let back: Settings = serde_json::from_str(&j).unwrap();
            assert_eq!(back, s, "{theme:?}");
            // It survives the clean-up a loaded file goes through.
            assert_eq!(back.sanitized().theme, theme);
        }
        // A theme this version doesn't know is not read as another one: the
        // file doesn't parse, and `store::load_json` sets it aside for its
        // backup (or the defaults), as it does a damaged file.
        assert!(serde_json::from_str::<Settings>(r#"{"theme":"snowglobe"}"#).is_err());
    }

    #[test]
    fn music_fps_defaults_to_60_and_keeps_to_its_range() {
        // Files from before the setting keep the old 60.
        let s: Settings = serde_json::from_str(r#"{"lyrics":true}"#).unwrap();
        assert_eq!(s.sanitized().music_fps, 60);
        let fps = |v: u32| Settings { music_fps: v, ..Default::default() }.sanitized().music_fps;
        assert_eq!((fps(0), fps(30), fps(5), fps(1000)), (0, 30, 15, 240));
    }

    #[test]
    fn lyric_style_and_progress_default_to_how_they_were() {
        let s: Settings = serde_json::from_str(r#"{"lyrics":true}"#).unwrap();
        let s = s.sanitized();
        assert_eq!((s.music_progress, s.lyrics_size, s.lyrics_bold), (true, 13, true));
        let big = Settings { lyrics_size: 40, ..Default::default() }.sanitized();
        assert_eq!(big.lyrics_size, 18);
    }

    #[test]
    fn a_paused_song_lingers_30_s_unless_told_otherwise() {
        let s: Settings = serde_json::from_str(r#"{"lyrics":true}"#).unwrap();
        assert_eq!(s.sanitized().paused_linger_s, Some(30));
        let keep: Settings = serde_json::from_str(r#"{"paused_linger_s":null}"#).unwrap();
        assert_eq!(keep.sanitized().paused_linger_s, None);
        let long = Settings { paused_linger_s: Some(99999), ..Default::default() }.sanitized();
        assert_eq!(long.paused_linger_s, Some(3600));
    }

    #[test]
    fn the_closed_island_keeps_its_size_unless_told() {
        let s: Settings = serde_json::from_str(r#"{"lyrics":true}"#).unwrap();
        assert_eq!(s.sanitized().island_scale_pct, 100);
        let tiny = Settings { island_scale_pct: 10, ..Default::default() }.sanitized();
        assert_eq!(tiny.island_scale_pct, 80);
    }

    #[test]
    fn sanitize_clamps() {
        let s = Settings { expanded_width: 5000.0, hover_delay_ms: 99999, ..Default::default() }.sanitized();
        assert_eq!(s.expanded_width, 900.0);
        assert_eq!(s.hover_delay_ms, 2000);
    }

    #[test]
    fn migrates_old_hover_default_once() {
        let s: Settings = serde_json::from_str(r#"{"hover_delay_ms":140}"#).unwrap();
        assert_eq!(s.settings_version, 0);
        let s = s.sanitized();
        assert_eq!((s.hover_delay_ms, s.settings_version), (220, SETTINGS_VERSION));
        // A user's own choice is kept, and a current file isn't touched.
        let s: Settings = serde_json::from_str(r#"{"hover_delay_ms":90}"#).unwrap();
        assert_eq!(s.sanitized().hover_delay_ms, 90);
        let s: Settings = serde_json::from_str(r#"{"settings_version":2,"hover_delay_ms":140}"#).unwrap();
        assert_eq!(s.sanitized().hover_delay_ms, 140);
    }

    #[test]
    fn files_with_clipboard_history_still_load_and_drop_it() {
        // Files from 0.2.8 and before hold the key: it's ignored, and gone after a save.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":4,"clipboard_history":true,"theme":"oyen"}"#).unwrap().sanitized();
        assert_eq!(s.theme, Theme::Classic);
        assert!(!serde_json::to_string(&s).unwrap().contains("clipboard_history"));
        // Nor does an old add-on key switch today's Clipboard on.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":6,"addons":{"clipboard":true}}"#).unwrap().sanitized();
        assert!(!s.addon_on("clipboard"));
        assert_eq!((s.clipboard_max, s.clipboard_keep_s), (25, Some(86_400)));
        // A Clipboard start page from before 0.2.7 opens Music.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":3,"start_page":"clipboard"}"#).unwrap().sanitized();
        assert_eq!((s.start_page.as_str(), s.settings_version), ("media", SETTINGS_VERSION));
    }

    #[test]
    fn migrates_old_collapse_grace_once() {
        // Files from 0.1.7 and earlier hold the old 380 ms grace.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":2,"collapse_delay_ms":380}"#).unwrap().sanitized();
        assert_eq!((s.collapse_delay_ms, s.settings_version), (0, SETTINGS_VERSION));
        let s = serde_json::from_str::<Settings>(r#"{"collapse_delay_ms":380,"hover_delay_ms":140}"#).unwrap().sanitized();
        assert_eq!((s.collapse_delay_ms, s.hover_delay_ms), (0, 220));
        // A grace the user chose is kept, a current file isn't touched, and 0 stays 0.
        let s: Settings = serde_json::from_str(r#"{"settings_version":2,"collapse_delay_ms":600}"#).unwrap();
        assert_eq!(s.sanitized().collapse_delay_ms, 600);
        let s: Settings = serde_json::from_str(r#"{"settings_version":3,"collapse_delay_ms":380}"#).unwrap();
        assert_eq!(s.sanitized().collapse_delay_ms, 380);
        assert_eq!(Settings::default().sanitized().collapse_delay_ms, 0);
        // A file from a newer Poni keeps its version.
        let s: Settings = serde_json::from_str(r#"{"settings_version":9}"#).unwrap();
        assert_eq!(s.sanitized().settings_version, 9);
    }

    #[test]
    fn the_island_sits_in_the_middle_until_dragged() {
        assert_eq!(Settings::default().island_x, None);
        // Files from before the drag, and hand-edited ones, stay on screen.
        let old: Settings = serde_json::from_str(r#"{"settings_version":4}"#).unwrap();
        assert_eq!(old.sanitized().island_x, None);
        let far: Settings = serde_json::from_str(r#"{"island_x":3.5}"#).unwrap();
        assert_eq!(far.sanitized().island_x, Some(1.0));
        let moved: Settings = serde_json::from_str(r#"{"island_x":0.8}"#).unwrap();
        assert_eq!(moved.sanitized().island_x, Some(0.8));
    }

    #[test]
    fn the_island_never_steps_aside() {
        assert!(!Settings::default().step_aside);
        // 0.2.4 and 0.2.5 saved Step aside, their default: the island stays now.
        let old: Settings = serde_json::from_str(r#"{"settings_version":3,"step_aside":true}"#).unwrap();
        assert!(!old.sanitized().step_aside);
    }

    #[test]
    fn notifications_switched_off_as_an_add_on_stays_off() {
        // Until 0.2.24 Notifications was an add-on, off by default; then a tab
        // (v5); now an add-on again, on by default (v6). Switched off by hand
        // in either, it stays off.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":4,"addons":{"notifications":false,"sholat":true}}"#).unwrap().sanitized();
        assert!(!s.addon_on("notifications"));
        assert!(s.hidden_tabs.is_empty());
        assert!(s.addon_on("sholat"));
        // Switched on, or never touched: on, like everyone's.
        for file in [r#"{"settings_version":4,"addons":{"notifications":true}}"#, r#"{"settings_version":4}"#] {
            let s = serde_json::from_str::<Settings>(file).unwrap().sanitized();
            assert!(s.hidden_tabs.is_empty() && s.addon_on("notifications"), "{file}");
        }
        // In v5 the old key went unread: a stale one doesn't switch it off.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":5,"addons":{"notifications":false}}"#).unwrap().sanitized();
        assert!(s.addon_on("notifications"));
    }

    #[test]
    fn tabs_hidden_before_are_their_add_ons_switched_off() {
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":5,"hidden_tabs":["today","tasks","focus","notifications"]}"#).unwrap().sanitized();
        assert_eq!(s.hidden_tabs, ["today"]);
        for id in ["tasks", "focus", "notifications"] {
            assert!(!s.addon_on(id), "{id}");
        }
        // Never hidden: on, as for everyone who never switched them off.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":5}"#).unwrap().sanitized();
        for id in ["tasks", "focus", "notifications"] {
            assert!(s.addon_on(id), "{id}");
        }
        // Once only: a v6 file's switches are the add-ons'.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":6,"addons":{"tasks":false}}"#).unwrap().sanitized();
        assert!(!s.addon_on("tasks") && s.addon_on("focus"));
    }

    #[test]
    fn every_tab_shows_until_hidden() {
        assert!(Settings::default().hidden_tabs.is_empty());
        // Files from before, and a newer Studio's tab, which stays hidden
        // when this one saves the file.
        let old: Settings = serde_json::from_str(r#"{"settings_version":4}"#).unwrap();
        assert!(old.hidden_tabs.is_empty());
        let s: Settings = serde_json::from_str(r#"{"hidden_tabs":["today","future"]}"#).unwrap();
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.hidden_tabs, ["today", "future"]);
    }

    #[test]
    fn roundtrip() {
        let s = Settings::default();
        let j = serde_json::to_string_pretty(&s).unwrap();
        let back: Settings = serde_json::from_str(&j).unwrap();
        assert_eq!(s, back);
    }
}
