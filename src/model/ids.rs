use std::fmt;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PieceId(pub u32);

impl fmt::Display for PieceId {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VertexKey {
    pub piece: PieceId,
    pub label: u32,
}

impl VertexKey {
    pub const fn new(piece: PieceId, label: u32) -> Self {
        Self { piece, label }
    }

    pub const fn valid(self) -> bool {
        self.piece.0 != 0 && self.label != 0
    }
}

impl fmt::Display for VertexKey {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}", self.piece, self.label)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FaceKey {
    pub piece: PieceId,
    pub label: u32,
}

impl FaceKey {
    pub const fn new(piece: PieceId, label: u32) -> Self {
        Self { piece, label }
    }

    pub const fn side(self, side: Side) -> HalfEdge {
        HalfEdge { face: self, side }
    }
}

impl fmt::Display for FaceKey {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}", self.piece, self.label)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Side {
    First,
    Second,
    Third,
}

impl Side {
    pub const ALL: [Self; 3] = [Self::First, Self::Second, Self::Third];

    pub const fn from_index(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::First),
            1 => Some(Self::Second),
            2 => Some(Self::Third),
            _ => None,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
            Self::Third => 2,
        }
    }

    pub const fn corners(self) -> [usize; 2] {
        match self {
            Self::First => [0, 1],
            Self::Second => [1, 2],
            Self::Third => [2, 0],
        }
    }

    pub fn endpoints<T: Copy>(self, vertices: [T; 3]) -> [T; 2] {
        let [first, second] = self.corners();
        [vertices[first], vertices[second]]
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct HalfEdge {
    pub face: FaceKey,
    pub side: Side,
}

impl fmt::Display for HalfEdge {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}", self.face, self.side.index())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EdgeKey(pub VertexKey, pub VertexKey);

impl EdgeKey {
    pub fn new([first, second]: [VertexKey; 2]) -> Self {
        if first <= second {
            Self(first, second)
        } else {
            Self(second, first)
        }
    }
}
