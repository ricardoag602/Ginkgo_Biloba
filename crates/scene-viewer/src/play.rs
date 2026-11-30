use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use engine_core::profile::{self, UpdateSample};
use engine_scene::{RoomDestination, Scene, SceneError};
use ginkgo_game::encounter::Encounter;
use ginkgo_game::melee::MeleeView;
use ginkgo_game::play::{PlaySession, STEP_INTERVAL};
use winit::keyboard::KeyCode;

use crate::document::Document;
use crate::textures::Textures;
use crate::workspace::project_root;

const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(230);

pub struct PlayPreview {
    session: PlaySession,
    pub document: Document,
    movement: MovementKeys,
    last_tick: Instant,
    last_w: Option<Instant>,
    textures: Textures,
    project: PathBuf,
    starting_room: Option<(PathBuf, Scene)>,
    room_notice: Option<String>,
    outgoing_sounds: Vec<String>,
}

impl PlayPreview {
    pub fn start(scene: &Scene) -> Result<Self, Box<dyn Error>> {
        Self::start_in_project(scene, &project_root())
    }

    pub(crate) fn start_in_project(scene: &Scene, project: &Path) -> Result<Self, Box<dyn Error>> {
        let session = PlaySession::start(project, scene)?;
        let mut textures = Textures::new(project)?;
        let document = live_document(&session, &mut textures)?;
        Ok(Self {
            session,
            document,
            movement: MovementKeys::default(),
            last_tick: Instant::now(),
            last_w: None,
            textures,
            project: project.to_path_buf(),
            starting_room: None,
            room_notice: None,
            outgoing_sounds: Vec::new(),
        })
    }

    pub(crate) fn start_from_source(
        scene: &Scene,
        project: &Path,
        source: &Path,
    ) -> Result<Self, Box<dyn Error>> {
        let mut play = Self::start_in_project(scene, project)?;
        if let Ok(source) = source.canonicalize() {
            play.starting_room = Some((source, scene.clone()));
        }
        Ok(play)
    }

    pub fn take_texture_warning(&mut self) -> Option<String> {
        self.textures.take_warning()
    }

    pub fn has_scripts(&self) -> bool {
        self.session.has_scripts()
    }

    pub fn uses_rhythm(&self) -> bool {
        self.encounter().health().is_some() || self.session.has_room_links()
    }

    pub fn take_room_notice(&mut self) -> Option<String> {
        self.room_notice.take()
    }

