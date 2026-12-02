//! The Ping add-on: an ICMP echo to 8.8.8.8 once a second, as `ping -t`
//! does in a command prompt, its round trip shown on the closed island.
//!
//! A thread of its own, `poni-ping`, exists only while the add-on is on and
//! someone can see the island (not while the session is locked or the
//! display is off): the app starts it and drops it (`App::sync_ping`). Each
//! echo waits at most a second; the answer, a time in milliseconds or none
//! (lost), goes to the UI thread as `AppEvent::Ping` only when it changed.
//! Nothing is kept or sent anywhere else.

use crate::events::{AppEvent, EventSink};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};

/// 8.8.8.8, Google's public DNS, as the address arrives on the wire.
const TARGET: [u8; 4] = [8, 8, 8, 8];
/// One echo a second, as `ping -t`.
const EVERY: Duration = Duration::from_secs(1);
/// An echo not back by then counts as lost.
const TIMEOUT_MS: u32 = 1000;
/// The echo's payload: 32 bytes, as Windows' ping sends.
const PAYLOAD: [u8; 32] = *b"abcdefghijklmnopqrstuvwabcdefghi";

pub struct Pinger {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Pinger {
    pub fn start(sink: EventSink) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new().name("poni-ping".into()).spawn(move || run(&sink, &flag))?;
        Ok(Self { stop, thread: Some(thread) })
    }
}

impl Drop for Pinger {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes it from its wait between echoes; an echo in flight ends by
        // its own timeout. Never joined from the UI thread.
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
        }
    }
}

fn run(sink: &EventSink, stop: &AtomicBool) {
    let handle = match unsafe { IcmpCreateFile() } {
        Ok(h) => h,
        Err(e) => {
            crate::pwarn!("ping: no ICMP handle ({e})");
            return;
        }
    };
    let mut last: Option<Option<u32>> = None;
    let reply_size = std::mem::size_of::<ICMP_ECHO_REPLY>() + PAYLOAD.len() + 8;
    let mut reply = vec![0u8; reply_size];
    while !stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        let n = unsafe {
            IcmpSendEcho(
                handle,
                u32::from_ne_bytes(TARGET),
                PAYLOAD.as_ptr().cast(),
                PAYLOAD.len() as u16,
                None,
                reply.as_mut_ptr().cast(),
                reply_size as u32,
                TIMEOUT_MS,
            )
        };
        let rtt = (n > 0)
            .then(|| {
                // SAFETY: on success the buffer starts with a reply.
                let r = unsafe { std::ptr::read_unaligned(reply.as_ptr().cast::<ICMP_ECHO_REPLY>()) };
                (r.Status == 0).then_some(r.RoundTripTime)
            })
            .flatten();
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if last != Some(rtt) {
            last = Some(rtt);
            sink.send(AppEvent::Ping(rtt));
        }
        if let Some(left) = EVERY.checked_sub(started.elapsed()) {
            std::thread::park_timeout(left);
        }
    }
    unsafe {
        let _ = IcmpCloseHandle(handle);
    }
}
