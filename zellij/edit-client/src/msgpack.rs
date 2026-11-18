//! The subset of msgpack that nvim's RPC needs here: nil, booleans,
//! integers, strings and arrays. Anything else in a reply is a protocol error.

use std::fmt;

/// A msgpack value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Str(String),
    Array(Vec<Value>),
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::Str(s.to_owned())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Str(s)
    }
}

impl From<i64> for Value {
    fn from(n: i64) -> Self {
        Value::Int(n)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(items: Vec<T>) -> Self {
        Value::Array(items.into_iter().map(Into::into).collect())
    }
}

// Format markers (msgpack spec, "Formats").
const NIL: u8 = 0xc0;
const FALSE: u8 = 0xc2;
const TRUE: u8 = 0xc3;
const UINT8: u8 = 0xcc;
const UINT16: u8 = 0xcd;
const UINT32: u8 = 0xce;
const UINT64: u8 = 0xcf;
const INT8: u8 = 0xd0;
const INT16: u8 = 0xd1;
const INT32: u8 = 0xd2;
const INT64: u8 = 0xd3;
const STR8: u8 = 0xd9;
const STR16: u8 = 0xda;
const STR32: u8 = 0xdb;
const ARRAY16: u8 = 0xdc;
const ARRAY32: u8 = 0xdd;
// Fix formats: the marker's high bits, with the value or length in the rest.
const FIXSTR: u8 = 0xa0;
const FIXSTR_MAX: usize = 31;
const FIXARRAY: u8 = 0x90;
const FIXARRAY_MAX: usize = 15;
const NEGATIVE_FIXINT_MIN: i64 = -32;

/// Appends `value` to `out`, in its shortest encoding.
pub fn encode(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Nil => out.push(NIL),
        Value::Bool(b) => out.push(if *b { TRUE } else { FALSE }),
        Value::Int(n) => encode_int(*n, out),
        Value::Str(s) => {
            encode_len(s.len(), FIXSTR, FIXSTR_MAX, [STR8, STR16, STR32], out);
            out.extend_from_slice(s.as_bytes());
        }
        Value::Array(items) => {
            // No 8-bit array format: 0 stands for "skip it".
            encode_len(
                items.len(),
                FIXARRAY,
                FIXARRAY_MAX,
                [0, ARRAY16, ARRAY32],
                out,
            );
            for item in items {
                encode(item, out);
            }
        }
    }
}

fn encode_int(n: i64, out: &mut Vec<u8>) {
    if (0..=0x7f).contains(&n) || (NEGATIVE_FIXINT_MIN..0).contains(&n) {
        out.push(n as u8); // positive or negative fixint: the byte itself
    } else if n >= 0 {
        out.push(UINT64);
        out.extend_from_slice(&(n as u64).to_be_bytes());
    } else {
        out.push(INT64);
        out.extend_from_slice(&n.to_be_bytes());
    }
}

/// The header of a string or array of `len` items: a fix format up to
/// `fix_max`, then the 8/16/32-bit formats in `sized` (0: no such format).
fn encode_len(len: usize, fix: u8, fix_max: usize, sized: [u8; 3], out: &mut Vec<u8>) {
    if len <= fix_max {
        out.push(fix | len as u8);
    } else if sized[0] != 0 && len <= u8::MAX as usize {
        out.extend_from_slice(&[sized[0], len as u8]);
    } else if len <= u16::MAX as usize {
        out.push(sized[1]);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(sized[2]);
        out.extend_from_slice(&(len as u32).to_be_bytes());
    }
}

/// Why bytes could not be decoded.
#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The input ends before the value does: read more and try again.
    Incomplete,
    /// A format outside the supported subset.
    Unsupported(u8),
    /// A string that is not UTF-8.
    InvalidUtf8,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Incomplete => write!(f, "incomplete message"),
            DecodeError::Unsupported(marker) => {
                write!(f, "unsupported msgpack format 0x{marker:02x}")
            }
            DecodeError::InvalidUtf8 => write!(f, "string is not UTF-8"),
        }
    }
}

/// Decodes the value at the start of `input`; returns it with the number of
/// bytes it took.
pub fn decode(input: &[u8]) -> Result<(Value, usize), DecodeError> {
    let mut reader = Reader { input, pos: 0 };
    let value = reader.value()?;
    Ok((value, reader.pos))
}

