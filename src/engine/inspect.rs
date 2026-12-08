use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek};

use crate::geometry::{MeshMeasures, SpatialIndex};
use crate::model::{
    Bounds, Code, FaceKey, Issue, Limits, PieceId, Source, Subject, Vertex, VertexKey, Work,
};
use crate::topology::{inspect_topology, Components, Topology};
use crate::wire::{read_archive, ReadError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PieceState {
    Unreadable,
    Rejected,
    Valid,
}

impl PieceState {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::Rejected => "rejected",
            Self::Valid => "valid",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PieceSummary {
    pub id: PieceId,
    pub state: PieceState,
    pub directory: Source,
    pub payload: Source,
    pub rows: usize,
    pub vertices: usize,
    pub faces: usize,
    pub seams: usize,
    pub accepted_faces: usize,
    pub owned_bounds: Option<Bounds>,
    pub face_bounds: Option<Bounds>,
}

#[derive(Debug)]
pub struct Inspection {
    pub pieces: Vec<PieceSummary>,
    pub topology: Topology,
    pub components: Components,
    pub issues: Vec<Issue>,
    pub work: Work,
    pub archive_bytes: u64,
    pub data_start: u64,
    pub(crate) vertices: BTreeMap<VertexKey, Vertex>,
    pub(crate) spatial: SpatialIndex,
    pub(crate) outgoing: BTreeMap<FaceKey, Vec<usize>>,
}

impl Inspection {
    pub fn partial(&self) -> bool {
        !self.issues.is_empty()
    }

    pub fn summaries(&self, piece: PieceId) -> impl Iterator<Item = &PieceSummary> {
        self.pieces.iter().filter(move |summary| summary.id == piece)
    }

    pub fn measures(&self) -> MeshMeasures {
        MeshMeasures::calculate(self.topology.faces.values())
    }

    pub fn contains_face(&self, key: FaceKey) -> bool {
        self.topology.faces.contains_key(&key)
    }

    /// The classification of a piece if the directory names it. `None` means the
    /// archive has no entry for that identity, so its absence is a real deletion
    /// rather than missing evidence.
    pub fn piece_state(&self, piece: PieceId) -> Option<PieceState> {
        self.pieces.iter().find(|summary| summary.id == piece).map(|summary| summary.state)
    }

    /// Byte spans that caused this piece to be rejected or left unreadable, in
    /// stable order. The subject of each issue points at the piece itself, so a
    /// rejection propagated from a neighbor still names the alias or seam row
    /// that carried the dependency.
    pub fn piece_issues(&self, piece: PieceId) -> impl Iterator<Item = &Issue> {
        self.issues.iter().filter(move |issue| issue.subject.piece() == Some(piece))
    }
}

pub fn inspect<R: Read + Seek>(input: R, limits: Limits) -> Result<Inspection, ReadError> {
    let archive = read_archive(input, limits)?;
    let mut initially_rejected = BTreeSet::new();
    let mut issues = Vec::new();
    if archive.directory.archive_length < archive.directory.declared_length {
        let at = archive.directory.archive_length;
        issues.push(Issue::new(
            Code::PieceSpan,
            Subject::Archive,
            Source::new(at, archive.directory.declared_length - at),
            "archive ends before the declared end of data",
        ));
    }
    for row in &archive.pieces {
        if row.decoded.is_none() {
            initially_rejected.insert(row.entry.id);
        }
        issues.extend_from_slice(&row.issues);
    }
    let decoded: Vec<_> = archive.pieces.iter().filter_map(|row| row.decoded.as_ref()).collect();
    let topology = inspect_topology(&decoded, initially_rejected, limits)?;
    issues.extend_from_slice(&topology.issues);
    issues.sort();
    issues.dedup();

    let mut valid_bounds: BTreeMap<PieceId, (usize, Bounds)> = BTreeMap::new();
    for (key, face) in &topology.faces {
        let face_bounds = face.bounds();
        let (count, bounds) = valid_bounds.entry(key.piece).or_insert((0, face_bounds));
        *count += 1;
        *bounds = bounds.union(face_bounds);
    }

    let summaries = archive.pieces.iter().map(|row| {
        let entry = &row.entry;
        let summary = valid_bounds.get(&entry.id);
        let state = match row.decoded.as_ref() {
            None => PieceState::Unreadable,
            Some(_) if topology.rejected.contains(&entry.id) => PieceState::Rejected,
            Some(_) => PieceState::Valid,
        };

        PieceSummary {
            id: entry.id,
            state,
            directory: entry.directory_source,
            payload: entry.payload,
            rows: entry.rows,
            vertices: row.decoded.as_ref().map_or(0, |piece| piece.vertices.len()),
            faces: row.decoded.as_ref().map_or(0, |piece| piece.faces.len()),
            seams: row.decoded.as_ref().map_or(0, |piece| piece.seams.len()),
            accepted_faces: summary.map_or(0, |entry| entry.0),
            owned_bounds: entry.owned_bounds,
            face_bounds: summary.map(|entry| entry.1),
        }
    }).collect();

    let vertices = decoded
        .iter()
        .flat_map(|piece| piece.vertices.iter().copied().map(|vertex| (vertex.key, vertex)))
        .collect();
    let components = Components::build(&topology.faces, &topology.edges);
    let spatial = SpatialIndex::build(topology.faces.values());
    let mut outgoing: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (index, edge) in topology.edges.iter().enumerate() {
        outgoing.entry(edge.left.face).or_default().push(index);
    }
    let work = Work {
        alias_steps: topology.alias_steps,
        checked_edges: topology.checked_edges,
        ..archive.work
    };

    Ok(Inspection {
        pieces: summaries,
        topology,
        components,
        issues,
        work,
        archive_bytes: archive.directory.archive_length,
        data_start: archive.directory.data_start,
        vertices,
        spatial,
        outgoing,
    })
}
