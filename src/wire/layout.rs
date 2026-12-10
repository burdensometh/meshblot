use crate::model::{Code, Issue, Source, Subject};

use super::bytes::{Bytes, Window};
use super::ReadError;

pub const MAGIC: &[u8; 8] = b"MBLOT1\r\n";
pub const PIECE_MAGIC: &[u8; 4] = b"MBP1";
pub const VERSION: u16 = 1;
pub const HEADER: usize = 48;
pub const ENTRY: usize = 64;
pub const PIECE_HEADER: usize = 32;
pub const PLACEMENT: usize = 16;
pub const VERTEX: usize = 24;
pub const FACE: usize = 24;
pub const SEAM: usize = 24;
pub const HAS_BOUNDS: u32 = 1;
pub const HAS_PLACEMENT: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub struct Header {
    pub declared_bytes: u64,
    pub count: usize,
    pub directory_crc: u32,
}

impl Header {
    pub fn read(bytes: &[u8]) -> Result<Self, ReadError> {
        let mut window = Window::new(bytes, 0);
        Self::decode(&mut window).ok_or_else(|| {
            ReadError::Format(Issue::new(
                Code::Header,
                Subject::Archive,
                Source::new(0, bytes.len() as u64),
                "invalid magic, version, header size or reserved fields",
            ))
        })
    }

    fn decode(window: &mut Window<'_>) -> Option<Self> {
        if window.take(8)? != MAGIC
            || window.u16()? != VERSION
            || usize::from(window.u16()?) != HEADER
            || usize::from(window.u16()?) != ENTRY
        {
            return None;
        }
        window.zero(2)?;
        let declared_bytes = window.u64()?;
        if window.u64()? != HEADER as u64 {
            return None;
        }
        let count = usize::try_from(window.u32()?).ok()?;
        let directory_crc = window.u32()?;
        window.zero(8)?;
        Some(Self {
            declared_bytes,
            count,
            directory_crc,
        })
    }

    pub fn write(self, bytes: &mut Bytes) {
        bytes.add(MAGIC);
        bytes.u16(VERSION);
        bytes.u16(HEADER as u16);
        bytes.u16(ENTRY as u16);
        bytes.zero(2);
        bytes.u64(self.declared_bytes);
        bytes.u64(HEADER as u64);
        bytes.u32(self.count as u32);
        bytes.u32(self.directory_crc);
        bytes.zero(8);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Counts {
    pub vertices: usize,
    pub faces: usize,
    pub seams: usize,
}

impl Counts {
    pub fn new(vertices: usize, faces: usize, seams: usize) -> Self {
        Self {
            vertices,
            faces,
            seams,
        }
    }

    pub fn decode(window: &mut Window<'_>) -> Option<Self> {
        Some(Self::new(
            usize::try_from(window.u32()?).ok()?,
            usize::try_from(window.u32()?).ok()?,
            usize::try_from(window.u32()?).ok()?,
        ))
    }

    pub fn write(self, bytes: &mut Bytes) {
        bytes.u32(self.vertices as u32);
        bytes.u32(self.faces as u32);
        bytes.u32(self.seams as u32);
    }

    pub fn total(self) -> Option<usize> {
        self.vertices.checked_add(self.faces)?.checked_add(self.seams)
    }

    pub fn length(self, placement: bool) -> Option<usize> {
        PIECE_HEADER
            .checked_add(if placement { PLACEMENT } else { 0 })?
            .checked_add(self.vertices.checked_mul(VERTEX)?)?
            .checked_add(self.faces.checked_mul(FACE)?)?
            .checked_add(self.seams.checked_mul(SEAM)?)
    }
}
