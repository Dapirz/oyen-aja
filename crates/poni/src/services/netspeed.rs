//! The Net speed add-on: how fast this PC downloads and uploads, once a
//! second, from the network adapters' own byte counters (what Task
//! Manager's Performance tab reads). Nothing is sent anywhere.
//!
//! A thread of its own, `poni-netspeed`, exists only while the add-on is on
//! and someone can see the island (not while the session is locked or the
//! display is off): the app starts it and drops it (`App::sync_net_speed`).
//! Each second it reads the counters (`GetIfTable2`), and sends the rates
//! to the UI thread as `AppEvent::NetSpeed`; the island redraws only when
//! what it shows changed.

use crate::events::{AppEvent, EventSink};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};

/// Once a second, as Task Manager.
const EVERY: Duration = Duration::from_secs(1);
/// `IF_TYPE_SOFTWARE_LOOPBACK`: the loopback adapter, never counted.
const LOOPBACK: u32 = 24;

pub struct NetMeter {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl NetMeter {
    pub fn start(sink: EventSink) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new().name("poni-netspeed".into()).spawn(move || run(&sink, &flag))?;
        Ok(Self { stop, thread: Some(thread) })
    }
}

impl Drop for NetMeter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes it from its wait; never joined from the UI thread.
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
        }
    }
}

/// One adapter's cumulative counters: its `InterfaceLuid` value, bytes
/// received, bytes sent.
type Counter = (u64, u64, u64);

/// The counters of the adapters that are up and are hardware (Wi-Fi,
/// Ethernet, a phone's USB tether): not the loopback, and not the filter
/// and virtual adapters stacked on them, whose bytes are the same bytes
/// counted again.
fn counters() -> Option<Vec<Counter>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return None;
    }
    let mut list = Vec::new();
    // SAFETY: GetIfTable2 succeeded: `table` holds NumEntries rows, freed below.
    unsafe {
        let n = (*table).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), n);
        for r in rows {
            let hardware = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            if hardware && r.Type != LOOPBACK && r.OperStatus.0 == 1 {
                list.push((r.InterfaceLuid.Value, r.InOctets, r.OutOctets));
            }
        }
        FreeMibTable(table.cast());
    }
    Some(list)
}

/// Bytes received and sent between two readings, adapter by adapter. An
/// adapter only counts if it is in both readings and its counters did not go
/// back: one that just came up (Wi-Fi reconnecting, a cable or tether
/// plugged in) brings its whole lifetime total, which is not traffic of this
/// second, so it adds nothing until the next reading.
fn delta(then: &[Counter], now: &[Counter]) -> (u64, u64) {
    let mut sum = (0u64, 0u64);
    for &(id, rx, tx) in now {
        let Some(&(_, rx0, tx0)) = then.iter().find(|c| c.0 == id) else { continue };
        if let (Some(d), Some(u)) = (rx.checked_sub(rx0), tx.checked_sub(tx0)) {
            sum.0 += d;
            sum.1 += u;
        }
    }
    sum
}

fn run(sink: &EventSink, stop: &AtomicBool) {
    let mut last: Option<(Vec<Counter>, Instant)> = None;
    while !stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        if let Some(now) = counters() {
            if let Some((then, at)) = &last {
                let secs = at.elapsed().as_secs_f64().max(0.2);
                let (rx, tx) = delta(then, &now);
                sink.send(AppEvent::NetSpeed((rx as f64 / secs) as u64, (tx as f64 / secs) as u64));
            }
            last = Some((now, Instant::now()));
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if let Some(left) = EVERY.checked_sub(started.elapsed()) {
            std::thread::park_timeout(left);
        }
    }
}

/// Bytes a second, short: "0K", "340K", "1.2M", "12M" (decimal, as speed
/// tests count; never more than four characters).
pub fn short(bytes_per_s: u64) -> String {
    let k = bytes_per_s as f64 / 1000.0;
    if k < 999.5 {
        format!("{}K", k.round() as u64)
    } else if k < 9_950.0 {
        format!("{:.1}M", k / 1000.0)
    } else if k < 999_500.0 {
        format!("{}M", (k / 1000.0).round() as u64)
    } else {
        format!("{:.1}G", k / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{delta, short};

    #[test]
    fn steady_traffic_adds_up_per_adapter() {
        let then = [(1, 1_000, 100), (2, 5_000, 500)];
        let now = [(1, 3_000, 150), (2, 5_400, 560)];
        assert_eq!(delta(&then, &now), (2_400, 110));
    }

    #[test]
    fn a_new_adapter_brings_no_spike() {
        let then = [(1, 1_000, 100)];
        let now = [(1, 2_000, 100), (2, 2_100_000_000, 900_000_000)];
        assert_eq!(delta(&then, &now), (1_000, 0));
    }

    #[test]
    fn an_adapter_going_away_changes_nothing_for_the_others() {
        let then = [(1, 1_000, 100), (2, 9_000_000, 800_000)];
        let now = [(1, 1_500, 120)];
        assert_eq!(delta(&then, &now), (500, 20));
    }

    #[test]
    fn a_counter_reset_adds_nothing() {
        let then = [(1, 9_000_000, 800_000), (2, 1_000, 100)];
        let now = [(1, 4_000, 300), (2, 1_200, 130)];
        assert_eq!(delta(&then, &now), (200, 30));
    }

    #[test]
    fn rates_are_short() {
        assert_eq!(short(0), "0K");
        assert_eq!(short(340_400), "340K");
        assert_eq!(short(999_400), "999K");
        assert_eq!(short(999_600), "1.0M");
        assert_eq!(short(1_234_000), "1.2M");
        assert_eq!(short(12_400_000), "12M");
        assert_eq!(short(250_000_000), "250M");
        assert_eq!(short(1_500_000_000), "1.5G");
    }
}
