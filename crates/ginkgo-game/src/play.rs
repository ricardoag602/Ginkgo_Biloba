//! A playtest runs script hooks on its own copy of the authored scene.

use std::num::NonZeroU32;
use std::path::Path;
use std::time::Duration;

use engine_2d::Affine2;
use engine_core::FixedStep;
use engine_core::profile::{self, UpdateSample};
use engine_scene::{RoomDestination, SHAPE_2D_COMPONENT, Scene, WorldTransforms};
use engine_script::{ObjectEffects, ObjectInput, SCRIPT_COMPONENT, ScriptError, ScriptRuntime};
use serde_json::Value;

use crate::encounter::{Encounter, HEALTH_COMPONENT};
use crate::melee::{self, Melee, MeleeView, Motion, SlashRequest, SweepArc};
use crate::rooms::{self, Doorways};
use crate::world_collision::WorldCollision;

pub const PLAYER_SPAWN: &str = "ginkgo.player_spawn";
pub const STEP_INTERVAL: Duration = Duration::from_nanos(16_666_667);
const MAX_PENDING_SOUNDS: usize = 64;

pub struct PlaySession {
    scene: Scene,
    scripts: ScriptRuntime,
    scripted_objects: Vec<usize>,
    player: Option<usize>,
    layers: Vec<i32>,
    textures: Vec<Option<String>>,
    clock: FixedStep,
    moving: bool,
    encounter: Encounter,
    world: WorldTransforms,
    world_collision: WorldCollision,
    doorways: Doorways,
    pending: Vec<ScriptChange>,
    pending_sounds: Vec<String>,
    sounds: Vec<String>,
    moved: Vec<usize>,
    changes: SceneChanges,
    melee: Melee,
    song_position: Option<Duration>,
}

#[derive(Default)]
pub struct PlayUpdate {
    pub scene_changed: bool,
    pub encounter_changed: bool,
    pub doorway: Option<RoomDestination>,
}

#[derive(Default)]
pub struct SceneChanges {
    pub transformed: Vec<usize>,
    pub resized: Vec<usize>,
    pub textured: Vec<usize>,
    pub layers_changed: bool,
}

impl SceneChanges {
    fn clear(&mut self) {
        self.transformed.clear();
        self.resized.clear();
        self.textured.clear();
        self.layers_changed = false;
    }
}

struct ScriptChange {
    index: usize,
    position: [f32; 2],
    size: Option<Value>,
    layer: i32,
    texture: Option<String>,
}

impl PlaySession {
    pub fn start(project_root: &Path, scene: &Scene) -> Result<Self, ScriptError> {
        let player = rooms::player_index(scene)?;
        let scripted_objects = scene
            .objects
            .iter()
            .enumerate()
            .filter_map(|(index, object)| {
                object
                    .components
                    .contains_key(SCRIPT_COMPONENT)
                    .then_some(index)
            })
            .collect();
        let mut session = Self {
            scene: scene.clone(),
            scripts: ScriptRuntime::load(project_root, scene)?,
            scripted_objects,
            player,
            layers: vec![0; scene.objects.len()],
            textures: vec![None; scene.objects.len()],
            clock: FixedStep::new(STEP_INTERVAL, NonZeroU32::new(5).unwrap()).unwrap(),
            moving: false,
            encounter: Encounter::load(scene, player)?,
            world: WorldTransforms::new(scene)?,
            world_collision: WorldCollision::load(scene)?,
            doorways: Doorways::load(scene, player)?,
            pending: Vec::new(),
            pending_sounds: Vec::new(),
            sounds: Vec::new(),
            moved: Vec::new(),
            changes: SceneChanges::default(),
            melee: Melee::default(),
            song_position: None,
        };
        session.collect_script_changes(|scripts, _, id| scripts.start(id))?;
        session.resolve_world_motion();
        session.apply_script_changes();
        session
            .world
            .refresh(&session.scene, &session.moved, |_| {})?;
        session.changes.clear();
        // An arrival can sit inside a doorway. It only fires after an exit and re-entry.
        session.doorways.scan(session.world.poses(), false);
        Ok(session)
    }

