/// A 2D affine transform with two basis vectors and a translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine2 {
    x_axis: [f64; 2],
    y_axis: [f64; 2],
    translation: [f64; 2],
}

impl Affine2 {
    pub const IDENTITY: Self = Self {
        x_axis: [1.0, 0.0],
        y_axis: [0.0, 1.0],
        translation: [0.0, 0.0],
    };

    /// Applies scale, then rotation in radians, then translation.
    pub fn from_trs(translation: [f64; 2], rotation: f64, scale: [f64; 2]) -> Self {
        let (sin, cos) = rotation.sin_cos();
        Self {
            x_axis: [cos * scale[0], sin * scale[0]],
            y_axis: [-sin * scale[1], cos * scale[1]],
            translation,
        }
    }

    /// Applies a local transform followed by this transform.
    pub fn compose(self, local: Self) -> Self {
        Self {
            x_axis: self.transform_vector(local.x_axis),
            y_axis: self.transform_vector(local.y_axis),
            translation: self.transform_point(local.translation),
        }
    }

    pub fn transform_point(self, point: [f64; 2]) -> [f64; 2] {
        let [x, y] = self.transform_vector(point);
        [x + self.translation[0], y + self.translation[1]]
    }

    pub fn inverse(self) -> Option<Self> {
        let [a, c] = self.x_axis;
        let [b, d] = self.y_axis;
        let determinant = a * d - b * c;
        if determinant == 0.0 || !determinant.is_finite() {
            return None;
        }
        let mut inverse = Self {
            x_axis: [d / determinant, -c / determinant],
            y_axis: [-b / determinant, a / determinant],
            translation: [0.0, 0.0],
        };
        inverse.translation = inverse.transform_vector(self.translation.map(|value| -value));
        inverse.is_finite().then_some(inverse)
    }

    pub fn is_finite(self) -> bool {
        self.x_axis
            .into_iter()
            .chain(self.y_axis)
            .chain(self.translation)
            .all(f64::is_finite)
    }

    pub fn transform_vector(self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            self.x_axis[0] * x + self.y_axis[0] * y,
            self.x_axis[1] * x + self.y_axis[1] * y,
        ]
    }
}

/// The two directions of the same camera projection. Positive Y points down.
/// Screen coordinates are relative to the top-left of the viewport.
#[derive(Clone, Copy, Debug)]
pub struct CameraProjection {
    world_to_screen: Affine2,
    screen_to_world: Affine2,
}

impl CameraProjection {
    pub fn new(
        camera_to_world: Affine2,
        viewport_size: [u32; 2],
        pixels_per_unit: f64,
    ) -> Option<Self> {
        if viewport_size.contains(&0) || pixels_per_unit <= 0.0 || !pixels_per_unit.is_finite() {
            return None;
        }
        let center = viewport_size.map(|size| f64::from(size) * 0.5);
        let camera_to_screen = Affine2::from_trs(center, 0.0, [pixels_per_unit; 2]);
        let world_to_screen = camera_to_screen.compose(camera_to_world.inverse()?);
        Some(Self {
            world_to_screen,
            screen_to_world: world_to_screen.inverse()?,
        })
    }

    pub fn world_to_screen(self, point: [f64; 2]) -> [f64; 2] {
        self.world_to_screen.transform_point(point)
    }

    pub fn screen_to_world(self, point: [f64; 2]) -> [f64; 2] {
        self.screen_to_world.transform_point(point)
    }

    pub fn screen_to_world_transform(self) -> Affine2 {
        self.screen_to_world
    }

    pub fn world_to_screen_transform(self) -> Affine2 {
        self.world_to_screen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    fn near(actual: [f64; 2], expected: [f64; 2]) {
        assert!(
            actual
                .into_iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-9),
            "{actual:?} differs from {expected:?}"
        );
    }

    #[test]
    fn composes_scaled_rotated_parent_with_child_translation() {
        let parent = Affine2::from_trs([10.0, 20.0], FRAC_PI_2, [2.0, 3.0]);
        let child = Affine2::from_trs([4.0, 2.0], 0.0, [1.0; 2]);
        near(parent.compose(child).transform_point([0.0; 2]), [4.0, 28.0]);
    }

    #[test]
    fn camera_projection_round_trips_when_panned_rotated_and_zoomed() {
        let camera = Affine2::from_trs([4.0, -2.0], FRAC_PI_2, [1.0; 2]);
        let projection = CameraProjection::new(camera, [800, 600], 40.0).unwrap();
        near(projection.world_to_screen([4.0, -2.0]), [400.0, 300.0]);
        near(projection.world_to_screen([4.0, -1.0]), [440.0, 300.0]);
        near(projection.screen_to_world([440.0, 300.0]), [4.0, -1.0]);
    }

    #[test]
    fn zero_scale_and_empty_viewports_have_no_inverse() {
        let flat = Affine2::from_trs([0.0; 2], 0.0, [1.0, 0.0]);
        assert!(flat.inverse().is_none());
        assert!(CameraProjection::new(flat, [800, 600], 16.0).is_none());
        assert!(CameraProjection::new(Affine2::IDENTITY, [800, 0], 16.0).is_none());
    }
}
