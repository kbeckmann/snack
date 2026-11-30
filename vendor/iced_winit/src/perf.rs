//! Opt-in performance counters (Snack local change). With `SNACK_PERF=1`
//! (for the app bundle: `open --env SNACK_PERF=1 snack.app`), a background
//! thread logs one summary line per second under the `snack::perf` target
//! and appends it to `~/Library/Logs/snack-energy/perf-<pid>.log`.
//!
//! Per second it reports:
//! - `fps`: frames presented, divided by the measured interval.
//! - `frame`: time from handling `RedrawRequested` until present returned:
//!   avg, min, p95 and max, and how many frames went over 16.7 ms.
//! - `prep` / `draw` / `present`: the same frame split into
//!   - resize relayout plus the redraw event's update and any app updates it
//!     caused,
//!   - widget draw (building the render primitives),
//!   - present (GPU upload, submit, and waiting for the next drawable).
//! - `update`: app `update` calls (messages handled) and their time.
//! - `view`: interface rebuilds (`view` plus layout) and their time.
//! - `busy`: share of wall time the iced event loop spent handling events.
//! - `events`: events the iced loop handled; `wakeups`: winit loop iterations.
//! - `cpu`: process CPU time (all threads) over wall time; 100% is one core.
//! - `rss`: resident memory now (macOS) and the peak.
//!
//! Disabled, every hook costs one initialized `OnceLock` read.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy)]
struct Phase { count: u32, total: Duration, max: Duration }

impl Phase {
    fn add(&mut self, d: Duration) {
        self.count += 1;
        self.total += d;
        self.max = self.max.max(d);
    }

    fn avg_ms(&self) -> f64 {
        if self.count == 0 { 0.0 } else { ms(self.total) / self.count as f64 }
    }
}

#[derive(Default)]
struct Stats {
    frames: Vec<Duration>,
    prep: Phase,
    draw: Phase,
    present: Phase,
    updates: Phase,
    messages: u64,
    views: Phase,
    busy: Duration,
    events: u64,
    wakeups: u64,
    size: (u32, u32),
}

static STATS: OnceLock<Option<Mutex<Stats>>> = OnceLock::new();

fn stats() -> Option<&'static Mutex<Stats>> {
    STATS.get_or_init(|| {
        let _enabled = std::env::var_os("SNACK_PERF")?;
        let _ = std::thread::Builder::new().name("snack-perf".into()).spawn(report);
        Some(Mutex::new(Stats::default()))
    }).as_ref()
}

fn with(f: impl FnOnce(&mut Stats)) {
    if let Some(stats) = stats() && let Ok(mut stats) = stats.lock() { f(&mut stats); }
}

fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1e3 }

/// A start time when counters are on, so hooks skip `Instant::now` otherwise.
pub(crate) fn start() -> Option<Instant> {
    stats().map(|_| Instant::now())
}

/// One presented frame and the instants between its phases.
pub(crate) fn frame(start: Instant, draw: Instant, present: Instant, width: u32, height: u32) {
    let end = Instant::now();
    with(|s| {
        s.frames.push(end - start);
        s.prep.add(draw - start);
        s.draw.add(present - draw);
        s.present.add(end - present);
        s.size = (width, height);
    });
}

pub(crate) fn update(start: Option<Instant>, messages: usize) {
    if let Some(start) = start && messages > 0 {
        let d = start.elapsed();
        with(|s| { s.updates.add(d); s.messages += messages as u64; });
    }
}

pub(crate) fn view(start: Option<Instant>) {
    if let Some(start) = start {
        let d = start.elapsed();
        with(|s| s.views.add(d));
    }
}

pub(crate) fn wakeup() {
    if stats().is_some() { with(|s| s.wakeups += 1); }
}

/// Counts one iced event and its handling time, until dropped.
pub(crate) struct Busy(Option<Instant>);

pub(crate) fn busy() -> Busy { Busy(start()) }

impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(start) = self.0 {
            let d = start.elapsed();
            with(|s| { s.busy += d; s.events += 1; });
        }
    }
}

fn report() {
    let file = std::env::var_os("HOME").map(|home| {
        let dir = std::path::PathBuf::from(home).join("Library/Logs/snack-energy");
        let _ = std::fs::create_dir_all(&dir);
        dir.join(format!("perf-{}.log", std::process::id()))
    }).and_then(|path| std::fs::File::create(&path).ok().map(|file| (file, path)));
    if let Some((_, path)) = &file { log::info!(target: "snack::perf", "Performance counters on; also writing {}", path.display()); }
    let mut file = file.map(|(file, _)| file);

    let mut last = Instant::now();
    let mut last_cpu = cpu_time();
    loop {
        std::thread::sleep(Duration::from_secs(1).saturating_sub(last.elapsed()));
        let Some(stats) = STATS.get().and_then(Option::as_ref) else { return; };
        let Ok(mut taken) = stats.lock().map(|mut s| std::mem::take(&mut *s)) else { return; };
        let now = Instant::now();
        let wall = now - last;
        last = now;
        let cpu = cpu_time();
        let cpu_pct = match (cpu, last_cpu) { (Some(c), Some(l)) => format!("{:.0}%", (c - l).as_secs_f64() / wall.as_secs_f64() * 100.0), _ => "?".into() };
        last_cpu = cpu;

        let line = summary(&mut taken, wall, &cpu_pct, &memory());
        log::info!(target: "snack::perf", "{line}");
        if let Some(out) = file.as_mut() {
            use std::io::Write;
            let _ = writeln!(out, "{} {line}", chrono_free_timestamp());
        }
    }
}