    pub fn enter_room(
        &self,
        project_root: &Path,
        mut scene: Scene,
        arrival: Option<&str>,
    ) -> Result<Self, ScriptError> {
        let from_player = self
            .player
            .ok_or_else(|| ScriptError::Invalid("Room travel needs a player.".into()))?;
        let player = rooms::arrange_arrival(&mut scene, arrival, &self.scene, from_player)?;
        let health = self.encounter.health();
        if let Some(health) = health {
            scene.objects[player].components.insert(
                HEALTH_COMPONENT.into(),
                serde_json::json!({ "max": health.max }),
            );
        }
        let mut next = Self::start(project_root, &scene)?;
        if let Some(health) = health {
            next.encounter.restore_health(health);
        }
        next.song_position = self.song_position;
        Ok(next)
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Script-provided offset within the object's authored render layer.
    pub fn layer(&self, object_index: usize) -> i32 {
        self.layers[object_index]
    }

    pub fn texture(&self, object_index: usize) -> Option<&str> {
        self.textures[object_index].as_deref()
    }

    pub fn has_scripts(&self) -> bool {
        !self.scripted_objects.is_empty()
    }

    pub fn has_room_links(&self) -> bool {
        self.doorways.has_links()
    }

    pub fn drain_sounds(&mut self) -> impl Iterator<Item = String> + '_ {
        self.sounds.drain(..)
    }

    pub fn encounter(&self) -> &Encounter {
        &self.encounter
    }

    pub fn melee(&self) -> MeleeView {
        self.melee.view()
    }

    pub fn set_song_position(&mut self, position: Option<Duration>) {
        self.song_position = position;
    }

    pub fn dash(&mut self, aim: Option<[f64; 2]>) {
        let Some(player) = self
            .active_player()
            .filter(|player| self.scripted_objects.contains(player))
        else {
            return;
        };
        let origin = self.world.poses()[player].transform_point([0.0; 2]);
        let target = aim
            .and_then(|point| self.encounter.target_at(point, self.world.poses()))
            .map(|(_, center)| center);
        let direction = target
            .or(aim)
            .and_then(|point| melee::direction(melee::difference(point, origin)))
            .unwrap_or([0.0, -1.0]);
        self.melee.dash(direction, target);
    }

    pub fn slash(&mut self, aim: [f64; 2], song_position: Option<Duration>) {
        if self.active_player().is_some() && aim.into_iter().all(f64::is_finite) {
            self.melee.slash(SlashRequest {
                aim,
                grade: melee::grade(song_position),
            });
        }
    }

    fn active_player(&self) -> Option<usize> {
        self.player.filter(|_| {
            self.encounter
                .health()
                .is_none_or(|health| health.current > 0)
        })
    }

    fn begin_slash(&mut self, origin: [f64; 2], request: SlashRequest, combo: bool) {
        let facing =
            melee::direction(melee::difference(request.aim, origin)).unwrap_or([0.0, -1.0]);
        let orbit = combo
            .then(|| self.encounter.target_at(request.aim, self.world.poses()))
            .flatten()
            .and_then(|(target, center)| SweepArc::around(origin, center).map(|arc| (target, arc)));
        let arc = orbit.map_or_else(|| SweepArc::front(origin, facing), |(_, arc)| arc);
        let feedback = self.encounter.slash(
            self.world.poses(),
            origin,
            facing,
            orbit.map(|(target, _)| target),
            request.grade,
        );
        self.melee.show_slash(arc, feedback);
    }

    fn movement_input(&mut self, player: usize, axis: [f64; 2], elapsed: Duration) -> ObjectInput {
        let origin = self.world.poses()[player].transform_point([0.0; 2]);
        let mut input = ObjectInput {
            axis,
            ..ObjectInput::default()
        };
        let motion = self.melee.motion(elapsed, origin);
        if matches!(motion, Motion::Walk) {
            return input;
        }
        let Some(inverse) = self.world.parent_pose(player).inverse() else {
            return ObjectInput::default();
        };
        match motion {
            Motion::Dash { direction, limit } => {
                let local = inverse.transform_vector(direction);
                let units = local[0].hypot(local[1]);
                input.axis = melee::direction(local).unwrap_or([0.0; 2]);
                input.dash = true;
                input.dash_limit = limit.map_or(-1.0, |limit| limit * units);
            }
            Motion::Sweep(target) => {
                input.axis = [0.0; 2];
                input.sweep_step = inverse.transform_vector(melee::difference(target, origin));
            }
            Motion::Walk => {}
        }
        input
    }

    pub fn world_transforms(&self) -> &[Affine2] {
        self.world.poses()
    }

    pub fn changes(&self) -> &SceneChanges {
        &self.changes
    }

