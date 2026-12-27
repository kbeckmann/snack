//! Turns the bytes a Unix terminal sends into events.
use super::{Event, KeyCode, KeyEvent, KeyModifiers};

const PASTE: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

enum Step {
    /// The sequence is not complete.
    More,
    /// Complete; `None` when it means nothing to Snack.
    Done(Option<Event>),
}

/// Keeps an unfinished sequence between reads.
#[derive(Default)]
pub struct Parser { buffer: Vec<u8> }

impl Parser {
    /// `more` says that further input is already waiting. It tells the Escape
    /// key from the start of a sequence.
    pub fn advance(&mut self, bytes: &[u8], more: bool, mut report: impl FnMut(Event)) {
        for (index, byte) in bytes.iter().enumerate() {
            self.buffer.push(*byte);
            if let Step::Done(event) = step(&self.buffer, more || index + 1 < bytes.len()) {
                self.buffer.clear();
                if let Some(event) = event { report(event); }
            }
        }
    }
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> Step { Step::Done(Some(Event::Key(KeyEvent::new(code, modifiers)))) }

fn step(buffer: &[u8], more: bool) -> Step {
    let control = |c: u8| key(KeyCode::Char(c as char), KeyModifiers::CONTROL);
    match buffer {
        [] => Step::More,
        [0x1b] => if more { Step::More } else { key(KeyCode::Esc, KeyModifiers::NONE) },
        [0x1b, 0x1b, ..] => key(KeyCode::Esc, KeyModifiers::NONE),
        [0x1b, b'[', ..] => sequence(buffer),
        [0x1b, b'O'] => Step::More,
        [0x1b, b'O', last, ..] => named(*last).map_or(Step::Done(None), |code| key(code, KeyModifiers::NONE)),
        [0x1b, rest @ ..] => match step(rest, more) {
            Step::Done(Some(Event::Key(event))) => key(event.code, event.modifiers | KeyModifiers::ALT),
            step => step,
        },
        [b'\r', ..] => key(KeyCode::Enter, KeyModifiers::NONE),
        [b'\t', ..] => key(KeyCode::Tab, KeyModifiers::NONE),
        [0x7f, ..] => key(KeyCode::Backspace, KeyModifiers::NONE),
        [0, ..] => control(b' '),
        // Raw mode leaves line feeds alone, so one is Ctrl-J.
        [c @ 1..=0x1a, ..] => control(c - 1 + b'a'),
        [c @ 0x1c..=0x1f, ..] => control(c - 0x1c + b'4'),
        _ => match std::str::from_utf8(buffer) {
            Ok(text) => text.chars().next().map_or(Step::More, |c|
                key(KeyCode::Char(c), if c.is_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE })),
            // No error length: the character is only cut short.
            Err(error) => if error.error_len().is_none() { Step::More } else { Step::Done(None) },
        },
    }
}

/// Keys named by the last letter of their sequence.
fn named(last: u8) -> Option<KeyCode> {
    Some(match last {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'F' => KeyCode::End,
        b'H' => KeyCode::Home,
        _ => return None,
    })
}

