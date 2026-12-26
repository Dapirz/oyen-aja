//! All state shared by pages, activities and the app loop.
//!
//! Owned by the UI thread. Services never touch it directly; they send
//! [`crate::events::AppEvent`]s that the app applies here.

use crate::commands::{Command, MediaCmd, Sound};
use crate::gfx::Image;
use crate::icons::Icon;
use crate::pages::PageKind;
use poni_core::addons::Status as AddonStatus;
use poni_core::datetime::LocalDateTime;
use poni_core::geom::{palette, Color};
use poni_core::lrc::Lyrics;
use poni_core::pomodoro::Pomodoro;
use poni_core::prayer::{Place, PlaceList, PrayerMoment, Site, World};
use poni_core::romanize::Ruby;
use poni_core::settings::Settings;
use poni_core::store::Store;
use poni_core::timeline::Timeline;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug)]
pub struct MediaSession {
    /// AppUserModelId of the player (e.g. `Spotify.exe`, `Chrome`).
    pub app_id: String,
    /// Friendly player name ("Spotify", "Chrome", …).
    pub app_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<Image>,
    /// Accent derived from the art (for progress bars / the activity glow).
    pub art_color: Option<Color>,
    pub timeline: Timeline,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub can_seek: bool,
    /// Identity of the track: `title\u{1}artist\u{1}album`.
    pub track_key: String,
}

impl PageUiState {
    /// Today's edit ended (saved or not): the next thing added there starts
    /// from the usual choices, not the edited one's.
    pub fn end_cal_edit(&mut self) {
        self.cal_editing = None;
        self.cal_time = None;
        self.cal_remind = None;
        self.cal_every = poni_core::agenda::Every::Once;
        self.cal_task = false;
    }
}

/// Endings of audio and video files: a title with one is a file's name, not
/// a site's (`MediaSession::is_blip`).
const MEDIA_EXT: [&str; 13] = ["mp3", "m4a", "flac", "wav", "ogg", "opus", "aac", "wma", "mp4", "mkv", "webm", "avi", "mov"];

impl MediaSession {
    pub fn make_track_key(title: &str, artist: &str, album: &str) -> String {
        format!("{title}\u{1}{artist}\u{1}{album}")
    }
    /// Not music: a sound a few seconds long with no artist, or a page that
    /// names only its site (WhatsApp Web's notification sound in a browser
    /// reports itself as "web.whatsapp.com"). The island doesn't show it as
    /// music. A short track with its artist (an intro, a skit) is music
    /// (audit C2).
    pub fn is_blip(&self) -> bool {
        let no_artist = self.artist.trim().is_empty();
        let short = self.timeline.has_duration() && self.timeline.duration_s < 20.0;
        let t = self.title.trim();
        // A file played by its name ("track01.mp3") is no site's name.
        let file = t.rsplit_once('.').is_some_and(|(_, ext)| MEDIA_EXT.iter().any(|m| ext.eq_ignore_ascii_case(m)));
        let site = !t.is_empty() && t.contains('.') && !t.contains(' ') && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && !file;
        no_artist && (short || site)
    }

    pub fn is_playing(&self) -> bool {
        self.timeline.playing
    }

