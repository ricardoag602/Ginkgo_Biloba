use std::collections::HashMap;
use std::path::Path;

use engine_2d::{Affine2, CameraProjection};
use engine_scene::{
    CAMERA_2D_COMPONENT, Camera2D, SHAPE_2D_COMPONENT, Scene, SceneError, SceneObject, Shape2D,
};

pub struct Document {
    pub scene: Scene,
    pub shapes: Vec<PlacedShape>,
    pub hierarchy: Vec<HierarchyRow>,
    game_camera: Option<(Affine2, f64)>,
}

pub struct HierarchyRow {
    pub object_index: usize,
    pub depth: usize,
}

pub struct PlacedShape {
    pub object_index: usize,
    pub shape: Shape2D,
    pub local_to_world: Affine2,
    world_to_local: Affine2,
}

impl PlacedShape {
    pub fn contains_world(&self, world_point: [f64; 2]) -> bool {
        self.shape
            .contains(self.world_to_local.transform_point(world_point))
    }
}

impl Document {
    pub fn load(path: &Path) -> Result<Self, SceneError> {
        Self::from_scene(Scene::load(path)?)
    }

    pub fn from_scene(scene: Scene) -> Result<Self, SceneError> {
        let transforms = scene.world_transforms()?;
        let mut shapes = Vec::new();
        let mut game_camera = None;
        for (index, (object, local_to_world)) in scene.objects.iter().zip(transforms).enumerate() {
            let Some(world_to_local) = local_to_world.inverse() else {
                continue; // A zero-area transform cannot produce a visible shape.
            };
            if game_camera.is_none() {
                game_camera = object
                    .component::<Camera2D>(CAMERA_2D_COMPONENT)?
                    .map(|camera| (local_to_world, f64::from(camera.zoom)));
            }
            if let Some(shape) = object.component::<Shape2D>(SHAPE_2D_COMPONENT)? {
                shapes.push(PlacedShape {
                    object_index: index,
                    shape,
                    local_to_world,
                    world_to_local,
                });
            }
        }
        let hierarchy = hierarchy_rows(&scene);
        Ok(Self {
            scene,
            shapes,
            hierarchy,
            game_camera,
        })
    }

    pub fn game_projection(&self, size: [u32; 2]) -> Option<CameraProjection> {
        let (camera_pose, zoom) = self.game_camera?;
        CameraProjection::new(camera_pose, size, base_scale(size) * zoom)
    }

    /// Traverses the draw order from front to back to select the visible object.
    pub fn pick(&self, projection: CameraProjection, pixel: [f64; 2]) -> Option<&SceneObject> {
        let world = projection.screen_to_world(pixel);
        let shape = self
            .shapes
            .iter()
            .rev()
            .find(|shape| shape.contains_world(world))?;
        Some(&self.scene.objects[shape.object_index])
    }
}

fn hierarchy_rows(scene: &Scene) -> Vec<HierarchyRow> {
    let mut children = HashMap::<Option<&str>, Vec<usize>>::new();
    for (index, object) in scene.objects.iter().enumerate() {
        children
            .entry(object.parent.as_deref())
            .or_default()
            .push(index);
    }
    let mut pending = Vec::new();
    if let Some(roots) = children.get(&None) {
        pending.extend(roots.iter().rev().map(|&index| (index, 0)));
    }
    let mut rows = Vec::with_capacity(scene.objects.len());
    while let Some((object_index, depth)) = pending.pop() {
        rows.push(HierarchyRow {
            object_index,
            depth,
        });
        let id = scene.objects[object_index].id.as_str();
        if let Some(children) = children.get(&Some(id)) {
            pending.extend(children.iter().rev().map(|&index| (index, depth + 1)));
        }
    }
    rows
}

#[derive(Default)]
pub struct SceneCamera {
    pub center: [f64; 2],
    pub zoom_exponent: f64,
}

impl SceneCamera {
    pub fn projection(&self, size: [u32; 2]) -> Option<CameraProjection> {
        let pose = Affine2::from_trs(self.center, 0.0, [1.0; 2]);
        CameraProjection::new(
            pose,
            size,
            base_scale(size) * 1.2_f64.powf(self.zoom_exponent),
        )
    }