/// `ESC [`, parameters, and a last byte that says what it is.
fn sequence(buffer: &[u8]) -> Step {
    if buffer.starts_with(PASTE) {
        if !buffer.ends_with(PASTE_END) { return Step::More; }
        return Step::Done(Some(Event::Paste(String::from_utf8_lossy(&buffer[PASTE.len()..buffer.len() - PASTE_END.len()]).into_owned())));
    }
    let [_, _, parameters @ .., last] = buffer else { return Step::More; };
    // The Linux console sends F1 to F5 as ESC [ [ A to E.
    if parameters.is_empty() && *last == b'[' { return Step::More; }
    if !(0x40..=0x7e).contains(last) { return Step::More; }
    let parameters = std::str::from_utf8(parameters).unwrap_or("[");
    if parameters.starts_with('[') { return Step::Done(None); }
    // The mouse: < button ; column ; row. Shift, Alt and Ctrl add 4, 8 and 16, and
    // moving adds 32.
    if let Some(mouse) = parameters.strip_prefix('<') {
        let mut numbers = mouse.split(';').map(|number| number.parse::<usize>().ok());
        let button = numbers.next().flatten().map(|button| button & !(4 | 8 | 16));
        let mut place = || numbers.next().flatten()?.checked_sub(1);
        return Step::Done(match (button, last) {
            (Some(0), b'M') => place().zip(place()).map(|(column, row)| Event::Press { column, row }),
            (Some(32), b'M') => place().zip(place()).map(|(column, row)| Event::Drag { column, row }),
            (Some(0), b'm') => place().zip(place()).map(|(column, row)| Event::Release { column, row }),
            (Some(64), b'M') => Some(Event::Wheel { up: true }),
            (Some(65), b'M') => Some(Event::Wheel { up: false }),
            _ => None,
        });
    }
    if parameters.starts_with('?') { return Step::Done((*last == b'u').then_some(Event::KeyProtocol)); }

    // key[:shifted key] ; modifiers[:press, repeat or release]
    let mut parts = parameters.split(';').map(|part| part.split(':').map(|number| number.parse::<u32>().ok()).collect::<Vec<_>>());
    let code = parts.next().and_then(|part| part[0]).unwrap_or(1);
    let held = parts.next().unwrap_or_default();
    if held.get(1) == Some(&Some(3)) { return Step::Done(None); }
    let mask = held.first().copied().flatten().unwrap_or(1).saturating_sub(1);
    let mut modifiers = KeyModifiers::NONE;
    for (bit, modifier) in [(1, KeyModifiers::SHIFT), (2, KeyModifiers::ALT), (4, KeyModifiers::CONTROL)] {
        if mask & bit != 0 { modifiers |= modifier; }
    }
    let code = match last {
        b'I' if parameters.is_empty() => return Step::Done(Some(Event::FocusGained)),
        b'O' if parameters.is_empty() => return Step::Done(Some(Event::FocusLost)),
        b'Z' => { modifiers |= KeyModifiers::SHIFT; Some(KeyCode::BackTab) }
        b'~' => match code {
            1 | 7 => Some(KeyCode::Home),
            4 | 8 => Some(KeyCode::End),
            3 => Some(KeyCode::Delete),
            5 => Some(KeyCode::PageUp),
            6 => Some(KeyCode::PageDown),
            _ => None,
        },
        b'u' => unicode(code, modifiers),
        last => named(*last),
    };
    code.map_or(Step::Done(None), |code| key(code, modifiers))
}