    pub fn drain_sounds(&mut self) -> impl Iterator<Item = String> + '_ {
        self.outgoing_sounds
            .drain(..)
            .chain(self.session.drain_sounds())
    }

    pub fn set_key(&mut self, key: KeyCode, pressed: bool) {
        self.movement.set(key, pressed);
    }

    pub fn clear_input(&mut self) {
        self.movement = MovementKeys::default();
        self.last_w = None;
    }

    pub fn key_input(&mut self, key: KeyCode, pressed: bool, now: Instant, aim: Option<[f64; 2]>) {
        let tap = key == KeyCode::KeyW && pressed && !self.movement.up;
        self.set_key(key, pressed);
        if tap {
            if self
                .last_w
                .is_some_and(|last| now.saturating_duration_since(last) <= DOUBLE_TAP_WINDOW)
            {
                self.last_w = None;
                self.session.dash(aim);
            } else {
                self.last_w = Some(now);
            }
        }
    }

    pub fn aim(&self, size: [u32; 2], pixel: [f64; 2]) -> Option<[f64; 2]> {
        Some(self.document.game_projection(size)?.screen_to_world(pixel))
    }

    pub fn slash(&mut self, aim: [f64; 2], song_position: Option<Duration>) {
        self.session.slash(aim, song_position);
    }

    pub fn set_song_position(&mut self, song_position: Option<Duration>) {
        self.session.set_song_position(song_position);
    }

    pub fn melee(&self) -> MeleeView {
        self.session.melee()
    }

    pub fn encounter(&self) -> &Encounter {
        self.session.encounter()
    }

    pub fn next_tick(&self) -> Instant {
        self.last_tick + STEP_INTERVAL
    }

    pub fn tick(
        &mut self,
        now: Instant,
        sample: Option<&mut UpdateSample>,
    ) -> Result<bool, Box<dyn Error>> {
        if now < self.next_tick() {
            return Ok(false);
        }
        let elapsed = now.duration_since(self.last_tick);
        self.last_tick = now;
        self.advance(elapsed, sample)
    }

    pub fn advance(
        &mut self,
        elapsed: Duration,
        mut sample: Option<&mut UpdateSample>,
    ) -> Result<bool, Box<dyn Error>> {
        let start = sample.as_ref().map(|_| Instant::now());
        let update =
            self.session
                .advance_profiled(elapsed, self.movement.axis(), sample.as_deref_mut())?;
        let switched = update.doorway.as_ref().is_some_and(|destination| {
            profile::time(
                sample.as_mut().map(|sample| &mut sample.viewport_sync),
                || self.follow_doorway(destination),
            )
        });
        if update.scene_changed && !switched {
            profile::time(
                sample.as_mut().map(|sample| &mut sample.viewport_sync),
                || {
                    let changes = self.session.changes();
                    let added_shapes = self.document.sync_geometry(
                        self.session.scene(),
                        self.session.world_transforms(),
                        &changes.transformed,
                        &changes.resized,
                    )?;
                    if changes.layers_changed || added_shapes {
                        self.document.sort_shapes(|index| self.session.layer(index));
                    }
                    for &index in &changes.textured {
                        let texture = self
                            .session
                            .texture(index)
                            .and_then(|path| self.textures.get(path));
                        self.document.set_texture(index, texture);
                    }
                    Ok::<(), SceneError>(())
                },
            )?;
        }
        if let Some((sample, start)) = sample.zip(start) {
            sample.total = start.elapsed();
        }
        Ok(update.scene_changed || update.encounter_changed || update.doorway.is_some())
    }

    fn follow_doorway(&mut self, destination: &RoomDestination) -> bool {
        let mut prepare = || -> Result<(PlaySession, Document), Box<dyn Error>> {
            let path = destination.resolve(&self.project)?;
            let scene = match &self.starting_room {
                Some((source, scene)) if source == &path => scene.clone(),
                _ => Scene::load(&path)?,
            };
            let session =
                self.session
                    .enter_room(&self.project, scene, destination.arrival.as_deref())?;
            let document = live_document(&session, &mut self.textures)?;
            Ok((session, document))
        };
        let (session, document) = match prepare() {
            Ok(room) => room,
            Err(error) => {
                self.room_notice = Some(format!("Could not enter the doorway. {error}"));
                return false;
            }
        };
        self.outgoing_sounds.extend(self.session.drain_sounds());
        self.room_notice = Some(format!("Entered {}.", document.scene.name));
        self.session = session;
        self.document = document;
        self.last_tick = self.last_tick.max(Instant::now());
        self.last_w = None;
        true
    }
}

fn live_document(session: &PlaySession, textures: &mut Textures) -> Result<Document, SceneError> {
    let mut document = Document::from_resolved_scene(
        session.scene().clone(),
        session.world_transforms().to_vec(),
        |index| session.layer(index),
    )?;
    document.load_terrain_images(textures);
    for index in 0..session.scene().objects.len() {
        if let Some(path) = session.texture(index) {
            document.set_texture(index, textures.get(path));
        }
    }
    Ok(document)
}

#[derive(Default)]
struct MovementKeys {
    up: bool,
    left: bool,
    down: bool,
    right: bool,
}

impl MovementKeys {
    fn set(&mut self, key: KeyCode, pressed: bool) {
        match key {
            KeyCode::KeyW => self.up = pressed,
            KeyCode::KeyA => self.left = pressed,
            KeyCode::KeyS => self.down = pressed,
            KeyCode::KeyD => self.right = pressed,
            _ => {}
        }
    }

