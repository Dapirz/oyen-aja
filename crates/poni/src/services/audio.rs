//! Master volume change notifications (Core Audio).
//!
//! A dedicated MTA thread owns the `IMMDeviceEnumerator` and the
//! `IAudioEndpointVolume` of the default render endpoint (console role).
//! Volume changes arrive on an audio-engine thread through
//! [`VolumeCallback::OnNotify`], which only takes a short lock, drops
//! duplicates and stale endpoints, and posts `AppEvent::Volume`.
//! Default-device changes arrive through [`DeviceClient`], which only wakes
//! the worker; the worker re-binds to the new endpoint (Core Audio forbids
//! (un)registering from inside its own callbacks) and reports its state.
//!
//! Each change of the default output also posts `AppEvent::Output`, with the
//! device's name and what became of the one before.
//!
//! Idle cost: the worker sleeps in a blocking `recv`; nothing polls.

use crate::events::{AppEvent, EventSink};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{implement, Result, GUID, PCWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    MMDeviceEnumerator, AUDCLNT_E_DEVICE_INVALIDATED, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE,
    PKEY_AudioEndpoint_FormFactor,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};

/// The endpoint's short name ("Speakers"), its hardware's ("Realtek(R)
/// Audio", "WH-1000XM4 Stereo") and what that hardware hangs on ("HDAUDIO",
/// "USB", "BTHENUM"): DEVPKEY_Device_DeviceDesc, _DeviceInterface_FriendlyName
/// and _Device_EnumeratorName, written out to spare the windows features
/// that declare them.
const PKEY_DESC: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 2 };
const PKEY_DEVICE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822), pid: 2 };
const PKEY_ENUMERATOR: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 24 };

/// A device that became active this long ago or less is what brought the
/// change of default that follows.
const ARRIVED: Duration = Duration::from_secs(10);

/// A volume key, taken over (`services::keys`), when the audio thread isn't
/// there to take it (`AudioService::volume_key`): the device is looked up
/// for this one press. UI thread.
pub fn volume_key(vk: u16) {
    let r = (|| -> Result<()> {
        let devices: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let device = unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole)? };
        let v: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        press(&v, vk)
    })();
    if let Err(e) = r {
        crate::pwarn!("audio: the volume key didn't reach the device ({e})");
    }
}

/// The mute shortcut when the audio thread isn't there to take it
/// (`AudioService::toggle_mic`): the default microphone is looked up for this
/// one press. Muted now, or None without one. UI thread.
pub fn toggle_mic() -> Option<bool> {
    let r = (|| -> Result<bool> {
        let devices: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let device = unsafe { devices.GetDefaultAudioEndpoint(eCapture, eConsole)? };
        let v: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        flip_mute(&v)
    })();
    r.map_err(|e| crate::pwarn!("audio: the microphone wasn't muted or unmuted ({e})")).ok()
}

/// Mute `v` or unmute it; whether it is muted now.
fn flip_mute(v: &IAudioEndpointVolume) -> Result<bool> {
    unsafe {
        let muted = !v.GetMute()?.as_bool();
        v.SetMute(muted, std::ptr::null())?;
        Ok(muted)
    }
}

/// One volume key on `v`: 2 % up or down (up also unmutes), or mute on and
/// off. The watcher reports the change, and the island shows it.
fn press(v: &IAudioEndpointVolume, vk: u16) -> Result<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP};
    const STEP: f32 = 0.02;
    unsafe {
        let muted = v.GetMute()?.as_bool();
        let level = v.GetMasterVolumeLevelScalar()?;
        if vk == VK_VOLUME_MUTE.0 {
            v.SetMute(!muted, std::ptr::null())?;
        } else {
            let d = if vk == VK_VOLUME_UP.0 { STEP } else if vk == VK_VOLUME_DOWN.0 { -STEP } else { 0.0 };
            let to = ((level + d) / STEP).round() * STEP;
            v.SetMasterVolumeLevelScalar(to.clamp(0.0, 1.0), std::ptr::null())?;
            if d > 0.0 && muted {
                v.SetMute(false, std::ptr::null())?;
            }
        }
    }
    Ok(())
}

/// How long `Drop` waits for the worker to unregister before detaching it.
const STOP_TIMEOUT: Duration = Duration::from_millis(800);