/// Keys of the kitty protocol, named by their character.
fn unicode(code: u32, modifiers: KeyModifiers) -> Option<KeyCode> {
    Some(match code {
        9 if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        9 => KeyCode::Tab,
        13 | 57414 => KeyCode::Enter,
        27 => KeyCode::Esc,
        127 => KeyCode::Backspace,
        // The number pad.
        57399..=57408 => KeyCode::Char((b'0' + (code - 57399) as u8) as char),
        57409..=57413 => KeyCode::Char(b"./*-+"[(code - 57409) as usize] as char),
        57415 => KeyCode::Char('='),
        57416 => KeyCode::Char(','),
        57417 => KeyCode::Left,
        57418 => KeyCode::Right,
        57419 => KeyCode::Up,
        57420 => KeyCode::Down,
        57421 => KeyCode::PageUp,
        57422 => KeyCode::PageDown,
        57423 => KeyCode::Home,
        57424 => KeyCode::End,
        57426 => KeyCode::Delete,
        // Media keys, function keys, and modifiers on their own.
        57344..=63743 => return None,
        code => KeyCode::Char(char::from_u32(code).filter(|c| !c.is_control())?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: KeyModifiers = KeyModifiers::NONE;
    const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const CONTROL: KeyModifiers = KeyModifiers::CONTROL;

    fn events(chunks: &[&[u8]]) -> Vec<Event> {
        let (mut parser, mut events) = (Parser::default(), Vec::new());
        for chunk in chunks { parser.advance(chunk, false, |event| events.push(event)); }
        assert!(parser.buffer.is_empty(), "left over: {:?}", parser.buffer);
        events
    }

    fn pressed(bytes: &[u8]) -> (KeyCode, KeyModifiers) {
        match events(&[bytes])[..] { [Event::Key(key)] => (key.code, key.modifiers), ref other => panic!("{bytes:?}: {other:?}") }
    }

    #[test]
    fn keys_are_recognized() {
        use KeyCode::*;
        for (bytes, code, modifiers) in [
            (&b"a"[..], Char('a'), NONE), (b"A", Char('A'), SHIFT), ("å".as_bytes(), Char('å'), NONE), ("👍".as_bytes(), Char('👍'), NONE),
            (b"\r", Enter, NONE), (b"\n", Char('j'), CONTROL), (b"\t", Tab, NONE), (b"\x7f", Backspace, NONE), (b"\x08", Char('h'), CONTROL),
            (b"\x0b", Char('k'), CONTROL), (b"\x11", Char('q'), CONTROL), (b"\0", Char(' '), CONTROL), (b"\x1b", Esc, NONE),
            (b"\x1bb", Char('b'), ALT), (b"\x1b\r", Enter, ALT), (b"\x1b\x7f", Backspace, ALT), ("\x1bå".as_bytes(), Char('å'), ALT),
            (b"\x1b[A", Up, NONE), (b"\x1bOB", Down, NONE), (b"\x1b[1;3A", Up, ALT), (b"\x1b[1;5A", Up, CONTROL), (b"\x1b[1;5F", End, CONTROL),
            (b"\x1b[Z", BackTab, SHIFT), (b"\x1b[H", Home, NONE), (b"\x1b[4~", End, NONE), (b"\x1b[5~", PageUp, NONE), (b"\x1b[3;5~", Delete, CONTROL),
            (b"\x1b[13;2u", Enter, SHIFT), (b"\x1b[27u", Esc, NONE), (b"\x1b[107;5u", Char('k'), CONTROL), (b"\x1b[122;6u", Char('z'), CONTROL | SHIFT),
            (b"\x1b[9;2u", BackTab, SHIFT), (b"\x1b[57414u", Enter, NONE), (b"\x1b[107;69:1u", Char('k'), CONTROL),
        ] {
            assert_eq!(pressed(bytes), (code, modifiers), "{bytes:?}");
        }
    }

    #[test]
    fn sequences_may_arrive_in_pieces() {
        let key = |code| Event::Key(KeyEvent::new(code, NONE));
        assert_eq!(events(&[b"\x1b[", b"A", b"\xc3", b"\xa5"]), [key(KeyCode::Up), key(KeyCode::Char('å'))]);
        assert_eq!(events(&[b"\x1b[200~one\rtw", b"o\x1b[A\x1b[201", b"~x"]), [Event::Paste("one\rtwo\x1b[A".into()), key(KeyCode::Char('x'))]);
        let mut parser = Parser::default();
        parser.advance(b"\x1b", true, |event| panic!("{event:?}"));
        parser.advance(b"[B", false, |event| assert_eq!(event, key(KeyCode::Down)));
    }

    #[test]
    fn reports_are_not_keys() {
        assert_eq!(events(&[b"\x1b[I\x1b[O\x1b[?0u"]), [Event::FocusGained, Event::FocusLost, Event::KeyProtocol]);
        // Device attributes, function keys, a key release, and broken UTF-8.
        for ignored in [&b"\x1b[?62;22c"[..], b"\x1bOP", b"\x1b[15~", b"\x1b[[A", b"\x1b[57441;2u", b"\x1b[97;1:3u", b"\x1b[0u", b"\xff"] {
            assert_eq!(events(&[ignored, b"x"]), [Event::Key(KeyEvent::new(KeyCode::Char('x'), NONE))], "{ignored:?}");
        }
    }

    #[test]
    fn the_wheel_is_told_from_clicks() {
        let (up, down) = (Event::Wheel { up: true }, Event::Wheel { up: false });
        assert_eq!(events(&[b"\x1b[<64;10;5M\x1b[<65;10;5M\x1b[<0;10;5M\x1b[<0;10;5m\x1b[<66;1;1M\x1b[<80;200;5M"]), [up.clone(), down, Event::Press { column: 9, row: 4 }, Event::Release { column: 9, row: 4 }, up]);
        assert_eq!(events(&[b"\x1b[<32;3;2M"]), [Event::Drag { column: 2, row: 1 }]);
        assert_eq!(events(&[b"\x1b[<0;0;5M\x1b[<0M\x1b[<;;M\x1b[<2;1;1M"]), []);
    }

    #[test]
    fn no_input_can_break_the_parser() {
        let mut seed = 1u32;
        let mut parser = Parser::default();
        for _ in 0..200_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let byte = match seed >> 28 { 0..=5 => b"\x1b[;:?u~O"[(seed >> 8 & 7) as usize], 6..=9 => b'0' + (seed >> 8) as u8 % 10, _ => (seed >> 16) as u8 };
            parser.advance(&[byte], seed & 1 == 0, |_| {});
            // As if a paste never ended.
            if parser.buffer.len() > 1000 { parser.buffer.clear(); }
        }
    }
}
