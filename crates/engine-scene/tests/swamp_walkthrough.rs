use std::error::Error;
use std::path::Path;

use engine_scene::Scene;
use serde::Deserialize;

// Game code can give its own component a Rust type.
#[derive(Deserialize)]
struct CypressSettings {
    windup_ms: u64,
}

#[test]
fn move_cypress_and_reopen() -> Result<(), Box<dyn Error>> {
    // 1. Load the room from the project.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/swamp-test.scene.json");
    let mut scene = Scene::load(&source)?;
    println!(
        "1. Loaded {} (format {}) with {} objects.",
        scene.name,
        scene.format_version(),
        scene.objects.len()
    );

    // 2. Edit one object by its stable ID.
    let cypress = scene.object_mut("cypress").expect("the room has a cypress");
    let old_position = cypress.transform.position;
    cypress.transform.position = [5.0, 2.0];
    println!(
        "2. Moved {} from {old_position:?} to {:?}.",
        cypress.name, cypress.transform.position
    );

    // 3. Save to a temporary directory so the example room is safe to run again.
    let directory = tempfile::tempdir()?;
    let copy = directory.path().join("swamp-test-copy.scene.json");
    scene.save(&copy)?;
    println!("3. Saved a temporary copy.");

    // 4. Reopen the copy and read the edited transform and game-specific data.
    let reopened = Scene::load(&copy)?;
    let cypress = reopened.object("cypress").expect("the cypress was saved");
    let settings = cypress
        .component::<CypressSettings>("ginkgo.cypress")?
        .expect("the cypress has gameplay settings");
    println!(
        "4. Reopened at {:?} with parent {:?} and a {} ms windup.",
        cypress.transform.position, cypress.parent, settings.windup_ms
    );
    assert_eq!(cypress.transform.position, [5.0, 2.0]);
    assert_eq!(cypress.parent.as_deref(), Some("clearing"));
    assert_eq!(settings.windup_ms, 350);
    assert_eq!(reopened, scene);

    Ok(())
}
