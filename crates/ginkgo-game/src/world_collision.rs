use engine_2d::{Aabb, Affine2};
use engine_scene::{
    BOX_COLLIDER_2D_COMPONENT, BoxCollider2D, CellBounds, Scene, SceneError, TileGrid,
    WorldTransforms,
};

pub(crate) struct WorldCollision {
    boxes: Vec<Option<[f32; 2]>>,
    solids: Vec<Solid>,
    solid_terrain: TileGrid<()>,
}

struct Solid {
    index: usize,
    size: [f32; 2],
    pose: Option<Affine2>,
    bounds: Option<Aabb>,
}

impl WorldCollision {
    pub(crate) fn load(scene: &Scene) -> Result<Self, SceneError> {
        let mut boxes = Vec::with_capacity(scene.objects.len());
        let mut solids = Vec::new();
        for (index, object) in scene.objects.iter().enumerate() {
            let collider = object.component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)?;
            if let Some(collider) = collider.filter(|collider| collider.solid) {
                solids.push(Solid {
                    index,
                    size: collider.size,
                    pose: None,
                    bounds: None,
                });
            }
            boxes.push(collider.map(|collider| collider.size));
        }
        let mut solid_terrain = TileGrid::default();
        for (cell, &tile) in scene.terrain.cells.iter() {
            if scene.terrain.palette[usize::from(tile)].solid {
                solid_terrain.set(cell, Some(()));
            }
        }
        Ok(Self {
            boxes,
            solids,
            solid_terrain,
        })
    }

    pub(crate) fn refresh(&mut self, world: &WorldTransforms) {
        for solid in &mut self.solids {
            let pose = world.poses()[solid.index];
            if solid.pose != Some(pose) {
                solid.pose = Some(pose);
                solid.bounds = Aabb::from_local_box(solid.size, pose);
            }
        }
    }

    pub(crate) fn limit_position(
        &self,
        index: usize,
        previous: [f32; 2],
        desired: [f32; 2],
        world: &WorldTransforms,
    ) -> [f32; 2] {
        if desired == previous || (self.solids.is_empty() && self.solid_terrain.is_empty()) {
            return desired;
        }
        let Some(body) =
            self.boxes[index].and_then(|size| Aabb::from_local_box(size, world.poses()[index]))
        else {
            return desired;
        };

        let parent = world.parent_pose(index);
        let delta = parent.transform_vector([
            f64::from(desired[0]) - f64::from(previous[0]),
            f64::from(desired[1]) - f64::from(previous[1]),
        ]);
        let obstacles = self.solids.iter().filter_map(|solid| {
            // A moving object and the parts in its own parent-child chain share motion.
            if world.is_in_subtree(index, solid.index) || world.is_in_subtree(solid.index, index) {
                return None;
            }
            solid.bounds
        });
        let terrain = (!self.solid_terrain.is_empty())
            .then(|| swept_cells(body, delta))
            .flatten()
            .into_iter()
            .flat_map(|area| self.solid_terrain.in_bounds(area))
            .filter_map(|(cell, ())| {
                let from = cell.map(|axis| axis as f32);
                Aabb::new(from, from.map(|axis| axis + 1.0))
            });
        let allowed = body.move_and_slide(delta, obstacles.chain(terrain));
        if allowed == delta {
            return desired;
        }

        let Some(inverse) = parent.inverse() else {
            return previous;
        };
        let local = inverse.transform_vector(allowed);
        let limited = std::array::from_fn(|axis| (f64::from(previous[axis]) + local[axis]) as f32);
        if limited.into_iter().all(f32::is_finite) {
            limited
        } else {
            previous
        }
    }
}

fn swept_cells(body: Aabb, delta: [f64; 2]) -> Option<CellBounds> {
    let [min, _, max, _] = body.corners();
    let min = std::array::from_fn(|axis| f64::from(min[axis]) + delta[axis].min(0.0));
    let max = std::array::from_fn(|axis| f64::from(max[axis]) + delta[axis].max(0.0));
    CellBounds::covering(min, max)
}
