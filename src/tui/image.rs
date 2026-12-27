//! Images as text: each cell shows two pixels, one above the other, as a half
//! block in 24-bit color.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use image::RgbaImage;

use super::term::Style;
use super::text::{Line, plain};
use crate::Snack;
use crate::media::Preview;
use crate::room::message::Message as Entry;

/// The largest image in the transcript, in columns and rows.
const COLUMNS: usize = 60;
const ROWS: usize = 15;
/// Scaled images kept for redrawing.
const KEPT: usize = 64;

/// A downloaded image and the pixels it gets on screen.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Picture { file: Arc<Path>, width: u32, height: u32 }

impl Picture {
    pub fn columns(&self) -> usize { self.width as usize }
    pub fn rows(&self) -> usize { self.height.div_ceil(2) as usize }
}

/// The images linked in a message that are ready, fitted to the space. Without
/// a space, they get what the transcript allows in `columns`.
pub fn pictures(state: &Snack, body: &str, columns: usize, rows: Option<usize>) -> Vec<Picture> {
    if !state.images { return Vec::new(); }
    let (columns, rows) = rows.map_or((columns.min(COLUMNS), ROWS), |rows| (columns, rows));
    crate::ui::chat::parse_urls(body).into_iter().filter(|(_, link)| *link).filter_map(|(url, _)| {
        let Preview::Ready { thumb, width, height, .. } = state.previews.get(url)? else { return None; };
        let (width, height) = fit((*width, *height), (columns.max(1) as u32, 2 * rows.max(1) as u32));
        Some(Picture { file: thumb.clone(), width, height })
    }).collect()
}

/// The links of a message whose images are ready.
pub fn count(state: &Snack, id: i64) -> usize {
    super::view::backlog(state).into_iter().flat_map(|log| log.messages()).find_map(|entry| match entry {
        Entry::Chat { id: entry, body, .. } if *entry == id => Some(pictures(state, body, 1, None).len()),
        _ => None,
    }).unwrap_or(0)
}

/// Shrinks a size into a box, keeping its shape. Nothing is enlarged.
fn fit((width, height): (u32, u32), (most_wide, most_high): (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(most_wide) / f64::from(width.max(1))).min(f64::from(most_high) / f64::from(height.max(1))).min(1.0);
    let scaled = |size: u32, most: u32| ((f64::from(size) * scale).round() as u32).clamp(1, most);
    (scaled(width, most_wide), scaled(height, most_high))
}

/// Images scaled for the screen. Only those in view are ever decoded.
#[derive(Default)]
pub struct Cache(RefCell<HashMap<Picture, Option<Rc<RgbaImage>>>>);

impl Cache {
    fn pixels(&self, picture: &Picture) -> Option<Rc<RgbaImage>> {
        let mut kept = self.0.borrow_mut();
        if let Some(pixels) = kept.get(picture) { return pixels.clone(); }
        if kept.len() >= KEPT { kept.clear(); }
        let decoded = image::ImageReader::open(&picture.file).and_then(|reader| reader.with_guessed_format()).map_err(image::ImageError::from)
            .and_then(|reader| reader.decode());
        let pixels = decoded.map_err(|error| log::debug!("Cannot show {}: {error}", picture.file.display())).ok()
            .map(|image| Rc::new(image::imageops::thumbnail(&image.into_rgba8(), picture.width, picture.height)));
        kept.insert(picture.clone(), pixels.clone());
        pixels
    }

    /// One row of an image, after `indent` columns.
    pub fn line(&self, picture: &Picture, row: usize, indent: usize) -> Line {
        let mut line = Line::new(&" ".repeat(indent), plain());
        let Some(pixels) = self.pixels(picture) else {
            return if row == 0 { line.then("(cannot show this image)", super::text::faint()) } else { line };
        };
        // Mostly transparent pixels show the terminal's background.
        let pixel = |x: u32, y: u32| pixels.get_pixel_checked(x, y).filter(|pixel| pixel[3] >= 128).map(|pixel| [pixel[0], pixel[1], pixel[2]]);
        let cell = |x: u32| (pixel(x, 2 * row as u32), pixel(x, 2 * row as u32 + 1));
        let mut x = 0;
        while x < picture.width {
            // Equal cells share one sequence.
            let same = cell(x);
            let count = (x..picture.width).take_while(|x| cell(*x) == same).count();
            let (block, style) = match same {
                (None, None) => (" ", plain()),
                (Some(top), None) => ("▀", Style::pixels(top, None)),
                (None, Some(bottom)) => ("▄", Style::pixels(bottom, None)),
                (Some(top), bottom) => ("▀", Style::pixels(top, bottom)),
            };
            line.push(&block.repeat(count), style);
            x += count as u32;
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_shrink_to_fit_and_keep_their_shape() {
        assert_eq!(fit((4000, 3000), (60, 30)), (40, 30));
        assert_eq!(fit((3000, 300), (60, 30)), (60, 6));
        assert_eq!(fit((16, 16), (60, 30)), (16, 16));
        assert_eq!(fit((100_000, 1), (60, 30)), (60, 1));
        assert_eq!(fit((0, 0), (60, 30)), (1, 1));
    }

    #[test]
    fn a_cell_shows_two_pixels() {
        let file = std::env::temp_dir().join(format!("snack-tui-{}.png", crate::uuid::Uuid::new_v4()));
        let mut image = RgbaImage::from_pixel(3, 3, image::Rgba([255, 0, 0, 255]));
        image.put_pixel(0, 1, image::Rgba([0, 0, 255, 255]));
        image.put_pixel(2, 0, image::Rgba([0, 0, 0, 0]));
        image.save(&file).unwrap();
        let picture = Picture { file: file.clone().into(), width: 3, height: 3 };
        let cache = Cache::default();
        assert_eq!(picture.rows(), 2);
        assert_eq!([cache.line(&picture, 0, 1).text(), cache.line(&picture, 1, 0).text()], [" ▀▀▄", "▀▀▀"]);
        let mut out = String::new();
        cache.line(&picture, 0, 0).write(3, &mut out);
        assert!(out.starts_with("\x1b[38;2;255;0;0;48;2;0;0;255m▀\x1b[0m"), "{out:?}");
        std::fs::remove_file(&file).unwrap();
        assert!(Cache::default().line(&picture, 0, 0).text().contains("cannot show"));
    }
}
