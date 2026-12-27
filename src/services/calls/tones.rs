//! The sound of keys on a phone, for the companies that can't press them for us.

use std::f32::consts::TAU;

const RATE: f32 = 8_000.0;
/// How long each one is heard, and the silence after it, in samples. Phone menus want at least half of both.
const HEARD: u16 = 960;
const SILENT: usize = 800;
/// How loud each of the two tones in a key is.
const LOUD: f32 = 8_000.0;
/// Silence in µ-law.
const NOTHING: u8 = 0xff;

/// These keys, one after the other, in µ-law. Whatever isn't on a phone is left out.
pub fn of(keys: &str) -> Vec<u8> {
    let mut sound = Vec::new();

    for (low, high) in keys.chars().filter_map(tones) {
        sound.extend((0..HEARD).map(|sample| {
            let at = f32::from(sample) / RATE * TAU;

            #[expect(clippy::cast_possible_truncation, reason = "two tones are never louder than 16,000")]
            let level = (LOUD * ((at * low).sin() + (at * high).sin())) as i16;

            mu_law(level)
        }));
        sound.extend([NOTHING; SILENT]);
    }

    sound
}

/// The two tones of a key, in hertz.
fn tones(key: char) -> Option<(f32, f32)> {
    const ROWS: [(&str, f32); 4] = [("123", 697.0), ("456", 770.0), ("789", 852.0), ("*0#", 941.0)];
    const COLUMNS: [f32; 3] = [1_209.0, 1_336.0, 1_477.0];

    ROWS.iter().find_map(|(keys, low)| {
        keys.chars()
            .position(|other| other == key)
            .map(|at| (*low, COLUMNS[at]))
    })
}

/// One sample as G.711 has it.
fn mu_law(level: i16) -> u8 {
    let sign = if level < 0 { 0x80 } else { 0 };
    let level = level.unsigned_abs().min(32_635) + 0x84;
    // Its first bit that's set says how coarse the rest is...
    let exponent = 8_u8.saturating_sub(u8::try_from(level.leading_zeros()).unwrap_or(8));
    let mantissa = u8::try_from((level >> (exponent + 3)) & 0x0f).unwrap_or(0);

    !(sign | (exponent << 4) | mantissa)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_as_the_standard_says() {
        for (level, expected) in [
            (0, 0xff),
            (-1, 0x7f),
            (1_000, 0xce),
            (-1_000, 0x4e),
            (8_031, 0xa0),
            (32_767, 0x80),
            (-32_768, 0x00),
        ] {
            assert_eq!(mu_law(level), expected, "{level}");
        }
    }

    #[test]
    fn every_key_has_its_sound() {
        let one = usize::from(HEARD) + SILENT;

        assert_eq!(of("0123456789*#").len(), 12 * one);
        assert_eq!(tones('5'), Some((770.0, 1_336.0)));
        assert_eq!(tones('#'), Some((941.0, 1_477.0)));
        assert_ne!(of("1"), of("2"));
        assert_eq!(of("a"), Vec::<u8>::new());
    }
}
