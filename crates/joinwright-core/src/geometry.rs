//! Axis-aligned geometry in exact lengths.

use crate::units::Length;
use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl Direction {
    pub const ALL: [Direction; 6] = [
        Direction::PosX,
        Direction::NegX,
        Direction::PosY,
        Direction::NegY,
        Direction::PosZ,
        Direction::NegZ,
    ];

    pub fn along(axis: Axis, positive: bool) -> Direction {
        match (axis, positive) {
            (Axis::X, true) => Direction::PosX,
            (Axis::X, false) => Direction::NegX,
            (Axis::Y, true) => Direction::PosY,
            (Axis::Y, false) => Direction::NegY,
            (Axis::Z, true) => Direction::PosZ,
            (Axis::Z, false) => Direction::NegZ,
        }
    }

    pub fn axis(self) -> Axis {
        match self {
            Direction::PosX | Direction::NegX => Axis::X,
            Direction::PosY | Direction::NegY => Axis::Y,
            Direction::PosZ | Direction::NegZ => Axis::Z,
        }
    }

    pub fn is_positive(self) -> bool {
        matches!(self, Direction::PosX | Direction::PosY | Direction::PosZ)
    }

    pub fn opposite(self) -> Direction {
        Direction::along(self.axis(), !self.is_positive())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: Length,
    pub y: Length,
    pub z: Length,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3::new(Length::ZERO, Length::ZERO, Length::ZERO);

    pub const fn new(x: Length, y: Length, z: Length) -> Self {
        Vec3 { x, y, z }
    }

    pub const fn mm(x: i64, y: i64, z: i64) -> Self {
        Vec3::new(Length::mm(x), Length::mm(y), Length::mm(z))
    }

    pub fn get(self, axis: Axis) -> Length {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z,
        }
    }

    pub fn with(mut self, axis: Axis, value: Length) -> Self {
        match axis {
            Axis::X => self.x = value,
            Axis::Y => self.y = value,
            Axis::Z => self.z = value,
        }
        self
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

/// An axis-aligned box. Boxes that only touch along a face do not overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    /// Builds a box from two opposite corners given in any order.
    pub fn from_corners(a: Vec3, b: Vec3) -> Self {
        Aabb {
            min: Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
            max: Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
        }
    }

    pub fn extent(&self, axis: Axis) -> Length {
        self.max.get(axis) - self.min.get(axis)
    }

    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    /// True when the two boxes share some volume.
    pub fn overlaps(&self, other: &Aabb) -> bool {
        Axis::ALL.iter().all(|&axis| {
            self.min.get(axis) < other.max.get(axis) && other.min.get(axis) < self.max.get(axis)
        })
    }

    /// True when `other` lies entirely inside this box, faces included.
    pub fn contains(&self, other: &Aabb) -> bool {
        Axis::ALL.iter().all(|&axis| {
            self.min.get(axis) <= other.min.get(axis) && other.max.get(axis) <= self.max.get(axis)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(min: (i64, i64, i64), max: (i64, i64, i64)) -> Aabb {
        Aabb::from_corners(Vec3::mm(min.0, min.1, min.2), Vec3::mm(max.0, max.1, max.2))
    }

    #[test]
    fn from_corners_orders_min_and_max() {
        let b = Aabb::from_corners(Vec3::mm(10, 0, 5), Vec3::mm(0, 20, 0));
        assert_eq!(b.min, Vec3::mm(0, 0, 0));
        assert_eq!(b.max, Vec3::mm(10, 20, 5));
    }

    #[test]
    fn extent_and_size() {
        let b = bx((0, 0, 0), (18, 300, 2000));
        assert_eq!(b.extent(Axis::Z), Length::mm(2000));
        assert_eq!(b.size(), Vec3::mm(18, 300, 2000));
    }

    #[test]
    fn overlapping_boxes_overlap() {
        assert!(bx((0, 0, 0), (10, 10, 10)).overlaps(&bx((5, 5, 5), (15, 15, 15))));
    }

    #[test]
    fn boxes_that_only_touch_do_not_overlap() {
        let side = bx((0, 0, 0), (18, 300, 2000));
        let bottom = bx((18, 0, 0), (782, 300, 18));
        assert!(!side.overlaps(&bottom));
        assert!(!bottom.overlaps(&side));
    }

    #[test]
    fn separate_boxes_do_not_overlap() {
        assert!(!bx((0, 0, 0), (10, 10, 10)).overlaps(&bx((20, 0, 0), (30, 10, 10))));
    }

    #[test]
    fn contains_is_inclusive_of_faces() {
        let outer = bx((0, 0, 0), (800, 300, 2000));
        assert!(outer.contains(&bx((0, 0, 0), (18, 300, 2000))));
        assert!(!outer.contains(&bx((0, 0, 0), (18, 301, 2000))));
    }

    #[test]
    fn vec3_get_and_with() {
        let v = Vec3::mm(1, 2, 3);
        assert_eq!(v.get(Axis::Y), Length::mm(2));
        assert_eq!(v.with(Axis::Z, Length::mm(9)), Vec3::mm(1, 2, 9));
        assert_eq!(v + Vec3::mm(1, 1, 1), Vec3::mm(2, 3, 4));
        assert_eq!(v - Vec3::mm(1, 1, 1), Vec3::mm(0, 1, 2));
    }

    #[test]
    fn direction_helpers() {
        assert_eq!(Direction::NegY.axis(), Axis::Y);
        assert!(!Direction::NegY.is_positive());
        assert_eq!(Direction::NegY.opposite(), Direction::PosY);
        assert_eq!(Direction::along(Axis::Z, true), Direction::PosZ);
    }

    #[test]
    fn directions_serialize_in_snake_case() {
        assert_eq!(
            serde_json::to_string(&Direction::NegY).unwrap(),
            "\"neg_y\""
        );
        assert_eq!(serde_json::to_string(&Axis::X).unwrap(), "\"x\"");
    }
}
