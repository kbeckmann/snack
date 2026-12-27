//! Raw mode, input and signals on macOS and Linux.
use std::io::{Error, ErrorKind, Result};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};

use super::Event;
use super::parse::Parser;

/// The terminal's settings from before raw mode.
static ORIGINAL: Mutex<Option<libc::termios>> = Mutex::new(None);
/// Where the signal handler writes the signals it gets.
static SIGNALS: AtomicI32 = AtomicI32::new(-1);

fn check(result: libc::c_int) -> Result<libc::c_int> { if result == -1 { Err(Error::last_os_error()) } else { Ok(result) } }

pub fn enable_raw_mode() -> Result<()> {
    let mut original = ORIGINAL.lock().unwrap_or_else(|error| error.into_inner());
    if original.is_some() { return Ok(()); }
    // SAFETY: termios is plain data, filled in by tcgetattr before it is used.
    unsafe {
        let mut settings: libc::termios = std::mem::zeroed();
        check(libc::tcgetattr(libc::STDIN_FILENO, &mut settings))?;
        let before = settings;
        libc::cfmakeraw(&mut settings);
        check(libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &settings))?;
        *original = Some(before);
    }
    Ok(())
}

pub fn disable_raw_mode() {
    let mut original = ORIGINAL.lock().unwrap_or_else(|error| error.into_inner());
    // SAFETY: the settings came from tcgetattr.
    if let Some(settings) = original.take() { unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &settings); } }
}

fn window() -> Result<libc::winsize> {
    // SAFETY: TIOCGWINSZ fills in a winsize.
    unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        check(libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size))?;
        Ok(size)
    }
}

/// The size of a cell in pixels, where the terminal tells.
pub fn cell_size() -> Option<(u32, u32)> {
    let size = window().ok()?;
    let part = |pixels: u16, cells: u16| pixels.checked_div(cells).filter(|size| *size > 0).map(u32::from);
    Some((part(size.ws_xpixel, size.ws_col)?, part(size.ws_ypixel, size.ws_row)?))
}

/// Columns and rows.
pub fn size() -> Result<(u16, u16)> {
    let size = window()?;
    // Some serial consoles do not know their size.
    Ok(if size.ws_col == 0 || size.ws_row == 0 { (80, 24) } else { (size.ws_col, size.ws_row) })
}

/// Reads into `buffer`; the end of the input is an error.
fn read(file: libc::c_int, buffer: &mut [u8]) -> Result<usize> {
    loop {
        // SAFETY: the pointer and length are those of `buffer`.
        match unsafe { libc::read(file, buffer.as_mut_ptr().cast(), buffer.len()) } {
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            count if count > 0 => return Ok(count as usize),
            _ => {
                let error = Error::last_os_error();
                if error.kind() != ErrorKind::Interrupted { return Err(error); }
            }
        }
    }
}

/// Only passes the signal on: little else is allowed in a signal handler.
extern "C" fn on_signal(signal: libc::c_int) {
    let byte = signal as u8;
    // SAFETY: write is async-signal-safe, and does not block on this pipe.
    unsafe { libc::write(SIGNALS.load(Ordering::Relaxed), (&raw const byte).cast(), 1); }
}

/// Catches resizing, the terminal closing, and requests to stop. Returns the
/// pipe the signals arrive on.
fn catch_signals() -> Result<libc::c_int> {
    // SAFETY: plain system calls; the handler only uses the pipe, which is
    // stored before the handler is installed and never closed.
    unsafe {
        let mut pipe = [0; 2];
        check(libc::pipe(pipe.as_mut_ptr()))?;
        for end in pipe { check(libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC))?; }
        check(libc::fcntl(pipe[1], libc::F_SETFL, libc::O_NONBLOCK))?;
        SIGNALS.store(pipe[1], Ordering::Relaxed);
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        for signal in [libc::SIGWINCH, libc::SIGHUP, libc::SIGTERM] { check(libc::sigaction(signal, &action, std::ptr::null_mut()))?; }
        Ok(pipe[0])
    }
}

/// Reports events from now on. Reading blocks, so it has threads, which end
/// with the process.
pub fn listen(report: impl Fn(Event) + Clone + Send + 'static) -> Result<()> {
    let signals = catch_signals()?;
    let signaled = report.clone();
    std::thread::Builder::new().name("snack-signals".into()).spawn(move || {
        let mut signal = [0];
        while read(signals, &mut signal).is_ok() {
            if i32::from(signal[0]) != libc::SIGWINCH { signaled(Event::HangUp); }
            else if let Ok((columns, rows)) = size() { signaled(Event::Resize(columns, rows)); }
        }
    })?;
    std::thread::Builder::new().name("snack-keys".into()).spawn(move || {
        let (mut parser, mut buffer) = (Parser::default(), [0; 4096]);
        loop {
            match read(libc::STDIN_FILENO, &mut buffer) {
                Ok(count) => parser.advance(&buffer[..count], count == buffer.len(), &report),
                Err(error) => {
                    log::warn!("Cannot read from the terminal: {error}");
                    return report(Event::HangUp);
                }
            }
        }
    })?;
    Ok(())
}
