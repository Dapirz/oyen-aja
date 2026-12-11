//! Messages from service threads to the UI thread.
//!
//! Services hold an [`EventSink`]. `send` pushes onto an mpsc channel and posts
//! `WM_APP_EVENT` to the island window; the UI thread drains the channel.

use crate::gfx::Image;
use crate::state::{MediaSession, PowerState};
use poni_core::lrc::Lyrics;
use poni_core::romanize::Ruby;
use poni_core::timeline::Timeline;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_EVENT: u32 = WM_APP + 1;
pub const WM_APP_FRAME: u32 = WM_APP + 2;
pub const WM_APP_TRAY: u32 = WM_APP + 3;
pub const WM_APP_APPBAR: u32 = WM_APP + 4;

/// An HWND that can cross threads (only used for PostMessage).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendHwnd(pub isize);
unsafe impl Send for SendHwnd {}
unsafe impl Sync for SendHwnd {}

impl SendHwnd {
    pub fn new(h: HWND) -> Self {
        Self(h.0 as isize)
    }
    pub fn hwnd(self) -> HWND {
        HWND(self.0 as *mut core::ffi::c_void)
    }
}

#[derive(Clone)]
pub struct EventSink {
    tx: Sender<AppEvent>,
    hwnd: SendHwnd,
}

impl EventSink {
    pub fn new(tx: Sender<AppEvent>, hwnd: SendHwnd) -> Self {
        Self { tx, hwnd }
    }

