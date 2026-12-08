//! Face-level prevalidation.
//!
//! The baseline topology phase isolates whole pieces: one fault anywhere in a
//! piece withholds every face of that piece.  Preflight refines the verdict to
//! the face and the independently certifiable surface (connected component of
//! certified adjacency) while keeping the hard rule that a piece whose record
//! boundaries cannot be confirmed is rejected as a whole.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::model::{
    Code, Face, FaceKey, Issue, Piece, PieceId, ResolvedFace, Source, Subject, Vertex, VertexKey,
    VertexValue,
};

use super::validate::Adjacency;

/// Why a particular face is withheld by prevalidation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RejectReason {
    /// An edge proof is missing or inconsistent: no reciprocal cross-piece
    /// witness, wrong endpoint orientation, a non-manifold pair or an
    /// unavailable neighbor record.
    BadEdge,
    /// A face corner cannot be resolved to an owned point (missing alias
    /// target or an alias cycle).
    DanglingVertex,
    /// The face consumes a record belonging to a piece that prevalidation
    /// rejected (an alias chain or an explicit seam reaches a bad shard).
    BadDependency,
    /// The triangle has zero area after resolution.
    Degenerate,
}

impl RejectReason {
    pub const fn code(self) -> &'static str {
        match self {
            Self::BadEdge => "bad-edge",
            Self::DanglingVertex => "dangling-vertex",
            Self::BadDependency => "bad-dependency",
            Self::Degenerate => "degenerate",
        }
    }

    /// Maps a topology issue code to the face rejection class it grounds.
    pub const fn for_code(code: Code) -> Option<Self> {
        match code {
            Code::MissingSeam
            | Code::SeamPair
            | Code::SeamDirection
            | Code::NonManifold
            | Code::MissingFace => Some(Self::BadEdge),
            Code::MissingVertex | Code::AliasCycle => Some(Self::DanglingVertex),
            Code::Degenerate => Some(Self::Degenerate),
            Code::Dependency => Some(Self::BadDependency),
            _ => None,
        }
    }

    /// Reporting priority when one face carries several faults.
    pub const fn rank(self) -> u8 {
        match self {
            Self::BadEdge => 0,
            Self::DanglingVertex => 1,
            Self::Degenerate => 2,
            Self::BadDependency => 3,
        }
    }
}

/// Three-way prevalidation verdict for a delivery scope or the whole archive.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum Verdict {
    /// Every face in scope passed prevalidation.
    #[default]
    Usable,
    /// Some faces/surfaces pass while other faces are rejected.
    Partial,
    /// Nothing can be delivered: record boundaries are unconfirmable or every
    /// declared face is rejected.
    Unreadable,
}

impl Verdict {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Usable => "usable",
            Self::Partial => "partial",
            Self::Unreadable => "unreadable",
        }
    }
}

/// Per-piece verdict.  Decoded pieces with only some rejected faces are
/// `Partial`; a decoded piece whose every face is rejected is `Rejected`; a
/// piece that could not be decoded with confirmed boundaries is `Unreadable`.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum PieceVerdict {
    #[default]
    Usable,
    Partial,
    Rejected,
    Unreadable,
}

impl PieceVerdict {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Usable => "usable",
            Self::Partial => "partial",
            Self::Rejected => "rejected",
            Self::Unreadable => "unreadable",
        }
    }
}

/// One rejected face, addressed by its original face identity and the physical
/// source span of its face record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RejectedFace {
    pub key: FaceKey,
    pub source: Source,
    pub reason: RejectReason,
    pub codes: Vec<Code>,
    pub detail: String,
}

/// Verdict and counts for a single piece (shard).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PiecePreflight {
    pub piece: PieceId,
    pub verdict: PieceVerdict,
    pub boundary_confirmed: bool,
    pub declared_faces: usize,
    pub accepted_faces: usize,
    pub rejected_faces: usize,
    pub reasons: BTreeSet<RejectReason>,
    pub codes: BTreeSet<Code>,
}

/// A surface: one connected component of faces joined by certified adjacency
/// after quarantining rejected faces.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Surface {
    /// Identity of the smallest member face; used for the delivery file name.
    pub id: FaceKey,
    pub members: Vec<FaceKey>,
    pub pieces: BTreeSet<PieceId>,
    pub interior_edges: usize,
    pub cross_edges: usize,
}

/// A piece-level dependency propagation edge discovered by the topology phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DependencyLink {
    pub dependent: PieceId,
    pub bad: PieceId,
    pub source: Source,
}

