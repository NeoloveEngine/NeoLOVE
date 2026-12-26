//! Packing values into as few bits as they need.

#[derive(Default, Clone)]
pub struct Writer {
    bytes: Vec<u8>,
    hold: u64,
    held: u32,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn bit(&mut self, value: bool) {
        self.bits(u64::from(value), 1);
    }
    /// The low `count` bits of a value, at most 64 of them.
    pub fn bits(&mut self, value: u64, count: u32) {
        if count > 32 {
            self.bits(value & 0xffff_ffff, 32);
            self.bits(value >> 32, count - 32);
            return;
        }
        debug_assert!(count == 32 || value < 1 << count);
        self.hold |= (value & ((1 << count) - 1)) << self.held;
        self.held += count;
        while self.held >= 8 {
            self.bytes.push(self.hold as u8);
            self.hold >>= 8;
            self.held -= 8;
        }
    }
    /// Small numbers take little space: 6, 10, 18, 34 or 67 bits.
    pub fn uint(&mut self, value: u64) {
        match value {
            0..=0xf => self.bits(value << 2, 6),
            0x10..=0xff => self.bits(value << 2 | 1, 10),
            0x100..=0xffff => self.bits(value << 2 | 2, 18),
            0x1_0000..=0x7fff_ffff => self.bits(value << 3 | 3, 34),
            _ => {
                self.bits(7, 3);
                self.bits(value, 64);
            }
        }
    }
    pub fn int(&mut self, value: i64) {
        self.uint(((value << 1) ^ (value >> 63)) as u64);
    }
    pub fn f32(&mut self, value: f32) {
        self.bits(u64::from(value.to_bits()), 32);
    }
    pub fn f64(&mut self, value: f64) {
        self.bits(value.to_bits(), 64);
    }
    pub fn bytes(&mut self, bytes: &[u8]) {
        self.uint(bytes.len() as u64);
        self.raw(bytes);
    }
    pub fn raw(&mut self, bytes: &[u8]) {
        if self.held == 0 {
            self.bytes.extend_from_slice(bytes);
        } else {
            for byte in bytes {
                self.bits(u64::from(*byte), 8);
            }
        }
    }
    pub fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }
    pub fn bit_len(&self) -> usize {
        self.bytes.len() * 8 + self.held as usize
    }
    /// Appends what another writer holds, bit by bit.
    pub fn append(&mut self, other: &Writer) {
        self.raw(&other.bytes);
        if other.held > 0 {
            self.bits(other.hold, other.held);
        }
    }
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.hold = 0;
        self.held = 0;
    }
    pub fn finish(mut self) -> Vec<u8> {
        if self.held > 0 {
            self.bytes.push(self.hold as u8);
        }
        self.bytes
    }
}

/// Everything read comes from another computer, so every read can fail and no
/// length is believed before the bytes behind it are there.
#[derive(Clone)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }
    pub fn left(&self) -> usize {
        self.bytes.len() * 8 - self.at
    }
    pub fn bit(&mut self) -> Option<bool> {
        Some(self.bits(1)? != 0)
    }
    pub fn bits(&mut self, count: u32) -> Option<u64> {
        if self.left() < count as usize {
            return None;
        }
        let mut value = 0u64;
        let mut have = 0;
        while have < count {
            let offset = (self.at & 7) as u32;
            let take = (8 - offset).min(count - have);
            let part = u64::from(self.bytes[self.at >> 3] >> offset) & ((1 << take) - 1);
            value |= part << have;
            have += take;
            self.at += take as usize;
        }
        Some(value)
    }
    pub fn uint(&mut self) -> Option<u64> {
        match self.bits(2)? {
            0 => self.bits(4),
            1 => self.bits(8),
            2 => self.bits(16),
            _ if !self.bit()? => self.bits(31),
            _ => self.bits(64),
        }
    }
    pub fn int(&mut self) -> Option<i64> {
        let value = self.uint()?;
        Some((value >> 1) as i64 ^ -((value & 1) as i64))
    }
    pub fn f32(&mut self) -> Option<f32> {
        Some(f32::from_bits(self.bits(32)? as u32))
    }
    pub fn f64(&mut self) -> Option<f64> {
        Some(f64::from_bits(self.bits(64)?))
    }
    pub fn bytes(&mut self) -> Option<Vec<u8>> {
        let count = usize::try_from(self.uint()?).ok()?;
        if count > self.left() / 8 {
            return None;
        }
        if self.at & 7 == 0 {
            let start = self.at >> 3;
            self.at += count * 8;
            return Some(self.bytes[start..start + count].to_vec());
        }
        (0..count)
            .map(|_| self.bits(8).map(|byte| byte as u8))
            .collect()
    }
    pub fn text(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_survive() {
        let numbers = [
            0,
            1,
            15,
            16,
            255,
            256,
            65535,
            65536,
            0x7fff_ffff,
            0x8000_0000,
            u64::MAX,
        ];
        let mut out = Writer::new();
        out.bit(true);
        for number in numbers {
            out.uint(number);
            out.int(number as i64);
            out.int(-(number as i64 >> 1));
        }
        out.text("Grüße");
        out.f64(-0.1);
        let bytes = out.finish();
        let mut from = Reader::new(&bytes);
        assert_eq!(from.bit(), Some(true));
        for number in numbers {
            assert_eq!(from.uint(), Some(number));
            assert_eq!(from.int(), Some(number as i64));
            assert_eq!(from.int(), Some(-(number as i64 >> 1)));
        }
        assert_eq!(from.text().as_deref(), Some("Grüße"));
        assert_eq!(from.f64(), Some(-0.1));
        assert_eq!(from.f64(), None);
    }

    #[test]
    fn appending_keeps_the_bits() {
        let mut inner = Writer::new();
        inner.bits(5, 3);
        inner.text("abc");
        let mut out = Writer::new();
        out.bits(1, 2);
        out.append(&inner);
        out.uint(77);
        let bytes = out.finish();
        let mut from = Reader::new(&bytes);
        assert_eq!(from.bits(2), Some(1));
        assert_eq!(from.bits(3), Some(5));
        assert_eq!(from.text().as_deref(), Some("abc"));
        assert_eq!(from.uint(), Some(77));
    }
}