    /// `new` is a site's sound over this song, which still plays: the island
    /// keeps the song (its time runs on by the clock, the lyrics with it),
    /// so a message's card comes in under the music, not instead of it.
    /// Windows hands the song back when the sound ends.
    /// Paused from the island meanwhile, a song still holds over another
    /// app's sound (audit C1); a paused song gives way to its own app's.
    pub fn holds_over(&self, new: &MediaSession) -> bool {
        new.is_blip() && !self.is_blip() && new.track_key != self.track_key && (self.is_playing() || new.app_id != self.app_id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LyricsStatus {
    Idle,
    Loading,
    Found,
    Instrumental,
    NotFound,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct LyricsState {
    pub track_key: String,
    pub status: LyricsStatus,
    pub lyrics: Option<Lyrics>,
    pub source: String,
    /// Each line's pieces with their readings in Latin letters (Japanese,
    /// Korean, Chinese); empty for lines that need none.
    pub ruby: Vec<Vec<Ruby>>,
    /// The song's kanji went unread because Windows has no Japanese reading
    /// data and the Japanese readings add-on isn't on this PC: the app
    /// switches the add-on on the first time, and the Music page shows how
    /// it comes in (or offers it, after a switch-off by hand).
    pub wants_ja_readings: bool,
    /// Where the Music page's "Wrong lyrics?" stands: "" ready, else what to
    /// show in its place ("Looking…", "No other copy").
    pub other_note: String,
    /// The song was looked up again once its length arrived (it was asked
    /// for before the player reported one); not done twice per track.
    pub dur_rechecked: bool,
    /// What the lines and their readings say, as one number
    /// ([`LyricsState::note_content`]): another copy of the same song's
    /// lyrics is measured anew.
    pub content: u64,
}

impl LyricsState {
    /// Work `content` out for the lyrics and readings now here.
    pub fn note_content(&mut self) {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for l in self.lyrics.iter().flat_map(|l| &l.lines) {
            l.text.hash(&mut h);
        }
        for r in self.ruby.iter().flatten() {
            (&r.text, &r.roman).hash(&mut h);
        }
        self.content = h.finish();
    }
}

impl Default for LyricsState {
    fn default() -> Self {
        Self {
            track_key: String::new(),
            status: LyricsStatus::Idle,
            lyrics: None,
            source: String::new(),
            ruby: Vec::new(),
            wants_ja_readings: false,
            other_note: String::new(),
            dur_rechecked: false,
            content: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VolumeState {
    pub level: f32,
    pub muted: bool,
    pub known: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PowerState {
    pub has_battery: bool,
    /// 0..=100 (meaningful only with a battery).
    pub percent: u8,
    pub charging: bool,
    pub on_ac: bool,
    pub saver: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HudKind {
    Volume { level: f32, muted: bool },
    /// Windows switched the sound to another output, by its name.
    Output { name: String, headphones: bool },
    Charging { percent: u8, plugged: bool },
    Bluetooth { name: String, connected: bool, battery: Option<u8>, audio: bool },
    LowBattery { percent: u8 },
    /// Caps Lock, Num Lock or Scroll Lock ("Caps Lock"), and whether it's on now.
    Lock { key: &'static str, on: bool },
    /// The keyboard's language, just switched ("English (United States)").
    Language { name: String },
    /// The screen's brightness, 0..100.
    Brightness { percent: u8 },
    /// The microphone muted (true) or back on.
    Mic { muted: bool },
    /// The mute shortcut found no microphone to mute.
    NoMic,
    /// The camera came on for an app, or went off.
    Camera { on: bool, app: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hud {
    pub kind: HudKind,
    /// Monotonic time when it disappears.
    pub until: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NoticeAction {
    OpenPage(PageKind),
    /// Open Focus and start the (idle) timer.
    StartFocus,
    /// Open the app another app's notification came from (its
    /// AppUserModelID, and the notification's id in Windows' database for
    /// where its toast opens, 0 when unknown; Notifications). The island
    /// stays closed.
    OpenApp(String, u32),
}

/// A one-click action shown as a small pill inside a notice (doesn't expand).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineAction {
    /// Start the idle Pomodoro phase.
    StartFocus,
    /// Put the notice's hidden words in place: a message and who it's from (Notifications).
    ShowAmount,
    /// Stop the adzan (Prayer times).
    StopAdzan,
    /// Put the notice away now (a new version's: the menu and Settings
    /// keep offering it).
    Hide,
    /// Open the app a notification came from (the notice's `OpenApp`).
    Open,
    /// A task's reminder: check the task (a repeating one moves on).
    TaskDone(u64),
    /// A reminder: again in 10 minutes.
    Snooze,
}

/// Whether this copy may read other apps' notifications (the Notifications
/// add-on, `services::notifications`), for its page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotifyAccess {
    /// Not looked at yet: the add-on is off, or just came on.
    #[default]
    Unknown,
    /// This copy has no package identity (the download from GitHub), and
    /// Windows lets only a packaged app read notifications.
    NoPackage,
    /// Windows hasn't been asked yet, or its question was closed unanswered.
    Ask,
    /// Windows' question is on screen.
    Asking,
    /// Asked, and Windows came back without an answer (the question was
    /// closed, or never showed): ask again, or turn it on in Windows' settings.
    Unanswered,
    /// Turned off for this app in Windows' settings.
    Denied,
    /// Windows lets it read them: new ones show on the island.
    Allowed,
    /// Windows' notification listener didn't answer (an older Windows, or a
    /// failure the log names).
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub icon: Icon,
    pub color: Color,
    pub title: String,
    /// Dimmer words after the title, on its line ("0.2.5" after "Update
    /// available"); empty for most notices.
    pub title_dim: String,
    pub subtitle: String,
    pub until: f64,
    pub action: Option<NoticeAction>,
    pub inline: Option<InlineAction>,
    /// The subtitle Show puts in place of `subtitle` ([`InlineAction::ShowAmount`]).
    pub reveal: Option<String>,
    /// A second pill, left of `inline` (a reminder's Snooze beside Done).
    pub also: Option<InlineAction>,
}

/// How long a notice with a sum or a message stays (seconds), and how much
/// longer once Show reveals it.
pub const NOTICE_S: f64 = 8.0;
pub const SHOWN_S: f64 = 6.0;
/// A notice held back by a full-screen app still shows within this time.
pub const HELD_MAX_S: f64 = 30.0 * 60.0;

impl Notice {
    /// No time limit (a new version's): it stays until clicked or put away,
    /// and lets a volume change show over it meanwhile.
    pub fn stays(&self) -> bool {
        self.until.is_infinite()
    }
}

/// Screen time's stretch under way: the app in front since `since` (unix
/// seconds), counted on `day`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenLive {
    pub key: String,
    pub name: String,
    pub path: String,
    pub since: i64,
    pub day: String,
}

/// Transient per-page UI state (scroll offsets, text being typed, …).
#[derive(Clone, Debug, Default)]
pub struct PageUiState {
    /// The Today page's calendar: the month on show and the day picked
    /// (None: today's), the event being typed and how often it comes.
    pub cal_month: Option<(i32, u8)>,
    pub cal_day: Option<(i32, u8, u8)>,
    pub cal_input: String,
    pub cal_every: poni_core::agenda::Every,
    /// The reminder for the next event added (None: the usual, 10 minutes
    /// before; Some(None): none).
    pub cal_remind: Option<Option<u16>>,
    /// The time picked for the next event (None: all day); a time typed
    /// first in its title wins.
    pub cal_time: Option<u16>,
    /// What the add line makes: an event (false) or a task due that day.
    pub cal_task: bool,
    /// The Tasks page's due day for the next task, in days since 1970 (None: no date).
    pub task_due: Option<i64>,
    /// The Tasks page shows its month to pick the due day from, at this
    /// month (None: closed).
    pub task_pick_month: Option<(i32, u8)>,
    /// The next task's time of day (None: all day), reminder and repeat,
    /// set beside the Tasks page's month.
    pub task_time: Option<u16>,
    pub task_remind: Option<u16>,
    pub task_every: poni_core::agenda::Every,
    /// The calendar row being edited in the add line: a task (true) or an
    /// event, and its id.
    pub cal_editing: Option<(bool, u64)>,
    /// How far the picked day's list is scrolled, and for which day.
    pub cal_scroll: f32,
    pub cal_scroll_day: Option<(i32, u8, u8)>,
    /// What's typed into the Settings window's search (empty: no search).
    pub settings_search: String,
    /// The Settings window has the keyboard: typing goes to its search.
    pub settings_keys: bool,
    /// Import was pressed once (until then, mono seconds): a second press
    /// replaces everything with the backup. And the line beside Backup.
    pub import_armed_until: f64,
    pub backup_note: Option<String>,
    /// A prayer's moment glows round the island's edge until then (mono
    /// seconds): its adzan notice, as Poni's does.
    pub glow_until: f64,
    /// The pointer rests on the Ping add-on's time on the closed island:
    /// the last minute's graph shows under it (`activities::ping_graph`).
    pub ping_graph: bool,
    pub task_input: String,
    pub task_scroll: f32,
    pub shelf_scroll: f32,
    /// Smoothly animated lyric scroll position (line index as float).
    pub lyric_pos: f32,
    pub lyric_track: String,
    /// Rows the wheel moved the synced lyrics from the sung line (to pick a
    /// verse and click it), and when it last did: back to the song after
    /// a few seconds.
    pub lyric_browse: f32,
    pub lyric_browse_at: f64,
    /// Volume HUD bar position, gliding toward the real level.
    pub hud_level: f32,
    /// Collapsed media pill shows the track title until this mono time.
    pub peek_until: f64,
    /// Header tab under the pointer and since when (for hover labels).
    pub tab_hover: Option<(usize, f64)>,
    /// The page the Settings button was pressed on (pressing it again goes back).
    pub before_settings: Option<PageKind>,
    /// Start with Windows, as last read off the UI thread (None until Settings first opens).
    pub autostart: Option<bool>,
    /// The Clipboard page's scroll, and the row that just got copied (index,
    /// mono time) for its "Copied" flash.
    pub clip_scroll: f32,
    pub clip_flash: Option<(usize, f64)>,
}

/// Where finding the PC's place stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Locate {
    /// Not asked (following the location is off, or not yet).
    #[default]
    Idle,
    Asking,
    /// Picked the nearest place, this far from the PC (km).
    Found { km: f64 },
    /// The nearest place in either list is too far away to use (km).
    Far { km: f64 },
    /// Away from Kemenag's places, and the cities around couldn't be looked
    /// up (offline): the place stays as it was.
    Offline,
    /// Windows' location is off, or not allowed for this app.
    Denied,
    /// Windows couldn't tell where the PC is.
    Unknown,
}

/// One of Prayer times' online city files, while it's wanted.
#[derive(Clone, Debug)]
pub enum CityFile {
    Asking,
    Here(std::sync::Arc<World>),
    /// Offline, or the website didn't answer.
    Failed,
}

/// A point waiting for the world's squares around it, to find its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub lat: f64,
    pub lng: f64,
    /// The squares' files it needs.
    pub files: Vec<String>,
    /// Close enough to be kept as the exact point.
    pub accurate: bool,
}

/// Coordinates typed in the place picker: being placed, or why they weren't.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Looking(Fix),
    /// The cities near them couldn't be looked up.
    Offline(f64, f64),
    /// Too far from every listed place.
    Far(f64, f64),
}

impl Typed {
    pub fn point(&self) -> (f64, f64) {
        match self {
            Typed::Looking(f) => (f.lat, f.lng),
            &Typed::Offline(lat, lng) | &Typed::Far(lat, lng) => (lat, lng),
        }
    }
}

/// The Prayer times add-on's live state.
#[derive(Clone, Debug, Default)]
pub struct PrayerState {
    /// The add-on's place list, read once its files are in place.
    pub places: Option<std::sync::Arc<PlaceList>>,
    /// The online city files asked for (`poni_core::prayer::world`): the
    /// picker's, dropped when it closes, and a location's squares, dropped
    /// once its place is found.
    pub cities: HashMap<String, CityFile>,
    /// A location waiting for its squares.
    pub fix: Option<Fix>,
    /// Coordinates typed in the picker, while they're placed.
    pub typed: Option<Typed>,
    /// The last location that went online and the place it found: the next
    /// one within a kilometre takes it again without asking.
    pub last_fix: Option<(f64, f64, Option<(Place, f64)>)>,
    /// The picker's last search: what was typed, and what it found.
    pub found: Option<(String, Vec<Place>)>,
    /// The place the times are for: the chosen one, or the time zone's
    /// suggestion while none is chosen.
    pub place: Option<Place>,
    /// `place` is the time zone's suggestion.
    pub suggested: bool,
    pub locate: Locate,
    /// When the PC's location was last asked (UTC seconds).
    pub located_at: Option<i64>,
    /// The place picker shows (Change), and what's typed in it.
    pub picking: bool,
    pub query: String,
    /// Prayer times up to this moment (UTC seconds) have had their moment.
    pub handled_until: Option<i64>,
    /// The adzan is playing.
    pub adzan: bool,
    /// Its notice, with the Stop button: put back while it plays when another
    /// notice took its place or a click took it (`restore_adzan_notice`).
    pub adzan_notice: Option<Notice>,
    /// OK on the countdown put it away until this prayer's time (UTC
    /// seconds): the closed island shows what it would otherwise (the song
    /// and its sung line) until then. Kept in memory only.
    pub countdown_ok: Option<i64>,
    /// Self-test only: moves the prayer clock by this many seconds.
    pub clock_shift: i64,
}

/// A notification the island showed, for the recent list (memory only).
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub app_id: String,
    /// The notification's id (where its Open goes: `shell::open_notification`).
    pub id: u32,
    pub app: String,
    /// What its card said: who it's from, and the message (as the
    /// Notifications settings let it show).
    pub title: String,
    pub text: String,
    /// When it came (unix seconds).
    pub at: i64,
}

pub struct AppState {
    pub settings: Settings,
    pub store: Store,
    /// Monotonic seconds at the current frame.
    pub now: f64,
    pub local: LocalDateTime,
    pub unix: i64,
    pub media: Option<MediaSession>,
    pub lyrics: LyricsState,
    pub pomodoro: Pomodoro,
    pub volume: VolumeState,
    /// Windows' id of the default audio output ("": none, or not known).
    pub output_id: String,
    pub power: PowerState,
    pub hud: Option<Hud>,
    pub notice: Option<Notice>,
    /// Screen time: the days counted, the stretch under way (for the page's
    /// running total), and the apps' icons by key.
    pub screen: poni_core::screentime::Usage,
    pub screen_live: Option<ScreenLive>,
    pub screen_icons: std::collections::HashMap<String, crate::gfx::Image>,
    /// The Clipboard add-on's history.
    pub clip: poni_core::cliphist::ClipHistory,
    /// The notifications shown lately, newest first, and how many came
    /// since the list was last looked at (the badge).
    pub recent: std::collections::VecDeque<Recent>,
    pub recent_unseen: u32,
    /// The Ping add-on's last echo: None before one came back, then its
    /// round trip in ms or None (lost).
    pub ping: Option<Option<u32>>,
    /// The last minute of echoes, oldest first (at most `PING_HISTORY`), for
    /// the graph under the ping. Only in memory, gone when it stops.
    pub ping_history: std::collections::VecDeque<Option<u32>>,
    /// The Net speed add-on's last second: bytes a second down and up.
    pub net_speed: Option<(u64, u64)>,
    /// An app uses the camera, the microphone (the privacy dot's watchers;
    /// false while they don't run).
    pub camera_in_use: bool,
    pub mic_in_use: bool,
    /// Apps' logos for the notification card, by AppUserModelID (each
    /// fetched once, the first time that app sends a notification).
    pub notify_logos: std::collections::HashMap<String, crate::gfx::Image>,
    /// The notification the card shows (Windows' id), and its sender's
    /// picture once read.
    pub notice_card_id: u32,
    pub notice_photo: Option<crate::gfx::Image>,
    pub shelf_thumbs: HashMap<String, Option<Image>>,
    pub ui: PageUiState,
    /// System accent colour (falls back to blue).
    pub accent: Color,
    /// The page currently shown when expanded.
    pub page: PageKind,
    /// When playback went from playing to paused (the pill lingers 30 s).
    pub media_paused_at: Option<f64>,
    pub pinned: bool,
    /// Stepped aside (Settings › Over maximized windows): an app window sits
    /// under where the island rests, so the closed island rests as an
    /// invisible strip at the top edge (`activities::Mode::Aside`). Windows
    /// sets it; the Mac never does.
    pub aside: bool,
    /// Files are being dragged over the island right now.
    pub drag_hover: bool,
    /// A notice that came while a full-screen app hid the island, and when
    /// (mono seconds): it shows once the island is back, if no older than
    /// [`HELD_MAX_S`].
    pub held: Option<(Notice, f64)>,
    /// Where each add-on stands, by id (every one in `poni_core::addons::ALL`).
    pub addons: BTreeMap<&'static str, AddonStatus>,
    /// The Prayer times add-on, while it is on (its choices: `settings.prayer`).
    pub prayer: PrayerState,
    /// The Script page's reading (its script and pace are in `store.script`).
    pub script: poni_core::script::Reader,
    /// A message under the script until a time (mono seconds).
    pub script_note: Option<(&'static str, f64)>,
    /// Whether Windows leaves the island out of screen capture while the
    /// Script page shows (None = not asked yet, or not on Windows).
    pub script_hidden: Option<bool>,
    /// Whether Windows lets the island read notifications.
    pub notify_access: NotifyAccess,
    /// This copy can read other apps' notifications: Windows lets only an app
    /// with a package identity, the Microsoft Store copy, do it. The download
    /// can't, so it offers no Notifications at all. Set once at start (the
    /// self-test sets it per scene).
    pub notify_can: bool,
    /// Side effects requested during the frame.
    pub cmds: Vec<Command>,
}

impl AppState {
    /// A reading under way on the Script page keeps the open island from
    /// closing, while that page is on screen.
    pub fn script_holds_island(&self) -> bool {
        self.page == PageKind::Script && self.script.active
    }

    /// Something on the page on screen keeps the open island from closing.
    pub fn page_holds_island(&self) -> bool {
        self.script_holds_island()
    }

    pub fn new(settings: Settings, store: Store) -> Self {
        let clip_cap = settings.clipboard_max as usize;
        let pomodoro = Pomodoro::new(settings.pomodoro.clone());
        let page = PageKind::from_key(if settings.remember_page && !store.last_page.is_empty() {
            &store.last_page
        } else {
            &settings.start_page
        });
        let mut st = Self {
            settings,
            store,
            now: 0.0,
            local: LocalDateTime::default(),
            unix: 0,
            media: None,
            lyrics: LyricsState::default(),
            pomodoro,
            volume: VolumeState::default(),
            output_id: String::new(),
            power: PowerState::default(),
            hud: None,
            notice: None,
            clip: poni_core::cliphist::ClipHistory::new(clip_cap),
            screen: poni_core::screentime::Usage::default(),
            screen_live: None,
            screen_icons: std::collections::HashMap::new(),
            notify_logos: std::collections::HashMap::new(),
            notice_card_id: 0,
            notice_photo: None,
            recent: Default::default(),
            recent_unseen: 0,
            ping: None,
            ping_history: std::collections::VecDeque::new(),
            net_speed: None,
            camera_in_use: false,
            mic_in_use: false,
            shelf_thumbs: HashMap::new(),
            ui: PageUiState::default(),
            accent: palette::BLUE,
            page,
            media_paused_at: None,
            pinned: false,
            aside: false,
            drag_hover: false,
            held: None,
            addons: BTreeMap::new(),
            prayer: PrayerState::default(),
            script: poni_core::script::Reader::default(),
            script_note: None,
            script_hidden: None,
            notify_access: NotifyAccess::Unknown,
            notify_can: false,
            cmds: Vec::new(),
        };
        // On ones start by checking their files (the worker reports back);
        // one without files is ready at once.
        for a in poni_core::addons::ALL {
            let on = st.settings.addon_on(a.id);
            st.addons.insert(a.id, if !on { AddonStatus::Off } else if a.downloads() { AddonStatus::Checking } else { AddonStatus::Ready });
        }
        // Last open on the Script
        // page, since switched off, or on a tab since hidden: open on the
        // first tab.
        let off = match st.page {
            PageKind::Script => !st.script_on(),
            PageKind::Notifications => true,
            PageKind::Tasks => !st.tasks_on(),
            PageKind::Clipboard => !st.clipboard_on(),
            PageKind::Screentime => !st.screentime_on(),
            PageKind::Focus => !st.focus_on(),
            p => st.tab_hidden(p),
        };
        if off {
            st.page = crate::pages::first_tab(&st);
        }
        st
    }

    /// Where the add-on `id` stands (`Off` for one this version doesn't know).
    pub fn addon(&self, id: &str) -> AddonStatus {
        self.addons.get(id).copied().unwrap_or(AddonStatus::Off)
    }

    /// The Script reader add-on is on: the Script tab shows.
    pub fn script_on(&self) -> bool {
        self.addon(poni_core::addons::SCRIPT_READER.id) == AddonStatus::Ready
    }

    /// Notifications is on: its tab shows, and new notifications from the
    /// apps picked there show on the island. A built-in add-on, on until
    /// switched off, where this copy can read them (`notify_can`).
    pub fn notifications_on(&self) -> bool {
        self.notify_can && self.addon(poni_core::addons::NOTIFICATIONS.id) == AddonStatus::Ready
    }

    /// The Screen time add-on is on: it counts and its tab shows.
    pub fn screentime_on(&self) -> bool {
        self.addon(poni_core::addons::SCREEN_TIME.id) == AddonStatus::Ready
    }

    /// The Clipboard add-on is on: its listener runs and its tab shows.
    /// The Ping add-on is on.
    pub fn ping_on(&self) -> bool {
        self.addon(poni_core::addons::PING.id) == AddonStatus::Ready
    }

    /// What the closed island shows of the Ping add-on: "23 ms", or "– ms"
    /// when the last echo was lost, in green, yellow or red by how long it
    /// took; None while it's off or no echo came back yet.
    pub fn ping_label(&self) -> Option<(String, poni_core::geom::Color)> {
        use poni_core::geom::palette;
        if !self.ping_on() {
            return None;
        }
        Some(match self.ping? {
            Some(ms) => (format!("{ms} ms"), if ms < 60 { palette::GREEN } else if ms < 150 { palette::YELLOW } else { palette::RED }),
            None => ("\u{2013} ms".to_string(), palette::RED),
        })
    }

    /// The number the closed island would show for the last echoes: the
    /// median of the last 5 that came back (one slow echo on Wi-Fi doesn't
    /// paint it red), or lost while the last one is.
    pub fn ping_steady(history: &std::collections::VecDeque<Option<u32>>) -> Option<u32> {
        if let Some(None) = history.back() {
            return None;
        }
        let mut last: Vec<u32> = history.iter().rev().flatten().take(5).copied().collect();
        last.sort_unstable();
        last.get(last.len() / 2).copied()
    }

    /// Whether the number on the closed island should change to `rtt`.
    /// Each new number is a frame (the UI thread, the GPU and DWM): it
    /// moves when it changes colour or is off by 5 ms and a tenth of the
    /// number shown, or when echoes are lost or come back.
    pub fn ping_moves(shown: Option<Option<u32>>, rtt: Option<u32>) -> bool {
        let band = |ms: u32| if ms < 60 { 0 } else if ms < 150 { 1 } else { 2 };
        match (shown, rtt) {
            (Some(Some(old)), Some(new)) => {
                let off = old.abs_diff(new);
                band(old) != band(new) || (off >= 5 && off * 10 >= old)
            }
            (Some(None), None) => false,
            _ => true,
        }
    }

    /// The Net speed add-on is on.
    pub fn net_speed_on(&self) -> bool {
        self.addon(poni_core::addons::NET_SPEED.id) == AddonStatus::Ready
    }

    /// What the closed island shows of the Net speed add-on: "↓1.2M ↑40K"
    /// (bytes a second); None while it's off or before its first second.
    pub fn net_speed_label(&self) -> Option<String> {
        use crate::services::netspeed::short;
        let (down, up) = self.net_speed.filter(|_| self.net_speed_on())?;
        Some(format!("\u{2193}{} \u{2191}{}", short(down), short(up)))
    }

    /// The echoes the graph under the ping keeps: a minute's.
    pub const PING_HISTORY: usize = 60;

    /// The last minute in numbers: the average and the slowest round trip
    /// (of the echoes that came back) and the share lost, in percent.
    pub fn ping_stats(&self) -> Option<(u32, u32, u32)> {
        let n = self.ping_history.len() as u32;
        if n == 0 {
            return None;
        }
        let back: Vec<u32> = self.ping_history.iter().flatten().copied().collect();
        let lost = (n - back.len() as u32) * 100 / n;
        let avg = if back.is_empty() { 0 } else { back.iter().sum::<u32>() / back.len() as u32 };
        Some((avg, back.iter().copied().max().unwrap_or(0), lost))
    }

    pub fn clipboard_on(&self) -> bool {
        self.addon(poni_core::addons::CLIPBOARD.id) == AddonStatus::Ready
    }

    /// The Tasks add-on is on (built in, on until switched off): its tab shows.
    pub fn tasks_on(&self) -> bool {
        self.addon(poni_core::addons::TASKS.id) == AddonStatus::Ready
    }

    /// The Focus add-on is on (built in, on until switched off): its tab
    /// shows and its timer may run.
    pub fn focus_on(&self) -> bool {
        self.addon(poni_core::addons::FOCUS.id) == AddonStatus::Ready
    }

    /// Settings took this page's tab off the header's row (Music, Today or
    /// Shelf; the add-ons' pages go with their switches).
    pub fn tab_hidden(&self, p: PageKind) -> bool {
        p.hideable() && self.settings.hidden_tabs.iter().any(|k| k == p.key())
    }

    /// Prayer times is on and its places are read: the tab and reminders run.
    pub fn prayer_on(&self) -> bool {
        self.addon(poni_core::addons::PRAYER_TIMES.id) == AddonStatus::Ready && self.prayer.places.is_some()
    }

    /// The person's own point, while the times are for it: Exact location on
    /// and a point kept with the chosen place (not with the time zone's
    /// suggestion, which it doesn't belong to).
    pub fn exact_point(&self) -> Option<(f64, f64)> {
        self.settings.prayer.exact_point().filter(|_| !self.prayer.suggested)
    }

    /// The point the times and the qibla are for: the exact one, else the
    /// place's own.
    pub fn prayer_point(&self) -> Option<(f64, f64)> {
        let place = self.prayer.place.as_ref()?;
        Some(self.exact_point().unwrap_or((place.lat, place.lng)))
    }

    /// The place the times are for, as the engine needs it, with the
    /// person's choice of Kemenag's or Muhammadiyah's times, at
    /// [`Self::prayer_point`].
    pub fn prayer_site(&self) -> Option<Site> {
        let site = self.prayer.place.as_ref()?.site_for(self.settings.prayer.follow)?;
        Some(site.at(self.prayer_point()?))
    }

    /// The prayer whose countdown is due and its minutes left, unless its OK
    /// put it away (`prayer.countdown_ok`). The countdown row and its OK both
    /// read this, so they always agree on which prayer it is.
    pub fn prayer_countdown_due(&self) -> Option<(PrayerMoment, i64)> {
        let site = self.prayer_site()?;
        poni_core::prayer::countdown(&site, self.prayer_now(), self.settings.prayer.remind_before_min).filter(|(m, _)| {
            // OK on Ramadan's Imsak countdown: Subuh's, which may have begun
            // too, doesn't take its place before Imsak.
            let imsak = m.at - poni_core::prayer::IMSAK_BEFORE_SUBUH_MIN * 60;
            let ok = self.prayer.countdown_ok;
            ok != Some(m.at) && !(m.prayer == poni_core::prayer::Prayer::Subuh && ok == Some(imsak) && self.prayer_now() < imsak)
        })
    }

    /// The prayer clock, UTC seconds (the self-test moves it).
    pub fn prayer_now(&self) -> i64 {
        self.unix + self.prayer.clock_shift
    }

    /// Tasks show on Today's calendar: switched on there, and the Tasks add-on on.
    pub fn calendar_tasks(&self) -> bool {
        self.settings.cal_tasks && self.tasks_on()
    }

    /// Ramadan mode: Imsak's time (unix) while it's near (within the
    /// countdown's minutes before) and not put away with OK, on a day of
    /// Ramadan by the calendar Prayer times follows.
    pub fn imsak_due(&self) -> Option<i64> {
        if !self.settings.ramadan_mode || !self.prayer_on() {
            return None;
        }
        let site = self.prayer_site()?;
        let now = self.prayer_now();
        let day = site.local_day(now);
        if !poni_core::hijri::is_ramadan(self.settings.prayer.follow.calendar(), day) {
            return None;
        }
        let at = poni_core::prayer::day_times(&site, day)?.imsak;
        let before = i64::from(self.settings.prayer.remind_before_min) * 60;
        (now < at && at - now <= before && self.prayer.countdown_ok != Some(at)).then_some(at)
    }

    /// The countdown to iqomah after a prayer's adzan: the prayer and when
    /// iqomah is (unix), while it's ahead and not put away with OK.
    pub fn iqomah_due(&self) -> Option<(poni_core::prayer::Prayer, i64)> {
        if !self.prayer_on() {
            return None;
        }
        let site = self.prayer_site()?;
        poni_core::prayer::iqomah(&site, self.prayer_now(), &self.settings.prayer.iqomah_wait())
            .filter(|(_, at)| self.prayer.countdown_ok != Some(*at))
            .map(|(m, at)| (m.prayer, at))
    }

    /// Ramadan mode is on and today is a day of Ramadan.
    pub fn in_ramadan(&self) -> bool {
        self.settings.ramadan_mode
            && self.prayer_site().is_some_and(|site| poni_core::hijri::is_ramadan(self.settings.prayer.follow.calendar(), site.local_day(self.prayer_now())))
    }

    /// OK on the countdown before a prayer: it goes away until that prayer's
    /// time (`activities::prayer_countdown`). The adzan still comes then,
    /// since what rings follows the prayer clock, not the countdown. Returns
    /// the prayer put away (none when no countdown runs).
    pub fn prayer_countdown_ok(&mut self) -> Option<PrayerMoment> {
        // Imsak's countdown (Ramadan mode) goes the same way.
        if let Some(at) = self.imsak_due() {
            self.prayer.countdown_ok = Some(at);
            return None;
        }
        if let Some((m, _)) = self.prayer_countdown_due() {
            self.prayer.countdown_ok = Some(m.at);
            return Some(m);
        }
        // The iqomah's countdown after the adzan goes the same way.
        if let Some((_, at)) = self.iqomah_due() {
            self.prayer.countdown_ok = Some(at);
        }
        None
    }

    /// Show `n` now or, while a full-screen app hides the island (`hidden`), keep
    /// it for when the island is back (`held`, shown then if no older than
    /// `HELD_MAX_S`). One notice waits at a time, and one already waiting stays.
    /// False when an earlier held one keeps its place and `n` goes.
    pub fn show_or_hold(&mut self, n: Notice, hidden: bool) -> bool {
        if !hidden {
            self.notice = Some(n);
        } else if self.held.as_ref().is_none_or(|(_, at)| self.now - at > HELD_MAX_S) {
            self.held = Some((n, self.now));
        } else {
            return false;
        }
        true
    }

    /// While the adzan plays, its notice (and Stop) comes back as soon as no
    /// other one shows; its copy goes once the adzan has ended or was stopped.
    pub fn restore_adzan_notice(&mut self) {
        if !self.prayer.adzan {
            self.prayer.adzan_notice = None;
        } else if self.notice.is_none() {
            self.notice = self.prayer.adzan_notice.clone().filter(|n| self.now < n.until);
        }
    }

    pub fn cmd(&mut self, c: Command) {
        self.cmds.push(c);
    }

    pub fn media_cmd(&mut self, c: MediaCmd) {
        self.cmds.push(Command::Media(c));
    }

    /// Mark the persisted store as changed.
    pub fn save(&mut self) {
        if !self.cmds.contains(&Command::SaveStore) {
            self.cmds.push(Command::SaveStore);
        }
    }

    pub fn chime(&mut self) {
        if self.settings.sounds {
            self.cmds.push(Command::Play(Sound::Chime));
        }
    }

    /// Show a notice pill for `secs` seconds.
    pub fn notify(&mut self, icon: Icon, color: Color, title: impl Into<String>, subtitle: impl Into<String>, secs: f64, action: Option<NoticeAction>) {
        self.notice = Some(Notice { icon, color, title: title.into(), title_dim: String::new(), subtitle: subtitle.into(), until: self.now + secs, action, inline: None, reveal: None, also: None });
    }

    /// Give the current notice a one-click inline action pill.
    pub fn set_notice_inline(&mut self, a: InlineAction) {
        if let Some(n) = self.notice.as_mut() {
            n.inline = Some(a);
        }
    }

    pub fn show_hud(&mut self, kind: HudKind, secs: f64) {
        self.hud = Some(Hud { kind, until: self.now + secs });
    }

    pub fn day_key(&self) -> String {
        self.local.day_key()
    }

    pub fn day_start_unix(&self) -> i64 {
        crate::clock::day_start_unix(&self.local, self.unix)
    }

    /// How far lyrics are shifted now (positive: earlier): Settings' timing
    /// plus what the current audio output has of its own.
    pub fn lyrics_offset_ms(&self) -> i32 {
        self.settings.lyrics_offset_ms + self.settings.device_offset_ms(&self.output_id)
    }

    /// Accent for media UI: art colour when available, else the system accent.
    pub fn media_accent(&self) -> Color {
        self.media.as_ref().and_then(|m| m.art_color).unwrap_or(self.accent)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_adzan_s_stop_comes_back_until_the_adzan_ends() {
        let mut st = super::AppState::new(Default::default(), Default::default());
        st.now = 100.0;
        st.prayer.adzan = true;
        st.notify(super::Icon::Moon, st.accent, "Ashar", "", 200.0, None);
        st.prayer.adzan_notice = st.notice.clone();
        // Another notice takes its place: it stays until it goes.
        st.notify(super::Icon::Bell, st.accent, "Other", "", 5.0, None);
        st.restore_adzan_notice();
        assert_eq!(st.notice.as_ref().map(|n| n.title.as_str()), Some("Other"));
        st.notice = None;
        st.restore_adzan_notice();
        assert_eq!(st.notice.as_ref().map(|n| n.title.as_str()), Some("Ashar"));
        // Ended or stopped: it doesn't come back.
        st.prayer.adzan = false;
        st.notice = None;
        st.restore_adzan_notice();
        assert!(st.notice.is_none() && st.prayer.adzan_notice.is_none());
    }

    #[test]
    fn the_steady_ping_is_the_median_of_the_last_echoes() {
        use super::AppState;
        let h = |v: &[Option<u32>]| v.iter().copied().collect::<std::collections::VecDeque<_>>();
        assert_eq!(AppState::ping_steady(&h(&[])), None);
        assert_eq!(AppState::ping_steady(&h(&[Some(20)])), Some(20));
        // One slow echo among quick ones doesn't show.
        assert_eq!(AppState::ping_steady(&h(&[Some(18), Some(20), Some(209), Some(21), Some(22)])), Some(21));
        // Only the last five count.
        assert_eq!(AppState::ping_steady(&h(&[Some(300), Some(300), Some(300), Some(20), Some(21), Some(22), Some(23), Some(24)])), Some(22));
        // A lost echo shows as lost; the next one back shows a number again.
        assert_eq!(AppState::ping_steady(&h(&[Some(20), None])), None);
        assert_eq!(AppState::ping_steady(&h(&[Some(20), None, Some(30)])), Some(30));
    }

    #[test]
    fn the_ping_moves_only_when_it_changes_enough() {
        use super::AppState;
        assert!(AppState::ping_moves(None, Some(23)));
        assert!(AppState::ping_moves(None, None));
        assert!(!AppState::ping_moves(Some(Some(23)), Some(25)));
        assert!(!AppState::ping_moves(Some(Some(23)), Some(19)));
        assert!(AppState::ping_moves(Some(Some(23)), Some(28)));
        assert!(!AppState::ping_moves(Some(Some(120)), Some(131)));
        assert!(AppState::ping_moves(Some(Some(120)), Some(132)));
        // A new colour moves it, however small the step.
        assert!(AppState::ping_moves(Some(Some(58)), Some(61)));
        assert!(AppState::ping_moves(Some(Some(148)), Some(151)));
        assert!(AppState::ping_moves(Some(Some(23)), None));
        assert!(AppState::ping_moves(Some(None), Some(23)));
        assert!(!AppState::ping_moves(Some(None), None));
    }

    use super::*;

    fn session(title: &str, artist: &str, len_s: f64, playing: bool) -> MediaSession {
        MediaSession {
            app_id: "Brave".into(),
            app_name: "Brave".into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            art: None,
            art_color: None,
            timeline: Timeline::new(10.0, len_s, 0.0, playing),
            can_prev: true,
            can_next: true,
            can_play_pause: true,
            can_seek: true,
            track_key: MediaSession::make_track_key(title, artist, ""),
        }
    }

    #[test]
    fn a_site_s_sound_doesn_t_take_the_song_s_place() {
        let song = session("Mangu", "Fourtwnty", 240.0, true);
        let ping = session("web.whatsapp.com", "", 0.0, true);
        let next = session("Zona Nyaman", "Fourtwnty", 230.0, true);
        assert!(song.holds_over(&ping));
        // A short track with its artist is music; a short sound with none isn't.
        assert!(!session("Intro", "Fourtwnty", 15.0, true).is_blip());
        assert!(session("Notification", "", 2.0, true).is_blip());
        for name in ["track01.mp3", "Intro.FLAC", "clip-2.webm", "video.mov"] {
            assert!(!session(name, "", 240.0, true).is_blip(), "{name} is a file");
        }
        assert!(session("web.whatsapp.com", "", 240.0, true).is_blip());
        // Another song, or the same one again, takes over as before.
        assert!(!song.holds_over(&next));
        assert!(!song.holds_over(&song.clone()));
        // A paused song gives way to its own app's sound, not another's.
        assert!(!session("Mangu", "Fourtwnty", 240.0, false).holds_over(&ping));
        let paused_elsewhere = MediaSession { app_id: "sonora.exe".into(), ..session("Mangu", "Fourtwnty", 240.0, false) };
        assert!(paused_elsewhere.holds_over(&ping));
    }

    #[test]
    fn a_notice_waits_while_a_full_screen_app_hides_the_island() {
        let mut st = AppState::new(Settings::default(), Store::default());
        st.now = 100.0;
        let notice = |title: &str| Notice {
            icon: Icon::Bell,
            color: palette::GREEN,
            title: title.into(),
            title_dim: String::new(),
            subtitle: String::new(),
            until: 0.0,
            action: None,
            inline: None,
            reveal: None,
            also: None,
        };
        let held = |st: &AppState| st.held.as_ref().map(|(n, at)| (n.title.clone(), *at));
        // Hidden: it waits for the island instead of expiring unseen.
        st.show_or_hold(notice("goal"), true);
        assert!(st.notice.is_none());
        assert_eq!(held(&st), Some(("goal".into(), 100.0)));
        // One already waiting stays...
        st.held = Some((notice("first"), 100.0));
        st.show_or_hold(notice("goal"), true);
        assert_eq!(held(&st), Some(("first".into(), 100.0)));
        // ...unless it's too old to show any more.
        st.now = 100.0 + HELD_MAX_S + 1.0;
        st.show_or_hold(notice("goal"), true);
        assert_eq!(held(&st).map(|h| h.0), Some("goal".into()));
        // The island on screen: it shows at once.
        st.show_or_hold(notice("now"), false);
        assert_eq!(st.notice.as_ref().map(|n| n.title.as_str()), Some("now"));
    }
}