/// The complete face-level prevalidation result for one archive inspection.
#[derive(Clone, Debug, Default)]
pub struct Preflight {
    pub verdict: Verdict,
    pub pieces: BTreeMap<PieceId, PiecePreflight>,
    pub rejected: BTreeMap<FaceKey, RejectedFace>,
    pub accepted: BTreeMap<FaceKey, ResolvedFace>,
    pub surfaces: Vec<Surface>,
    /// Every certified adjacency among resolved faces, including edges that
    /// touch quarantined faces; delivery filters to emitted faces.
    pub edges: Vec<Adjacency>,
    /// Pieces whose records could not be decoded with confirmed boundaries.
    pub unreadable: BTreeSet<PieceId>,
}

impl Preflight {
    pub fn piece(&self, piece: PieceId) -> Option<&PiecePreflight> {
        self.pieces.get(&piece)
    }

    pub fn is_accepted(&self, face: FaceKey) -> bool {
        self.accepted.contains_key(&face)
    }
}

#[derive(Clone, Debug)]
struct Hit {
    reason: RejectReason,
    code: Code,
    detail: String,
}

/// Build the face-level preflight from the topology phase's full analysis.
pub fn assess(
    pieces: &[&Piece],
    unreadable: &BTreeSet<PieceId>,
    resolved: &BTreeMap<FaceKey, ResolvedFace>,
    edges: &[Adjacency],
    issues: &[Issue],
    links: &[DependencyLink],
) -> Preflight {
    let vertices: BTreeMap<VertexKey, &Vertex> = pieces
        .iter()
        .flat_map(|piece| piece.vertices.iter().map(|vertex| (vertex.key, vertex)))
        .collect();
    let mut declared: BTreeMap<FaceKey, &Face> = BTreeMap::new();
    for piece in pieces {
        for face in &piece.faces {
            declared.insert(face.key, face);
        }
    }

    let mut hits: BTreeMap<FaceKey, Vec<Hit>> = BTreeMap::new();
    let record = |hits: &mut BTreeMap<FaceKey, Vec<Hit>>, key: FaceKey, hit: Hit| {
        hits.entry(key).or_default().push(hit);
    };

    // Direct faults: map every topology issue onto the face record(s) that own
    // the failing edge, corner or vertex.
    for issue in issues {
        let Some(reason) = RejectReason::for_code(issue.code) else {
            continue;
        };
        let mut targets = Vec::new();
        match &issue.subject {
            Subject::Face(key) => targets.push(*key),
            Subject::Edge(half) => targets.push(half.face),
            Subject::Vertex(key) => {
                for face in declared.values() {
                    if face.key.piece == key.piece && face.labels.contains(&key.label) {
                        targets.push(face.key);
                    }
                }
            }
            Subject::Piece(_) | Subject::Archive => {}
        }
        for key in targets {
            record(
                &mut hits,
                key,
                Hit {
                    reason,
                    code: issue.code,
                    detail: issue.detail.clone(),
                },
            );
        }
    }

    // Piece dependency propagation, narrowed to the exact faces whose alias
    // chains or seam declarations reach the rejected shard.
    for link in links {
        let Some(piece) = pieces.iter().find(|piece| piece.id == link.dependent) else {
            continue;
        };
        for face in &piece.faces {
            if face_uses_piece(face, piece, link.bad, &vertices) {
                record(
                    &mut hits,
                    face.key,
                    Hit {
                        reason: RejectReason::BadDependency,
                        code: Code::Dependency,
                        detail: format!(
                            "face depends on rejected piece {} through record at {}",
                            link.bad, link.source
                        ),
                    },
                );
            }
        }
    }

    let mut rejected: BTreeMap<FaceKey, RejectedFace> = BTreeMap::new();
    for (key, face_hits) in hits {
        let Some(face) = declared.get(&key) else {
            continue;
        };
        let primary = face_hits
            .iter()
            .min_by_key(|hit| hit.reason.rank())
            .expect("a face always has at least one hit");
        let mut codes: Vec<Code> = face_hits.iter().map(|hit| hit.code).collect();
        codes.sort();
        codes.dedup();
        rejected.insert(
            key,
            RejectedFace {
                key,
                source: face.source,
                reason: primary.reason,
                codes,
                detail: primary.detail.clone(),
            },
        );
    }

    let mut accepted: BTreeMap<FaceKey, ResolvedFace> = BTreeMap::new();
    for (key, resolved_face) in resolved {
        if !rejected.contains_key(key) {
            accepted.insert(*key, *resolved_face);
        }
    }

    let surfaces = build_surfaces(&accepted, edges);

    let mut piece_rows: BTreeMap<PieceId, PiecePreflight> = BTreeMap::new();
    for piece in pieces {
        let mut row = PiecePreflight {
            piece: piece.id,
            verdict: PieceVerdict::Usable,
            boundary_confirmed: true,
            declared_faces: piece.faces.len(),
            accepted_faces: 0,
            rejected_faces: 0,
            reasons: BTreeSet::new(),
            codes: BTreeSet::new(),
        };
        for rejected_face in rejected.values() {
            if rejected_face.key.piece != piece.id {
                continue;
            }
            row.rejected_faces += 1;
            row.reasons.insert(rejected_face.reason);
            for code in &rejected_face.codes {
                row.codes.insert(*code);
            }
        }
        row.accepted_faces = row.declared_faces - row.rejected_faces;
        row.verdict = if row.rejected_faces == 0 {
            PieceVerdict::Usable
        } else if row.accepted_faces > 0 {
            PieceVerdict::Partial
        } else {
            PieceVerdict::Rejected
        };
        piece_rows.insert(piece.id, row);
    }
    for id in unreadable {
        piece_rows.entry(*id).or_insert_with(|| PiecePreflight {
            piece: *id,
            verdict: PieceVerdict::Unreadable,
            boundary_confirmed: false,
            declared_faces: 0,
            accepted_faces: 0,
            rejected_faces: 0,
            reasons: BTreeSet::new(),
            codes: BTreeSet::new(),
        });
    }

    let verdict = if accepted.is_empty() && (!rejected.is_empty() || !unreadable.is_empty()) {
        Verdict::Unreadable
    } else if !rejected.is_empty() || !unreadable.is_empty() {
        Verdict::Partial
    } else {
        Verdict::Usable
    };

    Preflight {
        verdict,
        pieces: piece_rows,
        rejected,
        accepted,
        surfaces,
        edges: edges.to_vec(),
        unreadable: unreadable.clone(),
    }
}