    pub fn advance(
        &mut self,
        elapsed: Duration,
        axis: [f64; 2],
    ) -> Result<PlayUpdate, ScriptError> {
        self.advance_profiled(elapsed, axis, None)
    }

    pub fn advance_profiled(
        &mut self,
        elapsed: Duration,
        axis: [f64; 2],
        mut sample: Option<&mut UpdateSample>,
    ) -> Result<PlayUpdate, ScriptError> {
        let interval = self.clock.interval();
        self.changes.clear();
        let mut update = PlayUpdate::default();
        let player = self.player;
        let batch = self.clock.advance(elapsed);
        if let Some(sample) = sample.as_mut() {
            sample.fixed_steps = batch.steps;
            sample.discarded = batch.discarded;
        }
        for step in 0..batch.steps {
            let prior_melee = self.melee.view();
            let mut player_input = if let Some(active) = self.active_player() {
                if let Some((request, combo)) = self.melee.next_slash() {
                    let origin = self.world.poses()[active].transform_point([0.0; 2]);
                    profile::time(sample.as_mut().map(|sample| &mut sample.collision), || {
                        self.begin_slash(origin, request, combo);
                    });
                }
                self.movement_input(active, axis, interval)
            } else {
                self.melee.cancel();
                ObjectInput::default()
            };
            let moving = player_input.axis != [0.0; 2];
            player_input.started = moving && !self.moving;
            profile::time(sample.as_mut().map(|sample| &mut sample.scripts), || {
                self.collect_script_changes(|scripts, index, id| {
                    let input = if Some(index) == player {
                        player_input
                    } else {
                        ObjectInput::default()
                    };
                    scripts.update(id, interval, input)
                })
            })?;
            if !self.pending.is_empty() {
                profile::time(sample.as_mut().map(|sample| &mut sample.collision), || {
                    self.resolve_world_motion();
                });
            }
            let scene_changed =
                profile::time(sample.as_mut().map(|sample| &mut sample.scripts), || {
                    self.apply_script_changes()
                });
            if !self.moved.is_empty() {
                let updated =
                    profile::time(sample.as_mut().map(|sample| &mut sample.transforms), || {
                        self.world.refresh(&self.scene, &self.moved, |index| {
                            self.changes.transformed.push(index)
                        })
                    })?;
                if let Some(sample) = sample.as_mut() {
                    sample.transforms_updated += updated;
                }
            }
            update.scene_changed |= scene_changed;
            let (changed, doorway) =
                profile::time(sample.as_mut().map(|sample| &mut sample.collision), || {
                    let changed =
                        self.encounter
                            .advance(interval, self.world.poses(), self.song_position);
                    let can_enter = self.active_player().is_some();
                    (changed, self.doorways.scan(self.world.poses(), can_enter))
                });
            update.encounter_changed |= changed;
            update.encounter_changed |= prior_melee != self.melee.view();
            self.moving = moving;
            update.doorway = doorway;
            if update.doorway.is_some() {
                if let Some(sample) = sample.as_mut() {
                    sample.fixed_steps = step + 1;
                    sample.discarded = sample
                        .discarded
                        .saturating_add(interval * (batch.steps - step - 1));
                }
                break;
            }
        }
        self.changes.transformed.sort_unstable();
        self.changes.transformed.dedup();
        self.changes.resized.sort_unstable();
        self.changes.resized.dedup();
        self.changes.textured.sort_unstable();
        self.changes.textured.dedup();
        Ok(update)
    }