/// Master-volume watcher. Dropping it unregisters every callback.
pub struct AudioService {
    tx: Sender<Msg>,
    done: Receiver<()>,
    thread: Option<JoinHandle<()>>,
}

impl AudioService {
    /// A volume key, taken over: the audio thread applies it to the device
    /// it already holds, so the UI thread makes no COM objects per press
    /// (audit B2).
    pub fn volume_key(&self, vk: u16) {
        if self.tx.send(Msg::Key(vk)).is_err() {
            volume_key(vk);
        }
    }

    /// The mute shortcut: the audio thread flips the default microphone and
    /// reports it (`AppEvent::MicToggled`). False when the thread is gone.
    pub fn toggle_mic(&self) -> bool {
        self.tx.send(Msg::ToggleMic).is_ok()
    }

    pub fn start(sink: EventSink) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        let client_tx = tx.clone();
        let thread = std::thread::Builder::new()
            .name("poni-audio".into())
            .spawn(move || {
                worker(sink, rx, client_tx);
                let _ = done_tx.send(());
            })
            .map_err(|e| windows::core::Error::new(E_FAIL, format!("audio thread: {e}")))?;
        Ok(Self { tx, done, thread: Some(thread) })
    }
}

impl Drop for AudioService {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
        let Some(thread) = self.thread.take() else { return };
        match self.done.recv_timeout(STOP_TIMEOUT) {
            // Finished (or died): joining is immediate.
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                let _ = thread.join();
            }
            Err(RecvTimeoutError::Timeout) => crate::pwarn!("audio: worker did not stop in time; detaching it"),
        }
    }
}

enum Msg {
    /// The default render endpoint (console or multimedia role) changed.
    DefaultChanged,
    /// The default recording endpoint changed (the microphone's mute is
    /// watched there).
    MicChanged,
    /// A volume key (`AudioService::volume_key`).
    Key(u16),
    /// An endpoint became active (plugged in, connected).
    Arrived(String),
    /// The mute shortcut (`AudioService::toggle_mic`).
    ToggleMic,
    Shutdown,
}

// ---------------------------------------------------------------------------
// Publishing: dedupe + stale-endpoint filter, shared with the COM callbacks.

struct GateState {
    /// Bumped on every re-bind; callbacks of older endpoints are ignored.
    generation: u32,
    /// Last reported (level in 1/10000 steps, muted).
    last: Option<(u32, bool)>,
}

struct Gate {
    sink: EventSink,
    state: Mutex<GateState>,
}

impl Gate {
    fn lock(&self) -> MutexGuard<'_, GateState> {
        // A poisoned lock only means another thread panicked mid-update; the
        // two plain fields are still meaningful.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Start a new generation (before binding a new endpoint).
    fn next_generation(&self) -> u32 {
        let mut s = self.lock();
        s.generation = s.generation.wrapping_add(1);
        s.generation
    }

    /// Report `level`/`muted` unless it comes from a stale endpoint or
    /// repeats the last report. Cheap: one lock, no allocation on the
    /// duplicate path. Holding the lock while sending keeps reports ordered
    /// with respect to re-binds.
    fn publish(&self, generation: u32, level: f32, muted: bool) {
        let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
        let key = ((level * 10_000.0).round() as u32, muted);
        let mut s = self.lock();
        if s.generation != generation || s.last == Some(key) {
            return;
        }
        s.last = Some(key);
        self.sink.send(AppEvent::Volume { level, muted });
    }
}

// ---------------------------------------------------------------------------
// COM callbacks.

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    gate: Arc<Gate>,
    generation: u32,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        // SAFETY: Core Audio passes either null or a struct that is valid for
        // the duration of this call; we only read two fields.
        if let Some(data) = unsafe { pnotify.as_ref() } {
            self.gate.publish(self.generation, data.fMasterVolume, data.bMuted.as_bool());
        }
        Ok(())
    }
}

/// The default microphone's mute, for its pop-up: only the mute, and only
/// when it changes (its level moving says nothing).
#[implement(IAudioEndpointVolumeCallback)]
struct MicCallback {
    sink: EventSink,
    last: Arc<Mutex<Option<bool>>>,
}