fn build_surfaces(
    accepted: &BTreeMap<FaceKey, ResolvedFace>,
    edges: &[Adjacency],
) -> Vec<Surface> {
    let mut graph: BTreeMap<FaceKey, BTreeSet<FaceKey>> = BTreeMap::new();
    for key in accepted.keys() {
        graph.entry(*key).or_default();
    }
    for edge in edges {
        if accepted.contains_key(&edge.left.face) && accepted.contains_key(&edge.right.face) {
            graph.entry(edge.left.face).or_default().insert(edge.right.face);
            graph.entry(edge.right.face).or_default().insert(edge.left.face);
        }
    }

    let mut visited: BTreeSet<FaceKey> = BTreeSet::new();
    let mut surfaces = Vec::new();
    for seed in accepted.keys().copied() {
        if !visited.insert(seed) {
            continue;
        }
        let mut members = Vec::new();
        let mut queue = VecDeque::from([seed]);
        while let Some(face) = queue.pop_front() {
            members.push(face);
            if let Some(neighbors) = graph.get(&face) {
                for neighbor in neighbors.iter().copied() {
                    if visited.insert(neighbor) {
                        queue.push_back(neighbor);
                    }
                }
            }
        }
        members.sort_unstable();
        let id = members[0];
        let member_set: BTreeSet<FaceKey> = members.iter().copied().collect();
        let mut pieces = BTreeSet::new();
        let mut interior_edges = 0usize;
        let mut cross_edges = 0usize;
        for member in &members {
            pieces.insert(member.piece);
        }
        for edge in edges {
            if member_set.contains(&edge.left.face) && member_set.contains(&edge.right.face) {
                interior_edges += 1;
                cross_edges += usize::from(edge.proof.cross_piece());
            }
        }
        surfaces.push(Surface {
            id,
            members,
            pieces,
            interior_edges,
            cross_edges,
        });
    }
    surfaces.sort_by_key(|surface| surface.id);
    surfaces
}

/// True when one of the face's three local corner chains or one of its seam
/// declarations references a record owned by `target` piece.
fn face_uses_piece(
    face: &Face,
    piece: &Piece,
    target: PieceId,
    vertices: &BTreeMap<VertexKey, &Vertex>,
) -> bool {
    if piece.seams.iter().any(|seam| {
        seam.edge.face == face.key && seam.target.face.piece == target
    }) {
        return true;
    }
    face.labels.iter().any(|label| {
        let mut current = VertexKey::new(piece.id, *label);
        let mut seen = BTreeSet::new();
        loop {
            if current.piece == target {
                return true;
            }
            if !seen.insert(current) {
                return false;
            }
            let Some(vertex) = vertices.get(&current).copied() else {
                return false;
            };
            match vertex.value {
                VertexValue::Owned(_) => return false,
                VertexValue::Alias(next) => current = next,
            }
        }
    })
}
