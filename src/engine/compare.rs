use std::collections::{BTreeMap, BTreeSet};

use crate::model::{FaceKey, HalfEdge, Point, PieceId, Source, VertexKey};
use crate::topology::{Adjacency, Proof};

use super::{PieceState, Selection};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Change {
    Added,
    Removed,
    Modified,
    Relocated,
}

impl Change {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Modified => "modified",
            Self::Relocated => "relocated",
        }
    }
}

/// Which archive lacks a face or link. Pending entries name this side so a real
/// omission can be told apart from bytes that could not be read.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum MissingSide {
    Before,
    After,
}

impl MissingSide {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
        }
    }
}

/// One raw span that stopped an archive from certifying that a face is absent.
#[derive(Clone, Debug)]
pub struct PendingCause {
    pub source: Source,
    pub related: Option<Source>,
    pub detail: String,
}

/// A face held by only one selection whose absence on the other side is not
/// certified. `candidate` is what it would have been reported as had the
/// evidence been readable.
#[derive(Clone, Debug)]
pub struct PendingFace {
    pub face: FaceKey,
    pub candidate: Change,
    pub missing_from: MissingSide,
    pub piece: PieceState,
    pub causes: Vec<PendingCause>,
}

#[derive(Clone, Debug)]
pub struct PendingEndpoint {
    pub face: FaceKey,
    pub piece: PieceState,
    pub causes: Vec<PendingCause>,
}

/// An edge held by only one selection where at least one endpoint is
/// unavailable for the same reason as a pending face.
#[derive(Clone, Debug)]
pub struct PendingLink {
    pub left: HalfEdge,
    pub right: HalfEdge,
    pub candidate: Change,
    pub missing_from: MissingSide,
    pub endpoints: Vec<PendingEndpoint>,
}

#[derive(Clone, Debug)]
pub struct FaceChange {
    pub face: FaceKey,
    pub kind: Change,
    pub before_at: Option<Source>,
    pub after_at: Option<Source>,
    pub group_changed: bool,
    pub identity_changed: bool,
    pub point_changed: bool,
}

#[derive(Clone, Debug)]
pub struct LinkChange {
    pub left: HalfEdge,
    pub right: HalfEdge,
    pub kind: Change,
    pub before_proof: Option<Proof>,
    pub after_proof: Option<Proof>,
}

#[derive(Debug)]
pub struct Delta {
    pub before_partial: bool,
    pub after_partial: bool,
    pub before_faces: usize,
    pub after_faces: usize,
    pub unchanged: usize,
    pub faces: Vec<FaceChange>,
    pub links: Vec<LinkChange>,
    pub pending_faces: Vec<PendingFace>,
    pub pending_links: Vec<PendingLink>,
}

impl Delta {
    /// True when the comparison proved at least one difference. Pending
    /// observations are excluded; they are evidence gaps, not differences.
    pub fn changed(&self) -> bool {
        !self.faces.is_empty() || !self.links.is_empty()
    }

    pub fn has_pending(&self) -> bool {
        !self.pending_faces.is_empty() || !self.pending_links.is_empty()
    }

    /// Number of distinct faces whose absence on one side could not be certified.
    pub fn pending_face_count(&self) -> usize {
        self.pending_faces.iter().map(|pending| pending.face).collect::<BTreeSet<_>>().len()
    }
}

#[derive(Clone, Copy)]
struct Shape {
    group: u32,
    keys: [VertexKey; 3],
    points: [Point; 3],
    at: Source,
}

impl Shape {
    fn from_face(face: crate::model::ResolvedFace) -> Self {
        let mut keys = face.keys();
        let mut points = face.points();
        let start = if keys[0] <= keys[1] && keys[0] <= keys[2] {
            0
        } else if keys[1] <= keys[2] {
            1
        } else {
            2
        };
        keys.rotate_left(start);
        points.rotate_left(start);
        Self {
            group: face.face.group,
            keys,
            points,
            at: face.face.source,
        }
    }
}

