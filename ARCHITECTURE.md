# Hihu Island architecture

Hihu Island is a notch for Windows 10/11: a small island at the top of the screen that
shows what is going on while closed (music and synced lyrics, the focus timer, a prayer
countdown, pop-ups, notifications) and opens into pages on hover or a click.

It is a fork of Oyenza Studio by Jatevo Labs and its contributors (MIT); the credit stays.
The crates and some internal names are still `poni`, the app's earlier name upstream:
renaming them would only make upstream fixes harder to cherry-pick. What people see and
what could collide with another app carries the fork's name: `hihu.exe`, the data
folders, the mutex, the window classes and the Run value. Windows only.

Keep it light (see AGENTS.md): nothing runs at rest unless its feature is on.

## Crates

| Crate | What | Builds on |
|---|---|---|
| `crates/poni-core` | Logic and models with no Windows calls: settings and the JSON store, springs and frame timing, geometry and theme looks, lyrics (LRC, LRCLIB, Apple Music TTML, romaji in `romanize/`), prayer times (`prayer/`), the Hijri date (`hijri/`), the calendar (`agenda.rs`), tasks, Pomodoro, shelf, clipboard history, Screen time, notifications, the teleprompter, backup, add-ons and their checksums (`addons.rs`, `sha256.rs`). Unit-tested on any OS. | any OS |
| `crates/studio-diorama` | The Diorama theme's pixel-art picture: a `Moment` and a `View` in, pixels out. No dependencies, no clock, no OS calls. | any OS |
| `crates/poni` | The app: Win32, Direct2D and WinRT through `windows` 0.58. Its binary is `hihu`. | Windows |

`tools/ja-dict` is a separate little crate that writes the Japanese reading dictionary.

## The app's source (`crates/poni/src`)

| File | What |
|---|---|
| `app.rs` | `main_entry`, the message loop, window procedures, `struct App`, start and shutdown, timer ids |
| `app/placement` | position, DPI, monitors, topmost |
| `app/input` | the island window's messages, the hit mask |
| `app/helper` | the helper window, timers, the tray menu |
| `app/settings_ui` | the Settings window, applying changed settings |
| `app/backup` | export and import |
| `app/events` | what services report and what pages ask for |
| `app/music` | lyrics, media changes, the cover's tint |
| `app/opening` | hover, expand, collapse, make way for the pointer |
| `app/lock` | full-screen apps, the island lock |
| `app/popups` | keys, Windows' own pop-up, microphone, ping, net speed, the script reader |
| `app/screen_time`, `app/clipboard`, `app/prayers`, `app/agenda`, `app/notices` | those features' side of the app |
| `app/frame` | `tick`, `frame`, the wake timers |
| `app/selftest_hooks` | what the self-test drives |
| `state.rs`, `events.rs`, `commands.rs` | the shared contracts |
| `activities.rs`, `smoke.rs`, `glass.rs`, `pill/` | the closed island and the themes |
| `pages/` | the open island, one file per page (`card.rs` is a helper) |
| `gfx.rs`, `ui.rs`, `island.rs`, `window.rs`, `icons.rs`, `logo.rs`, `clock.rs` | rendering, widgets, the outline, windows and the frame clock |
| `settings_window.rs`, `settings_host.rs` | the Settings window's content, and its window |
| `services/` | everything that talks to Windows or the network |
| `screentime.rs`, `player.rs` | Screen time's tracker; finding the playing app's window |
| `tray.rs`, `dragdrop.rs`, `shell.rs`, `autostart.rs`, `paths.rs` | OS integration |
| `plog.rs`, `png.rs`, `version.rs`, `selftest.rs` | log, PNG writer, build label, self-test |

## Threads and data flow

```
 services (own threads, COM/WinRT callbacks)          UI thread (owns everything below)
 media, lyrics, audio, bluetooth, ...    AppEvent     App ── AppState (state.rs)
        └── EventSink::send ──── mpsc + WM_APP_EVENT ──►  │    ├─ pages, activities: draw,
                                                          │    │  push Commands
 frame clock thread ──────────── WM_APP_FRAME ──────────► │    └─ island: the outline
                                                          └─ run_commands -> services, shell, disk
```

