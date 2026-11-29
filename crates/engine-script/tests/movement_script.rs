use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use engine_scene::Scene;
use engine_script::{ObjectInput, SCRIPT_COMPONENT, ScriptAttachment, ScriptRuntime};
use serde_json::json;

const SWAMP: &str = include_str!("../../../scenes/swamp-test.scene.json");

fn project_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn only_the_attached_object_moves() {
    // The scene connects the player spawn to scripts/move_2d.rhai.
    let scene = Scene::from_json(SWAMP).unwrap();
    let runtime = ScriptRuntime::load(project_root(), &scene).unwrap();
    println!("Loaded the swamp room and its script attachments.");

    // Simulate half a second of rightward input for each object.
    let input = ObjectInput {
        axis: [1.0, 0.0],
        started: true,
    };
    let elapsed = Duration::from_millis(500);
    let player = runtime.update("player-spawn", elapsed, input).unwrap();
    let cypress = runtime.update("cypress", elapsed, input).unwrap();

    // The script says how far to move. The game can now use that request.
    let start = scene
        .object("player-spawn")
        .unwrap()
        .transform
        .position
        .map(f64::from);
    let delta = player[0].move_by;
    let end = [start[0] + delta[0], start[1] + delta[1]];
    println!("Player requested {delta:?} of movement, from {start:?} to {end:?}.");
    println!(
        "Cypress had no attached script and returned {} effects.",
        cypress.len()
    );
    assert_eq!(player.len(), 1);
    assert_eq!(delta, [2.5, 0.0]);
    assert_eq!(end, [-1.5, 0.0]);
    assert!(cypress.is_empty());
    assert!(runtime.start("cypress").unwrap().is_empty());
}

#[test]
fn shared_script_has_separate_settings_for_each_object() {
    let mut scene = Scene::from_json(SWAMP).unwrap();
    attach(
        &mut scene,
        "cypress",
        "scripts/move_2d.rhai",
        BTreeMap::from([
            ("move_speed".into(), json!(8)),
            ("size".into(), json!([2.0, 3.0])),
            ("layer".into(), json!(6)),
            ("texture".into(), json!("assets/cypress.png")),
            ("move_sound".into(), json!("assets/cypress-step.wav")),
        ]),
    );
    let runtime = ScriptRuntime::load(project_root(), &scene).unwrap();
    let start = runtime.start("cypress").unwrap();
    assert_eq!(start[0].size, Some([2.0, 3.0]));
    assert_eq!(start[0].layer, Some(6));
    assert_eq!(start[0].texture.as_deref(), Some("assets/cypress.png"));

    let input = ObjectInput {
        axis: [1.0, 1.0],
        started: true,
    };
    let elapsed = Duration::from_secs(1);
    let faster = runtime.update("cypress", elapsed, input).unwrap();
    let [x, y] = faster[0].move_by;
    assert!((x.hypot(y) - 8.0).abs() < 1e-9);
    assert_eq!(
        faster[0].play_sound.as_deref(),
        Some("assets/cypress-step.wav")
    );
    let held = ObjectInput {
        started: false,
        ..input
    };
    assert!(
        runtime.update("cypress", elapsed, held).unwrap()[0]
            .play_sound
            .is_none()
    );

    let original = runtime.start("player-spawn").unwrap();
    assert_eq!(original[0].layer, Some(2));
    assert!(original[0].texture.is_none());
    let player = runtime.update("player-spawn", elapsed, input).unwrap();
    let [x, y] = player[0].move_by;
    assert!((x.hypot(y) - 5.0).abs() < 1e-9);
}

#[test]
fn one_object_runs_its_scripts_in_attachment_order() {
    let mut scene = Scene::from_json(SWAMP).unwrap();
    let player = scene.object_mut("player-spawn").unwrap();
    player.components.insert(
        SCRIPT_COMPONENT.into(),
        json!([
            {"file":"scripts/move_2d.rhai", "properties":{"move_speed":2.0}},
            {"file":"scripts/move_2d.rhai", "properties":{"move_speed":7.0}},
        ]),
    );
    let runtime = ScriptRuntime::load(project_root(), &scene).unwrap();
    let effects = runtime
        .update(
            "player-spawn",
            Duration::from_secs(1),
            ObjectInput {
                axis: [1.0, 0.0],
                started: false,
            },
        )
        .unwrap();
    let moves: Vec<_> = effects.into_iter().map(|effect| effect.move_by).collect();
    assert_eq!(moves, [[2.0, 0.0], [7.0, 0.0]]);
}

#[test]
fn bad_attachment_reports_the_object_and_property() {
    let mut scene = Scene::from_json(SWAMP).unwrap();
    attach(
        &mut scene,
        "cypress",
        "scripts/move_2d.rhai",
        BTreeMap::from([("move_speed".into(), json!("fast"))]),
    );
    let error = ScriptRuntime::load(project_root(), &scene)
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("cypress") && error.contains("move_speed"),
        "{error}"
    );
    attach(&mut scene, "cypress", "../outside.rhai", BTreeMap::new());
    let error = ScriptRuntime::load(project_root(), &scene)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("project-relative"), "{error}");
}

#[test]
fn runaway_update_stops_with_an_error() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("loop.rhai"),
        "
        fn properties() { #{} }
        fn update(dt, input, properties) {
            let i = 0;
            loop { i += 1; }
        }
    ",
    )
    .unwrap();
    let mut scene = Scene::from_json(SWAMP).unwrap();
    scene
        .object_mut("player-spawn")
        .unwrap()
        .components
        .remove(SCRIPT_COMPONENT);
    attach(&mut scene, "cypress", "loop.rhai", BTreeMap::new());
    let runtime = ScriptRuntime::load(root.path(), &scene).unwrap();
    let error = runtime
        .update("cypress", Duration::ZERO, ObjectInput::default())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("cypress") && error.contains("operations"),
        "{error}"
    );
}

fn attach(
    scene: &mut Scene,
    id: &str,
    file: &str,
    properties: BTreeMap<String, serde_json::Value>,
) {
    let attachment = ScriptAttachment {
        file: file.into(),
        properties,
    };
    scene.object_mut(id).unwrap().components.insert(
        SCRIPT_COMPONENT.into(),
        serde_json::to_value([attachment]).unwrap(),
    );
}
