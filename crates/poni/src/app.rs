//! The app: owns the island window, state, renderer and services; routes
//! window messages, service events and page commands.

mod agenda;
mod backup;
mod clipboard;
mod events;
mod frame;
mod helper;
mod input;
mod lock;
mod music;
mod notices;
mod opening;
mod placement;
mod popups;
mod prayers;
mod screen_time;
mod selftest_hooks;
mod settings_ui;

use crate::activities::{self, Mode};
use crate::clock;
use crate::commands::{Command, MediaCmd, NotifyCmd};
use crate::events::{AppEvent, EventSink, SendHwnd, WM_APP_APPBAR, WM_APP_EVENT, WM_APP_FRAME, WM_APP_TRAY};
use crate::gfx::{px_rect, px_union, scale_about, union_rect, Canvas, Gfx, HitMask};
use crate::icons::Icon;
use crate::island::{Geom, Island, SHOULDER};
use crate::pages::{self, PageKind};
use crate::paths;
use crate::pill;
use crate::services::notifications::NotifyEvent;
use crate::services::{self, Services};
use crate::settings_host::{self, SettingsWindow};
use crate::settings_window::Section;
use crate::state::{
    AppState, HudKind, InlineAction, Locate, LyricsState, LyricsStatus, MediaSession, Notice, NoticeAction, NotifyAccess, PowerState, PrayerState,
};
use crate::tray::{self, Tray};
use crate::ui::{wid, CursorKind, Hit, Input, KeyInput, MouseButton, Ui};
use crate::window::{self, FrameClock, FrameTick, MonitorInfo};
use crate::{dragdrop, selftest, shell};
use poni_core::spot;
use poni_core::addons::Status as AddonStatus;
use poni_core::frametime::{ambient_divisor, trace_line, worst_note, worst_window, FrameRow, Handler, MotionStats, StallCount};
use poni_core::geom::{palette, Color, Point, Rect};
use poni_core::prayer::{Due, PlaceList, Prayer, PrayerMoment};
use poni_core::settings::{IdleStyle, PrayerSound, Settings, Theme};
use poni_core::settings::{LockKey, MicKey, MonitorChoice};
use poni_core::store::{load_json, save_json_atomic, LoadOutcome, Store};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
use windows::core::{w, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use self::helper::power_note;

/// Not exported by windows-rs 0.58's WindowsAndMessaging module.
const WM_MOUSELEAVE: u32 = 0x02A3;

const TIMER_HOVER: usize = 1;
const TIMER_COLLAPSE: usize = 2;
const TIMER_WAKE: usize = 3;
const TIMER_SAVE: usize = 4;
const TIMER_MINUTE: usize = 6;
pub const TIMER_SELFTEST: usize = 7;
const TIMER_TRAY: usize = 8;
const TIMER_RAISE: usize = 9;
/// Make way: while the island is out of the pointer's way, how often to
/// look whether the pointer left (the window no longer takes the mouse
/// there, so no message says so). Runs only while it makes way.
const TIMER_MAKE_WAY: usize = 10;
/// Screen time's look once a minute (`screentime::CHECK_MS`): idle, the day,
/// a cut so the page and the file keep up. Only while it's on and someone
/// is there (not locked, screen on).
const TIMER_SCREEN: usize = 11;
/// A moment after a key that switches the keyboard's language: Windows has
/// switched it by then, and the pop-up says which. One-shot.
const TIMER_LANGUAGE: usize = 12;
/// After the brightness changed, Windows' own pop-up is put away again this
/// often, this many times (it may come a moment after Windows' word).
const TIMER_OSD: usize = 13;
/// The next event reminder (Today's calendar): one-shot, set for when it's
/// due (at most 6 hours ahead, then set again), only while there's one.
const TIMER_AGENDA: usize = 14;
const AGENDA_MAX_WAIT_MS: i64 = 6 * 3600 * 1000;
/// Clipboard history: one-shot, set for when the first unpinned copy
/// expires (at most 6 hours ahead, then set again), only while there is one.
const TIMER_CLIP_EXPIRE: usize = 16;
/// The island closed and stayed closed this long: what drawing its pages left
/// in memory goes back to Windows. Set by each close and gone with the next
/// open; long enough that opening it again right away finds everything
/// still there. It fires twice, then stops: `Gfx::rest`, and once the GPU is
/// done with what that let go of, `Gfx::trim`.
const TIMER_REST: usize = 17;
const REST_AFTER_MS: u32 = 20_000;
const REST_TRIM_MS: u32 = 1000;
/// Another app's media while a song plays: one-shot, set when it comes and
/// gone when either one goes.
const TIMER_MEDIA_WAIT: usize = 15;
/// Alt+Shift+S pauses and resumes the Script page's reading from any app.
const HOTKEY_SCRIPT: i32 = 2;
/// Ctrl+Alt+I: lock the island or unlock it (Settings > Island).
const HOTKEY_LOCK: i32 = 3;
/// Ctrl+Alt+M: mute the microphone or unmute it (Settings > Pop-ups).
const HOTKEY_MIC: i32 = 4;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Posted messages that arrived while the app was borrowed (a nested
    /// message loop ran inside a handler). Replayed when the borrow ends.
    static MISSED: RefCell<Vec<(u32, WPARAM, LPARAM)>> = const { RefCell::new(Vec::new()) };
    /// A WM_APP_FRAME was swallowed: re-arm the frame clock.
    static FRAME_MISSED: Cell<bool> = const { Cell::new(false) };
}

/// Modal work that must run without the App borrowed (it pumps messages).
pub enum Deferred {
    DragOut(Vec<String>),
    Menu(POINT),
    /// One of the Settings window's menus.
    Pick(Pick),
}

/// What a row of one of those menus sets.
#[derive(Clone, Debug)]
enum Picked {
    LockApp(poni_core::settings::LockApp),
    LockKey(LockKey),
    MicKey(MicKey),
    /// None: the last open tab.
    StartPage(Option<PageKind>),
}

/// A menu of choices in the Settings window.
#[derive(Clone, Copy, Debug)]
pub enum Pick {
    LockApps,
    LockKey,
    MicKey,
    StartPage,
}

pub fn main_entry() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let selftest_dir = args.iter().position(|a| a == "--selftest").map(|i| args.get(i + 1).cloned().unwrap_or_else(|| "selftest-out".into()));
    if let Some(dir) = &selftest_dir {
        let home = std::path::Path::new(dir).join("home");
        let _ = std::fs::remove_dir_all(&home);
        std::env::set_var("PONI_HOME", &home);
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // Single instance (the self-test may run next to a normal instance).
    // Before the log: a second start mustn't roll over the file the running
    // copy writes to.
    let mutex_name = if selftest_dir.is_some() { w!("Local\\Hihu.Island.SelfTest") } else { w!("Local\\Hihu.Island") };
    let _mutex = unsafe { CreateMutexW(None, true, mutex_name) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return 0;
    }
    crate::plog::init(paths::log_path());
    pinfo!("Hihu {} starting (args: {:?})", env!("CARGO_PKG_VERSION"), &args[1..]);
    let selftest = selftest_dir.is_some();
    std::panic::set_hook(Box::new(move |info| {
        perror!("panic: {info}");
        // A panic in the island's own thread ends Hihu without Quit's clean-up
        // (it can't unwind out of a window procedure): give Windows its
        // notification banners and its volume and brightness bar back here.
        // On another thread Hihu goes on, and so does what it took.
        if !selftest && std::thread::current().name() == Some("main") {
            services::banners::Banners::load().set(&Default::default());
            services::osd::restore();
        }
    }));

    if let Err(e) = unsafe { OleInitialize(None) } {
        perror!("OleInitialize failed: {e}");
        return 2;
    }
    if crate::autostart::store_packaged() {
        pinfo!("running as the Microsoft Store package");
    } else if crate::autostart::packaged() {
        pinfo!("running with the identity package (notifications can be read)");
    }
    let code = match run(selftest_dir) {
        Ok(code) => code,
        Err(e) => {
            perror!("fatal: {e}");
            3
        }
    };
    unsafe { OleUninitialize() };
    pinfo!("Hihu exiting with code {code}");
    code
}

fn run(selftest_dir: Option<String>) -> Result<i32> {
    window::register_classes(island_wndproc, helper_wndproc)?;
    if let Err(e) = settings_host::register(settings_wndproc) {
        pwarn!("settings window: class not registered ({e})");
    }
    let hwnd = window::create_island_window()?;
    let helper = window::create_helper_window()?;
    pinfo!("windows created");

    let (raw_settings, s_out): (Settings, _) = poni_core::store::load_json_lenient(&paths::settings_path());
    if let Some(m) = s_out.message() {
        pwarn!("settings: {m}");
    }
    let settings = raw_settings.clone().sanitized();
    // Write new files, and write migrated / clamped values back so a
    // migration (e.g. the v2 hover delay) happens once and sticks.
    // A damaged file was moved aside by the load: what was recovered is written
    // back at once, or the next start would find none and take the defaults. No
    // backup copy is made of that, so the good one stays.
    if matches!(s_out, LoadOutcome::Recovered(_)) {
        if let Err(e) = poni_core::store::write_json_atomic(&paths::settings_path(), &settings) {
            pwarn!("saving settings failed: {e}");
        }
    } else if s_out == LoadOutcome::Missing || (settings != raw_settings && s_out.writable()) {
        if let Err(e) = save_json_atomic(&paths::settings_path(), &settings) {
            pwarn!("saving settings failed: {e}");
        } else if s_out != LoadOutcome::Missing {
            pinfo!("settings: wrote back migrated / out-of-range values (v{})", settings.settings_version);
        }
    }
    let (store, d_out): (Store, _) = load_json(&paths::store_path());
    if let Some(m) = d_out.message() {
        pwarn!("data: {m}");
    }
    if matches!(d_out, LoadOutcome::Recovered(_)) {
        if let Err(e) = poni_core::store::write_json_atomic(&paths::store_path(), &store) {
            pwarn!("saving data failed: {e}");
        }
    }

    let (tx, rx) = mpsc::channel();
    let sink = EventSink::new(tx, SendHwnd::new(hwnd));
    let app = App::new(hwnd, helper, sink, rx, settings, store, selftest_dir, s_out.writable(), d_out.writable())?;
    APP.with(|c| *c.borrow_mut() = Some(app));
    with_app(|app| app.start());
    pinfo!("started; entering message loop");

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let code = APP.with(|c| c.borrow_mut().take().map(|mut a| a.shutdown()).unwrap_or(0));
    Ok(code)
}

/// Run `f` with the app if it isn't already borrowed (re-entrancy safe).
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    let (r, hwnd) = APP.with(|c| match c.try_borrow_mut() {
        Ok(mut g) => match g.as_mut() {
            Some(app) => {
                let r = f(app);
                if FRAME_MISSED.with(|m| m.replace(false)) {
                    app.clock.frame_handled();
                    app.request_frame();
                }
                (Some(r), Some(app.hwnd))
            }
            None => (None, None),
        },
        Err(_) => (None, None),
    });
    // Re-post messages a nested loop swallowed while we were borrowed.
    if let Some(hwnd) = hwnd {
        let missed = MISSED.with(|m| std::mem::take(&mut *m.borrow_mut()));
        for (msg, wp, lp) in missed {
            unsafe {
                let _ = PostMessageW(hwnd, msg, wp, lp);
            }
        }
    }
    r
}