    fn collect_script_changes(
        &mut self,
        mut hook: impl FnMut(&ScriptRuntime, usize, &str) -> Result<Vec<ObjectEffects>, ScriptError>,
    ) -> Result<(), ScriptError> {
        self.moved.clear();
        self.pending.clear();
        self.pending_sounds.clear();
        for &index in &self.scripted_objects {
            let object = &self.scene.objects[index];
            let previous_position = object.transform.position;
            let mut position = previous_position.map(f64::from);
            let mut size = None;
            let mut layer = self.layers[index];
            let mut texture = None;
            for effect in hook(&self.scripts, index, &object.id)? {
                for (coordinate, delta) in position.iter_mut().zip(effect.move_by) {
                    *coordinate += delta;
                }
                size = effect.size.or(size);
                layer = effect.layer.unwrap_or(layer);
                texture = effect.texture.or(texture);
                if let Some(sound) = effect.play_sound {
                    if self.sounds.len() + self.pending_sounds.len() < MAX_PENDING_SOUNDS {
                        self.pending_sounds.push(sound);
                    }
                }
            }
            let position = position.map(|value| value as f32);
            if !position.into_iter().all(f32::is_finite) {
                return Err(ScriptError::Invalid(format!(
                    "script movement exceeds the scene position range for {}",
                    object.id
                )));
            }
            let shape = object.components.get(SHAPE_2D_COMPONENT);
            let new_sprite = shape.is_none() && texture.is_some();
            let size = if new_sprite {
                Some(size.unwrap_or([1.0; 2]))
            } else {
                size
            };
            let size = match size {
                Some(size) if shape.is_some() || new_sprite => {
                    let size = size.map(|value| value as f32);
                    if !size
                        .into_iter()
                        .all(|value| value.is_finite() && value > 0.0)
                    {
                        return Err(ScriptError::Invalid(format!(
                            "script size exceeds the scene shape range for {}",
                            object.id
                        )));
                    }
                    let size = serde_json::json!(size);
                    (shape.and_then(|shape| shape.get("size")) != Some(&size)).then_some(size)
                }
                _ => None,
            };
            let texture = texture.filter(|path| self.texture(index) != Some(path.as_str()));
            if position != previous_position
                || size.is_some()
                || layer != self.layers[index]
                || texture.is_some()
            {
                self.pending.push(ScriptChange {
                    index,
                    position,
                    size,
                    layer,
                    texture,
                });
            }
        }

        Ok(())
    }

    fn resolve_world_motion(&mut self) {
        self.world_collision.refresh(&self.world);
        for change in &mut self.pending {
            let previous = self.scene.objects[change.index].transform.position;
            change.position = self.world_collision.limit_position(
                change.index,
                previous,
                change.position,
                &self.world,
            );
        }
    }

    fn apply_script_changes(&mut self) -> bool {
        let mut changed = false;
        for ScriptChange {
            index,
            position,
            size,
            layer,
            texture,
        } in self.pending.drain(..)
        {
            let object = &mut self.scene.objects[index];
            if position != object.transform.position {
                object.transform.position = position;
                self.moved.push(index);
                changed = true;
            }
            if let Some(size) = size {
                if let Some(shape) = object.components.get_mut(SHAPE_2D_COMPONENT) {
                    shape["size"] = size;
                } else {
                    object.components.insert(
                        SHAPE_2D_COMPONENT.into(),
                        serde_json::json!({
                            "kind": "rectangle", "size": size, "color": [146, 171, 161]
                        }),
                    );
                }
                self.changes.resized.push(index);
                changed = true;
            }
            if layer != self.layers[index] {
                self.layers[index] = layer;
                self.changes.layers_changed = true;
                changed = true;
            }
            if let Some(texture) = texture {
                self.textures[index] = Some(texture);
                self.changes.textured.push(index);
                changed = true;
            }
        }
        self.sounds.append(&mut self.pending_sounds);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encounter::AttackCue;
    use engine_rhythm::TimingGrade;
    use engine_scene::Shape2D;

    #[test]
    fn scene_attachment_drives_speed_size_and_layer() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let player = scene.object_mut("player-spawn").unwrap();
        let settings = &mut player.components.get_mut(SCRIPT_COMPONENT).unwrap()[0]["properties"];
        settings["move_speed"] = serde_json::json!(10.0);
        settings["size"] = serde_json::json!([2.0, 1.0]);

        let mut play = PlaySession::start(&project, &scene).unwrap();
        let index = play.player.unwrap();
        assert_eq!(play.layer(index), 2);
        assert_eq!(
            play.scene().objects[index]
                .component::<Shape2D>(SHAPE_2D_COMPONENT)
                .unwrap()
                .unwrap()
                .size,
            [2.0, 1.0]
        );
        for _ in 0..12 {
            assert!(
                play.advance(STEP_INTERVAL, [1.0, 0.0])
                    .unwrap()
                    .scene_changed
            );
        }
        assert!((play.scene().objects[index].transform.position[0] + 2.0).abs() < 0.00001);
        assert_eq!(play.scene().object("cypress"), scene.object("cypress"));
        assert_eq!(scene.objects[index].transform.position, [-4.0, 0.0]);

        scene.objects[index].components.remove(SCRIPT_COMPONENT);
        let mut play = PlaySession::start(&project, &scene).unwrap();
        assert!(
            !play
                .advance(STEP_INTERVAL, [1.0, 0.0])
                .unwrap()
                .scene_changed
        );
        assert_eq!(play.scene(), &scene);
    }

