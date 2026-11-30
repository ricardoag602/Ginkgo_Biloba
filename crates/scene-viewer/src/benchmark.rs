use std::error::Error;
use std::hint::black_box;
use std::num::NonZeroUsize;
use std::path::Path;
use std::time::Instant;

use engine_core::profile::{self, Capture, DrawSample, Metric, Sample, UpdateSample};
use engine_scene::{BOX_COLLIDER_2D_COMPONENT, Scene, SpriteRegion, TileSprite};
use ginkgo_game::play::STEP_INTERVAL;
use winit::keyboard::KeyCode;

use crate::document::Document;
use crate::editor::Editor;
use crate::play::PlayPreview;
use crate::view::{self, Frame, Layout, Mode, UiSettings};

const WARMUP: usize = 120;
const FRAMES: usize = 600;
const SIZE: [u32; 2] = [1180, 690];

pub fn run() -> Result<(), Box<dyn Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/swamp-test.scene.json");
    let editor = Editor::open(path.clone())?;
    println!(
        "Swamp benchmark: {WARMUP} warmup frames, {FRAMES} measured, {}x{} software render",
        SIZE[0], SIZE[1]
    );
    if cfg!(debug_assertions) {
        println!("Debug build. Use --release for performance comparisons.");
    }
    benchmark("Swamp", &editor)?;
    let mut stress = Editor::open(path.clone())?;
    stress.document = Document::from_scene(stress_scene(stress.document.scene.clone())?)?;
    benchmark("Stress", &stress)?;
    let mut terrain = Editor::open(path)?;
    terrain.document = Document::from_scene(terrain_scene(terrain.document.scene.clone()))?;
    benchmark("Terrain", &terrain)?;
    let mut sprite = TileSprite::new("assets/sprites/swamp-explorer.png".into());
    sprite.region = Some(SpriteRegion {
        x: 559,
        y: 549,
        width: 96,
        height: 96,
    });
    for tile in &mut terrain.document.scene.terrain.palette[..2] {
        tile.sprite = Some(sprite.clone());
        sprite.tint = [170, 235, 198];
    }
    benchmark("Textured terrain", &terrain)
}

fn terrain_scene(mut scene: Scene) -> Scene {
    scene.terrain = Default::default();
    for y in -128_i32..128 {
        for x in -128_i32..128 {
            let solid = if y.abs() <= 1 && (-10..=8).contains(&x) {
                x == -2
            } else {
                x % 8 == 0 || y % 8 == 0
            };
            let tile = if solid { 4 } else { ((x ^ y) & 1) as u16 };
            scene.terrain.set([x, y], Some(tile));
        }
    }
    scene
}

fn stress_scene(mut scene: Scene) -> Result<Scene, Box<dyn Error>> {
    let mut template = scene
        .object("north-wall")
        .ok_or("Benchmark needs the swamp wall template")?
        .clone();
    template.components.remove(BOX_COLLIDER_2D_COMPONENT);
    for index in 0..100_usize.saturating_sub(scene.objects.len()) {
        let mut object = template.clone();
        object.id = format!("benchmark-{index}");
        let column = (index % 10) as f32;
        let row = (index / 10) as f32;
        object.transform.position = [(column - 4.5) * 1.35, (row - 5.5) * 0.9];
        object.transform.scale = [0.045, 0.45];
        scene.objects.push(object);
    }
    Ok(scene)
}

fn benchmark(label: &str, editor: &Editor) -> Result<(), Box<dyn Error>> {
    let mut play = PlayPreview::start(&editor.document.scene)?;
    let settings = UiSettings::default();
    let layout = Layout::new(SIZE, 1.0, &settings);
    let mut pixels = vec![0; (SIZE[0] * SIZE[1]) as usize];
    let mut capture = Capture::new(NonZeroUsize::new(FRAMES * 2).unwrap(), Instant::now());
    for frame in 0..WARMUP + FRAMES {
        let right = frame / 18 % 2 == 0;
        play.set_key(KeyCode::KeyD, right);
        play.set_key(KeyCode::KeyA, !right);
        let mut update = UpdateSample::default();
        let mut draw = DrawSample::default();
        play.advance(STEP_INTERVAL, Some(&mut update))?;
        let updated_at = Instant::now();
        profile::time(Some(&mut draw.render), || {
            view::render(
                &mut pixels,
                Frame {
                    editor,
                    viewport_document: &play.document,
                    layout,
                    mode: Mode::Game,
                    playing: true,
                    encounter: Some(play.encounter()),
                    melee: Some(play.melee()),
                    playback: None,
                    performance: None,
                    projection: play.document.game_projection(layout.viewport.size()),
                    hierarchy_offset: 0,
                    component_fields: crate::GAME_FIELDS,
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
            black_box(&pixels);
        });
        if frame >= WARMUP {
            capture.record(updated_at, Sample::Update(update));
            capture.record(Instant::now(), Sample::Draw(draw));
        }
    }
    println!(
        "\n{label}, {} objects, {} terrain cells",
        editor.document.scene.objects.len(),
        editor.document.scene.terrain.cells.len()
    );
    println!(
        "{:<15} {:>10} {:>10} {:>10} {:>10}",
        "Stage (us)", "Median", "p95", "p99", "Max"
    );
    for (label, metric) in [
        ("Update", Metric::Update),
        ("Scripts", Metric::Scripts),
        ("Transforms", Metric::Transforms),
        ("Collision", Metric::Collision),
        ("Viewport sync", Metric::ViewportSync),
        ("Draw", Metric::Render),
    ] {
        let stats = capture.distribution(metric, STEP_INTERVAL);
        let us = |duration: std::time::Duration| duration.as_secs_f64() * 1e6;
        println!(
            "{label:<15} {:>10.2} {:>10.2} {:>10.2} {:>10.2}",
            us(stats.median),
            us(stats.p95),
            us(stats.p99),
            us(stats.max)
        );
    }
    let work = capture.work();
    println!(
        "Simulation transforms per step: {:.2}",
        work.transforms_updated as f64 / work.fixed_steps as f64
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walking_in_the_stress_scene_updates_only_one_transform_per_step() {
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let scene = stress_scene(scene).unwrap();
        assert_eq!(scene.objects.len(), 100);
        let mut play = PlayPreview::start(&scene).unwrap();
        let before = play.document.collider("player-spawn").unwrap();
        let slam = play.document.collider("cypress-slam").unwrap();
        play.set_key(KeyCode::KeyD, true);
        let mut sample = UpdateSample::default();
        assert!(play.advance(STEP_INTERVAL * 8, Some(&mut sample)).unwrap());
        assert_eq!(sample.fixed_steps, 5);
        assert_eq!(sample.discarded, STEP_INTERVAL * 3);
        assert_eq!(sample.transforms_updated, sample.fixed_steps as usize);
        assert_ne!(play.document.collider("player-spawn"), Some(before));
        assert_eq!(play.document.collider("cypress-slam"), Some(slam));
    }
}