    pub fn send(&self, ev: AppEvent) {
        if self.tx.send(ev).is_ok() {
            unsafe {
                let _ = PostMessageW(self.hwnd.hwnd(), WM_APP_EVENT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// What Apple Music said about the user's token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleMusicStatus {
    /// The token works; Apple's synced lyrics come first from now on.
    Accepted,
    /// Apple refuses the token (expired, signed out, copied wrong).
    Rejected,
    /// Apple couldn't be reached to check; lookups will try again.
    Unreachable,
    /// The token works, but the account gets no lyrics (no subscription?).
    NoAccess,
}

#[derive(Clone, Debug)]
pub enum LyricsResult {
    /// `ruby`: each line's pieces with their readings (empty = none needed).
    /// `wants_ja_readings`: kanji went unread for want of the Japanese
    /// readings add-on (`services::romanize::Pronounced`).
    Found { lyrics: Lyrics, source: String, ruby: Vec<Vec<Ruby>>, wants_ja_readings: bool },
    /// Asked for another copy, none came: the lyrics shown stay, with this
    /// line under them.
    Kept(String),
    /// The song is marked instrumental (no words to show).
    Instrumental,
    NotFound,
    Error(String),
}

pub enum AppEvent {
    /// The default microphone's mute: on (true) or off; its first report is
    /// the state at start (`services::audio`).
    MicMute(bool),
    /// An app took the camera (`on`) or the last one let it go; the app's
    /// name ("" where Windows names it only by a code).
    Camera { on: bool, app: String },
    /// Whether any app uses the camera or the microphone now (at the
    /// watcher's start, then each time that changes): the privacy dot.
    InUse { device: crate::services::camera::Device, any: bool },
    /// The meeting being handed over, as it goes (`services::notes`).
    Notes(Box<poni_core::notes::Reply>),
    /// The meeting's recording stopped by itself: the longest meeting taken,
    /// or the disk wouldn't take more (`services::notes`).
    NotesStopped(poni_core::notes::CaptureIssue),
    /// Another window came to the front (Screen time, from the full-screen
    /// watcher's hook).
    FrontWindow(isize),
    /// An app's icon for the Screen time page (its program's key).
    ScreenIcon(String, crate::gfx::Image),
    /// Text copied in another app (the Clipboard add-on's listener).
    ClipboardText(String),
    /// The current media session changed (None = nothing playing / no session).
    Media(Option<MediaSession>),
    /// Only the timeline/playback state of the current track changed.
    MediaTimeline { track_key: String, timeline: Timeline },
    /// Album art finished decoding for a track.
    MediaArt { track_key: String, art: Option<Image> },
    Lyrics { track_key: String, result: LyricsResult },
    /// The Ping add-on's last echo: its round trip in ms, or None (lost).
    Ping(Option<u32>),
    /// The Net speed add-on's last second: bytes a second down and up.
    NetSpeed(u64, u64),
    /// The outcome of checking or using the user's Apple Music token.
    AppleMusic(AppleMusicStatus),
    /// Master volume changed (0..=1).
    Volume { level: f32, muted: bool },
    Power(PowerState),
    Bluetooth { name: String, connected: bool, battery: Option<u8>, audio: bool },
    /// A full-screen app took over (or left) the island's monitor. `true` is
    /// sent again when another window comes to the foreground while the
    /// monitor stays full-screen, so the island can be raised back on top.
    Fullscreen(bool),
    /// Another window came to the foreground on a monitor that isn't
    /// full-screen. It may have made itself topmost and now cover the island.
    Foreground,
    /// Step aside: the app windows at the top edge of the island's monitor
    /// changed (a browser maximized or restored, a window snapped or dragged
    /// to the top). Screen pixels (left, top, right, bottom), each clipped
    /// to the thin band along the edge.
    TopWindows(Vec<[i32; 4]>),
    /// Files dropped on the island.
    ShelfAdd(Vec<String>),
    /// Files are being dragged over the island (true) or left (false).
    DragHover(bool),
    ShelfThumb { path: String, image: Option<Image> },
    /// Phone drop's server: a phone opened the page, asked, sent, gave up.
    Phone(poni_core::phonedrop::Event),
    /// Paired phones: pairing done, the list changed, files from a phone.
    Paired(poni_core::pairdrop::MeetEvent),
    /// Where an add-on's files stand (`services::addons`).
    Addon { id: &'static str, status: poni_core::addons::Status },
    /// Where Windows says the PC is (`services::location`), for prayer times.
    Located(crate::services::location::Located),
    /// One of prayer times' online city files (`services::cities`).
    Cities { file: String, got: Result<poni_core::prayer::World, String> },
    /// Notifications: what Windows allows, and new notifications
    /// (`services::notifications`).
    Notify(crate::services::notifications::NotifyEvent),
    /// The adzan finished playing, or couldn't play on.
    AdzanEnded,
    /// Start with Windows is on (true) or off, read for the Settings page.
    Autostart(bool),
    /// The Glass theme's screen copy has new pixels (or stopped).
    Backdrop,
}

impl AppEvent {
    /// Events whose handler asks for a frame itself, only when what shows
    /// changed: they come every second, and a frame for each would keep
    /// the UI thread, the GPU and DWM busy while the island rests.
    pub fn draws_itself(&self) -> bool {
        matches!(self, AppEvent::Ping(_) | AppEvent::NetSpeed(..))
    }

    /// A short name for the frame-stall log: which handler took the time.
    pub fn kind(&self) -> &'static str {
        match self {
            AppEvent::MicMute(..) => "AppEvent::MicMute",
            AppEvent::FrontWindow(..) => "AppEvent::FrontWindow",
            AppEvent::ScreenIcon(..) => "AppEvent::ScreenIcon",
            AppEvent::ClipboardText(..) => "AppEvent::ClipboardText",
            AppEvent::Media(..) => "AppEvent::Media",
            AppEvent::Ping(..) => "AppEvent::Ping",
            AppEvent::NetSpeed(..) => "AppEvent::NetSpeed",
            AppEvent::AppleMusic(..) => "AppEvent::AppleMusic",
            AppEvent::Power(..) => "AppEvent::Power",
            AppEvent::Fullscreen(..) => "AppEvent::Fullscreen",
            AppEvent::TopWindows(..) => "AppEvent::TopWindows",
            AppEvent::ShelfAdd(..) => "AppEvent::ShelfAdd",
            AppEvent::DragHover(..) => "AppEvent::DragHover",
            AppEvent::Phone(..) => "AppEvent::Phone",
            AppEvent::Paired(..) => "AppEvent::Paired",
            AppEvent::Located(..) => "AppEvent::Located",
            AppEvent::Notify(..) => "AppEvent::Notify",
            AppEvent::Autostart(..) => "AppEvent::Autostart",
            AppEvent::Notes(..) => "AppEvent::Notes",
            AppEvent::NotesStopped(..) => "AppEvent::NotesStopped",
            AppEvent::Foreground => "AppEvent::Foreground",
            AppEvent::AdzanEnded => "AppEvent::AdzanEnded",
            AppEvent::Backdrop => "AppEvent::Backdrop",
            AppEvent::Camera { .. } => "AppEvent::Camera",
            AppEvent::InUse { .. } => "AppEvent::InUse",
            AppEvent::MediaTimeline { .. } => "AppEvent::MediaTimeline",
            AppEvent::MediaArt { .. } => "AppEvent::MediaArt",
            AppEvent::Lyrics { .. } => "AppEvent::Lyrics",
            AppEvent::Volume { .. } => "AppEvent::Volume",
            AppEvent::Bluetooth { .. } => "AppEvent::Bluetooth",
            AppEvent::ShelfThumb { .. } => "AppEvent::ShelfThumb",
            AppEvent::Addon { .. } => "AppEvent::Addon",
            AppEvent::Cities { .. } => "AppEvent::Cities",
        }
    }
}
