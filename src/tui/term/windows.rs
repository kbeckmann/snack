//! Raw mode and input in a Windows console.
use std::fs::{File, OpenOptions};
use std::io::Result;
use std::os::windows::io::AsRawHandle;
use std::sync::Mutex;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{
    CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS, ENABLE_LINE_INPUT, ENABLE_MOUSE_INPUT, ENABLE_PROCESSED_INPUT, ENABLE_PROCESSED_OUTPUT, ENABLE_QUICK_EDIT_MODE,
    ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_WINDOW_INPUT, FOCUS_EVENT, FROM_LEFT_1ST_BUTTON_PRESSED, GetConsoleMode, GetConsoleScreenBufferInfo, INPUT_RECORD, KEY_EVENT,
    KEY_EVENT_RECORD, LEFT_ALT_PRESSED, LEFT_CTRL_PRESSED, MOUSE_EVENT, MOUSE_WHEELED, RIGHT_ALT_PRESSED, RIGHT_CTRL_PRESSED, ReadConsoleInputW, SHIFT_PRESSED,
    SetConsoleMode, WINDOW_BUFFER_SIZE_EVENT,
};

use super::{Event, KeyCode, KeyEvent, KeyModifiers};

/// The console's input and output modes from before raw mode.
static ORIGINAL: Mutex<Option<(CONSOLE_MODE, CONSOLE_MODE)>> = Mutex::new(None);

/// The console itself, even where stdin or stdout goes elsewhere.
fn open(name: &str) -> Result<File> { OpenOptions::new().read(true).write(true).open(name) }

fn handle(file: &File) -> HANDLE { HANDLE(file.as_raw_handle()) }

fn mode(file: &File) -> Result<CONSOLE_MODE> {
    let mut mode = CONSOLE_MODE(0);
    // SAFETY: the handle is open and `mode` outlives the call.
    unsafe { GetConsoleMode(handle(file), &mut mode) }?;
    Ok(mode)
}

// SAFETY (both): the handle is open for the call.
fn set_mode(file: &File, mode: CONSOLE_MODE) -> Result<()> { Ok(unsafe { SetConsoleMode(handle(file), mode) }?) }

pub fn enable_raw_mode() -> Result<()> {
    let mut original = ORIGINAL.lock().unwrap_or_else(|error| error.into_inner());
    if original.is_some() { return Ok(()); }
    let (input, output) = (open("CONIN$")?, open("CONOUT$")?);
    let before = (mode(&input)?, mode(&output)?);
    // Quick edit keeps the mouse to the console.
    let cooked = ENABLE_QUICK_EDIT_MODE.0 | ENABLE_LINE_INPUT.0 | ENABLE_ECHO_INPUT.0 | ENABLE_PROCESSED_INPUT.0;
    set_mode(&output, CONSOLE_MODE(before.1.0 | ENABLE_PROCESSED_OUTPUT.0 | ENABLE_VIRTUAL_TERMINAL_PROCESSING.0))?;
    *original = Some(before);
    set_mode(&input, CONSOLE_MODE(before.0.0 & !cooked | ENABLE_WINDOW_INPUT.0 | ENABLE_MOUSE_INPUT.0 | ENABLE_EXTENDED_FLAGS.0))
}

pub fn disable_raw_mode() {
    let mut original = ORIGINAL.lock().unwrap_or_else(|error| error.into_inner());
    let Some((input, output)) = original.take() else { return; };
    if let Ok(file) = open("CONIN$") { let _ = set_mode(&file, input); }
    if let Ok(file) = open("CONOUT$") { let _ = set_mode(&file, output); }
}

/// The size of a cell in pixels, which consoles do not tell.
pub fn cell_size() -> Option<(u32, u32)> { None }

/// Columns and rows of the visible part of the console.
pub fn size() -> Result<(u16, u16)> {
    let output = open("CONOUT$")?;
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: the handle is open and `info` outlives the call.
    unsafe { GetConsoleScreenBufferInfo(handle(&output), &mut info) }?;
    let window = info.srWindow;
    Ok(((window.Right - window.Left + 1).max(1) as u16, (window.Bottom - window.Top + 1).max(1) as u16))
}