impl IAudioEndpointVolumeCallback_Impl for MicCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        // SAFETY: as in `VolumeCallback`.
        if let Some(data) = unsafe { pnotify.as_ref() } {
            let muted = data.bMuted.as_bool();
            let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            if *last != Some(muted) {
                *last = Some(muted);
                self.sink.send(AppEvent::MicMute { muted, start: false });
            }
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceClient {
    tx: Sender<Msg>,
}

impl IMMNotificationClient_Impl for DeviceClient_Impl {
    fn OnDeviceStateChanged(&self, id: &PCWSTR, state: DEVICE_STATE) -> Result<()> {
        if state == DEVICE_STATE_ACTIVE && !id.is_null() {
            // SAFETY: a NUL-terminated id, valid for this call.
            if let Ok(id) = unsafe { id.to_string() } {
                let _ = self.tx.send(Msg::Arrived(id));
            }
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _id: &PCWSTR) -> Result<()> {
        // Never touch Core Audio from here: just wake the worker.
        if flow == eRender && (role == eConsole || role == eMultimedia) {
            let _ = self.tx.send(Msg::DefaultChanged);
        }
        if flow == eCapture && role == eConsole {
            let _ = self.tx.send(Msg::MicChanged);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Worker thread.

/// COM apartment membership for the current thread.
struct ComApartment {
    initialized: bool,
}

impl ComApartment {
    fn enter_mta() -> Self {
        // S_OK and S_FALSE both need a matching CoUninitialize; a failure
        // (e.g. RPC_E_CHANGED_MODE) must not be balanced.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_err() {
            crate::pwarn!("audio: CoInitializeEx failed ({hr:?})");
        }
        Self { initialized: hr.is_ok() }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { CoUninitialize() };
        }
    }
}

/// The endpoint we listen to. The callback object stays alive (and
/// registered) for exactly as long as this binding.
struct Binding {
    id: String,
    volume: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Binding {
    fn unbind(self) {
        match unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) } {
            // An unplugged endpoint is already gone, together with its registration.
            Err(e) if e.code() == AUDCLNT_E_DEVICE_INVALIDATED => {}
            Err(e) => crate::pwarn!("audio: UnregisterControlChangeNotify failed ({e})"),
            Ok(()) => {}
        }
    }
}

fn worker(sink: EventSink, rx: Receiver<Msg>, client_tx: Sender<Msg>) {
    // Declared first so it is dropped last, after every COM object below.
    let com = ComApartment::enter_mta();
    if !com.initialized {
        return;
    }

    let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(e) => e,
        Err(e) => {
            crate::pwarn!("audio: MMDeviceEnumerator unavailable ({e}); volume pop-ups disabled");
            return;
        }
    };

    let client: IMMNotificationClient = DeviceClient { tx: client_tx }.into();
    let client_registered = match unsafe { enumerator.RegisterEndpointNotificationCallback(&client) } {
        Ok(()) => true,
        Err(e) => {
            crate::pwarn!("audio: default-device notifications unavailable ({e})");
            false
        }
    };

    let mic_last = Arc::new(Mutex::new(None));
    let mut mic = bind_mic(&enumerator, &sink, &mic_last);
    let gate = Arc::new(Gate { sink: sink.clone(), state: Mutex::new(GateState { generation: 0, last: None }) });
    // The first report doubles as the initial state, which the app shows silently.
    let mut binding = rebind(&enumerator, &gate, None);
    // The default output as the app knows it, and what became active lately.
    let mut output = Output::current(&enumerator);
    sink.send(output.event(&Output::default(), true, false, true));
    let mut arrived: Vec<(String, Instant)> = Vec::new();

    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Shutdown => break,
            Msg::Key(vk) => key(binding.as_ref(), vk),
            Msg::Arrived(id) => note_arrived(&mut arrived, id),
            Msg::ToggleMic => mic_key(mic.as_ref(), &sink),
            Msg::MicChanged => {
                if let Some(b) = mic.take() {
                    b.unbind();
                }
                mic = bind_mic(&enumerator, &sink, &mic_last);
            }
            Msg::DefaultChanged => {
                // One switch fires once per role; handle the burst once. A
                // microphone change in the burst (a headset brings both)
                // is kept, not dropped with the rest (audit B1).
                let (mut shutdown, mut mic_too, mut keys, mut mic_keys) = (false, false, Vec::new(), 0);
                while let Ok(m) = rx.try_recv() {
                    match m {
                        Msg::Shutdown => {
                            shutdown = true;
                            break;
                        }
                        Msg::MicChanged => mic_too = true,
                        // Pressed meanwhile: for the new device, below.
                        Msg::Key(vk) => keys.push(vk),
                        Msg::Arrived(id) => note_arrived(&mut arrived, id),
                        Msg::ToggleMic => mic_keys += 1,
                        Msg::DefaultChanged => {}
                    }
                }
                if shutdown {
                    break;
                }
                binding = rebind(&enumerator, &gate, binding);
                // After the new device's volume: its pop-up takes that one's place.
                output_changed(&enumerator, &sink, &mut output, &arrived);
                if mic_too {
                    if let Some(b) = mic.take() {
                        b.unbind();
                    }
                    mic = bind_mic(&enumerator, &sink, &mic_last);
                }
                for vk in keys {
                    key(binding.as_ref(), vk);
                }
                for _ in 0..mic_keys {
                    mic_key(mic.as_ref(), &sink);
                }
            }
        }
    }

    if let Some(b) = binding {
        b.unbind();
    }
    if let Some(b) = mic {
        b.unbind();
    }
    if client_registered {
        if let Err(e) = unsafe { enumerator.UnregisterEndpointNotificationCallback(&client) } {
            crate::pwarn!("audio: UnregisterEndpointNotificationCallback failed ({e})");
        }
    }
    // `client`, `enumerator`, then `com` drop here, in that order.
}

