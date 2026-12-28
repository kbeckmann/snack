//! Images at the screen's own resolution, through the kitty graphics protocol.
//!
//! Its placeholder characters stand for the cells of an image, so images move
//! and clip like any other text, also inside tmux. See
//! https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders.
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::{Arc, Mutex, mpsc};

use super::image::Picture;
use super::term::{self, Style};

/// Images kept ready to send again, and their size in bytes. Those in view
/// always are.
const KEPT: usize = 64;
const KEPT_BYTES: usize = 16 << 20;
/// The most columns or rows a placeholder can name.
pub const MOST: usize = NUMBERS.len();

/// Prepared images as base64 PNG; `None` for those that cannot be read.
type Prepared = Arc<Mutex<HashMap<Picture, Option<String>>>>;

pub struct Graphics {
    tmux: bool,
    /// The size of a cell in pixels.
    pub cell: (u32, u32),
    jobs: mpsc::Sender<Picture>,
    prepared: Prepared,
    requested: RefCell<HashSet<Picture>>,
    ids: RefCell<HashMap<Picture, u32>>,
    next: Cell<u32>,
    sent: RefCell<HashSet<Picture>>,
    /// Those drawn since the last `trim`.
    in_view: RefCell<HashSet<Picture>>,
    /// What the terminal must get before the next rows.
    outbox: RefCell<String>,
}

impl Graphics {
    /// `redraw` is called when another image is ready.
    pub fn new(tmux: bool, cell: (u32, u32), redraw: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (jobs, queue) = mpsc::channel::<Picture>();
        let prepared = Prepared::default();
        let results = prepared.clone();
        // Large photos take a while, so not on the thread that draws.
        std::thread::Builder::new().name("snack-images".into()).spawn(move || for picture in queue {
            let png = picture.png((picture.columns() as u32 * cell.0, picture.rows() as u32 * cell.1));
            results.lock().unwrap_or_else(|error| error.into_inner()).insert(picture, png.map(|png| term::base64(&png)));
            redraw();
        })?;
        // Other programs number images from one; colors carry 24 bits.
        let first = 0x01_0000 + (crate::uuid::Uuid::new_v4().to_string().bytes().fold(0u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into())) % 0xf0_0000);
        Ok(Self { tmux, cell, jobs, prepared, requested: Default::default(), ids: Default::default(), next: Cell::new(first), sent: Default::default(), in_view: Default::default(), outbox: Default::default() })
    }

    /// One row of an image, or `None` while it is not ready.
    pub fn row(&self, picture: &Picture, row: usize) -> Option<(Style, String)> {
        if !self.in_view.borrow().contains(picture) { self.in_view.borrow_mut().insert(picture.clone()); }
        let prepared = self.prepared.lock().unwrap_or_else(|error| error.into_inner());
        let Some(png) = prepared.get(picture) else {
            if self.requested.borrow_mut().insert(picture.clone()) { let _ = self.jobs.send(picture.clone()); }
            return None;
        };
        let png = png.as_ref()?;
        let id = *self.ids.borrow_mut().entry(picture.clone()).or_insert_with(|| self.next.replace(self.next.get() + 1));
        if self.sent.borrow_mut().insert(picture.clone()) { self.send(id, picture, png); }
        let number = |index: usize| NUMBERS.get(index).copied().and_then(char::from_u32);
        let mut cells = String::new();
        for column in 0..picture.columns() { cells.extend(['\u{10eeee}', number(row)?, number(column)?]); }
        let [_, r, g, b] = id.to_be_bytes();
        Some((Style::pixels([r, g, b], None), cells))
    }

    fn send(&self, id: u32, picture: &Picture, png: &str) {
        let mut keys = format!("a=T,U=1,f=100,i={id},c={},r={},", picture.columns(), picture.rows());
        let mut left = png;
        loop {
            // Base64 is ASCII, so any place will do.
            let (chunk, rest) = left.split_at(left.len().min(4096));
            self.command(&format!("{keys}q=2,m={};{chunk}", u8::from(!rest.is_empty())));
            if rest.is_empty() { return; }
            (keys, left) = (String::new(), rest);
        }
    }

    fn command(&self, command: &str) {
        let mut outbox = self.outbox.borrow_mut();
        // tmux passes on what is wrapped like this, with every escape doubled.
        let _ = if self.tmux { write!(outbox, "\x1bPtmux;\x1b\x1b_G{command}\x1b\x1b\\\x1b\\") } else { write!(outbox, "\x1b_G{command}\x1b\\") };
    }

    pub fn take_outbox(&self) -> String { self.outbox.take() }

    /// Sends the images again: the terminal may have lost them.
    pub fn resend(&self) { self.sent.borrow_mut().clear(); }

    /// tmux drops images sent while its window is hidden.
    pub fn shown_again(&self) { if self.tmux { self.resend(); } }

    /// Before drawing: frees what was not in view last time, here and in the
    /// terminal, when much has piled up.
    pub fn trim(&self) {
        let in_view = self.in_view.take();
        let mut prepared = self.prepared.lock().unwrap_or_else(|error| error.into_inner());
        if prepared.len() <= KEPT && prepared.values().flatten().map(String::len).sum::<usize>() <= KEPT_BYTES { return; }
        prepared.retain(|picture, _| {
            if in_view.contains(picture) { return true; }
            self.requested.borrow_mut().remove(picture);
            self.sent.borrow_mut().remove(picture);
            if let Some(id) = self.ids.borrow_mut().remove(picture) { self.command(&format!("a=d,d=I,i={id},q=2")); }
            false
        });
    }

    /// Frees the images here and in the terminal.
    fn forget(&self) {
        for (_, id) in self.ids.borrow_mut().drain() { self.command(&format!("a=d,d=I,i={id},q=2")); }
        self.sent.borrow_mut().clear();
        self.requested.borrow_mut().clear();
        self.prepared.lock().unwrap_or_else(|error| error.into_inner()).clear();
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        self.forget();
        let last = self.take_outbox();
        if !last.is_empty() { let _ = term::print(&last); }
    }
}

