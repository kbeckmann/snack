//! Diagnostic GUI-thread hang detector, enabled with `SNACK_HANG_WATCH=1`
//! (for the app bundle: `open --env SNACK_HANG_WATCH=1 snack.app`).
//!
//! A watchdog thread posts a no-op to the main dispatch queue every 200 ms
//! and times the reply. When the main thread has not answered within
//! `SAMPLE_AFTER`, it profiles the process with `sample` while the stall is
//! still in progress, and logs every stall's total length. Off by default:
//! the pings are periodic wakeups, which is what this branch removes.

#[cfg(target_os = "macos")]
pub fn start()
{
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    if std::env::var_os("SNACK_HANG_WATCH").is_none() { return; }

    static ANSWERED: AtomicU64 = AtomicU64::new(0);
    #[repr(C)] struct Queue { _private: [u8; 0] }
    unsafe extern "C" {
        static _dispatch_main_q: Queue;
        fn dispatch_async_f(queue: *const Queue, context: *mut std::ffi::c_void, work: extern "C" fn(*mut std::ffi::c_void));
    }
    extern "C" fn answer(context: *mut std::ffi::c_void) { ANSWERED.store(context as u64, Ordering::Release); }

    const PERIOD: Duration = Duration::from_millis(200);
    const REPORT_AFTER: Duration = Duration::from_millis(100);
    const SAMPLE_AFTER: Duration = Duration::from_millis(150);

    let out = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default().join("Library/Logs/snack-energy");
    let _ = std::fs::create_dir_all(&out);
    let pid = std::process::id().to_string();
    log::info!("Hang watch enabled; reports in {}", out.display());

    let _ = std::thread::Builder::new().name("snack-hang-watch".into()).spawn(move || {
        let mut seq = 0u64;
        loop {
            seq += 1;
            let sent = Instant::now();
            unsafe { dispatch_async_f(&_dispatch_main_q, seq as *mut _, answer) };
            let mut sampler = None;
            while ANSWERED.load(Ordering::Acquire) < seq {
                std::thread::sleep(Duration::from_millis(5));
                if sampler.is_none() && sent.elapsed() >= SAMPLE_AFTER {
                    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f").to_string();
                    let report = out.join(format!("hang-{stamp}.txt"));
                    sampler = std::process::Command::new("/usr/bin/sample")
                        .args([pid.as_str(), "2", "1", "-file"]).arg(&report)
                        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
                        .spawn().ok().map(|child| (child, report));
                }
            }
            let stalled = sent.elapsed();
            if stalled >= REPORT_AFTER {
                let report = sampler.as_ref().map(|(_, path)| path.display().to_string()).unwrap_or_default();
                let line = format!("{} main thread stalled {} ms {report}\n", chrono::Local::now().format("%F %T%.3f"), stalled.as_millis());
                log::warn!("{}", line.trim_end());
                use std::io::Write;
                if let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(out.join("hangs.log")) {
                    let _ = log.write_all(line.as_bytes());
                }
            }
            if let Some((mut child, _)) = sampler { let _ = child.wait(); }
            std::thread::sleep(PERIOD.saturating_sub(sent.elapsed()));
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub fn start() {}
