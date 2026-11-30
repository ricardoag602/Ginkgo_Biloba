use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use engine_2d::{Aabb, Affine2, CameraProjection, Texture2D};
use engine_scene::{
    ARRIVAL_2D_COMPONENT, BOX_COLLIDER_2D_COMPONENT, BoxCollider2D, CAMERA_2D_COMPONENT, Camera2D,
    DOORWAY_2D_COMPONENT, SHAPE_2D_COMPONENT, Scene, SceneError, SceneObject, Shape2D,
};

use crate::textures::Textures;
use crate::tile_image::TileImage;

pub struct Document {
    pub scene: Scene,
    pub shapes: Vec<PlacedShape>,
    pub hierarchy: Vec<HierarchyRow>,
    pub terrain_images: Vec<Option<TileImage>>,
    poses: Vec<Affine2>,
    shape_indices: Vec<Option<usize>>,
    game_cameras: Vec<(usize, f64)>,
    layer_indices: HashMap<String, usize>,
}

pub struct HierarchyRow {
    pub object_index: usize,
    pub depth: usize,
}

pub enum RoomGuide {
    Doorway(Aabb),
    Arrival([f64; 2]),
}

pub struct PlacedShape {
    pub object_index: usize,
    pub shape: Shape2D,
    pub local_to_world: Affine2,
    world_to_local: Option<Affine2>,
    layer_index: usize,
    draw_order: i32,
    pub texture: Option<Rc<Texture2D>>,
}

impl PlacedShape {
    pub fn contains_world(&self, world_point: [f64; 2]) -> bool {
        if let Some(texture) = &self.texture {
            return self
                .world_to_uv()
                .and_then(|uv| texture.sample(uv.transform_point(world_point)))
                .is_some_and(|texel| texel[3] != 0);
        }
        self.contains_shape(world_point)
    }

    pub fn contains_shape(&self, world_point: [f64; 2]) -> bool {
        self.world_to_local
            .is_some_and(|inverse| self.shape.contains(inverse.transform_point(world_point)))
    }

    pub fn world_to_uv(&self) -> Option<Affine2> {
        let local_to_uv = Affine2::from_trs(
            [0.5; 2],
            0.0,
            self.shape.size.map(|side| 1.0 / f64::from(side)),
        );
        Some(local_to_uv.compose(self.world_to_local?))
    }

    pub fn is_visible(&self) -> bool {
        self.world_to_local.is_some()
    }
}

impl Document {
    pub fn load(path: &Path) -> Result<Self, SceneError> {
        Self::from_scene(Scene::load(path)?)
    }

    pub fn from_scene(scene: Scene) -> Result<Self, SceneError> {
        let transforms = scene.world_transforms()?;
        Self::from_resolved_scene(scene, transforms, |_| 0)
    }

    pub fn from_resolved_scene(
        scene: Scene,
        poses: Vec<Affine2>,
        order_offset: impl FnMut(usize) -> i32,
    ) -> Result<Self, SceneError> {
        if poses.len() != scene.objects.len() {
            return Err(SceneError::Invalid(
                "viewport poses do not match scene objects".into(),
            ));
        }
        let mut shapes = Vec::new();
        let shape_indices = vec![None; scene.objects.len()];
        let mut game_cameras = Vec::new();
        let layer_indices: HashMap<_, _> = scene
            .render_layers
            .iter()
            .enumerate()
            .map(|(index, layer)| (layer.id.clone(), index))
            .collect();
        for (index, (object, &local_to_world)) in scene.objects.iter().zip(&poses).enumerate() {
            if let Some(camera) = object.component::<Camera2D>(CAMERA_2D_COMPONENT)? {
                game_cameras.push((index, f64::from(camera.zoom)));
            }
            if let Some(shape) = object.component::<Shape2D>(SHAPE_2D_COMPONENT)? {
                shapes.push(place_shape(
                    index,
                    object,
                    shape,
                    local_to_world,
                    &layer_indices,
                )?);
            }
        }
        let hierarchy = hierarchy_rows(&scene);
        let mut document = Self {
            scene,
            shapes,
            hierarchy,
            terrain_images: Vec::new(),
            poses,
            shape_indices,
            game_cameras,
            layer_indices,
        };
        document.sort_shapes(order_offset);
        Ok(document)
    }

