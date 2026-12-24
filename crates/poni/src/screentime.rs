//! Screen time's tracker (the Screen time add-on), on the UI thread.
//!
//! The full-screen watcher's foreground hook tells the app when another
//! window comes to the front (`AppEvent::FrontWindow`, only while the add-on
//! is on): the stretch that ends goes to the app that was in front
//! (`poni_core::screentime::Usage`), and a new one starts. The PC locked,
//! its screen off, or nobody touching it for [`IDLE_S`] ends the stretch
//! too, with nothing started until someone is back. A check once a minute
//! (only while the add-on is on and someone is there) notices the idle,
//! cuts the stretch so the page and the saved file keep up, and moves to a
//! new day at midnight.
//!
//! What's in front: the window's process, its program's name (lowercase,
//! the key) and the name its file gives ("Google Chrome"), read once per
//! program. A Store app runs in ApplicationFrameHost's frame: the app's
//! own process is the frame's child.

use poni_core::screentime::Usage;
use std::collections::HashMap;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE,
    GW_OWNER, WS_EX_TOOLWINDOW,
};

/// Nobody touched the PC for this long (seconds): the time since stops
/// counting, back to the last touch.
pub const IDLE_S: u64 = 5 * 60;
/// How often the tracker looks (ms): idle, midnight, and a cut so the page
/// and the file keep up. Only while the add-on is on and someone is there.
pub const CHECK_MS: u32 = 60_000;

/// An app in front.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Front {
    pub key: String,
    pub name: String,
    pub path: String,
}

struct Stretch {
    front: Front,
    since: i64,
    day: String,
}

#[derive(Default)]
pub struct Tracker {
    cur: Option<Stretch>,
    /// Program path -> the name its file gives (read once per program).
    names: HashMap<String, String>,
    /// Paused for idle (nobody touched the PC for [`IDLE_S`]).
    pub idle: bool,
    /// The latest moment a stretch was opened or closed at: time before it
    /// is already counted (or deliberately dropped), so a cut never goes back
    /// past it.
    edge: i64,
}

impl Tracker {
    /// The clock reads `now`. Set back (it was wrong, now it's right), what
    /// was counted up to the old time no longer bounds the new one: the next
    /// cut would add the whole jump to the app in front.
    pub fn clock(&mut self, now: i64) {
        if now < self.edge {
            self.edge = now;
            if let Some(s) = self.cur.as_mut() {
                s.since = s.since.min(now);
            }
        }
    }

    /// End the stretch under way at `now` (unix seconds), its time going to
    /// its app. True when anything was added.
    pub fn close(&mut self, usage: &mut Usage, now: i64) -> bool {
        self.edge = self.edge.max(now);
        let Some(s) = self.cur.take() else { return false };
        let secs = (now - s.since).max(0) as u64;
        usage.add(&s.day, &s.front.key, &s.front.name, &s.front.path, secs);
        secs > 0
    }

    /// Start a stretch of `front` (None: nothing to count, Hihu itself or the
    /// desktop), counted on `day`.
    pub fn open(&mut self, front: Option<Front>, now: i64, day: &str) {
        self.edge = self.edge.max(now);
        self.cur = front.map(|front| Stretch { front, since: now, day: day.to_string() });
    }

    /// The minute's cut while someone may be idle: end the stretch at `at`
    /// (the last touch) and start the next one there, so what comes after
    /// (an idle close at the same `at`) lands right and nothing counts
    /// twice. `at` never goes before the last open/close, and the new stretch
    /// never starts before `floor` (midnight: a day's time stays on its day).
    /// True when time was added.
    pub fn cut(&mut self, usage: &mut Usage, front: Option<Front>, at: i64, floor: i64, day: &str) -> bool {
        let at = at.max(self.edge);
        let added = self.close(usage, at);
        self.open(front, at.max(floor), day);
        added
    }

    /// The app in front now and since when (for the page's running total).
    pub fn current(&self) -> Option<(&Front, i64, &str)> {
        self.cur.as_ref().map(|s| (&s.front, s.since, s.day.as_str()))
    }

    /// End the stretch and start one for what's in front now (another window
    /// came to the front, or the minute's cut). True when time was added.
    pub fn switch(&mut self, usage: &mut Usage, hwnd: HWND, own_pid: u32, now: i64, day: &str) -> bool {
        let front = self.front_of(hwnd, own_pid);
        // Hihu itself in front (a click on the island): the app before keeps
        // counting, as the island sits on top of it.
        if front.is_none() && self.cur.is_some() && pid_of(hwnd) == Some(own_pid) {
            return false;
        }
        let added = self.close(usage, now);
        self.open(front, now, day);
        added
    }

