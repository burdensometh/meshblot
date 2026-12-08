use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::engine::{Expansion, Inspection, Selector, Selection};
use crate::model::{Exceeded, LimitKind, ResolvedFace};
use crate::topology::{ComponentId, PreflightVerdict};

use super::{write_obj, write_obj_faces, write_preflight, Output};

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

#[derive(Clone, Copy, Debug)]
pub struct PartitionReport {
    pub files: usize,
    pub faces: usize,
    pub bytes: u64,
    pub status: PreflightVerdict,
    pub surfaces: usize,
    pub rejected_faces: usize,
    pub unreadable_pieces: usize,
}

struct PlannedSurface<'a> {
    id: crate::model::FaceKey,
    filename: String,
    faces: Vec<&'a ResolvedFace>,
    seeds: BTreeSet<crate::model::FaceKey>,
}

/// Stages a partition tree driven by face-level prevalidation: one OBJ per
/// independently verifiable surface containing only accepted faces, a
/// `preflight.tsv` report annotating every rejected face by original identity
/// and source position, and an `index.tsv` summary.  Pieces whose record
/// boundaries are unconfirmed contribute no faces.
pub fn partition_preflight(
    state: &Inspection,
    selector: &Selector,
    destination: &Path,
    budget: u64,
) -> io::Result<PartitionReport> {
    require_new(destination)?;
    let _claim = claim(destination)?;
    let stage = Stage::start(destination)?;
    let planned = plan_surfaces(state, selector);

    let mut entries = Vec::with_capacity(planned.len());
    let mut bytes = 0u64;
    for surface in &planned {
        let entry = stage_preflight_component(&stage, surface, state, budget - bytes)?;
        bytes += entry.bytes;
        entries.push(entry);
    }
    let report_bytes = stage_preflight_report(&stage, state, budget - bytes)?;
    bytes += report_bytes;
    let index_bytes = stage_preflight_index(&stage, state, &entries, budget - bytes)?;
    bytes += index_bytes;
    Exceeded::check(LimitKind::OutputBytes, budget, bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::Other, error))?;
    stage.publish(destination)?;

    let preflight = state.preflight();
    Ok(PartitionReport {
        files: entries.len() + 2,
        faces: entries.iter().map(|entry| entry.faces).sum(),
        bytes,
        status: preflight.verdict,
        surfaces: entries.len(),
        rejected_faces: preflight.rejected.len(),
        unreadable_pieces: preflight.unreadable.len(),
    })
}

fn plan_surfaces<'a>(state: &'a Inspection, selector: &Selector) -> Vec<PlannedSurface<'a>> {
    let preflight = state.preflight();
    let mut seed_keys = BTreeSet::new();
    for (key, face) in &preflight.accepted {
        if !selector.pieces.is_empty() && !selector.pieces.contains(&key.piece) {
            continue;
        }
        if !selector.groups.is_empty() && !selector.groups.contains(&face.face.group) {
            continue;
        }
        if let Some(region) = selector.region {
            if !region.overlaps(face.bounds()) {
                continue;
            }
        }
        seed_keys.insert(*key);
    }

    let mut planned = Vec::new();
    for surface in &preflight.surfaces {
        let surface_seeds: BTreeSet<_> = surface
            .members
            .iter()
            .copied()
            .filter(|key| seed_keys.contains(key))
            .collect();
        if surface_seeds.is_empty() {
            continue;
        }
        let emitted: BTreeSet<_> = match selector.expansion {
            Expansion::Connected => surface.members.iter().copied().collect(),
            Expansion::Seeds => surface_seeds.clone(),
        };
        let mut faces: Vec<&ResolvedFace> = emitted
            .iter()
            .map(|key| &preflight.accepted[key])
            .collect();
        faces.sort_by_key(|face| face.face.key);
        planned.push(PlannedSurface {
            id: surface.id,
            filename: format!("component-{}-{}.obj", surface.id.piece, surface.id.label),
            faces,
            seeds: surface_seeds,
        });
    }
    planned
}

fn stage_preflight_component(
    stage: &Stage,
    surface: &PlannedSurface<'_>,
    state: &Inspection,
    budget: u64,
) -> io::Result<Entry> {
    let file = File::create(stage.folder.join(&surface.filename))?;
    let mut output = Output::new(BufWriter::new(&file), budget);
    write_obj_faces(
        &mut output,
        &surface.faces,
        &state.preflight().edges,
        &surface.seeds,
        state.partial(),
    )?;
    let bytes = output.finish()?;
    file.sync_all()?;
    Ok(Entry {
        component: ComponentId(surface.id),
        filename: surface.filename.clone(),
        bytes,
        faces: surface.faces.len(),
    })
}

fn stage_preflight_report(
    stage: &Stage,
    state: &Inspection,
    budget: u64,
) -> io::Result<u64> {
    let file = File::create(stage.folder.join("preflight.tsv"))?;
    let mut output = Output::new(BufWriter::new(&file), budget);
    write_preflight(&mut output, state)?;
    let bytes = output.finish()?;
    file.sync_all()?;
    Ok(bytes)
}

fn stage_preflight_index(
    stage: &Stage,
    state: &Inspection,
    entries: &[Entry],
    budget: u64,
) -> io::Result<u64> {
    let preflight = state.preflight();
    let file = File::create(stage.folder.join("index.tsv"))?;
    let mut output = Output::new(BufWriter::new(&file), budget);
    output.line(format_args!(
        "partition\tv1\t{}\tcomponents={}\tfaces={}\trejected={}\tunreadable={}\tpreflight=preflight.tsv",
        preflight.verdict.code(),
        entries.len(),
        entries.iter().map(|entry| entry.faces).sum::<usize>(),
        preflight.rejected.len(),
        preflight.unreadable.len(),
    ))?;
    for entry in entries {
        output.line(format_args!(
            "component\t{}\t{}\tfaces={}\tbytes={}",
            entry.component.0, entry.filename, entry.faces, entry.bytes,
        ))?;
    }
    output.line(format_args!(
        "preflight\tpreflight.tsv\tstatus={}\trejected={}\tpies={}",
        preflight.verdict.code(),
        preflight.rejected.len(),
        preflight.pieces.len(),
    ))?;
    let bytes = output.finish()?;
    file.sync_all()?;
    Ok(bytes)
}
