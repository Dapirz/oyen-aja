//! Which apps use the camera or the microphone, for the camera pop-up
//! (Settings > Pop-ups > Camera on and off) and the privacy dot.
//!
//! The camera: Media Foundation's sensor activity monitor
//! (`MFCreateSensorActivityMonitor`), the API made for "the camera is on"
//! lights, which reports each camera's streaming processes when that
//! changes. (Windows' own privacy records under `ConsentStore\webcam`,
//! read here before, are no longer written on Windows 11 25H2.)
//!
//! The microphone: Core Audio's capture sessions on every recording
//! device; a session that is Active is an app recording. Windows says when
//! a session starts (`IAudioSessionNotification`) and when one changes
//! state (`IAudioSessionEvents`); the thread looks again only then.
//!
//! One thread per device, `poni-camera` or `poni-mic`, there only while
//! something needs it, asleep between Windows' calls; nothing polls.

use crate::events::{AppEvent, EventSink};
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{implement, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eCapture, AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive, IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents,
    IAudioSessionEvents_Impl, IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDeviceEnumerator, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::Media::MediaFoundation::{
    IMFSensorActivitiesReport, IMFSensorActivitiesReportCallback, IMFSensorActivitiesReportCallback_Impl, MFCreateSensorActivityMonitor, MFShutdown, MFStartup,
    MFSTARTUP_LITE, MF_VERSION,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE};

/// What a watcher watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Camera,
    Microphone,
}

/// The watcher; dropping it ends its thread.
pub struct Camera {
    stop: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Camera {
    pub fn start(sink: EventSink, device: Device) -> Option<Camera> {
        let stop = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
        let stop_raw = stop.0 as isize;
        let name = if device == Device::Camera { "poni-camera" } else { "poni-mic" };
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let stop = HANDLE(stop_raw as *mut _);
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if hr.is_err() {
                    crate::pwarn!("camera: no COM for the {device:?} watcher ({hr:?})");
                    return;
                }
                let tracker = Tracker::new(sink, device);
                let done = match device {
                    Device::Camera => watch_camera(tracker, stop),
                    Device::Microphone => watch_mic(tracker, stop),
                };
                if let Err(e) = done {
                    crate::pwarn!("camera: can't watch the {device:?} ({e})");
                }
                unsafe { CoUninitialize() };
            })
            .ok()?;
        Some(Camera { stop: stop_raw, thread: Some(thread) })
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        let stop = HANDLE(self.stop as *mut _);
        unsafe {
            let _ = SetEvent(stop);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = CloseHandle(stop);
        }
    }
}

/// What uses the device now (process ids), and what to tell the app when
/// that changes.
struct Tracker {
    sink: EventSink,
    device: Device,
    using: Mutex<BTreeSet<u32>>,
    since: Instant,
}

/// What already uses the device when the watcher starts is the start, not
/// news: no pop-up for it (the dot shows it).
const SETTLING: Duration = Duration::from_millis(1500);

impl Tracker {
    fn new(sink: EventSink, device: Device) -> Self {
        Tracker { sink, device, using: Mutex::new(BTreeSet::new()), since: Instant::now() }
    }

    fn update(&self, now: BTreeSet<u32>) {
        let mut using = self.using.lock().unwrap_or_else(|e| e.into_inner());
        if *using == now {
            return;
        }
        if now.is_empty() != using.is_empty() {
            self.sink.send(AppEvent::InUse { device: self.device, any: !now.is_empty() });
        }
        // The camera's pop-up: an app took it, or the last one let it go.
        if self.device == Device::Camera && self.since.elapsed() >= SETTLING {
            if let Some(pid) = now.difference(&using).next() {
                self.sink.send(AppEvent::Camera { on: true, app: app_name(*pid) });
            } else if now.is_empty() {
                let app = using.iter().next().map(|p| app_name(*p)).unwrap_or_default();
                self.sink.send(AppEvent::Camera { on: false, app });
            }
        }
        *using = now;
    }
}

/// A process as people know it: its program's own name (FileDescription),
/// else its exe's name; none for one that's gone.
fn app_name(pid: u32) -> String {
    let Some(path) = crate::screentime::exe_path(pid) else { return String::new() };
    let stem = std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    crate::screentime::program_name(&path).unwrap_or(stem)
}

// ------------------------------------------------------------------ camera

#[implement(IMFSensorActivitiesReportCallback)]
struct CameraReports {
    tracker: std::sync::Arc<Tracker>,
}

