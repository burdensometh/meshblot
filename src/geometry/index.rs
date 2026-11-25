use crate::model::{Bounds, FaceKey, ResolvedFace};

const LEAF_FACES: usize = 12;

#[derive(Clone, Copy, Debug)]
struct FaceBounds {
    key: FaceKey,
    bounds: Bounds,
}

#[derive(Clone, Copy, Debug)]
enum NodeBody {
    Leaf { begin: usize, end: usize },
    Branch { left: usize, right: usize },
}

#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Bounds,
    body: NodeBody,
}

#[derive(Debug, Default)]
pub struct SpatialIndex {
    faces: Vec<FaceBounds>,
    nodes: Vec<Node>,
}

#[derive(Debug, Default)]
pub struct WindowHits {
    pub keys: Vec<FaceKey>,
    pub visited_nodes: usize,
    pub tested_faces: usize,
}

impl SpatialIndex {
    pub fn build<'a>(faces: impl IntoIterator<Item = &'a ResolvedFace>) -> Self {
        let leaves: Vec<_> = faces
            .into_iter()
            .map(|face| FaceBounds {
                key: face.face.key,
                bounds: face.bounds(),
            })
            .collect();
        let mut index = Self {
            faces: leaves,
            nodes: Vec::new(),
        };
        if !index.faces.is_empty() {
            build_nodes(&mut index.faces, &mut index.nodes, 0);
        }
        index
    }

    pub fn search(&self, window: Bounds) -> WindowHits {
        let mut result = WindowHits::default();
        if self.nodes.is_empty() {
            return result;
        }

        let mut queue = vec![0];
        while let Some(index) = queue.pop() {
            result.visited_nodes += 1;
            let node = self.nodes[index];
            if !node.bounds.overlaps(window) {
                continue;
            }
            match node.body {
                NodeBody::Leaf { begin, end } => {
                    let leaves = &self.faces[begin..end];
                    result.tested_faces += leaves.len();
                    result.keys.extend(leaves.iter().filter_map(|leaf| {
                        leaf.bounds.overlaps(window).then_some(leaf.key)
                    }));
                }
                NodeBody::Branch { left, right } => {
                    queue.push(right);
                    queue.push(left);
                }
            }
        }
        result.keys.sort_unstable();
        result
    }
}

fn build_nodes(faces: &mut [FaceBounds], nodes: &mut Vec<Node>, begin: usize) -> usize {
    let bounds = faces.iter().skip(1).fold(faces[0].bounds, |whole, leaf| whole.union(leaf.bounds));
    let index = nodes.len();
    nodes.push(Node {
        bounds,
        body: NodeBody::Leaf { begin, end: begin + faces.len() },
    });
    if faces.len() > LEAF_FACES {
        let [x, y, z] = bounds.extent();
        let axis = if x >= y && x >= z {
            0
        } else if y >= z {
            1
        } else {
            2
        };
        let middle = faces.len() / 2;
        faces.select_nth_unstable_by_key(middle, |face| {
            (face.bounds.doubled_midpoint(axis), face.key)
        });
        let (left, right) = faces.split_at_mut(middle);
        let left = build_nodes(left, nodes, begin);
        let right = build_nodes(right, nodes, begin + middle);
        nodes[index].body = NodeBody::Branch { left, right };
    }
    index
}
