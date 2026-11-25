use crate::model::{Point, ResolvedFace};

use super::Axis;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Along(Axis),
    Isometric,
}

impl View {
    pub fn raw(self, point: Point) -> [i64; 2] {
        let axes = point.values().map(i64::from);
        match self {
            Self::Along(axis) => axis.in_plane().map(|component| axes[component]),
            Self::Isometric => {
                let [x, y, z] = axes;
                [2 * (x - y), x + y - 3 * z]
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScreenPoint {
    pub x: i64,
    pub y: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    view: View,
    pub width: u32,
    pub height: u32,
    padding: i64,
    raw_min: [i64; 2],
    raw_max: [i64; 2],
}

impl Frame {
    pub fn fit<'a>(
        points: impl IntoIterator<Item = &'a ResolvedFace>,
        view: View,
        width: u32,
        height: u32,
    ) -> Self {
        let mut projected = points
            .into_iter()
            .flat_map(|face| face.points())
            .map(|point| view.raw(point));
        let first = projected.next().unwrap_or([0; 2]);
        let (raw_min, raw_max) = projected.fold((first, first), |(min, max), next| {
            ([min[0].min(next[0]), min[1].min(next[1])],
             [max[0].max(next[0]), max[1].max(next[1])])
        });
        Self {
            view,
            width,
            height,
            padding: i64::from(width.min(height) / 16),
            raw_min,
            raw_max,
        }
    }

    pub fn project(self, point: Point) -> ScreenPoint {
        let projected = self.view.raw(point);
        let raw_width = (self.raw_max[0] - self.raw_min[0]).max(1);
        let raw_height = (self.raw_max[1] - self.raw_min[1]).max(1);
        let available_x = i64::from(self.width) - 2 * self.padding;
        let available_y = i64::from(self.height) - 2 * self.padding;
        let (numerator, denominator) =
            if i128::from(raw_width) * i128::from(available_y) > i128::from(raw_height) * i128::from(available_x) {
                (available_x, raw_width)
            } else {
                (available_y, raw_height)
            };
        let scale = |value: i64| {
            ((i128::from(value) * i128::from(numerator)) / i128::from(denominator)) as i64
        };

        ScreenPoint {
            x: self.padding + (available_x - scale(self.raw_max[0] - self.raw_min[0])) / 2
                + scale(projected[0] - self.raw_min[0]),
            y: self.padding + (available_y - scale(self.raw_max[1] - self.raw_min[1])) / 2
                + scale(self.raw_max[1] - projected[1]),
        }
    }
}