    /// What should count after a look at the front window (the minute's cut,
    /// a return from the lock): like [`Tracker::switch`], one of Hihu's own
    /// windows in front (Settings, a click on the island) leaves the app
    /// before it counting, and only the desktop or nothing counts for none.
    pub fn foreground(&mut self, own_pid: u32) -> Option<Front> {
        let hwnd = unsafe { GetForegroundWindow() };
        let front = self.front_of(hwnd, own_pid);
        let own = front.is_none() && !hwnd.is_invalid() && pid_of(hwnd) == Some(own_pid);
        keep_on_own(front, own, self.cur.as_ref().map(|s| &s.front))
    }

    fn front_of(&mut self, hwnd: HWND, own_pid: u32) -> Option<Front> {
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = pid_of(hwnd)?;
        if pid == own_pid {
            return None;
        }
        let mut path = exe_path(pid)?;
        if file_name(&path).eq_ignore_ascii_case("ApplicationFrameHost.exe") {
            // A Store app: its own process owns a child of the frame.
            let child = store_app_pid(hwnd, pid)?;
            pid = child;
            path = exe_path(pid)?;
        }
        let key = file_name(&path).to_lowercase();
        let name = self.names.entry(path.clone()).or_insert_with(|| description(&path).unwrap_or_else(|| stem(&path))).clone();
        Some(Front { key, name, path })
    }
}

/// `front` as seen, or the app counting now when the window in front is
/// Hihu's own (`own`).
fn keep_on_own(front: Option<Front>, own: bool, current: Option<&Front>) -> Option<Front> {
    match front {
        None if own => current.cloned(),
        other => other,
    }
}

/// The app of window `hwnd`: its program's file name (lowercase), the name
/// it gives itself and its path; a Store app's own process behind its
/// frame. None for Hihu itself (`own_pid`) or a window without a process.
/// For the island's lock in picked apps; Screen time keeps its own names.
pub fn app_of(hwnd: HWND, own_pid: u32) -> Option<Front> {
    let Located::Path(path) = locate(hwnd, own_pid) else { return None };
    let key = file_name(&path).to_lowercase();
    let name = program_name(&path).unwrap_or_else(|| stem(&path));
    Some(Front { key, name, path })
}

/// The program path behind window `hwnd` (a Store app's own process behind
/// its frame); None for Hihu itself or one that can't be told.
pub fn path_of(hwnd: HWND, own_pid: u32) -> Option<String> {
    match locate(hwnd, own_pid) {
        Located::Path(p) => Some(p),
        _ => None,
    }
}

/// Which app a window belongs to, as far as it can be told.
pub enum Key {
    /// No window, or one of Hihu's own: says nothing about what's in front.
    Skip,
    /// An app whose program can't be found out (a protected or elevated
    /// process, a Store frame with no app behind it yet).
    Unknown,
    /// The program's file name, lowercase.
    App(String),
}

/// Only the program's file name for window `hwnd`, without reading its
/// version resource for a display name (that is what [`app_of`] adds, and
/// the lock only compares file names). Runs on every change of the front
/// window while an app is picked, so it stays cheap.
pub fn key_of(hwnd: HWND, own_pid: u32) -> Key {
    match locate(hwnd, own_pid) {
        Located::Skip => Key::Skip,
        Located::Unknown => Key::Unknown,
        Located::Path(p) => Key::App(file_name(&p).to_lowercase()),
    }
}

enum Located {
    Skip,
    Unknown,
    Path(String),
}

/// The program's path behind window `hwnd`; a Store app's own process
/// behind its frame.
fn locate(hwnd: HWND, own_pid: u32) -> Located {
    if hwnd.is_invalid() {
        return Located::Skip;
    }
    let Some(mut pid) = pid_of(hwnd) else { return Located::Unknown };
    if pid == own_pid {
        return Located::Skip;
    }
    let Some(mut path) = exe_path(pid) else { return Located::Unknown };
    if file_name(&path).eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        let Some(child) = store_app_pid(hwnd, pid) else { return Located::Unknown };
        pid = child;
        let Some(p) = exe_path(pid) else { return Located::Unknown };
        path = p;
    }
    Located::Path(path)
}

