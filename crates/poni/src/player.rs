//! The playing app's window, for a click on the Music page's cover. Looked
//! for at the click only; nothing is watched.
//!
//! The media session names its app by AppUserModelID alone. A window is that
//! app's when it carries the same id (browsers, web apps, Store frames), or
//! when its program is the one the id stands for (`belongs`).

use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, ShowWindowAsync, GWL_EXSTYLE, GW_OWNER,
    SW_RESTORE, WS_EX_TOOLWINDOW,
};

/// The window to show for the app `app_id` playing `song`, if it has one.
pub fn window(app_id: &str, song: &str) -> Option<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
        let list = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
        let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
        if unsafe { IsWindowVisible(hwnd) }.as_bool() && ex & WS_EX_TOOLWINDOW.0 == 0 && !owned {
            list.push(hwnd);
        }
        BOOL(1)
    }
    // Top to bottom.
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut windows as *mut Vec<HWND> as isize));
    }
    let own = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    let mut found: Vec<(HWND, String)> = Vec::new();
    for w in windows {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
        let title = text(w, false);
        // A Store app's own core window can't be brought up; its frame can.
        if pid == own || title.is_empty() || text(w, true) == "Windows.UI.Core.CoreWindow" {
            continue;
        }
        if belongs(app_id, window_id(w).as_deref(), crate::screentime::path_of(w, own).as_deref()) {
            found.push((w, title));
        }
    }
    let i = pick(found.iter().map(|f| f.1.as_str()), song)?;
    Some(found[i].0)
}

/// Put `hwnd` in front, restored if it was minimized. From the click on the
/// island, so Windows lets this process hand the foreground over.
pub fn bring_up(hwnd: HWND) {
    unsafe {
        // Async: a player that hangs must not hang the island.
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        crate::settings_host::take_keyboard(hwnd);
    }
}

/// A window's title, or its class name.
fn text(hwnd: HWND, class: bool) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { if class { GetClassNameW(hwnd, &mut buf) } else { GetWindowTextW(hwnd, &mut buf) } };
    String::from_utf16_lossy(&buf[..(n.max(0) as usize).min(buf.len())])
}

/// The AppUserModelID a window gives itself, when it gives one.
fn window_id(hwnd: HWND) -> Option<String> {
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd) }.ok()?;
    let value = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }.ok()?;
    Some(value.to_string()).filter(|s| !s.is_empty())
}

/// Whether a window with AppUserModelID `window_id`, run by the program at
/// `path`, is the app `app_id`'s.
fn belongs(app_id: &str, window_id: Option<&str>, path: Option<&str>) -> bool {
    let id = app_id.to_lowercase();
    let theirs = window_id.map(str::to_lowercase);
    if id.is_empty() {
        return false;
    }
    if theirs.as_deref() == Some(id.as_str()) {
        return true;
    }
    // A browser's web app is its own app, in the browser's program.
    if id.contains("_crx_") || theirs.is_some_and(|t| t.contains("_crx_")) {
        return false;
    }
    let Some(path) = path.map(str::to_lowercase) else { return false };
    let file = path.rsplit(['\\', '/']).next().unwrap_or("");
    // A packaged app, "Name_publisher!App": its install folder carries both.
    if let Some((family, _)) = id.split_once('!') {
        return family.rsplit_once('_').is_some_and(|(name, publisher)| {
            (path.contains(&format!("\\windowsapps\\{name}_")) && path.contains(&format!("__{publisher}\\"))) || path.contains(&format!("\\systemapps\\{family}\\"))
        });
    }
    // "Spotify.exe", or a path under a known folder that ends in one.
    if id.ends_with(".exe") {
        return id.rsplit(['\\', '/']).next() == Some(file);
    }
    let Some(stem) = file.strip_suffix(".exe") else { return false };
    // Firefox names itself by a 16-digit hash of where it is installed.
    if id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return stem == "firefox";
    }
    // "Chrome", "MSEdge", "Brave"; Squirrel's "com.squirrel.<package>.<exe>".
    stem == id || id.strip_prefix("com.squirrel.").and_then(|r| r.rsplit('.').next()) == Some(stem)
}

/// Which of an app's windows (top first) to show: the first whose title has
/// the song's in it (the browser window that is on that tab), else the first.
fn pick<'a>(titles: impl Iterator<Item = &'a str> + Clone, song: &str) -> Option<usize> {
    let song = song.trim().to_lowercase();
    let named = (!song.is_empty()).then(|| titles.clone().position(|t| t.to_lowercase().contains(&song))).flatten();
    named.or_else(|| titles.clone().next().map(|_| 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_the_players_by_its_id_or_its_program() {
        let yes = |id, w, p| assert!(belongs(id, w, p), "{id} {w:?} {p:?}");
        let no = |id, w, p| assert!(!belongs(id, w, p), "{id} {w:?} {p:?}");
        yes("Spotify.exe", None, Some(r"C:\Users\me\AppData\Roaming\Spotify\spotify.exe"));
        yes("Chrome", None, Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"));
        yes("MSEdge", Some("MSEdge"), None);
        yes("308046B0AF4A39CB", None, Some(r"C:\Program Files\Mozilla Firefox\firefox.exe"));
        yes(r"{6D809377-6AF0-444B-8957-A3773F02200E}\foobar2000\foobar2000.exe", None, Some(r"C:\Program Files\foobar2000\foobar2000.exe"));
        yes("com.squirrel.TIDAL.TIDAL", None, Some(r"C:\Users\me\AppData\Local\TIDAL\app-2\TIDAL.exe"));
        let store = "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify";
        yes(store, None, Some(r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.3.0_x64__zpdnekdrzrea0\Spotify.exe"));
        // A minimized Store app: only its frame's id is left.
        yes(store, Some(store), None);
        no(store, None, Some(r"C:\Program Files\WindowsApps\Other.App_1.0_x64__zpdnekdrzrea0\Spotify.exe"));
        no("Spotify.exe", None, Some(r"C:\x\notspotify.exe"));
        no("Chrome", None, Some(r"C:\x\msedge.exe"));
        no("Chrome", Some("Chrome._crx_abc"), Some(r"C:\x\chrome.exe"));
        no("Chrome._crx_abc", None, Some(r"C:\x\chrome.exe"));
        no("", None, Some(r"C:\x\chrome.exe"));
        no("Spotify.exe", None, None);
    }

    #[test]
    fn the_window_with_the_songs_title_wins() {
        let t = ["Inbox - Chrome", "Mangu - YouTube - Chrome"];
        assert_eq!(pick(t.into_iter(), "mangu"), Some(1));
        assert_eq!(pick(t.into_iter(), "Other song"), Some(0));
        assert_eq!(pick(t.into_iter(), " "), Some(0));
        assert_eq!(pick(std::iter::empty::<&str>(), "Mangu"), None);
    }
}