/// The default output device, read while it is the default: once gone it
/// may not answer any more.
#[derive(Default)]
struct Output {
    device: Option<IMMDevice>,
    id: String,
    name: String,
    headphones: bool,
    bluetooth: bool,
}

impl Output {
    fn current(enumerator: &IMMDeviceEnumerator) -> Self {
        let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
            return Self::default();
        };
        let id = device_id(&device);
        let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok();
        let text = |store: &Option<IPropertyStore>, key: &PROPERTYKEY| {
            store.as_ref().and_then(|s| unsafe { s.GetValue(key) }.ok()).map(|v| v.to_string()).unwrap_or_default()
        };
        let form = store
            .as_ref()
            .and_then(|s| unsafe { s.GetValue(&PKEY_AudioEndpoint_FormFactor) }.ok())
            .and_then(|v| u32::try_from(&v).ok())
            .unwrap_or(u32::MAX);
        let on = text(&store, &PKEY_ENUMERATOR).to_ascii_uppercase();
        let bluetooth = on.starts_with("BTH");
        let name = poni_core::output::output_name(&text(&store, &PKEY_DESC), &text(&store, &PKEY_DEVICE), bluetooth || on == "USB");
        let headphones = poni_core::output::is_headphones(form, bluetooth);
        Self { device: Some(device), id, name, headphones, bluetooth }
    }

    /// The report that this output took `old`'s place.
    fn event(&self, old: &Output, old_active: bool, by_bluetooth: bool, start: bool) -> AppEvent {
        AppEvent::Output {
            id: self.id.clone(),
            name: self.name.clone(),
            headphones: self.headphones,
            by_bluetooth,
            old_headphones: old.headphones,
            old_active,
            start,
        }
    }
}

/// Report the default output if it is another one now.
fn output_changed(enumerator: &IMMDeviceEnumerator, sink: &EventSink, output: &mut Output, arrived: &[(String, Instant)]) {
    let now = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.ok();
    if now.as_ref().map(device_id).unwrap_or_default() == output.id {
        return;
    }
    let active = |o: &Output| o.device.as_ref().is_some_and(|d| unsafe { d.GetState() }.is_ok_and(|s| s == DEVICE_STATE_ACTIVE));
    let mut old_active = active(output);
    // Headphones that just went may still read as active for a moment when
    // Windows says the default changed: looked at once more, so the song is
    // paused then too.
    if old_active && output.headphones {
        std::thread::sleep(Duration::from_millis(250));
        old_active = active(output);
    }
    let next = Output::current(enumerator);
    let by_bluetooth = (output.bluetooth && !old_active)
        || (next.bluetooth && arrived.iter().any(|(id, at)| *id == next.id && at.elapsed() < ARRIVED));
    sink.send(next.event(output, old_active, by_bluetooth, false));
    *output = next;
}

fn note_arrived(arrived: &mut Vec<(String, Instant)>, id: String) {
    arrived.retain(|(known, at)| *known != id && at.elapsed() < ARRIVED);
    arrived.push((id, Instant::now()));
}

