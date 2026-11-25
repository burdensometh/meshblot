use std::fmt;

pub const COORDINATE_LIMIT: i32 = 1_000_000_000;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Point {
    pub const ZERO: Self = Self::new(0, 0, 0);

    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub const fn values(self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }

    pub fn in_domain(self) -> bool {
        self.values()
            .iter()
            .all(|value| (-COORDINATE_LIMIT..=COORDINATE_LIMIT).contains(value))
    }

    pub fn displacement(self, origin: Self) -> [i128; 3] {
        [
            i128::from(self.x) - i128::from(origin.x),
            i128::from(self.y) - i128::from(origin.y),
            i128::from(self.z) - i128::from(origin.z),
        ]
    }
}

impl fmt::Display for Point {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "{},{},{}", self.x, self.y, self.z)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bounds {
    min: Point,
    max: Point,
}

impl Bounds {
    pub const ZERO: Self = Self::at(Point::ZERO);

    pub fn new(min: Point, max: Point) -> Option<Self> {
        if min.in_domain()
            && max.in_domain()
            && min.x <= max.x
            && min.y <= max.y
            && min.z <= max.z
        {
            Some(Self { min, max })
        } else {
            None
        }
    }

    pub const fn at(point: Point) -> Self {
        Self {
            min: point,
            max: point,
        }
    }

    pub fn enclosing(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        let mut points = points.into_iter();
        let first = points.next()?;
        Some(points.fold(Self::at(first), |bounds, point| {
            bounds.include(point)
        }))
    }

    pub const fn min(self) -> Point {
        self.min
    }

    pub const fn max(self) -> Point {
        self.max
    }

    pub fn include(self, point: Point) -> Self {
        self.union(Self::at(point))
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            min: Point::new(
                self.min.x.min(other.min.x),
                self.min.y.min(other.min.y),
                self.min.z.min(other.min.z),
            ),
            max: Point::new(
                self.max.x.max(other.max.x),
                self.max.y.max(other.max.y),
                self.max.z.max(other.max.z),
            ),
        }
    }

    pub fn contains(self, point: Point) -> bool {
        point.x >= self.min.x && point.x <= self.max.x
            && point.y >= self.min.y && point.y <= self.max.y
            && point.z >= self.min.z && point.z <= self.max.z
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.min.x <= other.max.x && self.max.x >= other.min.x
            && self.min.y <= other.max.y && self.max.y >= other.min.y
            && self.min.z <= other.max.z && self.max.z >= other.min.z
    }

    pub fn extent(self) -> [i64; 3] {
        [
            i64::from(self.max.x) - i64::from(self.min.x),
            i64::from(self.max.y) - i64::from(self.min.y),
            i64::from(self.max.z) - i64::from(self.min.z),
        ]
    }

    pub fn doubled_midpoint(self, axis: usize) -> i64 {
        i64::from(self.min.values()[axis]) + i64::from(self.max.values()[axis])
    }
}

impl fmt::Display for Bounds {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "{}..{}", self.min, self.max)
    }
}
