//! A reader for binary property lists (`bplist00`), the format cfprefsd writes preferences in
//! (`~/Library/Preferences/<bundle id>.plist`). Enough of Apple's format (CFBinaryPList.c) to read
//! the Swift app's preferences for the one-time import (M1); nothing writes plists.

/// One property list object.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Real(f64),
    /// Seconds since 2001-01-01 00:00:00 UTC.
    Date(f64),
    Data(Vec<u8>),
    String(String),
    Uid(u64),
    Array(Vec<Value>),
    /// Keys in file order. Keys that are not strings are left out.
    Dict(Vec<(String, Value)>),
}

impl Value {
    /// The value under `key` when this is a dictionary.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

/// Reads a binary property list. `None` for anything else (XML plists included) or a damaged file.
pub fn parse(bytes: &[u8]) -> Option<Value> {
    if bytes.len() < 8 + 32 || !bytes.starts_with(b"bplist0") {
        return None;
    }
    let trailer = &bytes[bytes.len() - 32..];
    let offset_size = trailer[6] as usize;
    let ref_size = trailer[7] as usize;
    let count = be(&trailer[8..16])?;
    let top = be(&trailer[16..24])?;
    let table = be(&trailer[24..32])?;
    if !(1..=8).contains(&offset_size) || !(1..=8).contains(&ref_size) {
        return None;
    }
    let table_len = count.checked_mul(offset_size as u64)?;
    let table_end = table.checked_add(table_len)?;
    if table_end > (bytes.len() - 32) as u64 || top >= count {
        return None;
    }
    let reader = Reader { bytes, offset_size, ref_size, count: count as usize, table: table as usize };
    reader.object(top as usize, &mut Vec::new())
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset_size: usize,
    ref_size: usize,
    count: usize,
    table: usize,
}

/// A big-endian unsigned integer of 1 to 8 bytes.
fn be(b: &[u8]) -> Option<u64> {
    if b.is_empty() || b.len() > 8 {
        return None;
    }
    Some(b.iter().fold(0u64, |n, &x| (n << 8) | x as u64))
}

impl Reader<'_> {
    fn slice(&self, at: usize, len: usize) -> Option<&[u8]> {
        self.bytes.get(at..at.checked_add(len)?)
    }

    fn offset(&self, object: usize) -> Option<usize> {
        if object >= self.count {
            return None;
        }
        usize::try_from(be(self.slice(self.table + object * self.offset_size, self.offset_size)?)?).ok()
    }

    /// The object's length and where its contents start: the marker's low nibble, or the
    /// integer object after it when the nibble is 0xF.
    fn length(&self, at: usize) -> Option<(usize, usize)> {
        let nibble = (self.bytes.get(at)? & 0x0F) as usize;
        if nibble != 0x0F {
            return Some((nibble, at + 1));
        }
        let marker = *self.bytes.get(at + 1)?;
        if marker & 0xF0 != 0x10 {
            return None;
        }
        let size = 1usize << (marker & 0x0F);
        let n = usize::try_from(be(self.slice(at + 2, size)?)?).ok()?;
        Some((n, at + 2 + size))
    }

    fn refs(&self, start: usize, n: usize) -> Option<Vec<usize>> {
        (0..n).map(|i| usize::try_from(be(self.slice(start + i * self.ref_size, self.ref_size)?)?).ok()).collect()
    }

    /// `path` holds the containers being read, so a reference loop is refused.
    fn object(&self, object: usize, path: &mut Vec<usize>) -> Option<Value> {
        if path.contains(&object) || path.len() > 512 {
            return None;
        }
        let at = self.offset(object)?;
        let marker = *self.bytes.get(at)?;
        let value = match marker >> 4 {
            0x0 => match marker {
                0x08 => Value::Bool(false),
                0x09 => Value::Bool(true),
                _ => return None,
            },
            0x1 => {
                let size = 1usize << (marker & 0x0F);
                let raw = self.slice(at + 1, size)?;
                match size {
                    // 1, 2 and 4 bytes are unsigned, 8 bytes two's complement.
                    1 | 2 | 4 | 8 => Value::Int(be(raw)? as i64),
                    // 16-byte integers hold values beyond i64 only in their high half.
                    16 => Value::Int(be(&raw[8..])? as i64),
                    _ => return None,
                }
            }
            0x2 => Value::Real(self.real(at, 1usize << (marker & 0x0F))?),
            0x3 if marker == 0x33 => Value::Date(self.real(at, 8)?),
            0x4 => {
                let (n, start) = self.length(at)?;
                Value::Data(self.slice(start, n)?.to_vec())
            }
            0x5 => {
                let (n, start) = self.length(at)?;
                // ASCII strings; Latin-1 bytes are taken as their code points, as CoreFoundation does.
                Value::String(self.slice(start, n)?.iter().map(|&b| b as char).collect())
            }
            0x6 => {
                let (n, start) = self.length(at)?;
                let units: Vec<u16> = self.slice(start, n.checked_mul(2)?)?.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                Value::String(String::from_utf16(&units).ok()?)
            }
            0x8 => Value::Uid(be(self.slice(at + 1, (marker & 0x0F) as usize + 1)?)?),
            0xA => {
                let (n, start) = self.length(at)?;
                let refs = self.refs(start, n)?;
                path.push(object);
                let items = refs.into_iter().map(|r| self.object(r, path)).collect::<Option<Vec<_>>>();
                path.pop();
                Value::Array(items?)
            }
            0xD => {
                let (n, start) = self.length(at)?;
                let keys = self.refs(start, n)?;
                let values = self.refs(start + n * self.ref_size, n)?;
                path.push(object);
                let mut pairs = Vec::with_capacity(n);
                for (k, v) in keys.into_iter().zip(values) {
                    let key = self.object(k, path);
                    let value = self.object(v, path);
                    match (key, value) {
                        (Some(Value::String(k)), Some(v)) => pairs.push((k, v)),
                        (Some(_), Some(_)) => {}
                        _ => {
                            path.pop();
                            return None;
                        }
                    }
                }
                path.pop();
                Value::Dict(pairs)
            }
            _ => return None,
        };
        Some(value)
    }

    fn real(&self, at: usize, size: usize) -> Option<f64> {
        let raw = self.slice(at + 1, size)?;
        match size {
            4 => Some(f32::from_be_bytes(raw.try_into().ok()?) as f64),
            8 => Some(f64::from_be_bytes(raw.try_into().ok()?)),
            _ => None,
        }
    }
}