    pub fn sync_geometry(
        &mut self,
        scene: &Scene,
        poses: &[Affine2],
        transformed: &[usize],
        resized: &[usize],
    ) -> Result<bool, SceneError> {
        for &index in transformed {
            let pose = poses[index];
            self.poses[index] = pose;
            self.scene.objects[index].transform = scene.objects[index].transform;
            if let Some(placed) = self.shape_indices[index] {
                let shape = &mut self.shapes[placed];
                shape.local_to_world = pose;
                shape.world_to_local = pose.inverse();
            }
        }
        let mut added = false;
        for &index in resized {
            let object = &scene.objects[index];
            let component = object
                .component::<Shape2D>(SHAPE_2D_COMPONENT)?
                .ok_or_else(|| {
                    SceneError::Invalid(format!("object {} has no shape to resize", object.id))
                })?;
            if let Some(placed) = self.shape_indices[index] {
                self.shapes[placed].shape = component;
            } else {
                let shape =
                    place_shape(index, object, component, poses[index], &self.layer_indices)?;
                self.shape_indices[index] = Some(self.shapes.len());
                self.shapes.push(shape);
                added = true;
            }
            self.scene.objects[index].components.insert(
                SHAPE_2D_COMPONENT.to_owned(),
                object.components[SHAPE_2D_COMPONENT].clone(),
            );
        }
        Ok(added)
    }

    pub fn set_texture(&mut self, index: usize, texture: Option<Rc<Texture2D>>) {
        if let Some(placed) = self.shape_indices[index] {
            self.shapes[placed].texture = texture;
        }
    }

    pub fn load_terrain_images(&mut self, textures: &mut Textures) {
        self.terrain_images = self
            .scene
            .terrain
            .palette
            .iter()
            .map(|tile| {
                tile.sprite
                    .as_ref()
                    .and_then(|sprite| textures.tile(sprite))
            })
            .collect();
    }

    pub fn tile_image(&self, index: usize) -> Option<&TileImage> {
        self.terrain_images.get(index)?.as_ref()
    }

    pub fn sort_shapes(&mut self, mut order_offset: impl FnMut(usize) -> i32) {
        self.shapes.sort_unstable_by_key(|shape| {
            let order = i64::from(shape.draw_order) + i64::from(order_offset(shape.object_index));
            (shape.layer_index, order, shape.object_index)
        });
        for (index, shape) in self.shapes.iter().enumerate() {
            self.shape_indices[shape.object_index] = Some(index);
        }
    }

    pub fn collider(&self, id: &str) -> Option<Aabb> {
        let index = self
            .scene
            .objects
            .iter()
            .position(|object| object.id == id)?;
        self.box_bounds(index)
    }

    fn box_bounds(&self, index: usize) -> Option<Aabb> {
        let collider = self.scene.objects[index]
            .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)
            .ok()??;
        Aabb::from_local_box(collider.size, self.poses[index])
    }

    pub fn room_guides(&self) -> impl Iterator<Item = (&SceneObject, RoomGuide)> {
        self.scene
            .objects
            .iter()
            .enumerate()
            .filter_map(|(index, object)| {
                if object.components.contains_key(DOORWAY_2D_COMPONENT) {
                    self.box_bounds(index)
                        .map(|bounds| (object, RoomGuide::Doorway(bounds)))
                } else if object.components.contains_key(ARRIVAL_2D_COMPONENT) {
                    Some((
                        object,
                        RoomGuide::Arrival(self.poses[index].transform_point([0.0; 2])),
                    ))
                } else {
                    None
                }
            })
    }

    pub fn game_projection(&self, size: [u32; 2]) -> Option<CameraProjection> {
        let (pose, zoom) = self
            .game_cameras
            .iter()
            .map(|&(index, zoom)| (self.poses[index], zoom))
            .find(|(pose, _)| pose.inverse().is_some())?;
        CameraProjection::new(pose, size, base_scale(size) * zoom)
    }

    /// Traverses the draw order from front to back to select the visible object.
    pub fn pick(&self, projection: CameraProjection, pixel: [f64; 2]) -> Option<&SceneObject> {
        let world = projection.screen_to_world(pixel);
        if let Some(shape) = self
            .shapes
            .iter()
            .rev()
            .find(|shape| shape.contains_world(world))
        {
            return Some(&self.scene.objects[shape.object_index]);
        }
        self.room_guides().find_map(|(object, guide)| {
            let hit = match guide {
                RoomGuide::Doorway(bounds) => {
                    let [min, _, max, _] = bounds.corners();
                    (0..2).all(|axis| {
                        (f64::from(min[axis])..=f64::from(max[axis])).contains(&world[axis])
                    })
                }
                RoomGuide::Arrival(world) => {
                    let center = projection.world_to_screen(world);
                    (center[0] - pixel[0]).hypot(center[1] - pixel[1]) <= 8.0
                }
            };
            hit.then_some(object)
        })
    }
}

