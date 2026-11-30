use engine_scene::{ObjectReference, Prefab, RenderLayerDefinition, Scene};

const LINKS: &[ObjectReference<'static>] = &[ObjectReference {
    component: "demo.guard",
    path: "/attack/target",
}];

const SOURCE: &str = r#"{
    "format_version": 1,
    "name": "Source",
    "render_layers": [
        {"id":"background","name":"Background"},
        {"id":"gameplay","name":"Gameplay"},
        {"id":"canopy","name":"Canopy"},
        {"id":"unused","name":"Unused"},
        {"id":"foreground","name":"Foreground"}
    ],
    "objects": [
        {"id":"hitbox","name":"Hitbox","parent":"guard","transform":{"position":[-1.0,0.0]}},
        {"id":"guard","name":"Guard","parent":"group",
         "transform":{"position":[2.0,3.0],"rotation_degrees":25.0,"scale":[2.0,1.0]},
         "components":{
            "engine.render_layer_2d":{"layer":"canopy","order":3},
            "demo.guard":{"attack":{"target":"hitbox"},"caption":"hitbox"}
         }},
        {"id":"group","name":"Group","transform":{"position":[9.0,7.0]}}
    ]
}"#;

#[test]
fn prefab_round_trip_preserves_file_order_and_remaps_only_declared_links() {
    let source = Scene::from_json(SOURCE).unwrap();
    let prefab = Prefab::capture(&source, "guard", "Bank Guard", LINKS).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("bank-guard.prefab.json");
    prefab.save_new(&path).unwrap();
    assert!(prefab.save_new(&path).is_err());
    let prefab = Prefab::load(path).unwrap();
    assert_eq!(
        prefab
            .objects()
            .iter()
            .map(|object| object.id.as_str())
            .collect::<Vec<_>>(),
        ["hitbox", "guard"]
    );
    let root = &prefab.objects()[1];
    assert_eq!(root.parent, None);
    assert_eq!(root.transform.position, [0.0; 2]);
    assert_eq!(root.transform.rotation_degrees, 25.0);
    assert_eq!(root.transform.scale, [2.0, 1.0]);

    let mut target = Scene::new("Destination");
    target.render_layers.insert(
        2,
        RenderLayerDefinition {
            id: "canopy".into(),
            name: "Props".into(),
        },
    );
    let first = prefab.place(&target, [5.0, -3.0], LINKS).unwrap();
    assert_eq!(
        first.objects[0].parent.as_deref(),
        Some(first.root.as_str())
    );
    assert_eq!(first.objects[1].transform.position, [5.0, -3.0]);
    assert_eq!(first.objects[0].transform.position, [-1.0, 0.0]);
    let behavior = &first.objects[1].components["demo.guard"];
    assert_eq!(
        behavior["attack"]["target"].as_str(),
        Some(first.objects[0].id.as_str())
    );
    assert_eq!(behavior["caption"], "hitbox");
    let placement = first.objects[1].render_layer().unwrap();
    assert_eq!(placement.layer, "canopy-2");
    assert_eq!(placement.order, 3);
    assert_eq!(first.render_layers[2].name, "Canopy");
    assert!(first.render_layers.iter().all(|layer| layer.id != "unused"));

    target.render_layers = first.render_layers;
    target.objects = first.objects;
    let second = prefab.place(&target, [3.0, 1.0], LINKS).unwrap();
    assert_ne!(second.root, first.root);
    assert_eq!(second.objects[1].name, "Bank Guard 2");
    assert_eq!(second.render_layers, target.render_layers);
    target.objects.extend(second.objects);
    target.validate().unwrap();
}

#[test]
fn prefab_rejects_an_external_link_and_a_malformed_root() {
    let mut source = Scene::from_json(SOURCE).unwrap();
    source
        .object_mut("guard")
        .unwrap()
        .components
        .get_mut("demo.guard")
        .unwrap()["attack"]["target"] = serde_json::json!("group");
    assert!(Prefab::capture(&source, "guard", "Guard", LINKS).is_err());

    let multiple_roots = r#"{
        "format_version": 1, "name": "Bad", "root": "first",
        "objects": [{"id":"first","name":"First"},{"id":"second","name":"Second"}]
    }"#;
    assert!(Prefab::from_json(multiple_roots).is_err());
}