impl IMFSensorActivitiesReportCallback_Impl for CameraReports_Impl {
    fn OnActivitiesReport(&self, report: Option<&IMFSensorActivitiesReport>) -> Result<()> {
        let Some(report) = report else { return Ok(()) };
        let mut streaming = BTreeSet::new();
        unsafe {
            for i in 0..report.GetCount()? {
                let sensor = report.GetActivityReport(i)?;
                for j in 0..sensor.GetProcessCount()? {
                    let p = sensor.GetProcessActivity(j)?;
                    if p.GetStreamingState()?.as_bool() {
                        streaming.insert(p.GetProcessId()?);
                    }
                }
            }
        }
        self.tracker.update(streaming);
        Ok(())
    }
}

fn watch_camera(tracker: Tracker, stop: HANDLE) -> Result<()> {
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE)? };
    let run = || -> Result<()> {
        let callback: IMFSensorActivitiesReportCallback = CameraReports { tracker: std::sync::Arc::new(tracker) }.into();
        let monitor = unsafe { MFCreateSensorActivityMonitor(&callback)? };
        unsafe { monitor.Start()? };
        unsafe { WaitForSingleObject(stop, INFINITE) };
        unsafe { monitor.Stop()? };
        Ok(())
    };
    let done = run();
    unsafe {
        let _ = MFShutdown();
    }
    done
}

// -------------------------------------------------------------- microphone

/// A capture session started, or one changed state: look again.
#[implement(IAudioSessionNotification, IAudioSessionEvents)]
struct Nudge {
    changed: isize,
}

impl Nudge {
    fn nudge(&self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.changed as *mut _));
        }
    }
}

impl IAudioSessionNotification_Impl for Nudge_Impl {
    fn OnSessionCreated(&self, _session: Option<&IAudioSessionControl>) -> Result<()> {
        self.nudge();
        Ok(())
    }
}

impl IAudioSessionEvents_Impl for Nudge_Impl {
    fn OnDisplayNameChanged(&self, _name: &PCWSTR, _context: *const windows::core::GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _path: &PCWSTR, _context: *const windows::core::GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _volume: f32, _mute: windows::Win32::Foundation::BOOL, _context: *const windows::core::GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _count: u32, _volumes: *const f32, _changed: u32, _context: *const windows::core::GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _param: *const windows::core::GUID, _context: *const windows::core::GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _state: AudioSessionState) -> Result<()> {
        self.nudge();
        Ok(())
    }
    fn OnSessionDisconnected(&self, _reason: AudioSessionDisconnectReason) -> Result<()> {
        self.nudge();
        Ok(())
    }
}

fn watch_mic(tracker: Tracker, stop: HANDLE) -> Result<()> {
    let changed = unsafe { CreateEventW(None, false, false, PCWSTR::null())? };
    let nudge = Nudge { changed: changed.0 as isize };
    let new_sessions: IAudioSessionNotification = nudge.into();
    let events: IAudioSessionEvents = new_sessions.cast()?;
    // Every recording device that's there now (one plugged in later is
    // seen when the watcher starts again: the dot switched, a sign-in).
    let devices: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let list = unsafe { devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)? };
    let mut managers: Vec<IAudioSessionManager2> = Vec::new();
    for i in 0..unsafe { list.GetCount()? } {
        let Ok(device) = (unsafe { list.Item(i) }) else { continue };
        let Ok(m) = (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else { continue };
        // Windows sends new sessions only once their list has been asked for.
        let _ = unsafe { m.GetSessionEnumerator() };
        if unsafe { m.RegisterSessionNotification(&new_sessions) }.is_ok() {
            managers.push(m);
        }
    }
    let mut watched: Vec<IAudioSessionControl> = Vec::new();
    loop {
        // Every session, each told to say when its state changes.
        for s in watched.drain(..) {
            let _ = unsafe { s.UnregisterAudioSessionNotification(&events) };
        }
        let mut active = BTreeSet::new();
        for m in &managers {
            let Ok(all) = (unsafe { m.GetSessionEnumerator() }) else { continue };
            for i in 0..unsafe { all.GetCount() }.unwrap_or(0) {
                let Ok(s) = (unsafe { all.GetSession(i) }) else { continue };
                if unsafe { s.GetState() }.is_ok_and(|st| st == AudioSessionStateActive) {
                    let pid = s.cast::<IAudioSessionControl2>().ok().and_then(|s2| unsafe { s2.GetProcessId() }.ok()).unwrap_or(0);
                    active.insert(pid);
                }
                if unsafe { s.RegisterAudioSessionNotification(&events) }.is_ok() {
                    watched.push(s);
                }
            }
        }
        tracker.update(active);
        let r = unsafe { WaitForMultipleObjects(&[stop, changed], false, INFINITE) };
        if r != windows::Win32::Foundation::WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
            break;
        }
    }
    for s in watched {
        let _ = unsafe { s.UnregisterAudioSessionNotification(&events) };
    }
    for m in &managers {
        let _ = unsafe { m.UnregisterSessionNotification(&new_sessions) };
    }
    unsafe {
        let _ = CloseHandle(changed);
    }
    Ok(())
}