    fn axis(&self) -> [f64; 2] {
        [
            f64::from(self.right) - f64::from(self.left),
            f64::from(self.down) - f64::from(self.up),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_swamp_rooms_make_a_round_trip_with_health_and_rhythm() {
        use engine_rhythm::TimingGrade;

        let project = project_root();
        let source = project.join("scenes/swamp-test.scene.json");
        let mut authored = Scene::load(&source).unwrap();
        authored.name = "Unsaved Swamp Test Room".into();
        let mut play = PlayPreview::start_from_source(&authored, &project, &source).unwrap();
        let player = |play: &PlayPreview| {
            play.document
                .scene
                .object("player-spawn")
                .unwrap()
                .transform
                .position
        };
        let health = |play: &PlayPreview| play.encounter().health().unwrap().current;
        let step = |play: &mut PlayPreview| play.advance(STEP_INTERVAL, None).unwrap();

        play.set_key(KeyCode::KeyD, true);
        for _ in 0..38 {
            step(&mut play);
        }
        play.set_key(KeyCode::KeyD, false);
        for _ in 0..24 {
            step(&mut play);
        }
        assert_eq!(health(&play), 80);

        play.set_key(KeyCode::KeyA, true);
        for _ in 0..120 {
            step(&mut play);
            if play.document.scene.name == "Mire Crossing" {
                break;
            }
        }
        play.set_key(KeyCode::KeyA, false);
        assert_eq!(
            play.take_room_notice().as_deref(),
            Some("Entered Mire Crossing.")
        );
        assert_eq!(player(&play), [8.0, 0.5]);
        assert_eq!(health(&play), 80);

        play.set_key(KeyCode::KeyA, true);
        for _ in 0..28 {
            step(&mut play);
        }
        play.set_key(KeyCode::KeyA, false);
        let beat = Some(Duration::from_millis(1850));
        play.set_song_position(beat);
        play.slash([4.4, 0.5], beat);
        step(&mut play);
        let feedback = play.melee().feedback.unwrap();
        assert_eq!(feedback.grade, Some(TimingGrade::Perfect));
        assert!(feedback.damage > 0);
        let saved_health = health(&play);

        play.set_key(KeyCode::KeyD, true);
        for _ in 0..100 {
            step(&mut play);
            if play.document.scene.name == authored.name {
                break;
            }
        }
        assert_eq!(
            play.take_room_notice().as_deref(),
            Some("Entered Unsaved Swamp Test Room.")
        );
        assert_eq!(player(&play), [-5.5, 0.0]);
        assert_eq!(health(&play), saved_health);
        assert_eq!(
            authored.object("player-spawn").unwrap().transform.position,
            [-4.0, 0.0]
        );
    }

    #[test]
    fn arrival_inside_a_door_rearms_after_leaving_and_a_missing_room_keeps_play_running() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::create_dir(root.join("scenes")).unwrap();
        std::fs::create_dir(root.join("scripts")).unwrap();
        std::fs::write(
            root.join("scripts/move.rhai"),
            include_bytes!("../../../scripts/move_2d.rhai"),
        )
        .unwrap();
        let a = Scene::from_json(r#"{
            "name":"First","format_version":1,"objects":[
                {"id":"avatar","name":"Explorer","components":{
                    "ginkgo.player_spawn":{},"ginkgo.health":{"max":100},
                    "engine.box_collider_2d":{"size":[1,1]},
                    "engine.scripts":[{"file":"scripts/move.rhai","properties":{"move_speed":60}}]
                }},
                {"id":"gate","name":"Gate","transform":{"position":[3,0]},"components":{
                    "engine.box_collider_2d":{"size":[1,1]},
                    "engine.doorway_2d":{"destination":{"scene":"scenes/b.scene.json","arrival":"entry"}}
                }}
            ]
        }"#).unwrap();
        let b = Scene::from_json(
            r#"{
            "name":"Second","format_version":1,"objects":[
                {"id":"entry","name":"Entry","components":{"engine.arrival_2d":{}}},
                {"id":"gate","name":"Gate","components":{
                    "engine.box_collider_2d":{"size":[1,1]},
                    "engine.doorway_2d":{"destination":{"scene":"scenes/a.scene.json"}}
                }}
            ]
        }"#,
        )
        .unwrap();
        a.save_new(root.join("scenes/a.scene.json")).unwrap();
        b.save_new(root.join("scenes/b.scene.json")).unwrap();
        let mut play = PlayPreview::start_in_project(&a, root).unwrap();
        let move_for = |play: &mut PlayPreview, key, steps| {
            play.set_key(key, true);
            for _ in 0..steps {
                play.advance(STEP_INTERVAL, None).unwrap();
            }
            play.set_key(key, false);
        };
        move_for(&mut play, KeyCode::KeyD, 2);
        assert_eq!(play.take_room_notice().as_deref(), Some("Entered Second."));
        assert_eq!(
            play.document
                .scene
                .objects
                .iter()
                .filter(|object| object
                    .components
                    .contains_key(ginkgo_game::play::PLAYER_SPAWN))
                .count(),
            1
        );
        for _ in 0..4 {
            play.advance(STEP_INTERVAL, None).unwrap();
        }
        assert_eq!(play.document.scene.name, "Second");
        assert!(play.take_room_notice().is_none());

        move_for(&mut play, KeyCode::KeyD, 2);
        move_for(&mut play, KeyCode::KeyA, 1);
        assert_eq!(play.take_room_notice().as_deref(), Some("Entered First."));
        std::fs::remove_file(root.join("scenes/b.scene.json")).unwrap();
        move_for(&mut play, KeyCode::KeyD, 2);
        assert!(
            play.take_room_notice()
                .unwrap()
                .contains("Could not enter the doorway")
        );
        assert_eq!(play.document.scene.name, "First");
        play.advance(STEP_INTERVAL, None).unwrap();
        assert!(play.take_room_notice().is_none());
    }

