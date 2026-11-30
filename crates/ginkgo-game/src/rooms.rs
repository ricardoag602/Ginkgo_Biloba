use engine_2d::{Aabb, Affine2};
use engine_scene::{
    ARRIVAL_2D_COMPONENT, BOX_COLLIDER_2D_COMPONENT, BoxCollider2D, DOORWAY_2D_COMPONENT,
    Doorway2D, Prefab, RoomDestination, Scene, SceneError, WorldTransforms,
};
use engine_script::ScriptError;

use crate::PREFAB_REFERENCES;
use crate::play::PLAYER_SPAWN;

pub(crate) struct Doorways {
    player: Option<(usize, [f32; 2])>,
    triggers: Vec<Trigger>,
}

struct Trigger {
    index: usize,
    size: [f32; 2],
    destination: RoomDestination,
    pose: Option<Affine2>,
    bounds: Option<Aabb>,
    inside: bool,
}

impl Doorways {
    pub(crate) fn has_links(&self) -> bool {
        !self.triggers.is_empty()
    }

    pub(crate) fn load(scene: &Scene, player: Option<usize>) -> Result<Self, SceneError> {
        let player = if let Some(index) = player {
            scene.objects[index]
                .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)?
                .map(|collider| (index, collider.size))
        } else {
            None
        };
        let mut triggers = Vec::new();
        if player.is_some() {
            for (index, object) in scene.objects.iter().enumerate() {
                let Some(destination) = object
                    .component::<Doorway2D>(DOORWAY_2D_COMPONENT)?
                    .and_then(|doorway| doorway.destination)
                else {
                    continue;
                };
                let size = object
                    .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)?
                    .ok_or_else(|| {
                        SceneError::Invalid(format!("Doorway {} has no box collider.", object.id))
                    })?
                    .size;
                triggers.push(Trigger {
                    index,
                    size,
                    destination,
                    pose: None,
                    bounds: None,
                    inside: false,
                });
            }
        }
        Ok(Self { player, triggers })
    }

    pub(crate) fn scan(&mut self, poses: &[Affine2], can_enter: bool) -> Option<RoomDestination> {
        if self.triggers.is_empty() {
            return None;
        }
        let body = self
            .player
            .and_then(|(index, size)| Aabb::from_local_box(size, poses[index]));
        let mut destination = None;
        for door in &mut self.triggers {
            let pose = poses[door.index];
            if door.pose != Some(pose) {
                door.pose = Some(pose);
                door.bounds = Aabb::from_local_box(door.size, pose);
            }
            let inside = body
                .zip(door.bounds)
                .is_some_and(|(body, doorway)| body.overlaps(doorway));
            if can_enter && inside && !door.inside && destination.is_none() {
                destination = Some(door.destination.clone());
            }
            door.inside = inside;
        }
        destination
    }
}

pub(crate) fn player_index(scene: &Scene) -> Result<Option<usize>, ScriptError> {
    let mut spawns = scene
        .objects
        .iter()
        .enumerate()
        .filter(|(_, object)| object.components.contains_key(PLAYER_SPAWN));
    let player = spawns.next().map(|(index, _)| index);
    if spawns.next().is_some() {
        return Err(ScriptError::Invalid(
            "Play expects at most one ginkgo.player_spawn in the scene".into(),
        ));
    }
    Ok(player)
}

pub(crate) fn arrange_arrival(
    scene: &mut Scene,
    marker: Option<&str>,
    from_scene: &Scene,
    from_player: usize,
) -> Result<usize, ScriptError> {
    let target_player = player_index(scene)?;
    let Some(marker) = marker else {
        return target_player.ok_or_else(|| {
            ScriptError::Invalid(format!(
                "{} needs a Player Spawn or a linked arrival marker.",
                scene.name
            ))
        });
    };
    let marker_index = scene
        .objects
        .iter()
        .position(|object| {
            object.id == marker && object.components.contains_key(ARRIVAL_2D_COMPONENT)
        })
        .ok_or_else(|| {
            ScriptError::Invalid(format!("{} has no arrival marker {marker}.", scene.name))
        })?;
    let transforms = WorldTransforms::new(scene)?;
    let destination = transforms.poses()[marker_index].transform_point([0.0; 2]);
    if let Some(index) = target_player {
        let inverse = transforms.parent_pose(index).inverse().ok_or_else(|| {
            ScriptError::Invalid(
                "The destination Player Spawn has a singular parent transform.".into(),
            )
        })?;
        scene.objects[index].transform.position =
            finite_position(inverse.transform_point(destination))?;
        return Ok(index);
    }

    let traveler = &from_scene.objects[from_player];
    let prefab = Prefab::capture(from_scene, &traveler.id, &traveler.name, PREFAB_REFERENCES)?;
    let placement = prefab.place(scene, finite_position(destination)?, PREFAB_REFERENCES)?;
    let offset = scene.objects.len();
    let index = placement
        .objects
        .iter()
        .position(|object| object.id == placement.root)
        .expect("the traveler prefab has its root");
    scene.render_layers = placement.render_layers;
    scene.objects.extend(placement.objects);
    Ok(offset + index)
}

fn finite_position(world: [f64; 2]) -> Result<[f32; 2], ScriptError> {
    let position = world.map(|value| value as f32);
    if !position.into_iter().all(f32::is_finite) {
        return Err(ScriptError::Invalid(
            "The room arrival exceeds the scene position range.".into(),
        ));
    }
    Ok(position)
}
