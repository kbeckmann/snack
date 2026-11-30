//! Opt-in performance counters (Snack local change). With `SNACK_PERF=1`
//! (for the app bundle: `open --env SNACK_PERF=1 snack.app`), a background
//! thread logs one summary line per second under the `snack::perf` target
//! and appends it to `~/Library/Logs/snack-energy/perf-<pid>.log`.
//!
//! The numbers describe what happened, not averages over idle time:
//!
//! - `anim`: frames drawn because the previous frame asked for the next one
//!   (an animation, kinetic scroll, rubber band). Its fps is measured over
//!   the time those frames took, so a 0.3 s animation at 60 fps reports
//!   60 fps, not 18. `missed` counts display refreshes skipped inside such
//!   runs; `worst` is the longest gap between two of their frames.
//! - `work`: CPU time Snack spent producing each frame, excluding the wait
//!   for the display: prep (resize relayout, the redraw event's update and
//!   any app updates it caused), draw (building primitives) and submit
//!   (encoding and submitting GPU work). `over` counts frames whose work
//!   alone did not fit in one refresh, which is what makes motion stutter.
//! - `vsync wait`: time blocked waiting for a free drawable, i.e. for the
//!   display to take the previous frame. Expected while animating; it is
//!   not work and is never counted as slowness.
//! - `input`: from a key press, click, scroll or committed text to the end
//!   of the first frame drawn after it.
//! - `update` / `view`: app `update` calls (messages) and interface rebuilds
//!   (`view` plus layout), wherever they happen.
//! - `main`: share of the second the iced event loop spent working, and
//!   how much it spent blocked on vsync.
//! - `cpu`: process CPU time (all threads) over wall time; 100% is one core.
//! - `rss`: resident memory now (macOS, Linux) and the peak.
//!
//! A second with no events and no frames logs just `idle`, CPU and memory.
//! Disabled, every hook costs one initialized `OnceLock` read.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Used until the display reports its refresh rate.
const DEFAULT_REFRESH: Duration = Duration::from_micros(16_667);
/// An input event with no frame drawn within this long caused no redraw.
const INPUT_HORIZON: Duration = Duration::from_secs(1);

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

/// Counters for one report interval.
#[derive(Default)]
struct Window {
    frames: u32,
    work: Vec<Duration>,
    prep: Phase,
    draw: Phase,
    submit: Phase,
    wait: Phase,
    over_budget: u32,
    anim_frames: u32,
    anim_time: Duration,
    anim_worst: Duration,
    missed: u32,
    input: Phase,
    updates: Phase,
    messages: u64,
    views: Phase,
    busy: Duration,
    events: u64,
    wakeups: u64,
    size: (u32, u32),
}

struct Stats {
    now: Window,
    /// End of the last presented frame and whether it asked for the next.
    last_frame: Option<(Instant, bool)>,
    refresh: Duration,
    refresh_checked: Option<Instant>,
    pending_input: Option<Instant>,
}

impl Stats {
    fn new() -> Self {
        Stats { now: Window::default(), last_frame: None, refresh: DEFAULT_REFRESH, refresh_checked: None, pending_input: None }
    }
}

/// One presented frame. `acquired` is when the surface texture was handed
/// over, if the compositor reported it.
pub(crate) struct Frame {
    pub start: Instant,
    pub draw: Instant,
    pub present: Instant,
    pub acquired: Option<Instant>,
    /// The frame asked to be followed by the next one.
    pub animating: bool,
    pub width: u32,
    pub height: u32,
}

static STATS: OnceLock<Option<Mutex<Stats>>> = OnceLock::new();

fn stats() -> Option<&'static Mutex<Stats>> {
    STATS.get_or_init(|| {
        let _enabled = std::env::var_os("SNACK_PERF")?;
        let _ = std::thread::Builder::new().name("snack-perf".into()).spawn(report);
        Some(Mutex::new(Stats::new()))
    }).as_ref()
}

fn with(f: impl FnOnce(&mut Stats)) {
    if let Some(stats) = stats() && let Ok(mut stats) = stats.lock() { f(&mut stats); }
}

fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1e3 }

pub(crate) fn enabled() -> bool { stats().is_some() }

/// A start time when counters are on, so hooks skip `Instant::now` otherwise.
pub(crate) fn start() -> Option<Instant> {
    stats().map(|_| Instant::now())
}

/// Records a presented frame. `refresh_millihertz` is asked about once a
/// second, for the display the window is on.
pub(crate) fn frame(frame: Frame, refresh_millihertz: impl FnOnce() -> Option<u32>) {
    let end = Instant::now();
    with(|s| {
        if s.refresh_checked.is_none_or(|at| end - at >= Duration::from_secs(1)) {
            s.refresh_checked = Some(end);
            if let Some(mhz) = refresh_millihertz().filter(|mhz| *mhz >= 1000) {
                s.refresh = Duration::from_secs_f64(1000.0 / mhz as f64);
            }
        }
        record(s, &frame, end);
    });
}

