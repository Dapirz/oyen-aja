//! Settings > About > Backup: Export and Import.

use super::*;

/// Name start of the file Import writes of what it replaces.
const BEFORE_IMPORT: &str = "Hihu before import";

impl App {
    /// Settings > About > Export: everything (but this PC's keys) in one file.
    pub(super) fn backup_export(&mut self) {
        let dir = paths::backups_dir();
        let t = self.st.local;
        let path = dir.join(poni_core::backup::file_name(t.year, t.month, t.day));
        // Never over an earlier backup (one from this morning): written
        // aside, then moved in under the first free name, "… (1).json" on
        // (audit H1).
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let tmp = dir.join(format!("{name}.tmp"));
        let saved = poni_core::backup::make(&self.st.settings, &self.st.store, self.st.unix)
            .map_err(std::io::Error::other)
            .and_then(|text| std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&tmp, text)))
            .and_then(|_| poni_core::names::place(&tmp, &dir, &name, &[]));
        if saved.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        let note = match saved {
            Ok(path) => {
                pinfo!("backup: written");
                format!("Saved as {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            }
            Err(e) => {
                pwarn!("backup: can't write it ({e})");
                "Couldn't save the backup".to_string()
            }
        };
        self.st.ui.backup_note = Some(note);
        if let Some(w) = self.settings_win.as_mut() {
            w.view.dirty = true;
        }
    }

    /// Settings > About > Import (pressed twice): the newest backup in the
    /// folder takes the place of the settings and the data. Newest by when
    /// it was written, not by name, and a JSON file that isn't a backup (or
    /// can't be read) is passed over for the next one (audit H2).
    ///
    /// What was there is written first as "Hihu before import ….json", which
    /// Import never picks itself, so pressing it again doesn't undo itself
    /// and the file stays to be moved back by hand; when it can't be written,
    /// nothing is replaced. Files over 8 MB aren't backups and are passed over.
    pub(super) fn backup_import(&mut self) {
        const MAX_BACKUP: u64 = 8 << 20;
        let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(paths::backups_dir())
            .map(|r| {
                r.flatten()
                    .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("json")))
                    .filter(|e| !e.file_name().to_string_lossy().starts_with(BEFORE_IMPORT))
                    .filter(|e| e.metadata().is_ok_and(|m| m.len() <= MAX_BACKUP))
                    .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
                    .collect()
            })
            .unwrap_or_default();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        // Why the newest one was passed over, said when none will do.
        let mut why = None;
        let found = files.iter().find_map(|(_, p)| {
            // Read up to the cap, whatever the file grew to since it was listed.
            let read = std::fs::File::open(p)
                .and_then(|f| {
                    use std::io::Read;
                    let mut text = String::new();
                    f.take(MAX_BACKUP + 1).read_to_string(&mut text).map(|_| text)
                })
                .map_err(|_| "Couldn't read the backup")
                .and_then(|t| if t.len() as u64 > MAX_BACKUP { Err("That file isn't a Hihu backup") } else { Ok(t) })
                .and_then(|t| poni_core::backup::read(&t));
            match read {
                Ok(b) => Some((p, b)),
                Err(w) => {
                    why.get_or_insert(w);
                    None
                }
            }
        });
        let note = match found {
            None if files.is_empty() => "No backup in the folder yet".to_string(),
            None => why.unwrap_or("That file isn't a Hihu backup").to_string(),
            Some((p, b)) => {
                let dir = paths::backups_dir();
                // What's there now, kept aside before it's replaced.
                let t = self.st.local;
                let name = format!("{BEFORE_IMPORT} {:04}-{:02}-{:02} {:02}{:02}.json", t.year, t.month, t.day, t.hour, t.minute);
                let tmp = dir.join(format!("{name}.tmp"));
                let kept = poni_core::backup::make(&self.st.settings, &self.st.store, self.st.unix)
                    .map_err(std::io::Error::other)
                    .and_then(|text| std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&tmp, text)))
                    .and_then(|_| poni_core::names::place(&tmp, &dir, &name, &[]));
                if let Err(e) = &kept {
                    let _ = std::fs::remove_file(&tmp);
                    pwarn!("backup: can't keep what's there first ({e}); nothing put back");
                }
                // Nothing is replaced that couldn't be kept aside first.
                if kept.is_err() {
                    self.st.ui.backup_note = Some("Not put back: the data there now couldn't be kept aside first".into());
                    self.request_frame();
                    if let Some(w) = self.settings_win.as_mut() {
                        w.view.dirty = true;
                    }
                    return;
                }
                let before = self.st.settings.clone();
                self.st.settings = b.settings;
                poni_core::backup::keep_collecting(&mut self.st.settings, &before);
                self.st.store = b.store;
                self.settings_changed(&before);
                self.save_settings();
                self.save_now();
                self.agenda_schedule();
                let from = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if !self.store_writable {
                    // data.json couldn't be read at start: the tasks and events
                    // came back only for this run.
                    pwarn!("backup: put back, but data.json can't be saved");
                    format!("Put back from {from}, but the data couldn't be saved")
                } else {
                    pinfo!("backup: put back");
                    format!("Put back from {from}; the old data is in \"{BEFORE_IMPORT}\"")
                }
            }
        };
        self.st.ui.backup_note = Some(note);
        self.request_frame();
        if let Some(w) = self.settings_win.as_mut() {
            w.view.dirty = true;
        }
    }
}