/// Why a face that one selection holds is not held by the other selection.
enum Absence {
    /// The other archive certifies the face is not there, or its selection
    /// simply excluded it. Either way the difference can be stated outright.
    Proven,
    /// The owning piece is unreadable or rejected, so absence is not provable.
    Unconfirmed(PieceState, Vec<PendingCause>),
}

pub fn compare(before: &Selection<'_>, after: &Selection<'_>, physical: bool) -> Delta {
    let mut delta = Delta {
        before_partial: before.source.partial(),
        after_partial: after.source.partial(),
        before_faces: before.faces.len(),
        after_faces: after.faces.len(),
        unchanged: 0,
        faces: Vec::new(),
        links: Vec::new(),
        pending_faces: Vec::new(),
        pending_links: Vec::new(),
    };
    for key in before.faces.union(&after.faces).copied() {
        let first = read_face(before, key);
        let second = read_face(after, key);
        match (first, second) {
            (Some(_), Some(_)) => {
                if let Some(change) = face_difference(key, first, second, physical) {
                    delta.faces.push(change);
                } else {
                    delta.unchanged += 1;
                }
            }
            (Some(_), None) => match absence(after, key) {
                Absence::Unconfirmed(piece, causes) => delta.pending_faces.push(PendingFace {
                    face: key,
                    candidate: Change::Removed,
                    missing_from: MissingSide::After,
                    piece,
                    causes,
                }),
                Absence::Proven => delta.faces.push(
                    face_difference(key, first, None, physical)
                        .expect("a present face always yields a change"),
                ),
            },
            (None, Some(_)) => match absence(before, key) {
                Absence::Unconfirmed(piece, causes) => delta.pending_faces.push(PendingFace {
                    face: key,
                    candidate: Change::Added,
                    missing_from: MissingSide::Before,
                    piece,
                    causes,
                }),
                Absence::Proven => delta.faces.push(
                    face_difference(key, None, second, physical)
                        .expect("a present face always yields a change"),
                ),
            },
            // Neither selection holds the face, so there is no row to compare.
            // A face that survives only in damaged bytes cannot be named at all.
            (None, None) => {}
        }
    }
    let (links, pending_links) = link_differences(before, after, physical);
    delta.links = links;
    delta.pending_links = pending_links;
    delta
}

fn read_face(selection: &Selection<'_>, key: FaceKey) -> Option<Shape> {
    if selection.faces.contains(&key) {
        Some(Shape::from_face(selection.source.topology.faces[&key]))
    } else {
        None
    }
}

fn absence(selection: &Selection<'_>, key: FaceKey) -> Absence {
    if selection.faces.contains(&key) {
        // Unreachable in practice: callers only ask about faces they lack.
        return Absence::Proven;
    }
    match selection.source.piece_state(key.piece) {
        Some(state @ (PieceState::Rejected | PieceState::Unreadable)) => {
            Absence::Unconfirmed(state, causes(selection, key.piece))
        }
        // A valid piece, one excluded by the selection, or a piece absent from
        // the directory all certify this face is genuinely not there.
        _ => Absence::Proven,
    }
}

fn causes(selection: &Selection<'_>, piece: PieceId) -> Vec<PendingCause> {
    let mut causes: Vec<PendingCause> = selection
        .source
        .piece_issues(piece)
        .map(|issue| PendingCause {
            source: issue.source,
            related: issue.related,
            detail: issue.detail.clone(),
        })
        .collect();
    if causes.is_empty() {
        // Rejections normally carry an issue; keep a fallback so a report never
        // loses the only evidence it has for an uncertified piece.
        if let Some(summary) = selection.source.summaries(piece).next() {
            causes.push(PendingCause {
                source: summary.payload,
                related: Some(summary.directory),
                detail: "piece is not certified".to_owned(),
            });
        }
    }
    causes
}

