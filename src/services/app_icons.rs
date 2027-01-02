//! Draws the icon of an artifact that someone opens as an app: a letter of large pixels on a colour. There's nothing
//! in it but that, and none of the colours is Nanocrew's own.

use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};

/// What an iPhone, and what Android asks for.
pub const SIZES: [u32; 3] = [180, 192, 512];

/// White can be read on all of them.
pub const COLOURS: [[u8; 3]; 10] = [
    [0xc2, 0x41, 0x0c],
    [0xb9, 0x1c, 0x1c],
    [0xbe, 0x18, 0x5d],
    [0xa2, 0x1c, 0xaf],
    [0x7e, 0x22, 0xce],
    [0x43, 0x38, 0xca],
    [0x1d, 0x4e, 0xd8],
    [0x0e, 0x74, 0x90],
    [0x0f, 0x76, 0x6e],
    [0x15, 0x80, 0x3d],
];

/// How large one of the pixels is. All of them stay in the middle, because Android cuts an icon to a circle.
const PIXEL: f32 = 0.075;

/// A letter or a digit, or a square for everything that isn't one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sign(char);

impl Sign {
    /// For an address. `of` reads it again.
    pub fn name(self) -> String {
        match self.0 {
            '\0' => "other".to_owned(),
            letter => letter.to_ascii_lowercase().to_string(),
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let mut letters = name.chars();

        match (letters.next(), letters.next()) {
            (Some(letter), None) if letter.is_ascii_lowercase() || letter.is_ascii_digit() => {
                Some(Self(letter.to_ascii_uppercase()))
            }
            _ if name == "other" => Some(Self('\0')),
            _ => None,
        }
    }

    pub fn of(letter: Option<char>) -> Self {
        Self(
            letter
                .filter(char::is_ascii_alphanumeric)
                .map_or('\0', |letter| letter.to_ascii_uppercase()),
        )
    }

    /// Seven rows of five pixels. The highest of the five bits is the one on the left.
    const fn rows(self) -> [u8; 7] {
        match self.0 {
            'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
            'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
            'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
            'D' => [0x1e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1e],
            'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
            'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
            'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0e],
            'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
            'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
            'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
            'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
            'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
            'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
            'N' => [0x11, 0x19, 0x19, 0x15, 0x13, 0x13, 0x11],
            'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
            'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
            'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
            'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
            'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
            'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
            'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
            'V' => [0x11, 0x11, 0x11, 0x11, 0x0a, 0x0a, 0x04],
            'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11],
            'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
            'Y' => [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
            'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
            '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
            '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
            '2' => [0x0e, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1f],
            '3' => [0x1e, 0x01, 0x01, 0x0e, 0x01, 0x01, 0x1e],
            '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
            '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
            '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
            '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
            '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
            '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
            _ => [0x00, 0x1f, 0x11, 0x11, 0x11, 0x1f, 0x00],
        }
    }
}

/// A PNG, full to its edges. The phone rounds them.
pub fn draw(colour: [u8; 3], sign: Sign, size: u32) -> laravel::Result<Vec<u8>> {
    let pixel = (size as f32 * PIXEL).round() as u32;
    let (left, top) = ((size - 5 * pixel) / 2, (size - 7 * pixel) / 2);
    let rows = sign.rows();
    let image = RgbImage::from_fn(size, size, |x, y| {
        let column = x.checked_sub(left).map(|x| x / pixel).filter(|column| *column < 5);
        let row = y.checked_sub(top).and_then(|y| rows.get((y / pixel) as usize));

        match (column, row) {
            (Some(column), Some(row)) if row & (0x10 >> column) != 0 => Rgb([0xff; 3]),
            _ => Rgb(colour),
        }
    });
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png)?;

    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sign_has_a_name_that_leads_back_to_it() {
        for letter in ('a'..='z').chain('0'..='9').map(Some).chain([None, Some('é')]) {
            let sign = Sign::of(letter);

            assert_eq!(Sign::named(&sign.name()), Some(sign));
        }

        for name in ["", "A", "ab", "é", "..", "/"] {
            assert_eq!(Sign::named(name), None, "{name}");
        }
    }

    #[test]
    fn white_can_be_read_on_every_colour() {
        for colour in COLOURS {
            let [red, green, blue] = colour.map(|part| {
                let part = f64::from(part) / 255.0;

                if part <= 0.04045 {
                    part / 12.92
                } else {
                    ((part + 0.055) / 1.055).powf(2.4)
                }
            });
            let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;

            assert!(1.05 / (light + 0.05) >= 4.5, "{colour:?}");
        }
    }

    #[test]
    fn nothing_is_lost_when_android_cuts_it_to_a_circle() {
        for size in SIZES {
            let image = image::load_from_memory(&draw(COLOURS[0], Sign::of(Some('e')), size).expect("a picture"))
                .expect("a PNG")
                .to_rgb8();
            let middle = f64::from(size) / 2.0;
            let farthest = image
                .enumerate_pixels()
                .filter(|(_, _, pixel)| pixel.0 == [0xff; 3])
                .map(|(x, y, _)| (f64::from(x) - middle).hypot(f64::from(y) - middle))
                .fold(0.0, f64::max);

            assert_eq!(image.width(), size);
            assert!(farthest > 0.0 && farthest < f64::from(size) * 0.4, "{size}: {farthest}");
        }
    }
}