The UI thread is the only one that touches `AppState`. Services report with an
`AppEvent`, the app applies it and asks for a frame (except events for which
`AppEvent::draws_itself` is true, such as ping: their handler asks only when what shows
changed). Pages never call services; they push a `Command`, run after the frame.

| Thread | Exists |
|---|---|
| `main` (UI, OLE apartment) | always; the full-screen WinEvent hooks and the keyboard hook run on it |
| `poni-frame-clock` | always; parked unless frames are wanted |
| `poni-media`, `poni-lyrics`, `poni-audio`, `poni-bluetooth`, `poni-addons` | started by `Services::start`; asleep until something happens |
| `poni-ping`, `poni-netspeed` | add-on on and someone can see the island (not locked, display on, not hidden by full screen, no battery saver) |
| `poni-camera` | camera pop-up or privacy dot on |
| `poni-mic` | privacy dot on |
| `poni-clip` | Clipboard add-on on |
| `poni-backdrop` | Glass theme, while the island can be seen and no full-screen app is in front |
| `poni-thumbs` | from the first Shelf thumbnail |
| `poni-shell`, `poni-cities`, `poni-location`, `poni-romaji`, `poni-notify-*`, `poni-screen-*`, `poni-clip-save`, `autostart` | for one job, then gone |

Without a thread of their own: the keyboard hook (`services/keys.rs`, installed only
while a pop-up needs it), the notification listener (Windows calls it; exists only while
Notifications is on) and Screen time (the foreground hook plus a once-a-minute timer).

The app can be borrowed only once at a time. `with_app` in `app.rs` handles re-entrant
window messages (from modal loops) by remembering and re-posting them, and anything that
runs its own loop (drag out, popup menus) goes through `Deferred`, after the borrow ends.

## The frame loop

`FrameClock` (`window.rs`) waits for the island display's vblank
(`IDXGIOutput::WaitForVBlank`, with `DwmFlush` or a timer as fallbacks) and posts
`WM_APP_FRAME`. Times are locked to the display (`poni_core::frametime`), and a frame is
stamped with the vblank it will be shown on, so animation steps are whole refreshes.

`App::frame`: `tick` (expire pop-ups, run due moments), pick the `Mode`, retarget and step
the `Island` springs (`poni_core::spring`), draw, present, update the hit mask,
`run_commands`, then decide what comes next:

* **Moving** (outline not settled, content fading, `ui.request_anim`, a page slide, Glass
  or tint changing, commands waiting): every vblank.
* **Live** (the equalizer, `activities::is_live`, or `ui.request_live`): every n-th vblank
  (`ambient_divisor`; music uses the Frame rate setting). Paused while the session is
  locked or the display is off.
