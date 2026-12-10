use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::geometry::triangle_normal;
use crate::model::{
    Code, EdgeKey, Exceeded, FaceKey, HalfEdge, Issue, Limits, Piece, PieceId, ResolvedFace,
    RootVertex, Source, Subject, VertexValue,
};

use super::aliases::{Fault, Resolutions};
use super::incidence::Evidence;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Proof {
    Local {
        left_face: Source,
        right_face: Source,
    },
    Seam {
        left_row: Source,
        right_row: Source,
    },
}

impl Proof {
    pub const fn cross_piece(self) -> bool {
        matches!(self, Self::Seam { .. })
    }

    pub const fn locations(self) -> [Source; 2] {
        match self {
            Self::Local { left_face, right_face } => [left_face, right_face],
            Self::Seam { left_row, right_row } => [left_row, right_row],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Adjacency {
    pub edge: EdgeKey,
    pub left: HalfEdge,
    pub right: HalfEdge,
    pub proof: Proof,
}

#[derive(Debug)]
pub struct Topology {
    pub faces: BTreeMap<FaceKey, ResolvedFace>,
    pub edges: Vec<Adjacency>,
    pub rejected: BTreeSet<PieceId>,
    pub issues: Vec<Issue>,
    pub alias_steps: usize,
    pub checked_edges: usize,
}

pub fn inspect_topology(
    pieces: &[&Piece],
    initially_rejected: BTreeSet<PieceId>,
    limits: Limits,
) -> Result<Topology, Exceeded> {
    let resolutions = Resolutions::resolve(pieces, limits.dependency_steps)?;
    let mut issues = resolutions.problems(pieces);
    for piece in pieces {
        if !piece.placement.valid() {
            issues.push(Issue::new(
                Code::Placement,
                Subject::Piece(piece.id),
                piece.source,
                "piece coordinate system reuses an axis or has an invalid origin",
            ));
        }
    }
    let faces = resolve_faces(pieces, &resolutions, &mut issues);
    let incidence = Evidence::from_faces(faces.values());
    let checked_edges = incidence.side_count();
    let seams = pieces
        .iter()
        .flat_map(|piece| &piece.seams)
        .map(|seam| (seam.edge, *seam))
        .collect();
    let mut edges = incidence.verify(&seams, &mut issues);

    let mut rejected = initially_rejected;
    rejected.extend(issues.iter().filter_map(|issue| issue.subject.piece()));
    let reverse = collect_dependencies(pieces);
    propagate(rejected.clone(), &mut rejected, &reverse, &mut issues);
    let mut faces = faces;
    faces.retain(|key, _| !rejected.contains(&key.piece));
    edges.retain(|edge| faces.contains_key(&edge.left.face) && faces.contains_key(&edge.right.face));
    issues.sort();
    issues.dedup();
    Ok(Topology {
        faces,
        edges,
        rejected,
        issues,
        alias_steps: resolutions.steps,
        checked_edges,
    })
}

fn resolve_faces(
    pieces: &[&Piece],
    resolutions: &Resolutions,
    issues: &mut Vec<Issue>,
) -> BTreeMap<FaceKey, ResolvedFace> {
    let mut faces = BTreeMap::new();
    for face in pieces.iter().flat_map(|piece| &piece.faces).copied() {
        let corners = face.corners();
        let records = corners.map(|corner| resolutions.get(corner));
        let [Ok(first), Ok(second), Ok(third)] = records else {
            for (corner, record) in corners.into_iter().zip(records) {
                if let Err(fault) = record {
                    let mut issue = match fault {
                        Fault::Placement(_) => Issue::new(
                            Code::Placement,
                            Subject::Face(face.key),
                            face.source,
                            format!("face corner {corner} has no deliverable position"),
                        ),
                        _ => Issue::new(
                            Code::MissingVertex,
                            Subject::Face(face.key),
                            face.source,
                            format!("face corner {corner} has no resolved owner"),
                        ),
                    };
                    if let Fault::Cycle(_, source) = fault {
                        issue.related = Some(source);
                    }
                    issues.push(issue);
                }
            }
            continue;
        };
        let roots: [RootVertex; 3] = [first, second, third];
        let own = ResolvedFace { face, roots };
        if triangle_normal(own.points()) == [0; 3] {
            issues.push(Issue::new(
                Code::Degenerate,
                Subject::Face(face.key),
                face.source,
                "face has zero area after alias resolution",
            ));
            continue;
        }
        faces.insert(face.key, own);
    }
    faces
}

type Reverse = BTreeMap<PieceId, BTreeMap<PieceId, Source>>;

fn collect_dependencies(pieces: &[&Piece]) -> Reverse {
    let mut reverse = Reverse::new();
    for piece in pieces {
        for vertex in &piece.vertices {
            if let VertexValue::Alias(target) = vertex.value {
                add_dependency(&mut reverse, piece.id, target.piece, vertex.source);
            }
        }
        for seam in &piece.seams {
            add_dependency(&mut reverse, piece.id, seam.target.face.piece, seam.source);
        }
    }
    reverse
}

fn add_dependency(reverse: &mut Reverse, dependent: PieceId, dependency: PieceId, at: Source) {
    if dependency != dependent {
        let previous = reverse.entry(dependency).or_default().entry(dependent).or_insert(at);
        *previous = (*previous).min(at);
    }
}

fn propagate(seeds: BTreeSet<PieceId>, rejected: &mut BTreeSet<PieceId>, reverse: &Reverse, issues: &mut Vec<Issue>) {
    let mut queue = VecDeque::from_iter(seeds);
    while let Some(bad) = queue.pop_front() {
        let Some(incoming) = reverse.get(&bad) else {
            continue;
        };
        for (&dependent, &source) in incoming {
            if rejected.insert(dependent) {
                issues.push(Issue::new(
                    Code::Dependency,
                    Subject::Piece(dependent),
                    source,
                    format!("depends on rejected piece {bad}"),
                ));
                queue.push_back(dependent);
            }
        }
    }
}
