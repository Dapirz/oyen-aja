//! Today's reminders, and catching up after sleep.

use super::*;

impl App {
    /// Now, in minutes from 1970-01-01 local time (the calendar's clock).
    pub(super) fn local_minute(&self) -> i64 {
        let t = self.st.local;
        poni_core::datetime::days_from_civil(t.year, t.month, t.day) * 1440 + i64::from(t.hour) * 60 + i64::from(t.minute)
    }

    /// Someone is back at the PC, or its clock was set. Windows' timers
    /// don't count the time asleep and know nothing of a new clock, so what
    /// hangs on the wall clock is looked at now: reminders due meanwhile,
    /// copies past their time.
    pub(super) fn catch_up(&mut self) {
        if self.session_locked || self.display_off || self.selftest.is_some() {
            return;
        }
        self.st.unix = clock::unix_now();
        self.st.clip.prune(self.st.unix, self.st.settings.clipboard_keep_s);
        self.clip_schedule();
        self.agenda_remind();
    }

    /// Set the one-shot timer for the next event reminder, if there is one.
    pub(super) fn agenda_schedule(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_AGENDA);
        }
        // A reminder whose minute has passed doesn't fire late (an event
        // added for 09:00 at 10:00, an import, an old repeating start date):
        // the one due this very minute still does. A timer that fires late
        // after sleep goes straight to agenda_remind and keeps its catch-up.
        self.st.local = clock::local_shown();
        self.agenda_done = self.agenda_done.max(self.local_minute() - 1);
        let next = poni_core::agenda::next_reminder(&self.st.store.agenda, &self.st.store.tasks, self.agenda_done);
        let snoozed = self.snoozed.iter().map(|s| s.0).min();
        let Some(at) = next.into_iter().chain(snoozed).min() else { return };
        let now = self.local_minute();
        let wait_ms = ((at - now) * 60 - i64::from(self.st.local.second)) * 1000 + 500;
        unsafe {
            SetTimer(self.hwnd, TIMER_AGENDA, wait_ms.clamp(1000, AGENDA_MAX_WAIT_MS) as u32, None);
        }
    }

    /// The reminders due by now, as notices; then the timer for the next.
    pub(super) fn agenda_remind(&mut self) {
        self.st.local = clock::local_shown();
        let now = self.local_minute();
        let due: Vec<(String, String, Option<u64>, u64)> = poni_core::agenda::reminders(&self.st.store.agenda, &self.st.store.tasks, self.agenda_done, now)
            .into_iter()
            .map(|e| {
                let line = match (e.time, e.remind) {
                    (None, _) => "Today".to_string(),
                    (Some(t), Some(0)) | (Some(t), None) => format!("Now \u{b7} {}", poni_core::agenda::fmt_time(t)),
                    (Some(t), Some(m)) if m % 60 == 0 => format!("In {} h \u{b7} {}", m / 60, poni_core::agenda::fmt_time(t)),
                    (Some(t), Some(m)) => format!("In {m} min \u{b7} {}", poni_core::agenda::fmt_time(t)),
                };
                let line = if e.task { format!("Task \u{b7} {line}") } else { line };
                (e.title, line, e.task.then_some(e.id), e.id)
            })
            .collect();
        self.agenda_done = poni_core::agenda::done_through(self.agenda_done, now, self.st.local.second);
        // Snoozed ones whose 10 minutes are up, after these (a task checked or
        // an event deleted meanwhile doesn't come back).
        let (back, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.snoozed).into_iter().partition(|s| s.0 <= now);
        self.snoozed = wait;
        let (tasks, events) = (&self.st.store.tasks.tasks, &self.st.store.agenda.events);
        let mut due = due;
        due.extend(back.into_iter().filter(|s| match s.3 {
            Some(id) => tasks.iter().any(|t| t.id == id && t.reminded_by(now)),
            None => events.iter().any(|e| e.id == s.4),
        }).map(|s| (s.1, s.2, s.3, s.4)));
        if due.len() > 1 {
            // Each notice would replace the one before: only the last would
            // show, with a chime apiece. One notice instead, with no inline
            // action (Done and Snooze belong to a single item); a click opens
            // Today, where each one is.
            pinfo!("agenda: {} reminders", due.len());
            let mut titles = String::new();
            for (i, (title, ..)) in due.iter().enumerate() {
                let next = if i == 0 { title.clone() } else { format!("{titles}, {title}") };
                if i > 0 && next.chars().count() > 36 {
                    titles.push_str(&format!(" +{} more", due.len() - i));
                    break;
                }
                titles = next;
            }
            let line = format!("{} reminders", due.len());
            self.st.notify(Icon::Calendar, self.st.accent, titles, line, 12.0, Some(crate::state::NoticeAction::OpenPage(PageKind::Today)));
            self.st.chime();
        } else if let Some((title, line, task, id)) = due.into_iter().next() {
            self.reminded = id;
            pinfo!("agenda: a reminder");
            self.st.notify(Icon::Calendar, self.st.accent, title, line, 12.0, Some(crate::state::NoticeAction::OpenPage(PageKind::Today)));
            // Done checks the task; 10 min brings it back then.
            if let Some(n) = self.st.notice.as_mut() {
                n.inline = Some(task.map_or(InlineAction::Snooze, InlineAction::TaskDone));
                n.also = task.map(|_| InlineAction::Snooze);
            }
            self.st.chime();
        }
        self.request_frame();
        self.agenda_schedule();
    }
}
