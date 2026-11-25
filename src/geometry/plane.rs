use std::cmp::Ordering;
use std::fmt;

use crate::model::{Bounds, FaceKey, Point, ResolvedFace, Side, Source, VertexKey};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }

    pub const fn in_plane(self) -> [usize; 2] {
        match self {
            Axis::X => [1, 2],
            Axis::Y => [2, 0],
            Axis::Z => [0, 1],
        }
    }
}

impl fmt::Display for Axis {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Plane {
    pub axis: Axis,
    pub level: i32,
}

impl Plane {
    pub fn overlaps(self, bounds: Bounds) -> bool {
        let axis = self.axis.index();
        bounds.min().values()[axis] <= self.level && bounds.max().values()[axis] >= self.level
    }

    fn difference(self, point: Point) -> i128 {
        i128::from(point.values()[self.axis.index()]) - i128::from(self.level)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fraction {
    numerator: i128,
    denominator: i128,
}

impl Fraction {
    pub fn integer(value: i32) -> Self {
        Self {
            numerator: i128::from(value),
            denominator: 1,
        }
    }

    fn new(numerator: i128, denominator: i128) -> Self {
        debug_assert_ne!(denominator, 0);
        let divisor = gcd(numerator.abs(), denominator.abs());
        let sign = if denominator.is_negative() { -1 } else { 1 };
        Self {
            numerator: sign * numerator / divisor,
            denominator: sign * denominator / divisor,
        }
    }

    pub const fn parts(self) -> (i128, i128) {
        (self.numerator, self.denominator)
    }
}

fn gcd(mut left: i128, mut right: i128) -> i128 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

impl Ord for Fraction {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.numerator * other.denominator).cmp(&(other.numerator * self.denominator))
    }
}

impl PartialOrd for Fraction {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Fraction {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.denominator == 1 {
            write!(out, "{}", self.numerator)
        } else {
            write!(out, "{}/{}", self.numerator, self.denominator)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum CutOrigin {
    Vertex(VertexKey),
    Edge(Side),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct CutPoint {
    pub coordinates: [Fraction; 2],
    pub origin: CutOrigin,
}

impl CutPoint {
    fn vertex(plane: Plane, point: Point, key: VertexKey) -> Self {
        let position = point.values();
        Self {
            coordinates: plane.axis.in_plane().map(|axis| Fraction::integer(position[axis])),
            origin: CutOrigin::Vertex(key),
        }
    }

    fn between(plane: Plane, side: Side, first: Point, second: Point) -> Self {
        let left = first.values();
        let right = second.values();
        let ldiff = plane.difference(first);
        let rdiff = plane.difference(second);
        let coordinates = plane.axis.in_plane().map(|axis| {
            Fraction::new(
                i128::from(left[axis]) * rdiff - i128::from(right[axis]) * ldiff,
                rdiff - ldiff,
            )
        });
        Self {
            coordinates,
            origin: CutOrigin::Edge(side),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cut {
    Point(CutPoint),
    Segment([CutPoint; 2]),
    Coplanar([CutPoint; 3]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FaceCut {
    pub face: FaceKey,
    pub source: Source,
    pub cut: Cut,
}

pub fn section(face: ResolvedFace, plane: Plane) -> Option<FaceCut> {
    if !plane.overlaps(face.bounds()) {
        return None;
    }
    let points = face.points();
    let keys = face.keys();
    let distances = points.map(|point| plane.difference(point));
    let mut contacts = Vec::with_capacity(3);
    for (index, distance) in distances.into_iter().enumerate() {
        if distance == 0 {
            contacts.push(CutPoint::vertex(plane, points[index], keys[index]));
        }
    }
    for side in Side::ALL {
        let [start, end] = side.corners();
        let first = distances[start];
        let second = distances[end];
        if first != 0 && second != 0 && first.signum() != second.signum() {
            contacts.push(CutPoint::between(plane, side, points[start], points[end]));
        }
    }

    let cut = match contacts.as_slice() {
        [only] => Cut::Point(*only),
        [first, second] if first <= second => Cut::Segment([*first, *second]),
        [first, second] => Cut::Segment([*second, *first]),
        [first, second, third] => Cut::Coplanar([*first, *second, *third]),
        _ => return None,
    };
    Some(FaceCut {
        face: face.face.key,
        source: face.face.source,
        cut,
    })
}
