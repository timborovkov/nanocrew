//! What goes over Lark's line. Each message is a Protocol Buffer with a few fixed fields.

/// For the line itself, or something that happened.
pub const CONTROL: i32 = 0;
pub const DATA: i32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub sequence: u64,
    pub log: u64,
    pub service: i32,
    pub method: i32,
    pub headers: Vec<(String, String)>,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value)
    }

    pub fn write(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.payload.len() + 64);

        for (field, value) in [
            (1, self.sequence),
            (2, self.log),
            (3, i64::from(self.service).cast_unsigned()),
            (4, i64::from(self.method).cast_unsigned()),
        ] {
            put_number(&mut bytes, field << 3);
            put_number(&mut bytes, value);
        }

        for (key, value) in &self.headers {
            let mut header = Vec::with_capacity(key.len() + value.len() + 8);
            put_bytes(&mut header, 1, key.as_bytes());
            put_bytes(&mut header, 2, value.as_bytes());
            put_bytes(&mut bytes, 5, &header);
        }

        put_bytes(&mut bytes, 8, &self.payload);

        bytes
    }

    /// Read one, or nothing if it isn't one.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut frame = Self::default();
        let mut rest = bytes;

        while !rest.is_empty() {
            match take_field(&mut rest)? {
                (1, Value::Number(number)) => frame.sequence = number,
                (2, Value::Number(number)) => frame.log = number,
                (3, Value::Number(number)) => frame.service = small(number)?,
                (4, Value::Number(number)) => frame.method = small(number)?,
                (5, Value::Bytes(header)) => frame.headers.push(read_header(header)?),
                (8, Value::Bytes(payload)) => frame.payload = payload.to_vec(),
                // Such as how the payload is packed, which nobody uses...
                _ => {}
            }
        }

        Some(frame)
    }
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Other,
}

fn read_header(mut bytes: &[u8]) -> Option<(String, String)> {
    let mut header = (String::new(), String::new());

    while !bytes.is_empty() {
        match take_field(&mut bytes)? {
            (1, Value::Bytes(key)) => header.0 = String::from_utf8(key.to_vec()).ok()?,
            (2, Value::Bytes(value)) => header.1 = String::from_utf8(value.to_vec()).ok()?,
            _ => {}
        }
    }

    Some(header)
}

/// The next field's number and what it holds.
fn take_field<'a>(bytes: &mut &'a [u8]) -> Option<(u64, Value<'a>)> {
    let tag = take_number(bytes)?;
    let value = match tag & 7 {
        0 => Value::Number(take_number(bytes)?),
        2 => {
            let length = usize::try_from(take_number(bytes)?).ok()?;

            Value::Bytes(take(bytes, length)?)
        }
        1 => take(bytes, 8).map(|_| Value::Other)?,
        5 => take(bytes, 4).map(|_| Value::Other)?,
        _ => return None,
    };

    Some((tag >> 3, value))
}

fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (taken, rest) = bytes.split_at_checked(length)?;
    *bytes = rest;

    Some(taken)
}

/// Seven bits at a time, the lowest first. All but the last byte have their highest bit set.
fn take_number(bytes: &mut &[u8]) -> Option<u64> {
    let mut number = 0;

    for shift in (0..64).step_by(7) {
        let byte = take(bytes, 1)?[0];
        number |= u64::from(byte & 0x7f) << shift;

        if byte < 0x80 {
            return Some(number);
        }
    }

    None
}

fn small(number: u64) -> Option<i32> {
    i32::try_from(number.cast_signed()).ok()
}

fn put_number(bytes: &mut Vec<u8>, mut number: u64) {
    while number >= 0x80 {
        bytes.push((number & 0x7f) as u8 | 0x80);
        number >>= 7;
    }

    bytes.push(number as u8);
}

fn put_bytes(bytes: &mut Vec<u8>, field: u64, value: &[u8]) {
    put_number(bytes, field << 3 | 2);
    put_number(bytes, value.len() as u64);
    bytes.extend_from_slice(value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_written_as_lark_reads_it() {
        let ping = Frame {
            service: 300,
            headers: vec![("type".to_owned(), "ping".to_owned())],
            ..Frame::default()
        };

        // From the fields' numbers and kinds in Lark's own description...
        assert_eq!(
            ping.write(),
            [
                &[0x08, 0, 0x10, 0, 0x18, 0xac, 0x02, 0x20, 0, 0x2a, 12, 0x0a, 4][..],
                b"type",
                &[0x12, 4],
                b"ping",
                &[0x42, 0],
            ]
            .concat()
        );
    }

    #[test]
    fn what_was_written_reads_the_same() {
        let frame = Frame {
            sequence: u64::MAX,
            log: 1 << 40,
            service: -1,
            method: DATA,
            headers: vec![
                ("message_id".to_owned(), "m1".to_owned()),
                ("é".to_owned(), String::new()),
            ],
            payload: vec![7; 300],
        };
        let mut bytes = frame.write();
        assert_eq!(Frame::read(&bytes).as_ref(), Some(&frame));

        // Fields that came later are passed over...
        bytes.extend([0x4a, 2, b'a', b'b', 0x50, 1, 0x5d, 0, 0, 0, 0]);
        assert_eq!(Frame::read(&bytes), Some(frame));
    }

    #[test]
    fn broken_ones_are_nothing() {
        for bytes in [
            &[0x08][..],
            &[0x42, 5, 1],
            &[0x2a, 2, 0x0a, 9],
            &[0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            &[0x42, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1],
            &[0x0b],
        ] {
            assert_eq!(Frame::read(bytes), None, "{bytes:?}");
        }
    }
}