    #[test]
    fn play_draws_script_textures_with_alpha_and_reuses_assets_on_update() {
        use std::fs::{self, File};
        use std::rc::Rc;

        use serde_json::json;

        use crate::editor::Editor;
        use crate::view::{self, Frame, Layout, Mode, UiSettings};

        let project = tempfile::tempdir().unwrap();
        let mut encoder = png::Encoder::new(
            File::create(project.path().join("sprite.png")).unwrap(),
            2,
            2,
        );
        encoder.set_color(png::ColorType::Rgba);
        let mut png = encoder.write_header().unwrap();
        png.write_image_data(&[
            240, 10, 20, 255, 255, 255, 0, 0, 0, 0, 200, 128, 10, 230, 60, 255,
        ])
        .unwrap();
        png.finish().unwrap();
        fs::write(
            project.path().join("show.rhai"),
            r#"
            fn properties() { #{ image: #{ kind: "texture", "default": "sprite.png" } } }
            fn start(props) { #{ texture: props.image, play_sound: "startup.wav" } }
        "#,
        )
        .unwrap();
        fs::write(
            project.path().join("late.rhai"),
            r#"
            fn properties() { #{} }
            fn update(dt, input, props) { #{ texture: "sprite.png", size: [2.0, 1.0], play_sound: "brush.wav" } }
        "#,
        )
        .unwrap();

        let scene = Scene::from_json(&json!({"format_version": 1, "name": "Sprite test", "objects": [
            {"id": "camera", "name": "Camera", "components": {"engine.camera_2d": {"zoom": 1.0}}},
            {"id": "sprite", "name": "Sprite", "components": {
                "engine.shape_2d": {"kind": "diamond", "size": [2.0, 2.0], "color": [180, 170, 160]},
                "engine.render_layer_2d": {"layer": "foreground"},
                "engine.scripts": [{"file": "show.rhai"}]
            }},
            {"id": "floor", "name": "Floor", "components": {
                "engine.shape_2d": {"kind": "rectangle", "size": [4.0, 4.0], "color": [30, 60, 90]},
                "engine.render_layer_2d": {"layer": "background"}
            }},
            {"id": "late", "name": "Late", "transform": {"position": [3.0, 0.0]}, "components": {
                "engine.scripts": [{"file": "late.rhai"}]
            }},
            {"id": "missing", "name": "Missing", "transform": {"position": [-3.0, 0.0]}, "components": {
                "engine.shape_2d": {"kind": "rectangle", "size": [1.0, 1.0], "color": [120, 40, 60]},
                "engine.scripts": [{"file": "show.rhai", "properties": {"image": "missing.png"}}]
            }}
        ]}).to_string()).unwrap();
        let source = project.path().join("test.scene.json");
        scene.save_new(&source).unwrap();
        let editor = Editor::open(source).unwrap();
        let mut play = PlayPreview::start_in_project(&scene, project.path()).unwrap();
        assert!(play.take_texture_warning().unwrap().contains("missing.png"));
        assert_eq!(
            play.drain_sounds().collect::<Vec<_>>(),
            ["startup.wav", "startup.wav"]
        );
        assert!(
            !play
                .document
                .shapes
                .iter()
                .any(|shape| shape.object_index == 3)
        );
        assert!(play.advance(STEP_INTERVAL, None).unwrap());
        assert_eq!(play.drain_sounds().collect::<Vec<_>>(), ["brush.wav"]);
        assert!(!play.advance(STEP_INTERVAL, None).unwrap());
        assert_eq!(play.drain_sounds().collect::<Vec<_>>(), ["brush.wav"]);
        let texture = |index| {
            play.document
                .shapes
                .iter()
                .find(|shape| shape.object_index == index)
                .unwrap()
                .texture
                .as_ref()
                .unwrap()
        };
        assert!(Rc::ptr_eq(texture(1), texture(3)));
        assert!(
            !scene.objects[3]
                .components
                .contains_key(engine_scene::SHAPE_2D_COMPONENT)
        );

        let size = [920, 540];
        let settings = UiSettings::default();
        let layout = Layout::new(size, 1.0, &settings);
        let projection = play
            .document
            .game_projection(layout.viewport.size())
            .unwrap();
        let mut pixels = vec![0; (size[0] * size[1]) as usize];
        view::render(
            &mut pixels,
            Frame {
                editor: &editor,
                viewport_document: &play.document,
                layout,
                mode: Mode::Game,
                playing: true,
                encounter: None,
                melee: None,
                playback: None,
                performance: None,
                projection: Some(projection),
                hierarchy_offset: 0,
                component_fields: &[],
                draft: None,
                layer_menu_open: false,
                layer_menu_offset: 0,
                scripts: None,
                doorways: None,
                project: None,
                terrain: None,
                tilemap: None,
                placement: None,
                status: None,
            },
            &settings,
        );
        let pixel = |world| {
            let [x, y] = projection.world_to_screen(world);
            let x = layout.viewport.x as usize + x as usize;
            let y = layout.viewport.y as usize + y as usize;
            pixels[y * size[0] as usize + x]
        };
        assert_eq!(pixel([-0.65, -0.65]), 0xF0_0A14); // The image covers the full rectangle.
        assert_eq!(pixel([0.5, -0.5]), 0x1E_3C5A); // Fully transparent lets the floor show through.
        assert_eq!(pixel([-0.5, 0.5]), 0x0F_1E91); // Half alpha blends over the floor.
        assert_eq!(pixel([0.5, 0.5]), 0x0A_E63C);
        assert_eq!(pixel([-3.0, 0.0]), 0x78_283C); // A missing image leaves the authored shape.
        let overlap = projection.world_to_screen([0.5, -0.5]);
        assert_eq!(play.document.pick(projection, overlap).unwrap().id, "floor");
    }

    #[test]
    fn w_requires_two_distinct_presses_inside_the_double_tap_window() {
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let mut play = PlayPreview::start(&scene).unwrap();
        let time = Instant::now();
        let aim = Some([3.0, 0.0]);
        play.key_input(KeyCode::KeyW, true, time, aim);
        play.key_input(KeyCode::KeyW, true, time + Duration::from_millis(45), aim);
        assert!(!play.melee().dashing);
        play.key_input(KeyCode::KeyW, false, time + Duration::from_millis(70), aim);
        play.key_input(KeyCode::KeyW, true, time + Duration::from_millis(260), aim);
        assert!(!play.melee().dashing);
        play.key_input(KeyCode::KeyW, false, time + Duration::from_millis(300), aim);
        play.key_input(KeyCode::KeyW, true, time + Duration::from_millis(390), aim);
        assert!(play.melee().dashing);
        play.advance(STEP_INTERVAL, None).unwrap();
        let [x, y] = play
            .document
            .scene
            .object("player-spawn")
            .unwrap()
            .transform
            .position;
        assert!((x + 3.5).abs() < 0.001);
        assert_eq!(y, 0.0);
    }
}
