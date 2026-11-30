//! Geometry and camera projection for the 2D engine.

mod texture;
mod transform;
mod world_collision;

pub use texture::Texture2D;
pub use transform::{Affine2, CameraProjection};

/// An axis-aligned bounding box in world coordinates. Its boundary is inclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    min: [f32; 2],
    max: [f32; 2],
}

impl Aabb {
    /// Requires finite corners ordered from minimum to maximum on both axes.
    pub fn new(min: [f32; 2], max: [f32; 2]) -> Option<Self> {
        min.into_iter()
            .zip(max)
            .all(|(low, high)| low.is_finite() && high.is_finite() && low <= high)
            .then_some(Self { min, max })
    }

    /// Builds a world-aligned box around a transformed rectangle centered at its local origin.
    pub fn from_local_box(size: [f32; 2], local_to_world: Affine2) -> Option<Self> {
        if !size
            .into_iter()
            .all(|value| value.is_finite() && value > 0.0)
        {
            return None;
        }
        local_to_world.inverse()?;
        let [half_width, half_height] = size.map(|value| f64::from(value) * 0.5);
        let corners = [
            [-half_width, -half_height],
            [half_width, -half_height],
            [half_width, half_height],
            [-half_width, half_height],
        ];
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for corner in corners {
            let point = local_to_world
                .transform_point(corner)
                .map(|value| value as f32);
            if !point.into_iter().all(f32::is_finite) {
                return None;
            }
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        Self::new(min, max)
    }

    pub fn corners(self) -> [[f32; 2]; 4] {
        let [left, top] = self.min;
        let [right, bottom] = self.max;
        [[left, top], [right, top], [right, bottom], [left, bottom]]
    }

    pub fn overlaps(self, other: Self) -> bool {
        (0..2).all(|axis| self.min[axis] <= other.max[axis] && other.min[axis] <= self.max[axis])
    }

    /// Checks the entire path between two positions, including its endpoints.
    pub fn intersects_segment(self, start: [f32; 2], end: [f32; 2]) -> bool {
        if !start.into_iter().chain(end).all(f32::is_finite) {
            return false;
        }
        let mut enter: f64 = 0.0;
        let mut exit: f64 = 1.0;

        // Intersect the intervals where the segment lies inside each axis.
        for axis in 0..2 {
            let origin = f64::from(start[axis]);
            let delta = f64::from(end[axis]) - origin;
            let low = f64::from(self.min[axis]);
            let high = f64::from(self.max[axis]);

            if delta == 0.0 {
                if origin < low || origin > high {
                    return false;
                }
                continue;
            }

            let first = (low - origin) / delta;
            let last = (high - origin) / delta;
            enter = enter.max(first.min(last));
            exit = exit.min(first.max(last));
            if enter > exit {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_fast_shots_with_both_endpoints_outside() {
        let target = Aabb::new([-1.0, -1.0], [1.0, 1.0]).unwrap();
        assert!(target.intersects_segment([-5.0, 0.0], [5.0, 0.0]));
        assert!(target.intersects_segment([5.0, 0.0], [-5.0, 0.0]));
        assert!(!target.intersects_segment([-5.0, 0.0], [-2.0, 0.0]));
    }

    #[test]
    fn distinguishes_parallel_misses_from_boundary_contacts() {
        let target = Aabb::new([0.0, 0.0], [2.0, 2.0]).unwrap();
        assert!(target.intersects_segment([-1.0, 2.0], [3.0, 2.0]));
        assert!(!target.intersects_segment([-1.0, 2.1], [3.0, 2.1]));
        assert!(target.intersects_segment([0.0, 0.0], [0.0, 0.0]));
        assert!(!target.intersects_segment([3.0, 0.0], [3.0, 0.0]));
    }

    #[test]
    fn rejects_invalid_bounds_and_positions() {
        assert!(Aabb::new([5.0, 0.0], [2.0, 2.0]).is_none());
        assert!(Aabb::new([f32::NAN, 0.0], [2.0, 2.0]).is_none());
        let target = Aabb::new([0.0, 0.0], [2.0, 2.0]).unwrap();
        assert!(!target.intersects_segment([f32::INFINITY, 1.0], [1.0, 1.0]));
    }
}