/// Reports events from now on. Reading blocks, so it has a thread, which ends
/// with the process.
pub fn listen(report: impl Fn(Event) + Clone + Send + 'static) -> Result<()> {
    let input = open("CONIN$")?;
    std::thread::Builder::new().name("snack-keys".into()).spawn(move || {
        let mut records = [INPUT_RECORD::default(); 64];
        let mut surrogate = None;
        // Whether the left mouse button is.
        let mut down = false;
        loop {
            let mut count = 0;
            // SAFETY: the handle is open and the buffer outlives the call.
            if let Err(error) = unsafe { ReadConsoleInputW(handle(&input), &mut records, &mut count) } {
                log::warn!("Cannot read from the console: {error}");
                return report(Event::HangUp);
            }
            for record in &records[..count as usize] {
                // SAFETY: the type says which part of the union is set.
                let event = match u32::from(record.EventType) {
                    KEY_EVENT => key(unsafe { &record.Event.KeyEvent }, &mut surrogate).map(Event::Key),
                    FOCUS_EVENT => Some(if unsafe { record.Event.FocusEvent }.bSetFocus.as_bool() { Event::FocusGained } else { Event::FocusLost }),
                    MOUSE_EVENT => {
                        let mouse = unsafe { record.Event.MouseEvent };
                        // The upper half is how far, negative toward the user.
                        if mouse.dwEventFlags == MOUSE_WHEELED { Some(Event::Wheel { up: (mouse.dwButtonState as i32) > 0 }) }
                        else {
                            let at = mouse.dwMousePosition;
                            let (column, row) = (at.X.max(0) as usize, at.Y.max(0) as usize);
                            let before = std::mem::replace(&mut down, mouse.dwButtonState & FROM_LEFT_1ST_BUTTON_PRESSED != 0);
                            match (before, down) {
                                (false, true) => Some(Event::Press { column, row }),
                                (true, true) => Some(Event::Drag { column, row }),
                                (true, false) => Some(Event::Release { column, row }),
                                (false, false) => None,
                            }
                        }
                    }
                    WINDOW_BUFFER_SIZE_EVENT => size().ok().map(|(columns, rows)| Event::Resize(columns, rows)),
                    _ => None,
                };
                if let Some(event) = event { report(event); }
            }
        }
    })?;
    Ok(())
}

/// `surrogate` keeps the first half of a character that takes two records.
fn key(record: &KEY_EVENT_RECORD, surrogate: &mut Option<u16>) -> Option<KeyEvent> {
    const ALT_KEY: u16 = 0x12;
    // SAFETY: ReadConsoleInputW fills in the UTF-16 unit.
    let unit = unsafe { record.uChar.UnicodeChar };
    let held = |keys: u32| record.dwControlKeyState & keys != 0;
    let mut modifiers = KeyModifiers::NONE;
    if held(SHIFT_PRESSED) { modifiers |= KeyModifiers::SHIFT; }
    if held(LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED) { modifiers |= KeyModifiers::ALT; }
    if held(LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) { modifiers |= KeyModifiers::CONTROL; }

    // Releases do not count, except of Alt after a character was typed by its
    // number, which carries that character.
    let by_number = record.wVirtualKeyCode == ALT_KEY && unit != 0;
    if !record.bKeyDown.as_bool() && !by_number { return None; }
    // The digits of such a number.
    if modifiers == KeyModifiers::ALT && (0x60..=0x69).contains(&record.wVirtualKeyCode) { return None; }

    let code = match record.wVirtualKeyCode {
        0x08 => KeyCode::Backspace,
        0x09 if held(SHIFT_PRESSED) => KeyCode::BackTab,
        0x09 => KeyCode::Tab,
        0x0d => KeyCode::Enter,
        0x1b => KeyCode::Esc,
        0x21 => KeyCode::PageUp,
        0x22 => KeyCode::PageDown,
        0x23 => KeyCode::End,
        0x24 => KeyCode::Home,
        0x25 => KeyCode::Left,
        0x26 => KeyCode::Up,
        0x27 => KeyCode::Right,
        0x28 => KeyCode::Down,
        0x2e => KeyCode::Delete,
        _ => match unit {
            0 => return None,
            // Ctrl and a letter.
            1..=0x1a => KeyCode::Char((b'a' + unit as u8 - 1) as char),
            0xd800..=0xdbff => { *surrogate = Some(unit); return None; }
            _ => {
                let c = char::decode_utf16(surrogate.take().into_iter().chain([unit])).last()?.ok()?;
                if c.is_control() { return None; }
                KeyCode::Char(c)
            }
        },
    };
    // The character is complete as it is; Alt was only the way to type it.
    Some(KeyEvent::new(code, if by_number { KeyModifiers::NONE } else { modifiers }))
}