fn summary(s: &mut Stats, wall: Duration, cpu: &str, rss: &str) -> String {
    let n = s.frames.len();
    let fps = n as f64 / wall.as_secs_f64();
    let frame = if n == 0 { "frame -".to_string() } else {
        s.frames.sort_unstable();
        let total: Duration = s.frames.iter().sum();
        let p95 = s.frames[((n * 95).div_ceil(100)).saturating_sub(1)];
        let slow = s.frames.iter().filter(|d| **d > Duration::from_micros(16_667)).count();
        format!("frame avg {:.2} min {:.2} p95 {:.2} max {:.2} ms, {slow} slow | prep {:.2}/{:.2} draw {:.2}/{:.2} present {:.2}/{:.2} ms avg/max | {}x{}",
            ms(total) / n as f64, ms(s.frames[0]), ms(p95), ms(s.frames[n - 1]),
            s.prep.avg_ms(), ms(s.prep.max), s.draw.avg_ms(), ms(s.draw.max), s.present.avg_ms(), ms(s.present.max),
            s.size.0, s.size.1)
    };
    format!("{fps:5.1} fps | {frame} | update {} msgs {:.2} ms max {:.2} | view {}x {:.2} ms max {:.2} | busy {:.0}% {} events {} wakeups | cpu {cpu} | rss {rss}",
        s.messages, ms(s.updates.total), ms(s.updates.max),
        s.views.count, ms(s.views.total), ms(s.views.max),
        s.busy.as_secs_f64() / wall.as_secs_f64() * 100.0, s.events, s.wakeups)
}

/// Seconds since the Unix epoch, to line the file up with other logs.
fn chrono_free_timestamp() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    format!("{}.{:03}", now.as_secs(), now.subsec_millis())
}

#[cfg(unix)]
#[allow(unsafe_code)]
mod sys {
    #[repr(C)]
    pub struct Timeval {
        pub tv_sec: i64,
        #[cfg(target_os = "macos")] pub tv_usec: i32,
        #[cfg(not(target_os = "macos"))] pub tv_usec: i64,
    }
    #[repr(C)]
    pub struct Rusage { pub ru_utime: Timeval, pub ru_stime: Timeval, pub ru_maxrss: i64, _rest: [i64; 13] }
    unsafe extern "C" { pub fn getrusage(who: i32, usage: *mut Rusage) -> i32; }

    pub fn rusage() -> Option<Rusage> {
        let mut usage: Rusage = unsafe { std::mem::zeroed() };
        (unsafe { getrusage(0, &mut usage) } == 0).then_some(usage)
    }
}

#[cfg(unix)]
fn cpu_time() -> Option<Duration> {
    let u = sys::rusage()?;
    let t = |tv: &sys::Timeval| Duration::from_secs(tv.tv_sec as u64) + Duration::from_micros(tv.tv_usec as u64);
    Some(t(&u.ru_utime) + t(&u.ru_stime))
}

#[cfg(not(unix))]
fn cpu_time() -> Option<Duration> { None }

fn memory() -> String {
    let mb = |bytes: u64| format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0));
    // ru_maxrss is bytes on macOS and KiB elsewhere.
    #[cfg(target_os = "macos")]
    let peak = sys::rusage().map(|u| u.ru_maxrss as u64);
    #[cfg(all(unix, not(target_os = "macos")))]
    let peak = sys::rusage().map(|u| u.ru_maxrss as u64 * 1024);
    #[cfg(not(unix))]
    let peak: Option<u64> = None;
    match (resident(), peak) {
        (Some(now), Some(peak)) => format!("{} (peak {})", mb(now), mb(peak)),
        (None, Some(peak)) => format!("peak {}", mb(peak)),
        (Some(now), None) => mb(now),
        (None, None) => "?".into(),
    }
}

/// Current resident size from `task_info(MACH_TASK_BASIC_INFO)`.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn resident() -> Option<u64> {
    #[repr(C, packed(4))]
    struct BasicInfo { virtual_size: u64, resident_size: u64, resident_size_max: u64, user_time: [i32; 2], system_time: [i32; 2], policy: i32, suspend_count: i32 }
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: i32, info: *mut BasicInfo, count: *mut u32) -> i32;
    }
    const MACH_TASK_BASIC_INFO: i32 = 20;
    let mut info: BasicInfo = unsafe { std::mem::zeroed() };
    let mut count = (std::mem::size_of::<BasicInfo>() / 4) as u32;
    let ok = unsafe { task_info(mach_task_self_, MACH_TASK_BASIC_INFO, &mut info, &mut count) } == 0;
    ok.then_some(info.resident_size)
}

#[cfg(target_os = "linux")]
fn resident() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn resident() -> Option<u64> { None }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_reports_frame_percentiles_and_slow_frames() {
        let mut s = Stats::default();
        for i in 1..=20u64 { s.frames.push(Duration::from_millis(i)); }
        s.prep.add(Duration::from_millis(2));
        s.messages = 3;
        let line = summary(&mut s, Duration::from_secs(2), "12%", "100 MB");
        assert!(line.starts_with(" 10.0 fps"), "{line}");
        assert!(line.contains("min 1.00 p95 19.00 max 20.00 ms, 4 slow"), "{line}");
        assert!(line.contains("update 3 msgs"), "{line}");
        let idle = summary(&mut Stats::default(), Duration::from_secs(1), "0%", "?");
        assert!(idle.contains("frame -"), "{idle}");
    }

    #[test]
    fn process_counters_read() {
        #[cfg(unix)]
        assert!(cpu_time().is_some());
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        assert!(resident().unwrap() > 1024 * 1024);
    }
}