/// Programs Windows itself runs: never offered as apps that lock the island.
const SHELL: &[&str] = &["explorer.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "textinputhost.exe", "systemsettings.exe", "applicationframehost.exe"];

/// The apps with a window open now (visible, not a tool window, not owned
/// by another), each once, by name; Hihu and Windows' shell left out. Read
/// when Settings' menu of apps that lock the island opens, never at rest.
pub fn running_apps(own_pid: u32) -> Vec<Front> {
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let list = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
        let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
        if unsafe { IsWindowVisible(hwnd) }.as_bool() && ex & WS_EX_TOOLWINDOW.0 == 0 && !owned && unsafe { GetWindowTextLengthW(hwnd) } > 0 {
            list.push(hwnd);
        }
        BOOL(1)
    }
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut windows as *mut Vec<HWND> as isize));
    }
    let mut apps: Vec<Front> = Vec::new();
    for w in windows {
        if let Some(f) = app_of(w, own_pid) {
            if !SHELL.contains(&f.key.as_str()) && !apps.iter().any(|a| a.key == f.key) {
                apps.push(f);
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Seconds since anyone touched the keyboard, mouse or pen.
pub fn idle_secs() -> u64 {
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return 0;
    }
    let now = unsafe { GetTickCount() };
    u64::from(now.wrapping_sub(info.dwTime)) / 1000
}

fn pid_of(hwnd: HWND) -> Option<u32> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

/// The program of process `pid`: its full path, or only its file name when
/// the process can't be opened (a game guarded by anti-cheat refuses even
/// the most limited access), so it still counts as itself.
pub(crate) fn exe_path(pid: u32) -> Option<String> {
    thread_local! {
        /// The last process named from the snapshot: a guarded game is
        /// looked up on every change in front, and the list is long.
        static NAMED: std::cell::RefCell<(u32, String)> = const { std::cell::RefCell::new((0, String::new())) };
    }
    full_path(pid).or_else(|| {
        if let Some(n) = NAMED.with_borrow(|(p, n)| (*p == pid && !n.is_empty()).then(|| n.clone())) {
            return Some(n);
        }
        let n = exe_name(pid)?;
        NAMED.with_borrow_mut(|c| *c = (pid, n.clone()));
        Some(n)
    })
}

fn full_path(pid: u32) -> Option<String> {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.is_ok();
    unsafe {
        let _ = CloseHandle(h);
    }
    ok.then(|| String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]))
}

/// The file name of process `pid` from a snapshot of the process list,
/// which needs no handle to the process. Only when [`full_path`] fails: the
/// snapshot lists every process, so it costs more than one open.
fn exe_name(pid: u32) -> Option<String> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut found = None;
    let mut more = unsafe { Process32FirstW(snap, &mut entry) }.is_ok();
    while more {
        if entry.th32ProcessID == pid {
            let n = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            found = Some(String::from_utf16_lossy(&entry.szExeFile[..n])).filter(|s| !s.is_empty());
            break;
        }
        more = unsafe { Process32NextW(snap, &mut entry) }.is_ok();
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    found
}

