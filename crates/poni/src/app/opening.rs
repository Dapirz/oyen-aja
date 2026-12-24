//! Opening and closing the island: hover, make way for the pointer and step
//! aside.

use super::*;

const MAKE_WAY_POLL_MS: u32 = 100;
/// Make way: the pointer this close to the top edge (DIPs, the strip the
/// island steps aside to) opens the island as usual instead.
const MAKE_WAY_EDGE: f32 = 5.0;
/// Make way: the island comes back once the pointer is this far (DIPs)
/// beyond where it rests.
const MAKE_WAY_MARGIN: f32 = 12.0;
/// A hold that kept the island open (typing, a file drag, the
/// pin) ended while the pointer is elsewhere: close after this grace, so
/// the change can be seen.
const HOLD_GRACE_MS: u32 = 380;

impl App {
    // ------------------------------------------------------------ island state

    pub(super) fn expand(&mut self) {
        if !self.expanded {
            self.expanded = true;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_REST);
            }
            self.retry_lock_hotkey();
            self.retry_mic_hotkey();
            self.st.ui.ping_graph = false;
            self.cancel_hover();
            if self.st.page == PageKind::Notifications {
                self.st.recent_unseen = 0;
            }
        }
        self.request_frame();
    }

    /// Make way: the pointer came onto the closed island at `p` (window
    /// DIPs), not pushed up to the top edge.
    pub(super) fn should_make_way(&self, p: Point) -> bool {
        self.st.settings.make_way
            && !self.expanded
            && !self.st.pinned
            && !self.input.down
            && self.grab.is_none()
            && !self.drag_hover
            && !self.rests_hidden()
            && matches!(self.mode, Mode::Idle | Mode::Activity(_))
            // The prayer countdown makes way like any activity, except under
            // a pointer landing on its OK: that stays to be pressed.
            && !self.over_prayer_ok(p)
            && p.y > MAKE_WAY_EDGE
    }

    /// Whether `p` is on the prayer countdown's OK pill (as last drawn).
    fn over_prayer_ok(&self, p: Point) -> bool {
        self.mode == Mode::Activity(activities::Activity::Prayer) && self.hit_at(p).is_some_and(|h| h.id == wid(activities::PRAYER_OK_ID))
    }

    /// Step aside out of the pointer's way, and watch for it leaving.
    pub(super) fn start_making_way(&mut self) {
        self.making_way = true;
        self.cancel_hover();
        unsafe {
            SetTimer(self.hwnd, TIMER_MAKE_WAY, MAKE_WAY_POLL_MS, None);
        }
        self.request_frame();
    }

    pub(super) fn stop_making_way(&mut self) {
        self.making_way = false;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_MAKE_WAY);
        }
        self.request_frame();
    }

    /// Make way: the pointer is still over (or near) where the island rests.
    pub(super) fn pointer_near_rest(&self) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let r = self.rest_rect();
        let m = (MAKE_WAY_MARGIN * self.gfx.scale()).round() as i32;
        pt.x >= r.left - m && pt.x < r.right + m && pt.y >= r.top && pt.y < r.bottom + m
    }

    /// (Re)start the hover dwell from `p`.
    pub(super) fn arm_hover(&mut self, p: Point) {
        // Set to open on a click (or locked): resting on it does nothing.
        if self.st.settings.open_on_click || self.locked() {
            return;
        }
        self.hover_arm = Some(p);
        unsafe {
            SetTimer(self.hwnd, TIMER_HOVER, self.st.settings.hover_delay_ms.max(1), None);
        }
    }

    pub(super) fn cancel_hover(&mut self) {
        self.hover_arm = None;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_HOVER);
        }
    }

    pub(super) fn collapse(&mut self) {
        if self.expanded {
            self.expanded = false;
            self.rested = false;
            unsafe {
                SetTimer(self.hwnd, TIMER_REST, REST_AFTER_MS, None);
            }
            // Today's calendar opens on this month and today again, with
            // no edit left half done; Prayer on its times, not its place list.
            self.st.ui.cal_month = None;
            self.st.ui.cal_day = None;
            self.st.ui.task_pick_month = None;
            self.leave_today_edit();
            self.st.prayer.picking = false;
            if self.text_focus {
                self.blur_text();
            }
            // Settings closes with the island: it opens again on the page it was opened from.
            if self.st.page == PageKind::Settings {
                self.st.page = self.st.ui.before_settings.take().filter(|p| pages::tabs(&self.st).contains(p)).unwrap_or_else(|| pages::first_tab(&self.st));
            }
            // The next open: the start page, or this one while it has a tab.
            self.st.page = pages::next_open(&self.st);
            // A notice that arrived while expanded gets its full time now.
            let min_until = self.st.now + 4.0;
            if let Some(n) = self.st.notice.as_mut() {
                n.until = n.until.max(min_until);
            }
        }
        self.request_frame();
    }

    /// Nothing holds the open island: no pointer on it, no pin, typing,
    /// file drag or press.
    pub(super) fn free_to_collapse(&self) -> bool {
        !self.hovering && !self.st.pinned && !self.text_focus && !self.drag_hover && !self.menu_open && self.input.pressed_id.is_none() && !self.st.page_holds_island()
    }

    /// The right-click menu closed: the island stays open with the pointer
    /// back on it, and closes after the hold's grace without.
    pub(super) fn menu_closed(&mut self) {
        if !std::mem::take(&mut self.menu_open) || !self.expanded || self.hovering {
            return;
        }
        let mut pt = POINT::default();
        let on_island = unsafe { GetCursorPos(&mut pt).is_ok() && windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt).as_bool() } && {
            let s = self.gfx.scale();
            self.hovering_inside(Point::new(pt.x as f32 / s, pt.y as f32 / s))
        };
        if on_island {
            // As a move onto it would: watch for the pointer leaving again.
            self.hovering = true;
            unsafe {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
            }
        } else {
            self.maybe_schedule_collapse();
        }
    }

    /// The pointer left the open island: it starts closing on the next frame,
    /// or after `collapse_delay_ms` when the user set a grace.
    pub(super) fn pointer_left(&mut self) {
        if !self.expanded || !self.free_to_collapse() {
            return;
        }
        match self.st.settings.collapse_delay_ms {
            0 => {
                self.collapse_due = true;
                self.request_frame();
            }
            ms => unsafe {
                SetTimer(self.hwnd, TIMER_COLLAPSE, ms, None);
            },
        }
    }

    /// A hold ended (see [`HOLD_GRACE_MS`]): close soon unless the pointer is on the island.
    pub(super) fn maybe_schedule_collapse(&mut self) {
        if self.expanded && !self.hovering && !self.st.pinned && !self.text_focus && !self.drag_hover && !self.menu_open && !self.st.page_holds_island() {
            unsafe {
                SetTimer(self.hwnd, TIMER_COLLAPSE, HOLD_GRACE_MS.max(self.st.settings.collapse_delay_ms), None);
            }
        }
    }

    /// Step aside: where the island rests (what it shows at rest, the clock
    /// or the song, never the strip it steps aside to), from the edge it
    /// hangs from to its bottom, in screen pixels. Classic's shoulders and
    /// the floating Pill's gap count: they cover what is under them too.
    fn rest_rect(&self) -> RECT {
        let g = activities::geom(&activities::resting_mode(&self.st), &self.st);
        let floating = self.island.floating();
        let w = g.w + if floating { 0.0 } else { 2.0 * SHOULDER };
        let h = g.h + if floating { pill::TOP_GAP } else { 0.0 };
        let s = self.gfx.scale();
        let cx = self.surface.x as f32 + self.cx * s;
        let left = (cx - w * s / 2.0).floor() as i32;
        let right = (cx + w * s / 2.0).ceil() as i32;
        RECT { left, top: self.surface.y, right, bottom: self.surface.y + (h * s).ceil() as i32 }
    }

    /// Step aside (off since 0.2.6, see `Settings::step_aside`) while an app window
    /// reaches under where the island rests. Over a full-screen app the
    /// full-screen choice decides instead (Hide, or Stay on top). Each frame, before the mode is picked: it only
    /// compares a few rects.
    pub(super) fn sync_aside(&mut self) {
        let r = self.rest_rect();
        let under = self.top_windows.iter().any(|t| t[0] < r.right && t[2] > r.left && t[1] < r.bottom && t[3] > r.top);
        let step = self.st.settings.step_aside && !self.fullscreen_on && under;
        let aside = step || self.making_way;
        if aside != self.st.aside {
            self.st.aside = aside;
            // (Making way comes and goes with the pointer: not worth a log line each time.)
            if step || !self.making_way {
                let why = if aside { "a window is under the island; it rests out of the way" } else { "nothing under the island; it rests as before" };
                self.log_queue.push(format!("step aside: {why}"));
            }
        }
    }
}
