use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};

use crate::model::{Exceeded, Issue, LimitKind, Limits, Source, Work};

#[derive(Debug)]
pub enum ReadError {
    Io {
        at: Option<Source>,
        error: io::Error,
    },
    Format(Issue),
    Limit(Exceeded),
}

impl fmt::Display for ReadError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { at: Some(source), error } => write!(out, "read at {source}: {error}"),
            Self::Io { at: None, error } => write!(out, "open input: {error}"),
            Self::Format(issue) => fmt::Display::fmt(issue, out),
            Self::Limit(error) => fmt::Display::fmt(error, out),
        }
    }
}

impl std::error::Error for ReadError {}

impl From<Exceeded> for ReadError {
    fn from(value: Exceeded) -> Self {
        Self::Limit(value)
    }
}

pub struct Reader<R> {
    inner: R,
    length: u64,
    limits: Limits,
    work: Work,
}

impl<R: Read + Seek> Reader<R> {
    pub fn open(mut inner: R, limits: Limits) -> Result<Self, ReadError> {
        let length = inner
            .seek(SeekFrom::End(0))
            .map_err(|error| ReadError::Io { at: None, error })?;
        Exceeded::check(LimitKind::ArchiveBytes, limits.archive_bytes, length)?;
        Ok(Self {
            inner,
            length,
            limits,
            work: Work::default(),
        })
    }

    pub fn length(&self) -> u64 {
        self.length
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    pub fn span(&mut self, source: Source) -> Result<Vec<u8>, ReadError> {
        let reject = |kind, message| ReadError::Io {
            at: Some(source),
            error: io::Error::new(kind, message),
        };
        if !source.end().is_some_and(|end| end <= self.length) {
            return Err(reject(io::ErrorKind::UnexpectedEof, "span ends outside the input"));
        }

        let length = usize::try_from(source.length)
            .map_err(|_| reject(io::ErrorKind::InvalidData, "span does not fit address space"))?;
        let requested = self.work.bytes_read.saturating_add(source.length);
        Exceeded::check(LimitKind::ReadBytes, self.limits.read_bytes, requested)?;

        let mut bytes = vec![0; length];
        self.inner.seek(SeekFrom::Start(source.offset)).map_err(|error| ReadError::Io {
            at: Some(source),
            error,
        })?;
        self.work.read_ops += 1;
        let mut loaded = 0;
        while loaded < length {
            match self.inner.read(&mut bytes[loaded..]) {
                Ok(0) => return Err(reject(io::ErrorKind::UnexpectedEof, "archive ended during read")),
                Ok(count) => {
                    loaded += count;
                    self.work.bytes_read += count as u64;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(ReadError::Io { at: Some(source), error }),
            }
        }
        Ok(bytes)
    }

    pub fn add_piece(&mut self, rows: usize) {
        self.work.decoded_pieces += 1;
        self.work.decoded_rows += rows;
    }

    pub fn work(&self) -> Work {
        self.work
    }
}
