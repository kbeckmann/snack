//! Images in the transcript: at full resolution where the terminal can (see
//! `kitty`), else as text, where each cell shows two pixels, one above the
//! other, as a half block in 24-bit color.
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use image::RgbaImage;

use super::kitty::{self, Graphics};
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

/// A downloaded image and its size on screen, in columns and half rows.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Picture { file: Arc<Path>, original: Arc<Path>, width: u32, height: u32 }

impl Picture {
    pub fn columns(&self) -> usize { self.width as usize }
    pub fn rows(&self) -> usize { self.height.div_ceil(2) as usize }

    /// The original as a PNG of at most `size` pixels.
    pub fn png(&self, size: (u32, u32)) -> Option<Vec<u8>> {
        let image = decode(&self.original)?;
        let image = if image.width() > size.0 || image.height() > size.1 { image.resize(size.0.max(1), size.1.max(1), image::imageops::FilterType::Triangle) } else { image };
        let mut png = std::io::Cursor::new(Vec::new());
        // Eight bits a color are enough here, and every terminal takes them.
        let image = if image.color().has_alpha() { image::DynamicImage::from(image.into_rgba8()) } else { image.into_rgb8().into() };
        image.write_to(&mut png, image::ImageFormat::Png).map_err(|error| log::debug!("Cannot prepare {}: {error}", self.original.display())).ok()?;
        Some(png.into_inner())
    }

    #[cfg(test)]
    pub fn for_test(file: &Path, (width, height): (u32, u32)) -> Self { Self { file: file.into(), original: file.into(), width, height } }
}

fn decode(file: &Path) -> Option<image::DynamicImage> {
    image::ImageReader::open(file).and_then(|reader| reader.with_guessed_format()).map_err(image::ImageError::from)
        .and_then(|reader| reader.decode()).map_err(|error| log::debug!("Cannot show {}: {error}", file.display())).ok()
}

/// Shrinks a size into a box, keeping its shape. Nothing is enlarged.
fn fit((width, height): (f64, f64), (most_wide, most_high): (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(most_wide) / width.max(1.0)).min(f64::from(most_high) / height.max(1.0)).min(1.0);
    let scaled = |size: f64, most: u32| ((size * scale).round() as u32).clamp(1, most);
    (scaled(width, most_wide), scaled(height, most_high))
}

/// Images scaled for the screen. Only those in view are ever decoded.
#[derive(Default)]
pub struct Cache {
    blocks: RefCell<HashMap<Picture, Option<Rc<RgbaImage>>>>,
    /// Set where the terminal can show real images.
    pub graphics: Option<Graphics>,
}

impl Cache {
    /// The images linked in a message that are ready, fitted to the space.
    /// Without `rows`, they get what the transcript allows in `columns`.
    pub fn pictures(&self, state: &Snack, body: &str, columns: usize, rows: Option<usize>) -> Vec<Picture> {
        if !state.images { return Vec::new(); }
        let (columns, rows) = rows.map_or((columns.min(COLUMNS), ROWS), |rows| (columns.min(kitty::MOST), rows.min(kitty::MOST)));
        crate::ui::chat::parse_urls(body).into_iter().filter(|(_, link)| *link).filter_map(|(url, _)| {
            let Preview::Ready { path, thumb, width, height, .. } = state.previews.get(url)? else { return None; };
            let size = (f64::from(*width), f64::from(*height));
            // A cell is about eight points wide, and images count in points.
            let size = self.graphics.as_ref().map_or(size, |graphics|
                (size.0 / 8.0, size.1 / 8.0 * 2.0 * f64::from(graphics.cell.0) / f64::from(graphics.cell.1)));
            let (width, height) = fit(size, (columns.max(1) as u32, 2 * rows.max(1) as u32));
            let height = if self.graphics.is_some() { height.next_multiple_of(2) } else { height };
            Some(Picture { file: thumb.clone(), original: path.clone(), width, height })
        }).collect()
    }

    /// The links of a message whose images are ready.
    pub fn count(&self, state: &Snack, id: i64) -> usize {
        super::view::backlog(state).into_iter().flat_map(|log| log.messages()).find_map(|entry| match entry {
            Entry::Chat { id: entry, body, .. } if *entry == id => Some(self.pictures(state, body, 1, None).len()),
            _ => None,
        }).unwrap_or(0)
    }

    fn pixels(&self, picture: &Picture) -> Option<Rc<RgbaImage>> {
        let mut kept = self.blocks.borrow_mut();
        if let Some(pixels) = kept.get(picture) { return pixels.clone(); }
        if kept.len() >= KEPT { kept.clear(); }
        let pixels = decode(&picture.file).map(|image| Rc::new(image::imageops::thumbnail(&image.into_rgba8(), picture.width, picture.height)));
        kept.insert(picture.clone(), pixels.clone());
        pixels
    }

    /// One row of an image, after `indent` columns.
    pub fn line(&self, picture: &Picture, row: usize, indent: usize) -> Line {
        let mut line = Line::new(&" ".repeat(indent), plain());
        // Blocks stand in until the real image is ready.
        if let Some((style, cells)) = self.graphics.as_ref().and_then(|graphics| graphics.row(picture, row)) { return line.image(style, cells); }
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
        assert_eq!(fit((4000.0, 3000.0), (60, 30)), (40, 30));
        assert_eq!(fit((3000.0, 300.0), (60, 30)), (60, 6));
        assert_eq!(fit((16.0, 16.0), (60, 30)), (16, 16));
        assert_eq!(fit((100_000.0, 1.0), (60, 30)), (60, 1));
        assert_eq!(fit((0.0, 0.0), (60, 30)), (1, 1));
    }

    #[test]
    fn a_cell_shows_two_pixels() {
        let file = std::env::temp_dir().join(format!("snack-tui-{}.png", crate::uuid::Uuid::new_v4()));
        let mut image = RgbaImage::from_pixel(3, 3, image::Rgba([255, 0, 0, 255]));
        image.put_pixel(0, 1, image::Rgba([0, 0, 255, 255]));
        image.put_pixel(2, 0, image::Rgba([0, 0, 0, 0]));
        image.save(&file).unwrap();
        let picture = Picture::for_test(&file, (3, 3));
        let cache = Cache::default();
        assert_eq!(picture.rows(), 2);
        assert_eq!([cache.line(&picture, 0, 1).text(), cache.line(&picture, 1, 0).text()], [" ▀▀▄", "▀▀▀"]);
        let mut out = String::new();
        cache.line(&picture, 0, 0).write(3, &mut out);
        assert!(out.ends_with("m▄\x1b[0m"), "{out:?}");
        // What follows the image is empty.
        let mut wider = String::new();
        cache.line(&picture, 0, 0).write(5, &mut wider);
        assert_eq!(wider, format!("{out}  "));
        assert!(out.starts_with("\x1b[38;2;255;0;0;48;2;0;0;255m▀\x1b[0m"), "{out:?}");
        std::fs::remove_file(&file).unwrap();
        assert!(Cache::default().line(&picture, 0, 0).text().contains("cannot show"));
    }
}