    pub fn pan(&mut self, size: [u32; 2], from: [f64; 2], to: [f64; 2]) {
        if let Some(projection) = self.projection(size) {
            self.move_center(
                projection.screen_to_world(from),
                projection.screen_to_world(to),
            );
        }
    }

    pub fn zoom_at(&mut self, size: [u32; 2], pixel: [f64; 2], steps: f64) {
        let Some(previous) = self.projection(size) else {
            return;
        };
        self.zoom_exponent = (self.zoom_exponent + steps).clamp(-7.0, 10.0);
        if let Some(current) = self.projection(size) {
            self.move_center(
                previous.screen_to_world(pixel),
                current.screen_to_world(pixel),
            );
        }
    }

    fn move_center(&mut self, previous: [f64; 2], current: [f64; 2]) {
        self.center[0] += previous[0] - current[0];
        self.center[1] += previous[1] - current[1];
    }
}

fn base_scale([width, height]: [u32; 2]) -> f64 {
    (f64::from(width) / 21.0).min(f64::from(height) / 14.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWAMP: &str = include_str!("../../../scenes/swamp-test.scene.json");

    #[test]
    fn resolves_and_picks_a_moved_scene_object_after_parent_transform_pan_and_zoom() {
        let mut scene = Scene::from_json(SWAMP).unwrap();
        scene.object_mut("cypress").unwrap().transform.position = [5.0, 2.0];
        let parent = &mut scene.object_mut("clearing").unwrap().transform;
        parent.position = [2.0, -3.0];
        parent.rotation_degrees = 90.0;
        parent.scale = [2.0, 1.0];
        scene.objects.reverse(); // Parent references also work when children appear first.

        let document = Document::from_scene(scene).unwrap();
        let mut camera = SceneCamera::default();
        let size = [800, 540];
        camera.pan(size, [400.0, 270.0], [435.0, 105.0]);
        camera.zoom_at(size, [430.0, 240.0], 2.0);
        let projection = camera.projection(size).unwrap();

        let world_cypress_center = [0.0, 7.0];
        let pixel = projection.world_to_screen(world_cypress_center);
        assert_eq!(document.pick(projection, pixel).unwrap().id, "cypress");

        // A point in the ellipse's bounding rectangle, outside the curved edge, misses.
        let corner = projection.world_to_screen([-0.9, 8.8]);
        assert!(document.pick(projection, corner).is_none());
    }

    #[test]
    fn zoom_around_cursor_keeps_the_same_world_point_under_it() {
        let size = [810, 450];
        let mut camera = SceneCamera::default();
        let cursor = [670.0, 120.0];
        let previous = camera.projection(size).unwrap().screen_to_world(cursor);
        camera.zoom_at(size, cursor, 1.0);
        let current = camera.projection(size).unwrap().screen_to_world(cursor);
        assert!((previous[0] - current[0]).abs() < 1e-9);
        assert!((previous[1] - current[1]).abs() < 1e-9);
    }

    #[test]
    fn selection_follows_draw_order_and_scene_camera_leaves_game_framing_intact() {
        let mut scene = Scene::from_json(SWAMP).unwrap();
        let mut overlapping = scene.object("cypress").unwrap().clone();
        overlapping.id = "top".into();
        scene.objects.push(overlapping);
        let document = Document::from_scene(scene).unwrap();
        let mut scene_camera = SceneCamera::default();
        let size = [800, 500];
        let target = [3.0, 0.0];
        let game_pixel = document
            .game_projection(size)
            .unwrap()
            .world_to_screen(target);
        scene_camera.pan(size, [400.0, 250.0], [630.0, 110.0]);
        let projection = scene_camera.projection(size).unwrap();
        let scene_pixel = projection.world_to_screen(target);
        assert_ne!(scene_pixel, game_pixel);
        assert_eq!(document.pick(projection, scene_pixel).unwrap().id, "top");
        assert_eq!(
            document
                .game_projection(size)
                .unwrap()
                .world_to_screen(target),
            game_pixel
        );
    }
}
