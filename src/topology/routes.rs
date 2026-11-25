use std::collections::{BTreeMap, VecDeque};

use crate::model::{FaceKey, HalfEdge, ResolvedFace};

use super::{Adjacency, Proof};

#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    pub from: HalfEdge,
    pub to: HalfEdge,
    pub proof: Proof,
}

#[derive(Clone, Debug)]
pub enum Route {
    Found {
        start: FaceKey,
        goal: FaceKey,
        steps: Vec<Crossing>,
        visited: usize,
    },
    Disconnected { start: FaceKey, goal: FaceKey, visited: usize },
    Unknown { start: FaceKey, goal: FaceKey, missing: FaceKey },
}

pub fn walk_route(
    faces: &BTreeMap<FaceKey, ResolvedFace>,
    edges: &[Adjacency],
    start: FaceKey,
    goal: FaceKey,
) -> Route {
    for missing in [start, goal] {
        if !faces.contains_key(&missing) {
            return Route::Unknown { start, goal, missing };
        }
    }

    let graph = graph(edges);
    let mut visited = BTreeMap::from([(start, None)]);
    let mut queue = VecDeque::from([start]);
    while let Some(face) = queue.pop_front() {
        if face == goal {
            let steps = rebuild_route(face, &visited);
            return Route::Found { start, goal, visited: visited.len(), steps };
        }
        if let Some(crossings) = graph.get(&face) {
            for crossing in crossings {
                let other = crossing.to.face;
                if let std::collections::btree_map::Entry::Vacant(entry) = visited.entry(other) {
                    entry.insert(Some(*crossing));
                    queue.push_back(other);
                }
            }
        }
    }
    Route::Disconnected { start, goal, visited: visited.len() }
}

fn graph(edges: &[Adjacency]) -> BTreeMap<FaceKey, Vec<Crossing>> {
    let mut graph: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for edge in edges {
        graph.entry(edge.left.face).or_default().push(Crossing {
            from: edge.left,
            to: edge.right,
            proof: edge.proof,
        });
        graph.entry(edge.right.face).or_default().push(Crossing {
            from: edge.right,
            to: edge.left,
            proof: reverse(edge.proof),
        });
    }
    for edges in graph.values_mut() {
        edges.sort_by_key(|edge| (edge.to, edge.from));
    }
    graph
}

fn reverse(proof: Proof) -> Proof {
    match proof {
        Proof::Local { left_face, right_face } => Proof::Local {
            left_face: right_face,
            right_face: left_face,
        },
        Proof::Seam { left_row, right_row } => Proof::Seam {
            left_row: right_row,
            right_row: left_row,
        },
    }
}

fn rebuild_route(mut current: FaceKey, visited: &BTreeMap<FaceKey, Option<Crossing>>) -> Vec<Crossing> {
    let mut steps = Vec::new();
    while let Some(Some(crossing)) = visited.get(&current) {
        steps.push(*crossing);
        current = crossing.from.face;
    }
    steps.reverse();
    steps
}
