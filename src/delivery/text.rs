use std::fmt;
use std::io::{self, Write};

use crate::model::{Exceeded, LimitKind};

pub struct Output<W> {
    inner: W,
    written: u64,
    limit: u64,
}

impl<W: Write> Output<W> {
    pub fn new(inner: W, limit: u64) -> Self {
        Self {
            inner,
            written: 0,
            limit,
        }
    }

    pub fn bytes_written(&self) -> u64 {
        self.written
    }

    pub fn line(&mut self, arguments: fmt::Arguments<'_>) -> io::Result<()> {
        self.write_fmt(arguments)?;
        self.write_all(b"\n")
    }

    pub fn finish(mut self) -> io::Result<u64> {
        self.flush()?;
        Ok(self.written)
    }
}

impl<W: Write> Write for Output<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let observed = self.written.saturating_add(bytes.len() as u64);
        Exceeded::check(LimitKind::OutputBytes, self.limit, observed)
            .map_err(|error| io::Error::new(io::ErrorKind::Other, error))?;
        let written = self.inner.write(bytes)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