/// Remember a message that couldn't be handled because the app was borrowed.
fn note_missed(msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    match msg {
        WM_APP_FRAME => {
            FRAME_MISSED.with(|f| f.set(true));
            true
        }
        WM_APP_EVENT | WM_MOUSELEAVE | WM_TIMER | WM_LBUTTONUP | WM_APP_TRAY | WM_APP_APPBAR => {
            MISSED.with(|m| {
                let mut v = m.borrow_mut();
                if v.len() < 64 && !(msg != WM_TIMER && v.iter().any(|x| x.0 == msg && x.1 == wp)) {
                    v.push((msg, wp, lp));
                }
            });
            true
        }
        _ => false,
    }
}

unsafe extern "system" fn island_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut deferred = Vec::new();
    let res = with_app(|app| app.handle_island(msg, wp, lp, &mut deferred));
    for d in deferred {
        run_deferred(d);
    }
    match res {
        Some(Some(r)) => r,
        Some(None) => DefWindowProcW(hwnd, msg, wp, lp),
        None if note_missed(msg, wp, lp) => LRESULT(0),
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn helper_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut deferred = Vec::new();
    let res = with_app(|app| app.handle_helper(msg, wp, lp, &mut deferred));
    for d in deferred {
        run_deferred(d);
    }
    match res {
        Some(Some(r)) => r,
        Some(None) => DefWindowProcW(hwnd, msg, wp, lp),
        // Helper messages are re-posted to the island window, which forwards
        // tray/appbar ids back to the helper handler.
        None if matches!(msg, WM_APP_TRAY | WM_APP_APPBAR) => {
            let _ = note_missed(msg, wp, lp);
            LRESULT(0)
        }
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// The Settings window's messages (`settings_window`).
unsafe extern "system" fn settings_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut deferred = Vec::new();
    let res = with_app(|app| app.handle_settings_window(hwnd, msg, wp, lp, &mut deferred));
    for d in deferred {
        run_deferred(d);
    }
    match res {
        Some(Some(r)) => r,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn run_deferred(d: Deferred) {
    match d {
        Deferred::DragOut(paths) => {
            with_app(|app| app.release_mouse());
            if let Err(e) = dragdrop::drag_out(&paths) {
                pwarn!("drag out failed: {e}");
            }
            with_app(|app| app.request_frame());
        }
        Deferred::Menu(pt) => {
            let Some((helper, items)) = with_app(|app| {
                // Right-clicked on the open island (the tray's menu leaves it as it is).
                app.menu_open = app.expanded && app.hovering;
                (app.helper, tray::menu_items(&app.st.settings, app.st.pinned, app.locked()))
            }) else {
                return;
            };
            let cmd = tray::show_menu(helper, pt, &items);
            with_app(|app| {
                app.menu_closed();
                if let Some(cmd) = cmd {
                    app.on_menu(cmd);
                }
            });
        }
        Deferred::Pick(what) => {
            // The menu runs a message loop of its own: the app isn't borrowed
            // meanwhile, so the island, the volume keys and a sign-out go on.
            let Some(Some((owner, choices, labels))) = with_app(|app| app.pick_choices(what)) else { return };
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            let chosen = tray::pick(owner, pt, &labels);
            with_app(|app| app.picked(chosen.and_then(|i| choices.get(i)).cloned()));
        }
    }
}

pub struct App {
    hwnd: HWND,
    helper: HWND,
    gfx: Gfx,
    pub st: AppState,
    island: Island,
    mode: Mode,
    input: Input,
    hits: Vec<Hit>,
    hovering: bool,
    expanded: bool,
    drag_hover: bool,
    text_focus: bool,
    prev_foreground: HWND,
    monitor: MonitorInfo,
    /// The Settings window, while it is open.
    settings_win: Option<SettingsWindow>,
    clock: FrameClock,
    sink: EventSink,
    rx: Receiver<AppEvent>,
    services: Option<Services>,
    /// The Glass theme's screen copy, light/dark choice and glass.
    glass: crate::glass::Glass,
    /// Prayer times' adzan, while it plays.
    adzan: services::adzan::AdzanPlayer,
    /// The glass was still changing on the last frame (turning light or dark).
    glass_moving: bool,
    /// The cover's shade in the closed island's black (Settings > Music and
    /// lyrics > Cover's colour): the colour, and how much of it shows now
    /// (0..=1), easing in and out over [`TINT_S`].
    tint: (Color, f32),
    /// Animation time of the last frame (the vblank it was shown on).
    last_frame_t: f64,
    /// The window: a fixed-size surface the island is drawn in, centred on
    /// the monitor unless the island was dragged along the top edge.
    surface: Surface,
    /// The island's centre in the window, DIPs (where it hangs from): where
    /// it rests (`home_cx`), unless its outline needs more room there.
    cx: f32,
    /// Where the island's centre rests in the window, DIPs: the window's
    /// middle, or off it once dragged towards an edge (`place_surface`).
    home_cx: f32,
    /// Canvas pixels drawn last frame (the next frame clears them).
    prev_canvas_px: Option<RECT>,
    /// GPU renderer: the hit mask last pushed to the window, and when.
    mask: Option<(HitMask, f64)>,
    /// Smoothness of the morph in progress (logged when it settles).
    motion: Option<MotionStats>,
    motion_name: &'static str,
    /// Motions logged so far, and when a hitchy one was last logged.
    motions_logged: u32,
    hitch_logged_at: f64,
    /// Per-frame timing of the morph in progress (for the log): vblanks
    /// since the last frame, ms from vblank to drawing, to draw, to present
    /// and to update the hit mask, and the UI thread's work in between.
    trace: Vec<FrameRow>,
    /// While a morph runs: seconds the UI thread spent in message and event
    /// handlers since the last frame, the longest single one, and when the
    /// last frame was drawn.
    work_acc: f64,
    work_worst: Handler,
    trace_prev_t: f64,
    /// Morphs since start, and how many had a gap over 100 ms.
    stalls: StallCount,
    /// DWM's counters when the morph began (refreshes, frames composed,
    /// frames missed), to tell our dropped frames from the compositor's.
    dwm_at_start: Option<(u64, u64, u64)>,
    /// Log lines written off the frame path (file writes can take tens of ms).
    log_queue: Vec<String>,
    /// Self-test: read the next frame back, and where it was.
    capture_next: bool,
    capture_rect: RECT,
    fullscreen_hidden: bool,
    /// The last full-screen state reported, hidden or not.
    fullscreen_on: bool,
    /// Step aside: the app windows at the top edge of the island's monitor
    /// (screen pixels, cut to the band along it), as last reported.
    top_windows: Vec<[i32; 4]>,
    /// Make way for the pointer: the island stepped aside because the
    /// pointer came onto it (`Settings::make_way`), until it leaves.
    making_way: bool,
    /// The Clipboard add-on's listener (its own thread; None while it's off).
    clip_listener: Option<services::clipboard::ClipboardHistory>,
    /// The Ping add-on's thread, while it pings (`sync_ping`).
    pinger: Option<services::ping::Pinger>,
    /// When the closed island's ping number last changed (it changes at
    /// most every `PING_EVERY_S`, unless echoes are lost or come back).
    ping_shown_at: f64,
    /// The Net speed add-on's thread, while it reads (`sync_net_speed`).
    net_meter: Option<services::netspeed::NetMeter>,
    /// Text we put on the clipboard ourselves, not to record it again.
    own_clip: Option<String>,
    /// The history's change counter when it was last saved.
    clip_saved: u64,
    /// The saved history may be saved over (false: it couldn't be read, nor
    /// moved aside).
    clip_writable: bool,
    /// Screen time's tracker (None while it's off), and whether its days
    /// changed since they were saved.
    screen: Option<crate::screentime::Tracker>,
    screen_dirty: bool,
    /// Show in screenshots off: what Windows was last asked (None: not yet).
    capture_hidden: Option<bool>,
    /// Follow-up raises still due (TIMER_RAISE).
    raises_left: u8,
    /// Window classes already logged for covering the island (once each).
    covered_by: HashSet<String>,
    shown: bool,
    /// Alt+Shift+S is registered (only while the Script page can read).
    script_hotkey: bool,
    /// The Script page has asked for the island to stay out of screen capture.
    script_excluded: bool,
    /// A reading held the island open at the last tick.
    script_held: bool,
    /// The Script page was on screen at the last tick.
    script_shown: bool,
    tray: Option<Tray>,
    taskbar_created_msg: u32,
    selftest: Option<selftest::SelfTest>,
    exit_code: i32,
    /// Settings as last written to disk (to diff page-made changes).
    saved_settings: Settings,
    /// Settings as the app last acted on them: the same as the saved ones
    /// unless settings.json can't be written.
    applied_settings: Settings,
    /// False when the file existed but couldn't be read: never overwrite it.
    settings_writable: bool,
    store_writable: bool,
    /// The current press started as a double-click (its click is ignored).
    dbl_press: bool,
    /// Pending high surrogate from WM_CHAR.
    high_surrogate: Option<u16>,
    /// Unconsumed wheel notches accumulated for page switching.
    wheel_acc: f32,
    wheel_t: f64,
    page_switch_t: f64,
    /// Session locked / display off: pause ambient animation.
    session_locked: bool,
    display_off: bool,
    tray_retries: u32,
    /// Content of the previous mode, fading out while the outline morphs:
    /// (mode, start time, its geometry, the opacity it fades from).
    outgoing: Option<(Mode, f64, Geom, f32)>,
    /// A page switch in progress: (from page, start time, slide direction).
    page_anim: Option<(PageKind, f64, f32)>,
    /// Where the hover (dwell) timer was last armed; None when it isn't.
    hover_arm: Option<Point>,
    /// The pointer left the open island: close it on the next frame.
    collapse_due: bool,
    /// When the pointer last closed the island by leaving it.
    left_at: f64,
    /// The right-click menu is open over the open island. The pointer on
    /// the menu has left the island as far as Windows is concerned, so the
    /// menu holds the island open until it closes.
    menu_open: bool,
    /// Whether the island floated when the window was last laid out (its
    /// room differs: see `sync_room`).
    laid_floating: bool,
    /// The spot along the top edge (`Settings::island_x`) the window was
    /// last laid out for (see `sync_spot`).
    laid_spot: Option<f32>,
    /// A press on the closed island, which a sideways move turns into a drag.
    grab: Option<Grab>,
    /// Notifications' listener while it is on; None while it's
    /// off, in the download (no package identity) and in the self-test.
    notify: Option<services::notifications::Listener>,
    /// Windows' own pop-ups hidden for the apps the island shows.
    banners: services::banners::Banners,
    /// The keyboard layout last shown (or found), and the screen's
    /// brightness Windows last reported: a pop-up only for a change.
    keyboard_layout: Option<isize>,
    brightness: Option<u8>,
    /// The microphone's mute as last reported (None: not yet).
    mic_muted: Option<bool>,
    /// Who uses the camera, watched while its pop-up is on.
    camera: Option<services::camera::Camera>,
    /// Locked (Ctrl+Alt+I or the tray): the island doesn't open and takes
    /// no clicks, until unlocked. Not kept: Hihu starts unlocked.
    island_locked: bool,
    /// One of the apps that lock the island (Settings > Island > Lock in
    /// these apps) is in front.
    front_locks: bool,
    /// The program in front the last time one of the picked apps was
    /// judged (lowercase file name), empty when it was unknown.
    front_key: String,
    /// Ctrl+Alt+I unlocked the island while it locks by itself (a
    /// full-screen app, a picked app); it locks again once that app leaves
    /// the front and comes back.
    auto_unlocked: bool,
    /// The picked app that unlock was for (empty: a full-screen app).
    unlocked_app: String,
    /// The picked app that left the front while unlocked so, and when (mono
    /// seconds): back within [`UNLOCK_GRACE_S`] (an overlay, an IME took the
    /// front for a moment), it stays unlocked.
    unlock_left: Option<(String, f64)>,
    /// The combination registered for the lock shortcut, if any.
    lock_hotkey: Option<LockKey>,
    /// Registering it failed (taken by another app) and was logged; the
    /// next failure of a retry stays quiet.
    lock_hotkey_failed: bool,
    /// The same two for the mute shortcut.
    mic_hotkey: Option<MicKey>,
    mic_hotkey_failed: bool,
    /// Who uses the microphone, watched while the privacy dot is on.
    mic_watch: Option<services::camera::Camera>,
    /// Looks left for a language switch after its keys.
    language_looks: u8,
    /// Looks left to put Windows' brightness pop-up away.
    osd_looks: u8,
    /// TIMER_REST fired once since the island closed; next it trims.
    rested: bool,
    /// The minute (local, from 1970) up to which event reminders were shown.
    agenda_done: i64,
    /// Another app's media while a song plays, and since when: it takes the
    /// song's place only once it has lasted MEDIA_WAIT_MS (a message's sound
    /// in a browser, a game's chime, are gone by then).
    media_wait: Option<(MediaSession, f64)>,
    /// The app whose waiting media is now let through.
    media_let: Option<String>,
    /// Reminders put off for 10 minutes: when (local minute), the notice's
    /// words, the task (None: an event) and either's id. In memory only.
    snoozed: Vec<(i64, String, String, Option<u64>, u64)>,
    /// screentime.json could be read (or wasn't there): it may be saved.
    screen_writable: bool,
    /// The apps whose icons were asked for since Screen time came on.
    icons_asked: std::collections::HashSet<String>,
    /// The event or task the reminder on show is for (its "10 min").
    reminded: u64,
}

/// The island window: position and size in screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Surface {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// A press on the closed island: let go where it was, it opens the
/// island; moved sideways first, it drags the island along the top edge.
#[derive(Clone, Copy, Debug)]
struct Grab {
    /// Where the pointer was pressed, screen pixels across.
    from_px: i32,
    /// The island's centre then, DIPs from the monitor's left edge.
    centre: f32,
    /// The pointer went past `spot::DRAG_SLOP`: a drag, not a click.
    moved: bool,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    fn new(
        hwnd: HWND,
        helper: HWND,
        sink: EventSink,
        rx: Receiver<AppEvent>,
        settings: Settings,
        store: Store,
        selftest_dir: Option<String>,
        settings_writable: bool,
        store_writable: bool,
    ) -> Result<Self> {
        let monitor = window::pick_monitor(settings.monitor);
        let gfx = Gfx::new(monitor.dpi as f32, hwnd)?;
        let mut st = AppState::new(settings, store);
        st.now = clock::mono();
        st.local = clock::local_now();
        st.unix = clock::unix_now();
        st.accent = theme_accent(st.settings.theme);
        // Notifications only where Windows lets this copy read them (the Store copy).
        st.notify_can = crate::autostart::packaged();
        let mode = Mode::Idle;
        let mut island = Island::new(activities::geom(&mode, &st));
        island.set_floating(pill::on(st.settings.theme).then_some(pill::TOP_GAP));
        let clock = FrameClock::start(SendHwnd::new(hwnd), monitor.handle);
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let selftest = selftest_dir.map(selftest::SelfTest::new);
        let saved_settings = st.settings.clone();
        Ok(Self {
            hwnd,
            helper,
            gfx,
            st,
            island,
            mode,
            input: Input::default(),
            hits: Vec::new(),
            hovering: false,
            expanded: false,
            drag_hover: false,
            text_focus: false,
            prev_foreground: HWND::default(),
            monitor,
            settings_win: None,
            clock,
            sink,
            rx,
            services: None,
            glass: crate::glass::Glass::new(services::apps_use_light_theme()),
            adzan: Default::default(),
            glass_moving: false,
            tint: (Color::black(1.0), 0.0),
            last_frame_t: 0.0,
            surface: Surface::default(),
            cx: 0.0,
            home_cx: 0.0,
            prev_canvas_px: None,
            mask: None,
            motion: None,
            work_acc: 0.0,
            work_worst: Handler::default(),
            trace_prev_t: 0.0,
            stalls: StallCount::default(),
            motion_name: "morph",
            motions_logged: 0,
            hitch_logged_at: f64::NEG_INFINITY,
            trace: Vec::new(),
            dwm_at_start: None,
            log_queue: Vec::new(),
            capture_next: false,
            capture_rect: RECT::default(),
            fullscreen_hidden: false,
            fullscreen_on: false,
            top_windows: Vec::new(),
            making_way: false,
            clip_listener: None,
            pinger: None,
            ping_shown_at: 0.0,
            net_meter: None,
            own_clip: None,
            clip_saved: 0,
            clip_writable: true,
            screen: None,
            screen_dirty: false,
            capture_hidden: None,
            raises_left: 0,
            covered_by: HashSet::new(),
            shown: false,
            script_hotkey: false,
            script_excluded: false,
            script_held: false,
            script_shown: false,
            tray: None,
            taskbar_created_msg,
            selftest,
            exit_code: 0,
            applied_settings: saved_settings.clone(),
            saved_settings,
            settings_writable,
            store_writable,
            dbl_press: false,
            high_surrogate: None,
            wheel_acc: 0.0,
            wheel_t: 0.0,
            page_switch_t: 0.0,
            session_locked: false,
            display_off: false,
            tray_retries: 0,
            outgoing: None,
            page_anim: None,
            hover_arm: None,
            collapse_due: false,
            left_at: f64::NEG_INFINITY,
            menu_open: false,
            laid_floating: false,
            laid_spot: None,
            grab: None,
            notify: None,
            banners: services::banners::Banners::load(),
            keyboard_layout: None,
            brightness: None,
            mic_muted: None,
            camera: None,
            mic_watch: None,
            island_locked: false,
            front_locks: false,
            front_key: String::new(),
            auto_unlocked: false,
            unlocked_app: String::new(),
            unlock_left: None,
            lock_hotkey: None,
            lock_hotkey_failed: false,
            mic_hotkey: None,
            mic_hotkey_failed: false,
            language_looks: 0,
            osd_looks: 0,
            rested: false,
            agenda_done: 0,
            media_wait: None,
            media_let: None,
            snoozed: Vec::new(),
            icons_asked: Default::default(),
            reminded: 0,
            screen_writable: true,
        })
    }

    fn start(&mut self) {
        self.layout_surface();
        let fake = self.selftest.is_some();
        self.st.power = services::power::query();
        pinfo!("renderer: power {}", power_note(&self.st.power));
        services::power::register(self.helper);
        if !fake {
            services::power::register_brightness(self.helper);
            self.sync_keys();
            self.sync_lock_hotkey();
            self.sync_mic_hotkey();
            self.sync_front_reports();
            // Pop-ups an earlier copy hid and couldn't put back (it ended
            // without quitting) come back now when Notifications won't run
            // this time; with it on, the listener's answer settles them.
            if !self.st.notifications_on() {
                self.sync_banners();
            }
            // A picked app already in front locks at once, not at its next event.
            if !self.st.settings.auto_lock_apps.is_empty() {
                self.front_recheck();
                self.lock_changed(false);
            }
            // Reminders from now on (one missed while Hihu was closed is past).
            self.agenda_done = self.local_minute();
            self.agenda_schedule();
            let s = &self.st.settings;
            if (s.hud_brightness || s.hud_volume) && s.hud_hide_windows_brightness {
                services::osd::hide();
            }
        }
        if !fake {
            self.services = Some(Services::start(&self.sink, self.hwnd, self.helper, &self.st.settings));
            self.sync_top_watch();
            // Notifications on: listen if Windows already allows it (its
            // question waits for the page's Allow).
            if self.st.notifications_on() {
                self.start_notify(false);
            }
            if self.st.clipboard_on() {
                self.clipboard_on();
            }
            self.sync_ping();
            self.sync_net_speed();
            if self.st.screentime_on() {
                self.screentime_on();
            }
            // Start with Windows keeps pointing at this exe.
            crate::autostart::refresh_path();
            // The Downloader left the app: the tools a copy from before kept
            // (yt-dlp, QuickJS, FFmpeg, about 28 MB) go, once.
            let tools = paths::addons_dir().join("downloader");
            if tools.exists() {
                std::thread::spawn(move || match std::fs::remove_dir_all(&tools) {
                    Ok(()) => crate::plog::write("INFO", "add-ons: the Downloader's old tools deleted"),
                    Err(e) => crate::plog::write("WARN", &format!("add-ons: the Downloader's old tools stay ({e})")),
                });
            }
            // Phone drop left the app: the paired phones' secrets a copy
            // from before kept go, once.
            let old_pairs = paths::old_paired_phones_path();
            if old_pairs.exists() {
                match std::fs::remove_file(&old_pairs) {
                    Ok(()) => crate::plog::write("INFO", "phone drop: the old paired phones file deleted"),
                    Err(e) => crate::plog::write("WARN", &format!("phone drop: the old paired phones file stays ({e})")),
                }
            }
            // Apple Music left the app: the token (and the web player's) a
            // copy from before kept goes, once. Its cached lyrics go with
            // the lyrics cache's pruning (`services::lyrics`).
            if self.selftest.is_none() {
                for path in paths::old_apple_music_paths() {
                    match std::fs::remove_file(&path) {
                        Ok(()) => crate::plog::write("INFO", "apple music: an old token file deleted"),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => crate::plog::write("WARN", &format!("apple music: an old token file stays ({e})")),
                    }
                }
            }
            // Meeting notes left the app: its Gemini key and the audio of a
            // meeting never written up go, once. The notes written to
            // Documents are the person's files and stay.
            if self.selftest.is_none() {
                let (audio, key) = (paths::old_notes_audio_dir(), paths::old_gemini_key_path());
                if audio.exists() || key.exists() {
                    std::thread::spawn(move || {
                        let _ = std::fs::remove_file(&key);
                        match std::fs::remove_dir_all(&audio) {
                            Ok(()) => crate::plog::write("INFO", "notes: Meeting notes' old key and audio deleted"),
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => crate::plog::write("WARN", &format!("notes: Meeting notes' old audio stays ({e})")),
                        }
                    });
                }
            }
            self.try_add_tray();
            services::power::register_session(self.helper);
        }
        if let Err(e) = dragdrop::register(self.hwnd, self.sink.clone()) {
            pwarn!("drop target registration failed: {e}");
        }
        // Shelf thumbnails load when the Shelf page first draws (pages/shelf.rs sync).
        self.schedule_minute_timer();
        // Said once: what's added or checked off this run is gone at the next.
        if !self.store_writable {
            self.st.now = clock::mono();
            self.st.notify(Icon::Calendar, palette::ORANGE, "Tasks and calendar won't be saved", "data.json can't be read; restart Hihu to retry", 15.0, None);
        }
        if let Some(t) = self.selftest.as_mut() {
            t.begin(&mut self.st);
            unsafe { SetTimer(self.hwnd, TIMER_SELFTEST, 50, None) };
        }
        self.request_frame();
    }

    fn shutdown(&mut self) -> i32 {
        self.save_now();
        self.save_settings();
        self.flush_clipboard();
        // With Hihu closed, Windows shows its own pop-ups again.
        self.banners.set(&Default::default());
        services::keys::set(self.helper, false, false, false);
        self.camera = None;
        self.mic_watch = None;
        if self.st.settings.hud_hide_windows_brightness && self.selftest.is_none() {
            services::osd::restore();
        }
        self.screen_close(self.st.unix);
        self.save_screentime(false);
        self.settings_win = None;
        self.set_script_hotkey(false);
        if self.lock_hotkey.take().is_some() {
            unsafe {
                let _ = UnregisterHotKey(self.helper, HOTKEY_LOCK);
            }
        }
        if self.mic_hotkey.take().is_some() {
            unsafe {
                let _ = UnregisterHotKey(self.helper, HOTKEY_MIC);
            }
        }
        self.glass.stop(self.hwnd, &mut self.gfx);
        if let Some(t) = self.tray.take() {
            t.remove();
        }
        if let Some(s) = self.services.take() {
            s.stop(self.helper);
        }
        dragdrop::revoke(self.hwnd);
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DestroyWindow(self.helper);
        }
        self.exit_code
    }

    /// Leave the message loop. Never call DestroyWindow while the app is
    /// borrowed: WM_DESTROY would re-enter and be swallowed.
    fn quit(&mut self, code: i32) {
        self.exit_code = code;
        self.clock.set_active(false);
        unsafe { PostQuitMessage(code) };
    }

    pub fn request_frame(&mut self) {
        self.clock.set_active(true);
    }

    /// Write settings only when they changed and the file is safe to overwrite.
    fn save_settings(&mut self) {
        self.applied_settings = self.st.settings.clone();
        if self.st.settings == self.saved_settings {
            return;
        }
        if !self.settings_writable {
            pwarn!("settings.json couldn't be read at start; not overwriting it");
            return;
        }
        match save_json_atomic(&paths::settings_path(), &self.st.settings) {
            Ok(()) => self.saved_settings = self.st.settings.clone(),
            Err(e) => pwarn!("saving settings failed: {e}"),
        }
    }

    fn save_now(&mut self) {
        if !self.store_writable {
            pwarn!("data.json couldn't be read at start; not overwriting it");
            return;
        }
        if let Err(e) = save_json_atomic(&paths::store_path(), &self.st.store) {
            pwarn!("saving data failed: {e}");
        }
    }
}

/// Diorama's own accent (which its day and night looks paint as theirs),
/// Windows' accent colour otherwise.
fn theme_accent(theme: Theme) -> Color {
    if theme == Theme::Diorama {
        poni_core::look::DIORAMA_ACCENT
    } else if theme == Theme::Glass {
        services::system_accent_base().unwrap_or(palette::BLUE)
    } else {
        services::system_accent().unwrap_or(palette::BLUE)
    }
}
