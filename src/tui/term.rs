//! The terminal itself: keys, colors, raw mode and escape sequences.
//!
//! Only what Snack uses, so no terminal crate is needed. Key decoding follows
//! crossterm 0.29 (MIT, Copyright (c) 2019 Timon).
use std::fmt::{self, Write as _};
use std::ops::{BitAnd, BitOr, BitOrAssign};

#[cfg(unix)]
#[path = "term/unix.rs"]
mod system;
#[cfg(windows)]
#[path = "term/windows.rs"]
mod system;
#[cfg(any(unix, test))]
#[path = "term/parse.rs"]
mod parse;

pub use system::{cell_size, enable_raw_mode, disable_raw_mode, listen, size};

/// What the terminal reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Key(KeyEvent),
    /// Windows sends pasted text as keys.
    #[cfg_attr(windows, allow(dead_code))]
    Paste(String),
    Resize(u16, u16),
    /// One step of the mouse wheel.
    Wheel { up: bool },
    /// The left mouse button went down on a cell, moved while down, and came
    /// up. Cells count from zero.
    Press { column: usize, row: usize },
    Drag { column: usize, row: usize },
    Release { column: usize, row: usize },
    FocusGained,
    FocusLost,
    /// The answer to `QUERY_KEYS`: the terminal can tell Shift-Enter from Enter.
    #[cfg_attr(windows, allow(dead_code))]
    KeyProtocol,
    /// Something else to show is ready.
    Redraw,
    /// The terminal is gone or the process was asked to stop.
    HangUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode { Backspace, Enter, Left, Right, Up, Down, Home, End, PageUp, PageDown, Tab, BackTab, Delete, Esc, Char(char) }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyModifiers(u8);

impl KeyModifiers {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(1);
    pub const ALT: Self = Self(2);
    pub const CONTROL: Self = Self(4);
    pub fn contains(self, other: Self) -> bool { self.0 & other.0 == other.0 }
    pub fn is_empty(self) -> bool { self.0 == 0 }
}

impl BitOr for KeyModifiers { type Output = Self; fn bitor(self, other: Self) -> Self { Self(self.0 | other.0) } }
impl BitAnd for KeyModifiers { type Output = Self; fn bitand(self, other: Self) -> Self { Self(self.0 & other.0) } }
impl BitOrAssign for KeyModifiers { fn bitor_assign(&mut self, other: Self) { self.0 |= other.0; } }

/// A key press or repeat; releases are not reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent { pub code: KeyCode, pub modifiers: KeyModifiers }

impl KeyEvent {
    pub fn new(code: KeyCode, modifiers: KeyModifiers) -> Self { Self { code, modifiers } }
}

/// The terminal's palette, by color number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color { Black = 0, DarkGreen = 2, DarkBlue = 4, DarkCyan = 6, DarkGrey = 8, Red, Green, Yellow, Blue, Magenta, Cyan, White }

#[derive(Debug, Clone, Copy)]
pub enum Attribute { Bold, Underlined, Reverse }

#[derive(Debug, Clone, Copy, Default)]
pub struct Style {
    color: Option<Color>,
    background: Option<Color>,
    /// Two exact colors: the text and what is behind it.
    pixels: Option<([u8; 3], Option<[u8; 3]>)>,
    bold: bool,
    underlined: bool,
    reverse: bool,
}

impl Style {
    pub fn with(mut self, color: Color) -> Self { self.color = Some(color); self }
    pub fn on(mut self, color: Color) -> Self { self.background = Some(color); self }
    pub fn pixels(text: [u8; 3], behind: Option<[u8; 3]>) -> Self { Self { pixels: Some((text, behind)), ..Self::default() } }
    pub fn bold(self) -> Self { self.attribute(Attribute::Bold) }
    pub fn attribute(mut self, attribute: Attribute) -> Self {
        match attribute {
            Attribute::Bold => self.bold = true,
            Attribute::Underlined => self.underlined = true,
            Attribute::Reverse => self.reverse = true,
        }
        self
    }

    /// Writes `text` in this style, and resets the style after it.
    pub fn write(self, text: &str, out: &mut String) {
        let mut codes = Vec::new();
        if self.bold { codes.push("1".to_string()); }
        if self.underlined { codes.push("4".into()); }
        // Without colors, a background still has to stand out.
        if self.reverse || (self.background.is_some() && !colors()) { codes.push("7".into()); }
        if colors() {
            if let Some(color) = self.color { codes.push(format!("38;5;{}", color as u8)); }
            if let Some(color) = self.background { codes.push(format!("48;5;{}", color as u8)); }
        }
        if let Some(([r, g, b], behind)) = self.pixels {
            codes.push(format!("38;2;{r};{g};{b}"));
            if let Some([r, g, b]) = behind { codes.push(format!("48;2;{r};{g};{b}")); }
        }
        if codes.is_empty() { out.push_str(text); return; }
        let _ = write!(out, "\x1b[{}m{text}\x1b[0m", codes.join(";"));
    }
}

