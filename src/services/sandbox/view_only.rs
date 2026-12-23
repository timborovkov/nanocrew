//! Keeps someone who may only watch a screen from using it.

/// The only version whose start is known here. In an older one the same bytes mean something else.
const VERSION: &[u8] = b"RFB 003.008\n";
/// The way in without a password, which is the only one the screen has.
const NO_PASSWORD: u8 = 1;
/// How much of a message to wait for. The longest lists the ways to send a picture, of which there are
/// far fewer than this.
const MAX_WAITING_BYTES: usize = 4 * 1024;

/// What a watcher's page sends, taken apart message by message. Their bytes come in pieces of any size,
/// so looking at how one starts wouldn't do.
#[derive(Default)]
pub struct ViewOnly {
    stage: Stage,
    waiting: Vec<u8>,
    /// How much is still to come of a message that's left out.
    skip: usize,
}

#[derive(Default, Clone, Copy)]
enum Stage {
    #[default]
    Version,
    WayIn,
    Sharing,
    Open,
}

enum Next {
    Pass(usize),
    Skip(usize),
    /// Too little of it is here to tell.
    Unclear,
}

impl ViewOnly {
    /// What may go on to the screen: how to show it, and when to send more. Keys, the pointer, text to
    /// paste and a new size are left out. Nothing if this isn't something a page of ours sends.
    pub fn pass(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
        let skipped = self.skip.min(bytes.len());
        self.skip -= skipped;
        self.waiting.extend_from_slice(&bytes[skipped..]);

        let mut passed = Vec::new();
        let mut done = 0;

        while done < self.waiting.len() {
            let rest = &self.waiting[done..];

            match self.stage.next(rest)? {
                Next::Pass(length) if length <= rest.len() => {
                    passed.extend_from_slice(&rest[..length]);
                    done += length;
                    self.stage = match self.stage {
                        Stage::Version => Stage::WayIn,
                        Stage::WayIn => Stage::Sharing,
                        Stage::Sharing | Stage::Open => Stage::Open,
                    };
                }
                Next::Skip(length) => {
                    let here = length.min(rest.len());
                    done += here;
                    self.skip = length - here;
                }
                Next::Pass(_) | Next::Unclear if rest.len() <= MAX_WAITING_BYTES => break,
                Next::Pass(_) | Next::Unclear => return None,
            }
        }

        self.waiting.drain(..done);

        Some(passed)
    }
}

impl Stage {
    /// What to do with the message these bytes start with. There's at least one.
    fn next(self, bytes: &[u8]) -> Option<Next> {
        match self {
            Self::Version => {
                let here = bytes.len().min(VERSION.len());

                return (bytes[..here] == VERSION[..here]).then_some(Next::Pass(VERSION.len()));
            }
            Self::WayIn => return (bytes[0] == NO_PASSWORD).then_some(Next::Pass(1)),
            Self::Sharing => return Some(Next::Pass(1)),
            Self::Open => {}
        }

        Some(match bytes[0] {
            // The colours, and a request for a picture...
            0 => Next::Pass(20),
            3 | 150 => Next::Pass(10),
            2 => match bytes.get(2..4) {
                Some(count) => Next::Pass(4 + 4 * usize::from(u16::from_be_bytes([count[0], count[1]]))),
                None => Next::Unclear,
            },
            // An answer that says how far the page has come...
            248 => match bytes.get(8) {
                Some(length) => Next::Pass(9 + usize::from(*length)),
                None => Next::Unclear,
            },
            4 => Next::Skip(8),
            // The highest bit says that there are more buttons...
            5 => match bytes.get(1) {
                Some(buttons) => Next::Skip(if buttons & 0x80 == 0 { 6 } else { 7 }),
                None => Next::Unclear,
            },
            // Text to paste. A length below zero means that it's in the newer form...
            6 => match bytes.get(4..8) {
                Some(length) => {
                    let length = i32::from_be_bytes([length[0], length[1], length[2], length[3]]);
                    Next::Skip(8 + length.unsigned_abs() as usize)
                }
                None => Next::Unclear,
            },
            251 => match bytes.get(6) {
                Some(screens) => Next::Skip(8 + 16 * usize::from(*screens)),
                None => Next::Unclear,
            },
            255 => Next::Skip(12),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &[u8] = b"RFB 003.008\n\x01\x01";

    /// Everything a page sends to show a screen, one after the other.
    fn shows() -> Vec<u8> {
        let mut fence = vec![248, 0, 0, 0, 0, 0, 0, 1, 3];
        // What's inside looks like a key, and isn't one...
        fence.extend([4, 1, 0]);

        [
            vec![0; 20],
            vec![2, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1],
            vec![3, 1, 0, 0, 0, 0, 5, 0, 3, 32],
            vec![150, 1, 0, 0, 0, 0, 5, 0, 3, 32],
            fence,
        ]
        .concat()
    }

    /// A key both ways, the pointer both ways, text to paste both ways, and a new size.
    fn uses() -> Vec<Vec<u8>> {
        vec![
            vec![4, 1, 0, 0, 0, 0, 0, 97],
            vec![255, 0, 0, 1, 0, 0, 0, 97, 0, 0, 0, 30],
            vec![5, 1, 0, 9, 0, 9],
            vec![5, 0x81, 0, 9, 0, 9, 1],
            vec![6, 0, 0, 0, 0, 0, 0, 2, 104, 105],
            vec![6, 0, 0, 0, 255, 255, 255, 252, 1, 0, 0, 1],
            [vec![251, 0, 5, 0, 3, 32, 1, 0], vec![0; 16]].concat(),
        ]
    }

    #[test]
    fn a_watcher_sees_the_screen_and_never_uses_it() {
        let mut sent = START.to_vec();
        let mut expected = START.to_vec();

        for used in uses() {
            sent.extend(used);
            sent.extend(shows());
            expected.extend(shows());
        }

        // However it's cut up, also with a click behind something harmless...
        for size in [1, 2, 7, 13, sent.len()] {
            let mut viewer = ViewOnly::default();
            let passed: Option<Vec<_>> = sent.chunks(size).map(|bytes| viewer.pass(bytes)).collect();

            assert_eq!(passed.map(|passed| passed.concat()), Some(expected.clone()), "{size}");
        }
    }

    #[test]
    fn a_lot_of_clicks_takes_no_time() {
        let mut viewer = ViewOnly::default();
        assert!(viewer.pass(START).is_some());
        let clicks = [5, 1, 0, 9, 0, 9].repeat(200_000);
        let began = std::time::Instant::now();

        assert_eq!(viewer.pass(&clicks), Some(Vec::new()));
        assert!(began.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn what_no_page_of_ours_sends_ends_it() {
        for start in [&b"RFB 003.003\n"[..], b"RFB 003.008\n\x02", b"\x04"] {
            assert!(ViewOnly::default().pass(start).is_none(), "{start:?}");
        }

        let mut viewer = ViewOnly::default();
        assert!(viewer.pass(START).is_some());
        assert!(viewer.pass(&[99]).is_none());

        // A list that never ends...
        let mut viewer = ViewOnly::default();
        assert!(viewer.pass(&[START, &[2, 0, 255, 255]].concat()).is_some());
        assert!(viewer.pass(&[0; MAX_WAITING_BYTES]).is_none());
    }
}