* **Rest**: the clock parks. `schedule_wake` sets one one-shot timer (`TIMER_WAKE`) for the
  next visible change (`activities::next_wake`, `pages::next_wake`, a pop-up's end, the
  timer's second); `TIMER_MINUTE` turns the minute; `TIMER_AGENDA` is the next reminder.

While a full-screen app hides the island nothing is drawn, but `tick` and commands still
run. 20 s after the island closes (`TIMER_REST`) `Gfx::rest` drops cached resources and a
second later `Gfx::trim` returns graphics memory to Windows.

## Windows and the mouse

* **Island** (`Hihu.Island`): `WS_EX_LAYERED | TOPMOST | TOOLWINDOW | NOACTIVATE`, so it
  never takes focus on click; a text field drops NOACTIVATE while it is being typed in
  (`Ui` asks, `focus_text` / `blur_text` do it). The window is laid out for the largest
  island and does not move or resize as it morphs; it grows if outgrown. Dragged along
  the top edge (`Settings::island_x`, `poni_core::spot`), the window follows until it
  meets the monitor's edge, then the island moves inside it.
* **Visual** (`Hihu.Visual`, GPU renderer only): click-through window owned by the island
  that shows the DirectComposition swap chain. The island window then carries only an
  invisible hit mask (alpha 1/255 where it takes the mouse).
* **Helper** (`Hihu.Helper`, hidden): tray icon, AppBar full-screen notifications, power
  and session messages, hotkeys, the keyboard hook's messages.
* **Settings** (`settings_host.rs`): exists only while open. A borderless layered window
  with its own software `Gfx`, drawing only when something in it changes.

The hit mask (`hit_mask_for`) is the canvas when open, the notch shape or the floating
pill when closed, and empty when the island is locked, so clicks pass through.

The software renderer (no DirectComposition, repeated device loss, or
`PONI_RENDERER=software`) draws into a DIB pushed with `UpdateLayeredWindowIndirect`.
All drawing coordinates are DIPs. A single instance is kept by the mutex
`Local\Hihu.Island`. `WM_CLOSE` to the island window quits cleanly; killing the process
leaves Windows' notification banners and volume bar hidden until the next start.

## Contracts

### A page (`pages/*.rs`)

```rust
pub fn height(st: &AppState) -> f32;                      // content height in DIPs
pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect);  // draw and handle input
```

Add a `PageKind` variant in `pages/mod.rs` (`ALL`, `key`, `title`, `icon`, `content_height`,
`row`, and `next_wake` if it changes by itself). A page that belongs to an add-on also
needs its case in `tick`, which leaves the page when the add-on goes off.

* Immediate mode: `ui.button(id, rect) -> Resp`; ids from `wid` / `wid_n`, unique per
  frame. Also `icon_button`, `pill`, `progress_bar`, `text_input_row`, `wheel_in`.
* Draw with `ui.c` (a `Canvas`); text through `TextStyle` (sizes in `gfx::ts`, nothing
  under 11); colours from `poni_core::geom::palette`, `st.accent`, `st.media_accent()`.
* Side effects go through `st.cmd`, `st.media_cmd`, `st.save`, `st.chime`, `st.notify`.
* `ui.request_anim()` only while something must move; never at rest.
* Transient state lives in `st.ui` (`PageUiState`).

### A service (`services/*.rs`)

* Takes an `EventSink` and returns a handle; dropping it (or its `stop`) ends it. Never
  panic, never block the UI thread; a failure is logged and the feature is skipped.
* Talks to the UI only through `sink.send(AppEvent::..)`. A new event gets its variant and
  `kind` name in `events.rs` and its handling in `app/events`. A new `Command` is added in
  `commands.rs` and handled by `run_commands`.
* COM on a worker thread: `CoInitializeEx(None, COINIT_MULTITHREADED)`; call `.get()` on
  WinRT async only there.
* Always-on services live in `Services` (`services/mod.rs`). One that belongs to a feature
  is held by `App` and started and dropped by a `sync_*` function (see `sync_ping`) that
  is called at start, on a settings change and when presence changes.

### A setting

Add the field to `Settings` (`poni_core::settings`) with its default, and clamp it in
`sanitized` if a hand edit could break something. To change a default for existing files,
bump `SETTINGS_VERSION` and migrate there. For a row: a `Key`, its `Item` in `blocks` and
its case in `apply` (`settings_window.rs`; search finds it by itself). Every change ends
in `Command::SaveSettings`, and `settings_changed` compares before and after to start or
stop things. A `Ctl::Menu` row opens a Win32 menu through `Deferred::Pick`.

### A pop-up or a notice

A pop-up: a `HudKind` in `state.rs`, its `HudTag` (`hud_tag`), drawing and size in
`activities.rs` (and `pill/hud.rs`), a switch in Settings, then `st.show_hud`,
`sync_fullscreen_hud` and `request_frame` where the event arrives. The app's own notices
use `st.notify` or a `Notice` (`show_or_hold` keeps one that comes while a full-screen app
hides the island). Neither replaces what is running: `popup_top` stacks it under the music
or timer in every theme.

### An activity (what rests on the closed island)

`Activity` and `current_activity` in `activities.rs`, then its size (`base_geom`), drawing,
`content_key`, `is_live` (only if it must animate), `next_wake`, and the Pill version in
`pill/` (optional: a hook returning `None` / `false` falls back to Classic).

### An add-on

A `poni_core::addons::Addon` in `ALL`, its icon in `pages/addons.rs`, what turns it on and
off in `settings_changed`, and an `AppState` check such as `ping_on`. Off means no thread,
timer, tab or Settings section, and data it collected is deleted if the feature says so.
An add-on with no files is just a switch.

## Themes

`Theme`: Classic, Smoke, Glass, Pill, Diorama. Colours per theme are in `poni_core::look`.

| Theme | Where it draws |
|---|---|
| Classic | `App::frame` paints the notch, `activities.rs` its content |
| Smoke | Classic in translucent black (`smoke::ground`). `smoke.rs` also has the two-row music island used by Classic, Smoke and Glass (`smoke::two_rows`) |
| Glass | `services/backdrop.rs` copies the screen under the island, `glass.rs` with `res/glass.hlsl` bends and frosts it (maths in `poni_core::glass`, HDR in `poni_core::hdr`). GPU only, else smoked glass |
| Pill | floats `pill::TOP_GAP` below the edge; `pill/` through the hooks `pill::geom`, `draw`, `is_live`, `next_wake` |
| Diorama | the Pill island; its resting pill is `pill/diorama.rs` drawing `studio_diorama`'s picture |

## Data

| Where | What |
|---|---|
| `%APPDATA%\Hihu\` | `settings.json`, `data.json` (tasks, events, shelf, focus counts, script), `screentime.json`, `banners.json` (Windows' banner settings to put back) |
| `%LOCALAPPDATA%\Hihu\` | `hihu.log`, `lyrics\`, `addons\`, `clipboard.bin`, `apple-music-token.bin` (both sealed with DPAPI), `apple-music-web.json` |
| `Documents\Hihu Island\Backups\` | exported backups (settings and data, no secrets) |

`PONI_HOME` moves all three into one folder (the self-test uses it).

`poni_core::store` writes `<name>.tmp`, flushes, keeps the old file as `<stem>.bak.json`
and renames over the target. A damaged file is moved to `<stem>.corrupt-<unix>.json` and
the backup is used; a file that exists but cannot be read is never written over that run.
Settings load leniently: one bad value goes back to its default, the rest stay. Unknown
keys from removed features are ignored. Import keeps what was there as
"Hihu before import" first, and does nothing if that write fails.

## Add-on downloads

Only Prayer times and Japanese readings have files. `services/addons.rs` downloads them to
`addons\<id>\<tag>\`, checks each against the size and SHA-256 built into the app, and
deletes them when switched off. It tries this fork's GitHub releases first, then upstream's
(`poni_core::addons::RELEASES`). A network failure retries with a growing wait; a wrong
file is thrown away and not retried until off and on. New files need a new `tag`, a release
holding them and new sizes and hashes.

Prayer times' cities outside Indonesia are fetched a small file at a time from
`site/places/1/` in this repository (`poni_core::prayer::world::BASE_URLS`, upstream's site
as the fallback). So the repository must stay public and that folder must stay put.

## Tests and self-test

`cargo test --workspace --release` runs the unit tests; those in `poni-core` and
`studio-diorama` run on any OS.

`hihu.exe --selftest <dir>` drives the real app through scripted scenes with fake data and
writes a screenshot of each and `report.json` with layout and frame-time checks; exit code
0 means all passed. It keeps its files in `<dir>\home`, starts no services and uses its own
mutex, so it can run beside the installed copy. `PONI_SELFTEST_*` variables pick the theme,
DPI, lyrics language and more (the top of `selftest.rs`). `tools/selftest_diff.py` compares
two runs pixel by pixel.

## Building and installing

```
cargo build -p poni --release        # target\release\hihu.exe (MSVC)
```

Windows cannot replace a running exe, so quit a copy running from `target\release` first.
`.cargo/config.toml` has `wcheck` / `wclippy` / `wbuild` aliases for cross-checking.

* `tools\install.ps1` quits Hihu, copies the build to `%LOCALAPPDATA%\Programs\Hihu` and
  starts it (`-Identity` the first time, or after the folder changed).
* `tools\identity.ps1 register | status | unregister` manages the sparse identity package
  (`installer\identity`) that Notifications needs; Developer Mode, no certificate.
* `tools\measure_cpu.ps1` measures CPU in cycles.
* Generators: `make_ja_dict.py`, `make_pinyin.py`, `make_world_places.py`,
  `make_notices.py`, `make_fonts.py`, `make_hihu_icon.py` in `tools/`.
