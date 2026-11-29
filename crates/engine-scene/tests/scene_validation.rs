use engine_scene::{CAMERA_2D_COMPONENT, Scene, SceneError};
use serde_json::{Value, json};

fn load_objects(objects: Value) -> Result<Scene, SceneError> {
    Scene::from_json(
        &json!({ "format_version": 1, "name": "Test Room", "objects": objects }).to_string(),
    )
}

#[test]
fn rejects_a_new_format_before_reading_its_objects() {
    let future_scene = r#"{"format_version": 2, "rooms": []}"#;
    assert!(matches!(
        Scene::from_json(future_scene),
        Err(SceneError::UnsupportedVersion(2))
    ));
}

#[test]
fn rejects_duplicate_ids_missing_parents_and_parent_cycles() {
    let cases = [
        (
            json!([{"id":"a","name":"A"}, {"id":"a","name":"Second A"}]),
            "duplicate object ID a",
        ),
        (
            json!([{"id":"a","name":"A","parent":"missing"}]),
            "object a references missing parent missing",
        ),
        (
            json!([{"id":"a","name":"A","parent":"b"}, {"id":"b","name":"B","parent":"a"}]),
            "parent cycle includes object a",
        ),
    ];
    for (objects, expected) in cases {
        assert_eq!(load_objects(objects).unwrap_err().to_string(), expected);
    }
}

#[test]
fn checks_known_component_payloads() {
    let invalid = json!([{
        "id": "camera",
        "name": "Camera",
        "components": { (CAMERA_2D_COMPONENT): { "zoom": "wide" } }
    }]);
    assert!(matches!(
        load_objects(invalid),
        Err(SceneError::Component { ref object, ref key, .. })
            if object == "camera" && key == CAMERA_2D_COMPONENT
    ));
}

#[test]
fn preserves_new_component_data_during_a_round_trip() {
    let new_data = json!({"tint":[0.5, 1.0, 0.25], "enabled":true, "options":{"pulse":"downbeat"}});
    let scene = load_objects(json!([{
        "id": "lamp",
        "name": "Lamp",
        "components": { "example.beat_light": new_data }
    }]))
    .unwrap();
    let reopened = Scene::from_json(&scene.to_json().unwrap()).unwrap();
    assert_eq!(reopened, scene);
}

#[test]
fn invalid_edits_leave_the_last_valid_save_intact() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.scene.json");
    let original = Scene::new("Original");
    original.save(&path).unwrap();

    let mut edited = load_objects(json!([{"id":"child", "name":"Child"}])).unwrap();
    edited.objects[0].parent = Some("missing".into());
    assert!(edited.save(&path).is_err());
    assert_eq!(Scene::load(&path).unwrap(), original);

    edited.objects[0].parent = None;
    edited.save(&path).unwrap();
    assert_eq!(Scene::load(&path).unwrap(), edited);
}
