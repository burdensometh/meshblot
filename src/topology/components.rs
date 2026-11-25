use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::model::{Bounds, FaceKey, PieceId, ResolvedFace};

use super::Adjacency;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ComponentId(pub FaceKey);

#[derive(Clone, Debug)]
pub struct Component {
    pub id: ComponentId,
    pub members: Vec<FaceKey>,
    pub pieces: BTreeSet<PieceId>,
    pub bounds: Bounds,
    pub interior_edges: usize,
    pub cross_edges: usize,
}

impl Component {
    pub fn boundary_edges(&self) -> usize {
        self.members.len() * 3 - self.interior_edges * 2
    }
}

#[derive(Debug, Default)]
pub struct Components {
    by_id: BTreeMap<ComponentId, Component>,
    by_face: BTreeMap<FaceKey, ComponentId>,
}

impl Components {
    pub fn build(faces: &BTreeMap<FaceKey, ResolvedFace>, edges: &[Adjacency]) -> Self {
        let mut graph: BTreeMap<FaceKey, Vec<FaceKey>> = BTreeMap::new();
        for edge in edges {
            graph.entry(edge.left.face).or_default().push(edge.right.face);
            graph.entry(edge.right.face).or_default().push(edge.left.face);
        }

        let mut components = Self::default();
        for seed in faces.keys().copied() {
            let id = ComponentId(seed);
            if let std::collections::btree_map::Entry::Vacant(entry) = components.by_face.entry(seed) {
                entry.insert(id);
                let part = visit(id, faces, &graph, &mut components.by_face);
                components.by_id.insert(id, part);
            }
        }

        for edge in edges {
            let Some(part) = components.by_face.get(&edge.left.face) else {
                continue;
            };
            if let Some(component) = components.by_id.get_mut(part) {
                component.interior_edges += 1;
                component.cross_edges += usize::from(edge.proof.cross_piece());
            }
        }
        components
    }

    pub fn get(&self, id: ComponentId) -> Option<&Component> {
        self.by_id.get(&id)
    }

    pub fn of(&self, face: FaceKey) -> Option<ComponentId> {
        self.by_face.get(&face).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Component> {
        self.by_id.values()
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

fn visit(
    id: ComponentId,
    faces: &BTreeMap<FaceKey, ResolvedFace>,
    graph: &BTreeMap<FaceKey, Vec<FaceKey>>,
    visited: &mut BTreeMap<FaceKey, ComponentId>,
) -> Component {
    let seed = id.0;
    let mut queue = VecDeque::from([seed]);
    let mut members = Vec::new();
    let mut pieces = BTreeSet::new();
    let mut bounds = faces[&seed].bounds();
    while let Some(face) = queue.pop_front() {
        members.push(face);
        pieces.insert(face.piece);
        bounds = bounds.union(faces[&face].bounds());
        if let Some(neighbors) = graph.get(&face) {
            for neighbor in neighbors.iter().copied() {
                if let std::collections::btree_map::Entry::Vacant(entry) = visited.entry(neighbor) {
                    entry.insert(id);
                    queue.push_back(neighbor);
                }
            }
        }
    }
    members.sort_unstable();
    Component {
        id,
        members,
        pieces,
        bounds,
        interior_edges: 0,
        cross_edges: 0,
    }
}