/// See https://no-color.org.
fn colors() -> bool {
    static COLORS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *COLORS.get_or_init(|| std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty()))
}

/// Whether the terminal says it shows 24-bit color, which images need.
pub fn true_color() -> bool {
    static TRUE_COLOR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // Every Windows console that knows escape sequences has it.
    *TRUE_COLOR.get_or_init(|| colors() && (cfg!(windows) || std::env::var("COLORTERM").is_ok_and(|value| matches!(value.as_str(), "truecolor" | "24bit"))
        || std::env::var("TERM").is_ok_and(|value| value.ends_with("-direct"))))
}

/// Full screen, pasted text in one piece, focus reports, and the mouse with
/// dragging (1002, in the 1006 format). Where the mouse is not reported anyway, the wheel
/// must not arrive as arrow keys (1007), which bring back earlier messages.
pub const ENTER: &str = "\x1b[?1049h\x1b[?2004h\x1b[?1004h\x1b[?1007s\x1b[?1007l\x1b[?1002h\x1b[?1006h";
pub const LEAVE: &str = "\x1b[?1006l\x1b[?1002l\x1b[?1007r\x1b[?1004l\x1b[?2004l\x1b[?1049l\x1b[?25h";
/// The kitty keyboard protocol: ask for it, turn it on, turn it off.
pub const QUERY_KEYS: &str = "\x1b[?u";
pub const PUSH_KEYS: &str = "\x1b[>1u";
pub const POP_KEYS: &str = "\x1b[<1u";
/// The terminal shows everything between these at once.
pub const BEGIN_UPDATE: &str = "\x1b[?2026h";
pub const END_UPDATE: &str = "\x1b[?2026l";
pub const CLEAR: &str = "\x1b[2J";
pub const HIDE_CURSOR: &str = "\x1b[?25l";
pub const SHOW_CURSOR: &str = "\x1b[?25h";

/// Moves the cursor to a column and row, counted from zero.
pub struct MoveTo(pub u16, pub u16);

impl fmt::Display for MoveTo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "\x1b[{};{}H", self.1 + 1, self.0 + 1) }
}

/// Sets the window's title. `title` must be free of control characters.
pub fn set_title(title: &str) -> String { format!("\x1b]0;{title}\x07") }

/// Puts text on the clipboard of the terminal.
pub fn copy(text: &str) -> std::io::Result<()> {
    let tmux = std::env::var_os("TMUX").is_some();
    // By default tmux ignores the sequence from programs, but not this.
    if tmux && load_tmux_buffer(text).is_ok_and(|done| done) { return Ok(()); }
    print(&clipboard_sequence(text, tmux))
}

/// Has tmux keep the text and pass it on to the terminal's clipboard.
fn load_tmux_buffer(text: &str) -> std::io::Result<bool> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut tmux = Command::new("tmux").args(["load-buffer", "-w", "-"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    // Dropped after writing, which ends the input.
    let written = tmux.stdin.take().map_or(Ok(()), |mut input| input.write_all(text.as_bytes()));
    Ok(tmux.wait()?.success() && written.is_ok())
}

/// OSC 52. The clipboard's name is left out in tmux, which adds its own.
fn clipboard_sequence(text: &str, tmux: bool) -> String {
    format!("\x1b]52;{};{}\x1b\\", if tmux { "" } else { "c" }, base64(text.as_bytes()))
}

pub fn print(text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bits = chunk.iter().enumerate().fold(0u32, |bits, (index, byte)| bits | u32::from(*byte) << (16 - 8 * index));
        for index in 0..4 {
            out.push(if index <= chunk.len() { DIGITS[(bits >> (18 - 6 * index) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_text_is_base64() {
        for (text, encoded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy"), ("å?>", "w6U/Pg==")] {
            assert_eq!(base64(text.as_bytes()), encoded);
        }
        assert_eq!(clipboard_sequence("foo", false), "\x1b]52;c;Zm9v\x1b\\");
        assert_eq!(clipboard_sequence("foo", true), "\x1b]52;;Zm9v\x1b\\");
    }

    #[test]
    fn plain_text_has_no_styling() {
        let mut out = String::new();
        Style::default().write("a", &mut out);
        Style::default().bold().attribute(Attribute::Reverse).write("b", &mut out);
        assert_eq!(out, "a\x1b[1;7mb\x1b[0m");
    }
}
