use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::engine::Selection;
use crate::model::{Exceeded, LimitKind};
use crate::topology::ComponentId;

use super::{write_obj, Output};

static NONCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug)]
pub struct Delivery {
    pub files: usize,
    pub faces: usize,
    pub bytes: u64,
}

struct Stage {
    folder: PathBuf,
    published: bool,
}

impl Stage {
    fn start(destination: &Path) -> io::Result<Self> {
        let parent = parent_of(destination);
        for _ in 0..64 {
            let index = NONCE.fetch_add(1, Ordering::Relaxed);
            let folder = parent.join(format!(".meshblot-partition-{}-{index}", std::process::id()));
            match fs::create_dir(&folder) {
                Ok(()) => return Ok(Self { folder, published: false }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "partition staging namespace is occupied"))
    }

    fn publish(mut self, destination: &Path) -> io::Result<()> {
        require_new(destination)?;
        fs::rename(&self.folder, destination)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }
}

fn parent_of(path: &Path) -> &Path {
    path.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

fn require_new(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(io::ErrorKind::AlreadyExists, "partition destination already exists")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

struct Claim(PathBuf);

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

fn claim(path: &Path) -> io::Result<Claim> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "partition destination must name a directory")
    })?;
    let mut marker = name.to_os_string();
    marker.push(".meshblot-reservation");
    let marker = parent_of(path).join(marker);
    fs::create_dir(&marker)?;
    Ok(Claim(marker))
}

struct Entry {
    component: ComponentId,
    filename: String,
    bytes: u64,
    faces: usize,
}

pub fn partition(selection: &Selection<'_>, destination: &Path, budget: u64) -> io::Result<Delivery> {
    require_new(destination)?;
    let _claim = claim(destination)?;
    let stage = Stage::start(destination)?;
    let mut entries = Vec::with_capacity(selection.components.len());
    let mut bytes = 0;
    for &component in &selection.components {
        let part = selection.component_selection(component);
        let entry = stage_component(&stage, component, &part, budget - bytes)?;
        bytes += entry.bytes;
        entries.push(entry);
    }
    bytes += stage_index(&stage, &entries, selection, budget - bytes)?;
    Exceeded::check(LimitKind::OutputBytes, budget, bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::Other, error))?;
    stage.publish(destination)?;
    Ok(Delivery {
        files: entries.len() + 1,
        faces: entries.iter().map(|entry| entry.faces).sum(),
        bytes,
    })
}

fn stage_component(
    stage: &Stage,
    component: ComponentId,
    part: &Selection<'_>,
    budget: u64,
) -> io::Result<Entry> {
    let root = component.0;
    let filename = format!("component-{}-{}.obj", root.piece, root.label);
    let file = File::create(stage.folder.join(&filename))?;
    let mut output = Output::new(BufWriter::new(&file), budget);
    write_obj(&mut output, part)?;
    let bytes = output.finish()?;
    file.sync_all()?;
    Ok(Entry { component, filename, bytes, faces: part.faces.len() })
}

fn stage_index(
    stage: &Stage,
    entries: &[Entry],
    selection: &Selection<'_>,
    budget: u64,
) -> io::Result<u64> {
    let file = File::create(stage.folder.join("index.tsv"))?;
    let mut output = Output::new(BufWriter::new(&file), budget);
    output.line(format_args!(
        "partition\tv1\t{}\tcomponents={}\tfaces={}",
        if selection.source.partial() { "partial" } else { "valid" }, entries.len(), selection.faces.len(),
    ))?;
    for entry in entries {
        output.line(format_args!(
            "component\t{}\t{}\tfaces={}\tbytes={}",
            entry.component.0, entry.filename, entry.faces, entry.bytes,
        ))?;
    }
    let bytes = output.finish()?;
    file.sync_all()?;
    Ok(bytes)
}