/// A volume key on the bound default device; a device that went away
/// (unplugged before Windows said so) is looked up afresh.
fn key(binding: Option<&Binding>, vk: u16) {
    match binding.map(|b| press(&b.volume, vk)) {
        Some(Ok(())) => {}
        _ => volume_key(vk),
    }
}

/// The mute shortcut on the bound default microphone, which is watched
/// whether its pop-up is on or not; one that went away (or appeared since) is
/// looked up afresh.
fn mic_key(binding: Option<&Binding>, sink: &EventSink) {
    let muted = match binding.map(|b| flip_mute(&b.volume)) {
        Some(Ok(m)) => Some(m),
        _ => toggle_mic(),
    };
    sink.send(AppEvent::MicToggled(muted));
}

/// Bind to the current default endpoint (unless it is the one already bound)
/// and report its state.
fn rebind(enumerator: &IMMDeviceEnumerator, gate: &Arc<Gate>, current: Option<Binding>) -> Option<Binding> {
    let device = match unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) } {
        Ok(d) => d,
        Err(e) => {
            // No output device at all (all unplugged / disabled).
            crate::pinfo!("audio: no default output device ({e})");
            gate.next_generation();
            if let Some(b) = current {
                b.unbind();
            }
            return None;
        }
    };
    let id = device_id(&device);
    if let Some(b) = &current {
        // Same endpoint (a per-role repeat of one switch) and still alive. A
        // quick unplug + replug keeps the id but invalidates the old object,
        // which then fails this read and gets re-bound below.
        if !id.is_empty() && b.id == id && unsafe { b.volume.GetMasterVolumeLevelScalar() }.is_ok() {
            return current;
        }
    }

    // A new generation silences the old endpoint's late callbacks.
    let generation = gate.next_generation();
    if let Some(b) = current {
        b.unbind();
    }
    match bind(&device, id, gate, generation) {
        Ok(b) => {
            match unsafe { (b.volume.GetMasterVolumeLevelScalar(), b.volume.GetMute()) } {
                (Ok(level), Ok(muted)) => gate.publish(generation, level, muted.as_bool()),
                (Err(e), _) | (_, Err(e)) => crate::pwarn!("audio: reading the volume failed ({e})"),
            }
            Some(b)
        }
        Err(e) => {
            crate::pwarn!("audio: binding the default output device failed ({e})");
            None
        }
    }
}

fn bind(device: &IMMDevice, id: String, gate: &Arc<Gate>, generation: u32) -> Result<Binding> {
    let volume: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
    let callback: IAudioEndpointVolumeCallback = VolumeCallback { gate: Arc::clone(gate), generation }.into();
    unsafe { volume.RegisterControlChangeNotify(&callback)? };
    Ok(Binding { id, volume, callback })
}

/// Watch the default microphone's mute (none: no microphone). Its state now
/// is reported once, which the app takes as the start, not a change.
fn bind_mic(enumerator: &IMMDeviceEnumerator, sink: &EventSink, last: &Arc<Mutex<Option<bool>>>) -> Option<Binding> {
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) }.ok()?;
    let id = device_id(&device);
    let r = (|| -> Result<Binding> {
        let volume: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        let callback: IAudioEndpointVolumeCallback = MicCallback { sink: sink.clone(), last: Arc::clone(last) }.into();
        unsafe { volume.RegisterControlChangeNotify(&callback)? };
        if let Ok(m) = unsafe { volume.GetMute() } {
            *last.lock().unwrap_or_else(|e| e.into_inner()) = Some(m.as_bool());
            sink.send(AppEvent::MicMute { muted: m.as_bool(), start: true });
        }
        Ok(Binding { id, volume, callback })
    })();
    match r {
        Ok(b) => Some(b),
        Err(e) => {
            crate::pwarn!("audio: watching the microphone failed ({e})");
            None
        }
    }
}

/// The endpoint id string ("" if it cannot be read).
fn device_id(device: &IMMDevice) -> String {
    match unsafe { device.GetId() } {
        Ok(p) if !p.is_null() => {
            // SAFETY: GetId returns a NUL-terminated, CoTaskMemAlloc'ed string
            // that we own and free exactly once.
            let id = unsafe { p.to_string() }.unwrap_or_default();
            unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
            id
        }
        _ => String::new(),
    }
}
