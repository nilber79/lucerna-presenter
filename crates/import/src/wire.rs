//! Just enough of the protocol-buffers wire format to read the few fields
//! needed from ProPresenter 7 files. Damaged data ends the reading; it
//! never panics.

/// One field of a message.
pub(crate) enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Other,
}

/// The fields of a message, in order.
pub(crate) struct Fields<'a>(pub &'a [u8]);

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let key = varint(&mut self.0)?;
        let value = match key & 7 {
            0 => Value::Number(varint(&mut self.0)?),
            1 => {
                take(&mut self.0, 8)?;
                Value::Other
            }
            2 => {
                let length = usize::try_from(varint(&mut self.0)?).ok()?;
                Value::Bytes(take(&mut self.0, length)?)
            }
            5 => {
                take(&mut self.0, 4)?;
                Value::Other
            }
            _ => return None,
        };
        Some((key >> 3, value))
    }
}

fn varint(from: &mut &[u8]) -> Option<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = from.split_first()?;
        *from = rest;
        out |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(out);
        }
    }
    None
}

fn take<'a>(from: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let taken = from.get(..length)?;
    *from = &from[length..];
    Some(taken)
}

/// Every message or text stored in field `number`.
pub(crate) fn all(message: &[u8], number: u64) -> impl Iterator<Item = &[u8]> {
    Fields(message).filter_map(move |(field, value)| match value {
        Value::Bytes(bytes) if field == number => Some(bytes),
        _ => None,
    })
}

/// The message found by following `path`, or an empty one.
pub(crate) fn at<'a>(message: &'a [u8], path: &[u64]) -> &'a [u8] {
    path.iter().fold(message, |inside, &number| {
        all(inside, number).next().unwrap_or_default()
    })
}

/// The text found by following `path`, or an empty one.
pub(crate) fn text(message: &[u8], path: &[u64]) -> String {
    String::from_utf8_lossy(at(message, path)).into_owned()
}

/// The number in field `number`, or 0.
pub(crate) fn number(message: &[u8], number: u64) -> u64 {
    Fields(message)
        .find_map(|(field, value)| match value {
            Value::Number(n) if field == number => Some(n),
            _ => None,
        })
        .unwrap_or(0)
}
