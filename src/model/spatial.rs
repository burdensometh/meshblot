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

/// One signed world-axis direction used by a piece coordinate system.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AxisDirection {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl AxisDirection {
    pub const ALL: [Self; 6] = [
        Self::PosX,
        Self::NegX,
        Self::PosY,
        Self::NegY,
        Self::PosZ,
        Self::NegZ,
    ];

    pub const fn from_index(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::PosX),
            1 => Some(Self::NegX),
            2 => Some(Self::PosY),
            3 => Some(Self::NegY),
            4 => Some(Self::PosZ),
            5 => Some(Self::NegZ),
            _ => None,
        }
    }

    pub const fn index(self) -> u8 {
        match self {
            Self::PosX => 0,
            Self::NegX => 1,
            Self::PosY => 2,
            Self::NegY => 3,
            Self::PosZ => 4,
            Self::NegZ => 5,
        }
    }

    /// World axis this direction points along: 0, 1 or 2.
    pub const fn axis(self) -> usize {
        (self.index() / 2) as usize
    }

    /// Sign applied to the local coordinate: +1 or -1.
    pub const fn sign(self) -> i32 {
        if self.index() % 2 == 0 {
            1
        } else {
            -1
        }
    }

    pub const fn token(self) -> &'static str {
        match self {
            Self::PosX => "+x",
            Self::NegX => "-x",
            Self::PosY => "+y",
            Self::NegY => "-y",
            Self::PosZ => "+z",
            Self::NegZ => "-z",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|direction| direction.token() == text)
    }
}

/// A piece coordinate system: where local stored points land in real space.
///
/// Each local axis maps to one signed world axis, then the origin is added:
/// `real[axes[i].axis()] = origin[axes[i].axis()] + axes[i].sign() * local[i]`.
/// The identity placement leaves stored coordinates unchanged and is how
/// archives without a coordinate system record are read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Placement {
    pub origin: Point,
    pub axes: [AxisDirection; 3],
}

impl Placement {
    pub const IDENTITY: Self = Self {
        origin: Point::ZERO,
        axes: [AxisDirection::PosX, AxisDirection::PosY, AxisDirection::PosZ],
    };

    pub fn new(origin: Point, axes: [AxisDirection; 3]) -> Option<Self> {
        let placement = Self { origin, axes };
        placement.valid().then_some(placement)
    }

    pub const fn is_identity(self) -> bool {
        self.origin.x == 0
            && self.origin.y == 0
            && self.origin.z == 0
            && matches!(
                self.axes,
                [AxisDirection::PosX, AxisDirection::PosY, AxisDirection::PosZ]
            )
    }

    /// The origin is in domain and the three axes name each world axis once.
    pub fn valid(self) -> bool {
        if !self.origin.in_domain() {
            return false;
        }
        let mut seen = [false; 3];
        for direction in self.axes {
            let axis = direction.axis();
            if seen[axis] {
                return false;
            }
            seen[axis] = true;
        }
        true
    }

    /// Real position of a locally stored point, or `None` when the coordinate
    /// system is invalid or the result leaves the coordinate domain.
    pub fn apply(self, local: Point) -> Option<Point> {
        if !self.valid() {
            return None;
        }
        let mut real = self.origin.values().map(i64::from);
        for (from, direction) in self.axes.iter().enumerate() {
            real[direction.axis()] += i64::from(direction.sign()) * i64::from(local.values()[from]);
        }
        let [x, y, z] = real;
        let point = Point::new(
            i32::try_from(x).ok()?,
            i32::try_from(y).ok()?,
            i32::try_from(z).ok()?,
        );
        point.in_domain().then_some(point)
    }
}

impl fmt::Display for Placement {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            output,
            "{}:{},{},{}",
            self.origin,
            self.axes[0].token(),
            self.axes[1].token(),
            self.axes[2].token()
        )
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
