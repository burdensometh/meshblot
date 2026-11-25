use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::Output;

static SERIAL: AtomicU64 = AtomicU64::new(0);

struct Temporary(Option<PathBuf>);

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn publish<F>(target: &Path, budget: u64, write: F) -> io::Result<u64>
where
    F: FnOnce(&mut Output<BufWriter<&File>>) -> io::Result<()>,
{
    let location = target
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "output must name a file"))?;
    let parent = target.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let (temporary_path, file) = allocate(parent, location)?;
    let mut temporary = Temporary(Some(temporary_path.to_owned()));

    let mut output = Output::new(BufWriter::new(&file), budget);
    write(&mut output)?;
    let written = output.finish()?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary_path, target)?;
    temporary.0 = None;
    Ok(written)
}

fn allocate(parent: &Path, name: &std::ffi::OsStr) -> io::Result<(PathBuf, File)> {
    for _ in 0..64 {
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let mut file_name = OsString::from(format!(".meshblot-{}-{serial}-", std::process::id()));
        file_name.push(name);
        file_name.push(".tmp");
        let path = parent.join(file_name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not reserve a sibling temporary output file",
    ))
}