/// Whether the terminal has the protocol and its placeholders, and whether
/// tmux is in between.
pub fn detect() -> Option<bool> {
    let known = |term: &str| matches!(term, "xterm-ghostty" | "xterm-kitty");
    if std::env::var_os("TMUX").is_none() { return known(&std::env::var("TERM").ok()?).then_some(false); }
    // The variables here are from when tmux started; the terminal may be
    // another one now.
    let mut command = std::process::Command::new("tmux");
    command.args(["display-message", "-p"]);
    if let Some(pane) = std::env::var_os("TMUX_PANE") { command.arg("-t").arg(pane); }
    let output = command.arg("#{client_termname} #{allow-passthrough}").stdin(std::process::Stdio::null()).output().ok()?;
    let answer = String::from_utf8_lossy(&output.stdout);
    let (term, passthrough) = answer.trim().split_once(' ')?;
    if known(term) && !matches!(passthrough, "on" | "all" | "1" | "2") { log::info!("tmux needs allow-passthrough for sharp images"); return None; }
    known(term).then_some(true)
}

/// The combining characters that number rows and columns, from kitty's
/// rowcolumn-diacritics.txt.
const NUMBERS: [u32; 297] = [
    0x0305, 0x030d, 0x030e, 0x0310, 0x0312, 0x033d, 0x033e, 0x033f, 0x0346, 0x034a, 0x034b, 0x034c, 0x0350, 0x0351, 0x0352, 0x0357,
    0x035b, 0x0363, 0x0364, 0x0365, 0x0366, 0x0367, 0x0368, 0x0369, 0x036a, 0x036b, 0x036c, 0x036d, 0x036e, 0x036f, 0x0483, 0x0484,
    0x0485, 0x0486, 0x0487, 0x0592, 0x0593, 0x0594, 0x0595, 0x0597, 0x0598, 0x0599, 0x059c, 0x059d, 0x059e, 0x059f, 0x05a0, 0x05a1,
    0x05a8, 0x05a9, 0x05ab, 0x05ac, 0x05af, 0x05c4, 0x0610, 0x0611, 0x0612, 0x0613, 0x0614, 0x0615, 0x0616, 0x0617, 0x0657, 0x0658,
    0x0659, 0x065a, 0x065b, 0x065d, 0x065e, 0x06d6, 0x06d7, 0x06d8, 0x06d9, 0x06da, 0x06db, 0x06dc, 0x06df, 0x06e0, 0x06e1, 0x06e2,
    0x06e4, 0x06e7, 0x06e8, 0x06eb, 0x06ec, 0x0730, 0x0732, 0x0733, 0x0735, 0x0736, 0x073a, 0x073d, 0x073f, 0x0740, 0x0741, 0x0743,
    0x0745, 0x0747, 0x0749, 0x074a, 0x07eb, 0x07ec, 0x07ed, 0x07ee, 0x07ef, 0x07f0, 0x07f1, 0x07f3, 0x0816, 0x0817, 0x0818, 0x0819,
    0x081b, 0x081c, 0x081d, 0x081e, 0x081f, 0x0820, 0x0821, 0x0822, 0x0823, 0x0825, 0x0826, 0x0827, 0x0829, 0x082a, 0x082b, 0x082c,
    0x082d, 0x0951, 0x0953, 0x0954, 0x0f82, 0x0f83, 0x0f86, 0x0f87, 0x135d, 0x135e, 0x135f, 0x17dd, 0x193a, 0x1a17, 0x1a75, 0x1a76,
    0x1a77, 0x1a78, 0x1a79, 0x1a7a, 0x1a7b, 0x1a7c, 0x1b6b, 0x1b6d, 0x1b6e, 0x1b6f, 0x1b70, 0x1b71, 0x1b72, 0x1b73, 0x1cd0, 0x1cd1,
    0x1cd2, 0x1cda, 0x1cdb, 0x1ce0, 0x1dc0, 0x1dc1, 0x1dc3, 0x1dc4, 0x1dc5, 0x1dc6, 0x1dc7, 0x1dc8, 0x1dc9, 0x1dcb, 0x1dcc, 0x1dd1,
    0x1dd2, 0x1dd3, 0x1dd4, 0x1dd5, 0x1dd6, 0x1dd7, 0x1dd8, 0x1dd9, 0x1dda, 0x1ddb, 0x1ddc, 0x1ddd, 0x1dde, 0x1ddf, 0x1de0, 0x1de1,
    0x1de2, 0x1de3, 0x1de4, 0x1de5, 0x1de6, 0x1dfe, 0x20d0, 0x20d1, 0x20d4, 0x20d5, 0x20d6, 0x20d7, 0x20db, 0x20dc, 0x20e1, 0x20e7,
    0x20e9, 0x20f0, 0x2cef, 0x2cf0, 0x2cf1, 0x2de0, 0x2de1, 0x2de2, 0x2de3, 0x2de4, 0x2de5, 0x2de6, 0x2de7, 0x2de8, 0x2de9, 0x2dea,
    0x2deb, 0x2dec, 0x2ded, 0x2dee, 0x2def, 0x2df0, 0x2df1, 0x2df2, 0x2df3, 0x2df4, 0x2df5, 0x2df6, 0x2df7, 0x2df8, 0x2df9, 0x2dfa,
    0x2dfb, 0x2dfc, 0x2dfd, 0x2dfe, 0x2dff, 0xa66f, 0xa67c, 0xa67d, 0xa6f0, 0xa6f1, 0xa8e0, 0xa8e1, 0xa8e2, 0xa8e3, 0xa8e4, 0xa8e5,
    0xa8e6, 0xa8e7, 0xa8e8, 0xa8e9, 0xa8ea, 0xa8eb, 0xa8ec, 0xa8ed, 0xa8ee, 0xa8ef, 0xa8f0, 0xa8f1, 0xaab0, 0xaab2, 0xaab3, 0xaab7,
    0xaab8, 0xaabe, 0xaabf, 0xaac1, 0xfe20, 0xfe21, 0xfe22, 0xfe23, 0xfe24, 0xfe25, 0xfe26, 0x10a0f, 0x10a38, 0x1d185, 0x1d186, 0x1d187,
    0x1d188, 0x1d189, 0x1d1aa, 0x1d1ab, 0x1d1ac, 0x1d1ad, 0x1d242, 0x1d243, 0x1d244,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::text::Line;

    fn ready(tmux: bool, size: (u32, u32)) -> (Graphics, Picture, std::path::PathBuf) {
        let file = std::env::temp_dir().join(format!("snack-kitty-{}.png", crate::uuid::Uuid::new_v4()));
        // Noise, so that it takes several chunks.
        ::image::RgbImage::from_fn(300, 200, |x, y| ::image::Rgb([(x * 7 ^ y * 13) as u8, (x * y) as u8, (x * 31 + y * 17) as u8])).save(&file).unwrap();
        let (done, wait) = mpsc::channel();
        let graphics = Graphics::new(tmux, (10, 20), move || { let _ = done.send(()); }).unwrap();
        let picture = Picture::for_test(&file, size);
        assert!(graphics.row(&picture, 0).is_none() && graphics.take_outbox().is_empty());
        wait.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
        (graphics, picture, file)
    }

    #[test]
    fn an_image_is_sent_once_and_shown_by_placeholders() {
        let (graphics, picture, file) = ready(false, (12, 8));
        let (style, cells) = graphics.row(&picture, 1).unwrap();
        assert!(cells.starts_with("\u{10eeee}\u{30d}\u{305}\u{10eeee}\u{30d}\u{30d}\u{10eeee}\u{30d}\u{30e}"));
        let line = Line::default().image(style, cells);
        assert_eq!(line.width(), 12);
        let mut out = String::new();
        line.write(14, &mut out);
        assert!(out.ends_with("\x1b[0m  "), "{out:?}");

        let sent = graphics.take_outbox();
        let commands: Vec<&str> = sent.split_terminator("\x1b\\").collect();
        let id = graphics.ids.borrow()[&picture];
        assert!(commands.len() > 1 && commands[0].starts_with(&format!("\x1b_Ga=T,U=1,f=100,i={id},c=12,r=4,q=2,m=1;")));
        assert!(commands[1..commands.len() - 1].iter().all(|command| command.starts_with("\x1b_Gq=2,m=1;")));
        assert!(commands.last().unwrap().starts_with("\x1b_Gq=2,m=0;"));
        graphics.row(&picture, 2).unwrap();
        assert!(graphics.take_outbox().is_empty());
        graphics.resend();
        graphics.row(&picture, 0).unwrap();
        assert_eq!(graphics.take_outbox(), sent);
        graphics.forget();
        assert_eq!(graphics.take_outbox(), format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\"));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn tmux_gets_wrapped_commands() {
        let (graphics, picture, file) = ready(true, (4, 4));
        graphics.row(&picture, 0).unwrap();
        let sent = graphics.take_outbox();
        assert!(sent.starts_with("\x1bPtmux;\x1b\x1b_Ga=T,") && sent.ends_with("\x1b\x1b\\\x1b\\"));
        graphics.forget();
        graphics.take_outbox();
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn piled_up_images_are_freed_unless_in_view() {
        let (graphics, picture, file) = ready(false, (12, 8));
        graphics.row(&picture, 0).unwrap();
        graphics.take_outbox();
        let id = graphics.ids.borrow()[&picture];
        let other = Picture::for_test(&file, (6, 4));
        graphics.requested.borrow_mut().insert(other.clone());
        graphics.prepared.lock().unwrap().insert(other.clone(), Some("A".repeat(KEPT_BYTES)));
        // Only the first one was in view.
        graphics.trim();
        assert!(graphics.prepared.lock().unwrap().contains_key(&picture) && !graphics.prepared.lock().unwrap().contains_key(&other));
        assert!(!graphics.requested.borrow().contains(&other) && graphics.take_outbox().is_empty());
        // Little is left, so it stays, in view or not.
        graphics.trim();
        assert!(graphics.row(&picture, 0).is_some());
        graphics.trim();
        // Then the other fills the space, and the first is out of view.
        graphics.prepared.lock().unwrap().insert(other.clone(), Some("A".repeat(KEPT_BYTES)));
        graphics.row(&other, 0).unwrap();
        graphics.take_outbox();
        graphics.trim();
        assert_eq!(graphics.take_outbox(), format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\"));
        assert!(graphics.prepared.lock().unwrap().contains_key(&other) && !graphics.sent.borrow().contains(&picture));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn numbers_take_no_room() {
        assert!(NUMBERS.iter().all(|code| crate::tui::text::width(&char::from_u32(*code).unwrap().to_string()) == 0));
    }
}