struct Reader<'a> {
    input: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError::Incomplete)?;
        let bytes = self
            .input
            .get(self.pos..end)
            .ok_or(DecodeError::Incomplete)?;
        self.pos = end;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    /// A big-endian unsigned integer of `n` bytes (n <= 8).
    fn uint(&mut self, n: usize) -> Result<u64, DecodeError> {
        Ok(self
            .take(n)?
            .iter()
            .fold(0, |acc, b| acc << 8 | u64::from(*b)))
    }

    /// A big-endian signed integer of `n` bytes (n <= 8).
    fn int(&mut self, n: usize) -> Result<i64, DecodeError> {
        let shift = 64 - 8 * n as u32;
        Ok(((self.uint(n)? << shift) as i64) >> shift)
    }

    fn value(&mut self) -> Result<Value, DecodeError> {
        let marker = self.byte()?;
        Ok(match marker {
            0x00..=0x7f => Value::Int(i64::from(marker)),
            0xe0..=0xff => Value::Int(i64::from(marker as i8)),
            NIL => Value::Nil,
            FALSE => Value::Bool(false),
            TRUE => Value::Bool(true),
            UINT8 => Value::Int(self.uint(1)? as i64),
            UINT16 => Value::Int(self.uint(2)? as i64),
            UINT32 => Value::Int(self.uint(4)? as i64),
            UINT64 => Value::Int(self.uint(8)? as i64),
            INT8 => Value::Int(self.int(1)?),
            INT16 => Value::Int(self.int(2)?),
            INT32 => Value::Int(self.int(4)?),
            INT64 => Value::Int(self.int(8)?),
            m if m & 0xe0 == FIXSTR => self.str(usize::from(m & 0x1f))?,
            STR8 => {
                let len = self.uint(1)? as usize;
                self.str(len)?
            }
            STR16 => {
                let len = self.uint(2)? as usize;
                self.str(len)?
            }
            STR32 => {
                let len = self.uint(4)? as usize;
                self.str(len)?
            }
            m if m & 0xf0 == FIXARRAY => self.array(usize::from(m & 0x0f))?,
            ARRAY16 => {
                let len = self.uint(2)? as usize;
                self.array(len)?
            }
            ARRAY32 => {
                let len = self.uint(4)? as usize;
                self.array(len)?
            }
            other => return Err(DecodeError::Unsupported(other)),
        })
    }

    fn str(&mut self, len: usize) -> Result<Value, DecodeError> {
        let bytes = self.take(len)?;
        let text = std::str::from_utf8(bytes).map_err(|_| DecodeError::InvalidUtf8)?;
        Ok(Value::Str(text.to_owned()))
    }

    fn array(&mut self, len: usize) -> Result<Value, DecodeError> {
        // Not with_capacity(len): len comes from the peer.
        let mut items = Vec::new();
        for _ in 0..len {
            items.push(self.value()?);
        }
        Ok(Value::Array(items))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(value: Value) {
        let mut bytes = Vec::new();
        encode(&value, &mut bytes);
        assert_eq!(decode(&bytes), Ok((value, bytes.len())));
    }

    #[test]
    fn round_trips_every_supported_value() {
        for n in [0, 1, 0x7f, 0x80, 1 << 40, -1, -32, -33, i64::MIN, i64::MAX] {
            round_trip(Value::Int(n));
        }
        for len in [0, 31, 32, 255, 256, 70_000] {
            round_trip(Value::Str("é".repeat(len / 2)));
            round_trip(Value::Str("x".repeat(len)));
        }
        for len in [0, 15, 16, 70_000] {
            round_trip(Value::Array(vec![Value::Nil; len]));
        }
        round_trip(Value::Bool(true));
        round_trip(Value::Bool(false));
        round_trip(Value::from(vec![
            Value::from("a"),
            Value::from(vec![1i64, -2]),
        ]));
    }

    #[test]
    fn uses_the_shortest_encodings() {
        let mut bytes = Vec::new();
        encode(
            &Value::from(vec![Value::Int(1), Value::from("ab")]),
            &mut bytes,
        );
        assert_eq!(bytes, [0x92, 0x01, 0xa2, b'a', b'b']);
    }

    #[test]
    fn reports_input_that_ends_early() {
        let mut bytes = Vec::new();
        encode(&Value::from(vec!["hello", "world"]), &mut bytes);
        for cut in 0..bytes.len() {
            assert_eq!(
                decode(&bytes[..cut]),
                Err(DecodeError::Incomplete),
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn rejects_formats_outside_the_subset() {
        assert_eq!(decode(&[0x80]), Err(DecodeError::Unsupported(0x80))); // fixmap
        assert_eq!(decode(&[0xa1, 0xff]), Err(DecodeError::InvalidUtf8));
    }
}