fn record(s: &mut Stats, f: &Frame, end: Instant) {
    let refresh = s.refresh;
    // Without the compositor's acquire time, all of present counts as work.
    let acquired = f.acquired.filter(|at| *at >= f.present && *at <= end).unwrap_or(f.present);
    let (prep, draw, wait, submit) = (f.draw - f.start, f.present - f.draw, acquired - f.present, end - acquired);
    let work = prep + draw + submit;
    let w = &mut s.now;
    w.frames += 1;
    w.prep.add(prep);
    w.draw.add(draw);
    w.submit.add(submit);
    w.wait.add(wait);
    w.work.push(work);
    if work > refresh { w.over_budget += 1; }
    w.size = (f.width, f.height);

    if let Some((last, true)) = s.last_frame {
        let gap = end - last;
        w.anim_frames += 1;
        w.anim_time += gap;
        w.anim_worst = w.anim_worst.max(gap);
        let refreshes = (gap.as_secs_f64() / refresh.as_secs_f64()).round() as u32;
        w.missed += refreshes.saturating_sub(1);
    }
    s.last_frame = Some((end, f.animating));

    if let Some(input) = s.pending_input.take() && end - input <= INPUT_HORIZON {
        s.now.input.add(end - input);
    }
}

/// A key press, click, scroll or text commit arrived.
pub(crate) fn input() {
    if enabled() {
        let now = Instant::now();
        with(|s| if s.pending_input.is_none_or(|at| now - at > INPUT_HORIZON) { s.pending_input = Some(now); });
    }
}

pub(crate) fn update(start: Option<Instant>, messages: usize) {
    if let Some(start) = start && messages > 0 {
        let d = start.elapsed();
        with(|s| { s.now.updates.add(d); s.now.messages += messages as u64; });
    }
}

pub(crate) fn view(start: Option<Instant>) {
    if let Some(start) = start {
        let d = start.elapsed();
        with(|s| s.now.views.add(d));
    }
}

pub(crate) fn wakeup() {
    if enabled() { with(|s| s.now.wakeups += 1); }
}

/// Counts one iced event and its handling time, until dropped.
pub(crate) struct Busy(Option<Instant>);

pub(crate) fn busy() -> Busy { Busy(start()) }

impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(start) = self.0 {
            let d = start.elapsed();
            with(|s| { s.now.busy += d; s.now.events += 1; });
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
        let Ok((mut taken, refresh)) = stats.lock().map(|mut s| (std::mem::take(&mut s.now), s.refresh)) else { return; };
        let now = Instant::now();
        let wall = now - last;
        last = now;
        let cpu = cpu_time();
        let cpu_pct = match (cpu, last_cpu) { (Some(c), Some(l)) => format!("{:.0}%", (c - l).as_secs_f64() / wall.as_secs_f64() * 100.0), _ => "?".into() };
        last_cpu = cpu;

        let line = summary(&mut taken, wall, refresh, &cpu_pct, &memory());
        log::info!(target: "snack::perf", "{line}");
        if let Some(out) = file.as_mut() {
            use std::io::Write;
            let _ = writeln!(out, "{} {line}", timestamp());
        }
    }
}

fn summary(w: &mut Window, wall: Duration, refresh: Duration, cpu: &str, rss: &str) -> String {
    let tail = format!("cpu {cpu} | rss {rss}");
    if w.frames == 0 && w.events == 0 && w.messages == 0 {
        return format!("idle | {tail}");
    }
    let mut parts = Vec::new();
    if w.anim_frames > 0 {
        parts.push(format!("anim {:.1} fps for {:.2} s, {} missed, worst {:.1} ms",
            w.anim_frames as f64 / w.anim_time.as_secs_f64(), w.anim_time.as_secs_f64(), w.missed, ms(w.anim_worst)));
    } else {
        parts.push("anim -".into());
    }
    let n = w.work.len();
    if n > 0 {
        w.work.sort_unstable();
        let total: Duration = w.work.iter().sum();
        let p95 = w.work[(n * 95).div_ceil(100).saturating_sub(1)];
        parts.push(format!("{} frames, work avg {:.2} p95 {:.2} max {:.2} ms, {} over {:.1} ms | prep/draw/submit avg {:.2}/{:.2}/{:.2} max {:.2}/{:.2}/{:.2} ms | vsync wait avg {:.1} max {:.1} ms | {}x{}",
            w.frames, ms(total) / n as f64, ms(p95), ms(w.work[n - 1]), w.over_budget, ms(refresh),
            w.prep.avg_ms(), w.draw.avg_ms(), w.submit.avg_ms(), ms(w.prep.max), ms(w.draw.max), ms(w.submit.max),
            w.wait.avg_ms(), ms(w.wait.max), w.size.0, w.size.1));
    } else {
        parts.push("0 frames".into());
    }
    if w.input.count > 0 {
        parts.push(format!("input {}x avg {:.1} max {:.1} ms", w.input.count, w.input.avg_ms(), ms(w.input.max)));
    }
    parts.push(format!("update {} msgs {:.2} ms max {:.2} | view {}x {:.2} ms max {:.2}",
        w.messages, ms(w.updates.total), ms(w.updates.max), w.views.count, ms(w.views.total), ms(w.views.max)));
    let pct = |d: Duration| d.as_secs_f64() / wall.as_secs_f64() * 100.0;
    parts.push(format!("main work {:.0}% vsync {:.0}% | {} events {} wakeups",
        pct(w.busy.saturating_sub(w.wait.total)), pct(w.wait.total), w.events, w.wakeups));
    parts.push(tail);
    parts.join(" | ")
}