fn face_difference(
    face: FaceKey,
    before: Option<Shape>,
    after: Option<Shape>,
    physical: bool,
) -> Option<FaceChange> {
    let mut change = FaceChange {
        face,
        kind: Change::Modified,
        before_at: before.map(|shape| shape.at),
        after_at: after.map(|shape| shape.at),
        group_changed: false,
        identity_changed: false,
        point_changed: false,
    };

    match (before, after) {
        (None, None) => return None,
        (Some(_), None) => change.kind = Change::Removed,
        (None, Some(_)) => change.kind = Change::Added,
        (Some(first), Some(second)) => {
            change.identity_changed = first.keys != second.keys;
            change.point_changed = first.points != second.points;
            change.group_changed = first.group != second.group;
            if !change.identity_changed && !change.point_changed && !change.group_changed {
                if !physical || first.at == second.at {
                    return None;
                }
                change.kind = Change::Relocated;
            }
        }
    }
    Some(change)
}

fn links(selection: &Selection<'_>) -> BTreeMap<(FaceKey, FaceKey), Vec<Adjacency>> {
    let mut pairs: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for link in selection.adjacencies().copied() {
        let pair = (link.left.face, link.right.face);
        pairs.entry(pair).or_default().push(link);
    }
    for edges in pairs.values_mut() {
        edges.sort_unstable_by_key(|link| link.edge);
    }
    pairs
}

fn link_differences(
    before_selection: &Selection<'_>,
    after_selection: &Selection<'_>,
    physical: bool,
) -> (Vec<LinkChange>, Vec<PendingLink>) {
    let before = links(before_selection);
    let after = links(after_selection);
    let pairs: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    let mut changes = Vec::new();
    let mut pending = Vec::new();
    for pair in pairs {
        let left = before.get(&pair).map_or(&[][..], |rows| rows.as_slice());
        let right = after.get(&pair).map_or(&[][..], |rows| rows.as_slice());
        for index in 0..left.len().max(right.len()) {
            match (left.get(index), right.get(index)) {
                (Some(link), None) => match pending_link(after_selection, link, Change::Removed, MissingSide::After) {
                    Some(gap) => pending.push(gap),
                    None => changes.extend(link_difference(Some(link), None, physical)),
                },
                (None, Some(link)) => match pending_link(before_selection, link, Change::Added, MissingSide::Before) {
                    Some(gap) => pending.push(gap),
                    None => changes.extend(link_difference(None, Some(link), physical)),
                },
                (Some(first), Some(second)) => {
                    changes.extend(link_difference(Some(first), Some(second), physical))
                }
                (None, None) => {}
            }
        }
    }
    (changes, pending)
}

fn pending_link(
    selection: &Selection<'_>,
    sample: &Adjacency,
    candidate: Change,
    missing_from: MissingSide,
) -> Option<PendingLink> {
    let mut endpoints = Vec::new();
    for face in [sample.left.face, sample.right.face] {
        if let Absence::Unconfirmed(piece, causes) = absence(selection, face) {
            endpoints.push(PendingEndpoint { face, piece, causes });
        }
    }
    if endpoints.is_empty() {
        None
    } else {
        Some(PendingLink {
            left: sample.left,
            right: sample.right,
            candidate,
            missing_from,
            endpoints,
        })
    }
}

fn link_difference(before: Option<&Adjacency>, after: Option<&Adjacency>, physical: bool) -> Option<LinkChange> {
    let (sample, kind) = match (before, after) {
        (None, None) => return None,
        (Some(before), None) => (before, Change::Removed),
        (None, Some(after)) => (after, Change::Added),
        (Some(before), Some(after)) => {
            if before.edge != after.edge || before.proof.cross_piece() != after.proof.cross_piece() {
                (after, Change::Modified)
            } else if physical && before.proof != after.proof {
                (after, Change::Relocated)
            } else {
                return None;
            }
        }
    };
    Some(LinkChange {
        left: sample.left,
        right: sample.right,
        kind,
        before_proof: before.map(|edge| edge.proof),
        after_proof: after.map(|edge| edge.proof),
    })
}
