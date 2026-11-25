use crate::model::Source;

pub struct Window<'a> {
    offset: u64,
    remaining: &'a [u8],
}

impl<'a> Window<'a> {
    pub fn new(remaining: &'a [u8], offset: u64) -> Self {
        Self { offset, remaining }
    }

    pub fn at(&self) -> u64 {
        self.offset
    }

    pub fn left(&self) -> usize {
        self.remaining.len()
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let bytes = self.remaining.get(..count)?;
        self.remaining = self.remaining.get(count..)?;
        self.offset = self.offset.checked_add(count as u64)?;
        Some(bytes)
    }

    pub fn row(&mut self, count: usize) -> Option<(Source, Self)> {
        let start = self.at();
        let bytes = self.take(count)?;
        Some((Source::new(start, count as u64), Self::new(bytes, start)))
    }

    pub fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    pub fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    pub fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    pub fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    pub fn zero(&mut self, count: usize) -> Option<()> {
        self.take(count)?.iter().all(|byte| *byte == 0).then_some(())
    }
}

#[derive(Default)]
pub struct Bytes(Vec<u8>);

impl Bytes {
    pub fn reserved(capacity: usize) -> Self {
        Self(Vec::with_capacity(capacity))
    }

    pub fn slice(&self) -> &[u8] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }

    pub fn add(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }

    pub fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    pub fn u16(&mut self, value: u16) {
        self.add(&value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.add(&value.to_le_bytes());
    }

    pub fn i32(&mut self, value: i32) {
        self.add(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.add(&value.to_le_bytes());
    }

    pub fn zero(&mut self, count: usize) {
        self.0.resize(self.0.len() + count, 0);
    }
}