/// Seconds since the Unix epoch, to line the file up with other logs.
fn timestamp() -> String {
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

    /// A frame ending at `end_ms` that took `work_ms` of work, the last
    /// 0.5 ms of it after waiting `wait_ms` for vsync.
    fn frame(s: &mut Stats, t0: Instant, end_ms: f64, work_ms: f64, wait_ms: f64, animating: bool) {
        let at = |x: f64| t0 + Duration::from_secs_f64(x / 1e3);
        let end = at(end_ms + 100.0);
        let acquired = at(end_ms + 100.0 - 0.5);
        let present = at(end_ms + 100.0 - 0.5 - wait_ms);
        let start = at(end_ms + 100.0 - 0.5 - wait_ms - (work_ms - 0.5));
        record(s, &Frame { start, draw: start, present, acquired: Some(acquired), animating, width: 100, height: 100 }, end);
    }

    #[test]
    fn a_short_animation_reports_its_own_frame_rate() {
        let (mut s, t0) = (Stats::new(), Instant::now());
        // 0.3 s at 60 fps inside an otherwise idle second, each frame
        // blocked ~14 ms on vsync: smooth, nothing missed, nothing slow.
        for i in 0..=18 { frame(&mut s, t0, i as f64 * 16.667, 2.0, 14.0, i < 18); }
        let line = summary(&mut s.now, Duration::from_secs(1), DEFAULT_REFRESH, "5%", "100 MB");
        assert!(line.starts_with("anim 60.0 fps for 0.30 s, 0 missed, worst 16.7 ms"), "{line}");
        assert!(line.contains("19 frames, work avg 2.00"), "{line}");
        assert!(line.contains("0 over 16.7 ms"), "{line}");
        assert!(line.contains("vsync wait avg 14.0"), "{line}");
    }

    #[test]
    fn skipped_refreshes_and_slow_work_are_counted() {
        let (mut s, t0) = (Stats::new(), Instant::now());
        frame(&mut s, t0, 0.0, 2.0, 0.0, true);
        frame(&mut s, t0, 16.7, 2.0, 0.0, true);
        frame(&mut s, t0, 66.7, 40.0, 0.0, true); // two refreshes skipped
        frame(&mut s, t0, 83.3, 2.0, 0.0, false);
        frame(&mut s, t0, 900.0, 2.0, 0.0, false); // event-driven, not animation
        let line = summary(&mut s.now, Duration::from_secs(1), DEFAULT_REFRESH, "5%", "100 MB");
        assert!(line.starts_with("anim 36.0 fps for 0.08 s, 2 missed, worst 50.0 ms"), "{line}");
        assert!(line.contains("1 over 16.7 ms"), "{line}");
    }

    #[test]
    fn input_latency_runs_to_the_first_frame_after_it() {
        let (mut s, t0) = (Stats::new(), Instant::now());
        s.pending_input = Some(t0 + Duration::from_millis(100));
        frame(&mut s, t0, 12.0, 2.0, 0.0, false);
        frame(&mut s, t0, 40.0, 2.0, 0.0, false);
        assert_eq!(s.now.input.count, 1);
        assert!((ms(s.now.input.max) - 12.0).abs() < 0.01);
    }

    #[test]
    fn an_idle_second_is_one_short_line() {
        let line = summary(&mut Window::default(), Duration::from_secs(1), DEFAULT_REFRESH, "0%", "100 MB");
        assert_eq!(line, "idle | cpu 0% | rss 100 MB");
    }

    #[test]
    fn process_counters_read() {
        #[cfg(unix)]
        assert!(cpu_time().is_some());
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        assert!(resident().unwrap() > 1024 * 1024);
    }
}
