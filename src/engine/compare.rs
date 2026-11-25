use std::collections::{BTreeMap, BTreeSet};

use crate::model::{FaceKey, HalfEdge, Point, Source, VertexKey};
use crate::topology::{Adjacency, Proof};

use super::Selection;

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
}

impl Delta {
    pub fn changed(&self) -> bool {
        !self.faces.is_empty() || !self.links.is_empty()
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

pub fn compare(before: &Selection<'_>, after: &Selection<'_>, physical: bool) -> Delta {
    let mut delta = Delta {
        before_partial: before.source.partial(),
        after_partial: after.source.partial(),
        before_faces: before.faces.len(),
        after_faces: after.faces.len(),
        unchanged: 0,
        faces: Vec::new(),
        links: Vec::new(),
    };
    for key in before.faces.union(&after.faces).copied() {
        let first = read_face(before, key);
        let second = read_face(after, key);
        if let Some(change) = face_difference(key, first, second, physical) {
            delta.faces.push(change);
        } else {
            delta.unchanged += 1;
        }
    }
    delta.links = link_differences(before, after, physical);
    delta
}

fn read_face(selection: &Selection<'_>, key: FaceKey) -> Option<Shape> {
    if selection.faces.contains(&key) {
        Some(Shape::from_face(selection.source.topology.faces[&key]))
    } else {
        None
    }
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

fn link_differences(before: &Selection<'_>, after: &Selection<'_>, physical: bool) -> Vec<LinkChange> {
    let before = links(before);
    let after = links(after);
    let pairs: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    let mut changes = Vec::new();
    for pair in pairs {
        let left = before.get(&pair).map_or(&[][..], |rows| rows.as_slice());
        let right = after.get(&pair).map_or(&[][..], |rows| rows.as_slice());
        for index in 0..left.len().max(right.len()) {
            if let Some(change) = link_difference(left.get(index), right.get(index), physical) {
                changes.push(change);
            }
        }
    }
    changes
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
