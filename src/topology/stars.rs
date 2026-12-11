use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::model::{FaceKey, ResolvedFace, VertexKey};

use super::Adjacency;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StarKind {
    Interior,
    Boundary,
    Split,
    Branched,
}

impl StarKind {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Interior => "interior",
            Self::Boundary => "boundary",
            Self::Split => "split",
            Self::Branched => "branched",
        }
    }
}

#[derive(Debug)]
pub struct Fan {
    pub root: FaceKey,
    pub size: usize,
    pub terminal_sides: usize,
    pub members: Vec<FaceKey>,
}

#[derive(Debug)]
pub struct VertexStar {
    pub key: VertexKey,
    pub kind: StarKind,
    pub members: usize,
    pub fans: Vec<Fan>,
}

pub fn survey_stars<'a>(
    faces: impl IntoIterator<Item = &'a ResolvedFace>,
    edges: impl IntoIterator<Item = &'a Adjacency>,
) -> Vec<VertexStar> {
    let mut star_faces: BTreeMap<VertexKey, Vec<FaceKey>> = BTreeMap::new();
    for face in faces {
        for key in face.keys() {
            star_faces.entry(key).or_default().push(face.face.key);
        }
    }
    let mut star_pairs: BTreeMap<VertexKey, Vec<(FaceKey, FaceKey)>> = BTreeMap::new();
    for edge in edges {
        for key in [edge.edge.0, edge.edge.1] {
            star_pairs.entry(key).or_default().push((edge.left.face, edge.right.face));
        }
    }
    star_faces
        .into_iter()
        .map(|(key, faces)| {
            let pairs = star_pairs.remove(&key).unwrap_or_default();
            survey_one(key, faces, pairs)
        })
        .collect()
}

fn survey_one(key: VertexKey, faces: Vec<FaceKey>, pairs: Vec<(FaceKey, FaceKey)>) -> VertexStar {
    let mut neighbors: BTreeMap<FaceKey, Vec<FaceKey>> = BTreeMap::new();
    for (first, second) in pairs {
        neighbors.entry(first).or_default().push(second);
        neighbors.entry(second).or_default().push(first);
    }

    let mut roots = BTreeSet::new();
    let members = faces.len();
    let mut fans = Vec::new();
    let mut branched = false;
    for face in faces {
        if roots.insert(face) {
            let (fan, irregular) = fan_members(face, &neighbors, &mut roots);
            branched |= irregular;
            fans.push(fan);
        }
    }
    let kind = classify(&fans, branched);
    VertexStar { key, kind, members, fans }
}

fn classify(fans: &[Fan], branched: bool) -> StarKind {
    match fans {
        _ if branched => StarKind::Branched,
        [single] if single.terminal_sides == 0 => StarKind::Interior,
        [single] if single.terminal_sides == 2 => StarKind::Boundary,
        [_] => StarKind::Branched,
        _ => StarKind::Split,
    }
}

fn fan_members(
    root: FaceKey,
    neighbors: &BTreeMap<FaceKey, Vec<FaceKey>>,
    seen: &mut BTreeSet<FaceKey>,
) -> (Fan, bool) {
    let mut queue = VecDeque::from([root]);
    let mut members = Vec::new();
    let mut terminal_sides = 0;
    let mut irregular = false;
    while let Some(face) = queue.pop_front() {
        members.push(face);
        let adjacent = neighbors.get(&face).map_or(&[][..], |faces| faces.as_slice());
        terminal_sides += 2usize.saturating_sub(adjacent.len());
        irregular |= adjacent.len() > 2;
        for &other in adjacent {
            if seen.insert(other) {
                queue.push_back(other);
            }
        }
    }
    members.sort_unstable();
    let size = members.len();
    (Fan { root, size, terminal_sides, members }, irregular)
}