/// The Store app's own process behind ApplicationFrameHost's frame `hwnd`
/// (`frame_pid`): the first child window of another process.
fn store_app_pid(hwnd: HWND, frame_pid: u32) -> Option<u32> {
    struct Find {
        frame: u32,
        found: u32,
    }
    unsafe extern "system" fn each(child: HWND, lp: LPARAM) -> BOOL {
        let f = unsafe { &mut *(lp.0 as *mut Find) };
        match pid_of(child) {
            Some(p) if p != f.frame => {
                f.found = p;
                BOOL(0)
            }
            _ => BOOL(1),
        }
    }
    let mut find = Find { frame: frame_pid, found: 0 };
    unsafe {
        let _ = EnumChildWindows(hwnd, Some(each), LPARAM(&mut find as *mut Find as isize));
    }
    (find.found != 0).then_some(find.found)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// "chrome" for "C:\...\chrome.exe": the name when the file gives none.
fn stem(path: &str) -> String {
    let f = file_name(path);
    let s = f.rsplit_once('.').map_or(f, |(s, _)| s);
    let mut c = s.chars();
    c.next().map_or_else(String::new, |first| first.to_uppercase().chain(c).collect())
}

/// The name the program at `path` gives itself ("Google Chrome"), for the
/// camera pop-up too.
pub fn program_name(path: &str) -> Option<String> {
    // Only a file name (a process that couldn't be opened): no file to read,
    // and Windows would look for one of that name elsewhere.
    if !path.contains(['\\', '/']) {
        return None;
    }
    description(path).filter(|s| !s.trim().is_empty())
}

/// The name the program's file gives itself (its version resource's
/// FileDescription: "Google Chrome").
fn description(path: &str) -> Option<String> {
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(wide.as_ptr()), 0, size, data.as_mut_ptr() as *mut _).ok()?;
        // The first language and code page it lists.
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        let key: Vec<u16> = "\\VarFileInfo\\Translation".encode_utf16().chain(Some(0)).collect();
        if !VerQueryValueW(data.as_ptr() as *const _, PCWSTR(key.as_ptr()), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let pair = std::slice::from_raw_parts(ptr as *const u16, 2);
        let key: Vec<u16> = format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", pair[0], pair[1]).encode_utf16().chain(Some(0)).collect();
        if !VerQueryValueW(data.as_ptr() as *const _, PCWSTR(key.as_ptr()), &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let name = String::from_utf16_lossy(s).trim_end_matches('\0').trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_named_from_the_list_without_opening_it() {
        let name = exe_name(std::process::id()).expect("this test's own process is listed");
        assert!(name.to_lowercase().ends_with(".exe"), "{name}");
        assert!(!name.contains('\\'));
        assert_eq!(program_name(&name), None, "a bare name reads no file");
    }

    #[test]
    fn hihus_own_window_keeps_the_app_before_it() {
        let chrome = Front { key: "chrome.exe".into(), name: "Google Chrome".into(), path: "C:\\chrome.exe".into() };
        let code = Front { key: "code.exe".into(), name: "Code".into(), path: "C:\\code.exe".into() };
        assert_eq!(keep_on_own(None, true, Some(&chrome)), Some(chrome.clone()));
        // The desktop (not Hihu's) counts for nothing.
        assert_eq!(keep_on_own(None, false, Some(&chrome)), None);
        assert_eq!(keep_on_own(None, true, None), None);
        assert_eq!(keep_on_own(Some(code.clone()), false, Some(&chrome)), Some(code));
    }

    #[test]
    fn a_stretch_goes_to_its_app_when_it_ends() {
        let mut t = Tracker::default();
        let mut u = Usage::default();
        let chrome = Front { key: "chrome.exe".into(), name: "Google Chrome".into(), path: "C:\\chrome.exe".into() };
        t.open(Some(chrome), 100, "2026-11-23");
        assert!(t.close(&mut u, 400));
        assert_eq!(u.total("2026-11-23"), 300);
        // Nothing open: nothing to add.
        assert!(!t.close(&mut u, 500));
    }

    #[test]
    fn a_clock_set_back_adds_no_time() {
        let chrome = Front { key: "chrome.exe".into(), name: "Google Chrome".into(), path: "C:\\chrome.exe".into() };
        let mut t = Tracker::default();
        let mut u = Usage::default();
        // Five hours ahead, then right: only the real minute after it counts.
        t.open(Some(chrome.clone()), 18_100, "d");
        t.clock(100);
        t.cut(&mut u, Some(chrome.clone()), 100, 0, "d");
        t.clock(160);
        t.cut(&mut u, Some(chrome), 160, 0, "d");
        assert_eq!(u.total("d"), 60);
    }

    #[test]
    fn a_cut_at_the_last_touch_keeps_idle_time_out() {
        let chrome = Front { key: "chrome.exe".into(), name: "Google Chrome".into(), path: "C:\\chrome.exe".into() };
        let mut t = Tracker::default();
        let mut u = Usage::default();
        // Opened at 0; the last touch was at 100, and the checks come every 60 s.
        t.open(Some(chrome.clone()), 0, "d");
        assert!(t.cut(&mut u, Some(chrome.clone()), 100, 0, "d"));
        // Idle since 100: later cuts at the same touch add nothing.
        assert!(!t.cut(&mut u, Some(chrome.clone()), 100, 0, "d"));
        assert!(!t.cut(&mut u, Some(chrome.clone()), 100, 0, "d"));
        // The idle close, still at 100.
        t.close(&mut u, 100);
        assert_eq!(u.total("d"), 100);
        // A cut can't go back before what's counted.
        t.open(Some(chrome.clone()), 500, "d");
        assert!(!t.cut(&mut u, Some(chrome.clone()), 300, 0, "d"));
        assert!(t.close(&mut u, 560));
        assert_eq!(u.total("d"), 160);
        // A cut after midnight (floor) starts on the new day's side.
        t.open(Some(chrome.clone()), 600, "d1");
        t.cut(&mut u, Some(chrome), 650, 700, "d2");
        t.close(&mut u, 760);
        assert_eq!(u.total("d1"), 50);
        assert_eq!(u.total("d2"), 60);
    }

    #[test]
    fn names_fall_back_to_the_program() {
        assert_eq!(stem("C:\\Program Files\\Foo\\sonora.exe"), "Sonora");
        assert_eq!(file_name("C:\\a\\b.exe"), "b.exe");
    }
}