fn place_shape(
    object_index: usize,
    object: &SceneObject,
    shape: Shape2D,
    local_to_world: Affine2,
    layer_indices: &HashMap<String, usize>,
) -> Result<PlacedShape, SceneError> {
    let placement = object.render_layer()?;
    let layer_index = *layer_indices.get(&placement.layer).ok_or_else(|| {
        SceneError::Invalid(format!(
            "object {} references unknown render layer {}",
            object.id, placement.layer
        ))
    })?;
    Ok(PlacedShape {
        object_index,
        shape,
        local_to_world,
        world_to_local: local_to_world.inverse(),
        layer_index,
        draw_order: placement.order,
        texture: None,
    })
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
    use engine_scene::{BACKGROUND_LAYER, FOREGROUND_LAYER, RENDER_LAYER_2D_COMPONENT};

    const SWAMP: &str = include_str!("../../../scenes/swamp-test.scene.json");

    #[test]
    fn layer_sorting_uses_order_within_each_layer_even_at_script_offset_limits() {
        let mut scene = Scene::from_json(SWAMP).unwrap();
        let mut foreground = scene.object("cypress").unwrap().clone();
        foreground.id = "reeds".into();
        foreground.components.insert(
            RENDER_LAYER_2D_COMPONENT.into(),
            serde_json::json!({"layer":"foreground", "order": i32::MIN}),
        );
        scene.objects.insert(0, foreground);
        let mut background = scene.object("cypress").unwrap().clone();
        background.id = "grass".into();
        background.components.insert(
            RENDER_LAYER_2D_COMPONENT.into(),
            serde_json::json!({"layer":"background", "order": i32::MAX}),
        );
        scene.objects.push(background);
        let mut rock = scene.object("cypress").unwrap().clone();
        rock.id = "rock".into();
        rock.components.insert(
            RENDER_LAYER_2D_COMPONENT.into(),
            serde_json::json!({"layer":"gameplay", "order": -1}),
        );
        scene.objects.push(rock);

        let mut document = Document::from_scene(scene).unwrap();
        let projection = SceneCamera::default().projection([800, 540]).unwrap();
        let point = projection.world_to_screen([3.0, 0.0]);
        assert_eq!(document.pick(projection, point).unwrap().id, "reeds");
        let indices = document
            .scene
            .objects
            .iter()
            .map(|object| object.render_layer().unwrap().layer)
            .collect::<Vec<_>>();
        document.sort_shapes(|index| match indices[index].as_str() {
            BACKGROUND_LAYER => i32::MAX,
            FOREGROUND_LAYER => i32::MIN,
            _ => 0,
        });
        assert_eq!(document.pick(projection, point).unwrap().id, "reeds");
        let visible = document
            .shapes
            .iter()
            .rev()
            .filter(|shape| shape.contains_world([3.0, 0.0]))
            .map(|shape| document.scene.objects[shape.object_index].id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(visible, ["reeds", "cypress", "rock", "grass"]);
    }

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