    #[test]
    fn walking_stops_at_the_north_wall_and_slides_along_it() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let mut play = PlaySession::start(&project, &scene).unwrap();
        let player = play.player.unwrap();
        for _ in 0..80 {
            play.advance(STEP_INTERVAL, [0.0, -1.0]).unwrap();
        }
        let [x, y] = play.scene().objects[player].transform.position;
        assert_eq!(x, -4.0);
        assert!((-4.0..-3.999).contains(&y));
        assert!(
            !play
                .advance(STEP_INTERVAL, [0.0, -1.0])
                .unwrap()
                .scene_changed
        );
        assert!(play.changes().transformed.is_empty());

        for _ in 0..12 {
            play.advance(STEP_INTERVAL, [1.0, -1.0]).unwrap();
        }
        let [slide_x, slide_y] = play.scene().objects[player].transform.position;
        assert!(slide_x > x + 0.65);
        assert_eq!(slide_y, y);
    }

    #[test]
    fn dash_cannot_cross_a_wall_even_from_a_scaled_rotated_parent() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let parent = &mut scene.object_mut("game-camera").unwrap().transform;
        parent.position = [0.0; 2];
        parent.rotation_degrees = -90.0;
        parent.scale = [2.0, 1.0];
        let player = scene.object_mut("player-spawn").unwrap();
        player.parent = Some("game-camera".into());
        player.transform.position = [1.5, -4.0];
        player.components.get_mut(SCRIPT_COMPONENT).unwrap()[0]["properties"]["dash_speed"] =
            serde_json::json!(300.0);

        let mut play = PlaySession::start(&project, &scene).unwrap();
        let player = play.player.unwrap();
        play.dash(None);
        for _ in 0..12 {
            play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        }
        let [x, y] = play.world_transforms()[player].transform_point([0.0; 2]);
        assert!((x + 4.0).abs() < 0.001);
        assert!((-3.5..-3.499).contains(&y));
    }

    #[test]
    fn a_fast_dash_crosses_floor_but_stops_at_the_first_solid_terrain_cell() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        for x in -6..=-2 {
            scene.terrain.set([x, -1], Some(1)); // Mud
            scene.terrain.set([x, -3], Some(4)); // Stone
        }
        scene
            .object_mut("player-spawn")
            .unwrap()
            .components
            .get_mut(SCRIPT_COMPONENT)
            .unwrap()[0]["properties"]["dash_speed"] = serde_json::json!(300.0);

        let mut play = PlaySession::start(&project, &scene).unwrap();
        play.dash(None);
        for _ in 0..9 {
            play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        }
        let player = play.scene().object("player-spawn").unwrap();
        let [x, y] = player.transform.position;
        assert_eq!(x, -4.0);
        assert!((-1.5..-1.499).contains(&y));
        for _ in 0..3 {
            play.advance(STEP_INTERVAL, [1.0, -1.0]).unwrap();
        }
        let [slide_x, slide_y] = play
            .scene()
            .object("player-spawn")
            .unwrap()
            .transform
            .position;
        assert!(slide_x > x);
        assert_eq!(slide_y, y);
    }

    #[test]
    fn mire_crossing_has_a_walkable_trail_and_a_solid_north_barrier() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let scene =
            Scene::from_json(include_str!("../../../scenes/mire-crossing.scene.json")).unwrap();
        let position = |play: &PlaySession| {
            play.scene()
                .object("player-spawn")
                .unwrap()
                .transform
                .position
        };
        let mut play = PlaySession::start(&project, &scene).unwrap();
        for _ in 0..54 {
            play.advance(STEP_INTERVAL, [0.0, -1.0]).unwrap();
        }
        let [x, y] = position(&play);
        assert_eq!(x, -7.0);
        assert!((-1.5..-1.499).contains(&y), "player stopped at {y}");

        let mut play = PlaySession::start(&project, &scene).unwrap();
        for _ in 0..111 {
            play.advance(STEP_INTERVAL, [1.0, 0.0]).unwrap();
        }
        let [x, y] = position(&play);
        assert!(x > 2.0);
        assert_eq!(y, 0.5);
    }

    #[test]
    fn slam_damages_only_players_still_overlapping_at_impact() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let mut play = PlaySession::start(&project, &scene).unwrap();
        let hp = |play: &PlaySession| play.encounter().health().unwrap().current;
        let cue = |play: &PlaySession| play.encounter().cues().next().map(|(_, cue)| cue);
        let step = |play: &mut PlaySession, x| play.advance(STEP_INTERVAL, [x, 0.0]).unwrap();
        for _ in 0..45 {
            step(&mut play, 0.0);
        }
        assert_eq!(cue(&play), None);

        for _ in 0..38 {
            step(&mut play, 1.0);
        }
        assert_eq!(cue(&play), Some(AttackCue::Windup));
        assert_eq!(hp(&play), 100);
        for _ in 0..21 {
            step(&mut play, -1.0); // Dodge after the windup has already started.
        }
        assert_eq!(cue(&play), Some(AttackCue::Impact));
        assert_eq!(hp(&play), 100);

        for _ in 0..45 {
            step(&mut play, 0.0);
        }
        for _ in 0..23 {
            step(&mut play, 1.0);
        }
        assert_eq!(cue(&play), Some(AttackCue::Windup));
        for _ in 0..24 {
            step(&mut play, 0.0);
        }
        assert_eq!(hp(&play), 80);
        for _ in 0..20 {
            step(&mut play, 0.0);
        }
        assert_eq!(hp(&play), 80, "each slam damages the player once");

        for _ in 0..300 {
            step(&mut play, 0.0);
        }
        assert_eq!(hp(&play), 0);
        assert!(
            !step(&mut play, 1.0).scene_changed,
            "the downed player cannot move"
        );
        let restarted = PlaySession::start(&project, &scene).unwrap();
        assert_eq!(hp(&restarted), 100);
        assert_eq!(
            restarted
                .scene()
                .object("player-spawn")
                .unwrap()
                .transform
                .position,
            [-4.0, 0.0]
        );
    }

    #[test]
    fn buffered_dash_slash_sweeps_around_cypress_and_interrupts_once() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let mut play = PlaySession::start(&project, &scene).unwrap();
        let aim = [3.0, 0.0];
        play.dash(Some(aim));
        for _ in 0..4 {
            play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        }
        play.slash(aim, Some(Duration::from_millis(850)));
        for _ in 0..5 {
            play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        }
        assert!(play.melee().combo_ready);
        assert_eq!(play.encounter().enemies().next().unwrap().1.current, 100);
        assert_eq!(play.encounter().cues().next().unwrap().1, AttackCue::Windup);

        play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        let attack = play.melee();
        let arc = attack.arc.unwrap();
        assert!(arc.orbit);
        assert_eq!(arc.center, aim);
        let result = attack.feedback.unwrap();
        assert_eq!(result.grade, Some(TimingGrade::Perfect));
        assert_eq!(result.damage, 35);
        assert!(result.interrupted);
        assert_eq!(
            play.encounter().cues().next().unwrap().1,
            AttackCue::Interrupted
        );
        for _ in 0..5 {
            play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        }
        let spawn = |play: &PlaySession| {
            play.scene()
                .object("player-spawn")
                .unwrap()
                .transform
                .position
        };
        assert!(
            spawn(&play)[1].abs() > 2.0,
            "the player traverses the flank"
        );
        for _ in 0..16 {
            play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        }
        let [x, y] = spawn(&play);
        assert!((x - 5.5).abs() < 0.001 && y.abs() < 0.001);
        assert_eq!(play.encounter().enemies().next().unwrap().1.current, 65);
        assert_eq!(play.encounter().health().unwrap().current, 100);
    }

    #[test]
    fn audible_windup_waits_for_beat_and_off_beat_slash_leaves_it_active() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        scene.object_mut("player-spawn").unwrap().transform.position = [0.0; 2];
        let mut play = PlaySession::start(&project, &scene).unwrap();
        play.set_song_position(Some(Duration::from_millis(500)));
        play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        assert!(play.encounter().cues().next().is_none());

        let windup = Duration::from_millis(650);
        play.set_song_position(Some(windup));
        play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        play.slash([3.0, 0.0], Some(windup));
        play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        assert_eq!(play.encounter().cues().next().unwrap().1, AttackCue::Windup);
        assert_eq!(
            play.melee().feedback.unwrap().grade,
            Some(TimingGrade::OffBeat)
        );
        assert_eq!(play.encounter().enemies().next().unwrap().1.current, 75);
        for _ in 0..20 {
            play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
        }
        assert_eq!(play.encounter().health().unwrap().current, 80);
    }
}
