mod combat_overlay;
pub mod doorways;
pub mod hierarchy;
pub mod inspector;
mod melee_overlay;
mod performance_overlay;
pub mod project_panel;
mod render_layer;
pub mod script_panel;
mod script_properties;
pub mod terrain;
pub mod tilemap;
pub mod toolbar;
mod ui;
mod viewport;

use engine_2d::CameraProjection;
use ginkgo_game::encounter::Encounter;
use ginkgo_game::melee::MeleeView;

use crate::diagnostics::Report;
use crate::document::Document;
use crate::editor::{Editor, file_name};
use crate::prefabs::PlacementPreview;

use self::inspector::{Draft, FieldSpec};
pub use self::melee_overlay::Playback;
use self::ui::Canvas;
pub use self::ui::{Layout, UiSettings};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Scene,
    Game,
}

pub struct Frame<'a> {
    pub editor: &'a Editor,
    pub viewport_document: &'a Document,
    pub layout: Layout,
    pub mode: Mode,
    pub playing: bool,
    pub encounter: Option<&'a Encounter>,
    pub melee: Option<MeleeView>,
    pub playback: Option<Playback>,
    pub performance: Option<&'a Report>,
    pub projection: Option<CameraProjection>,
    pub hierarchy_offset: usize,
    pub component_fields: &'a [FieldSpec],
    pub draft: Option<&'a Draft>,
    pub layer_menu_open: bool,
    pub layer_menu_offset: usize,
    pub scripts: Option<&'a script_panel::Panel>,
    pub doorways: Option<&'a doorways::Panel>,
    pub project: Option<&'a project_panel::Panel>,
    pub terrain: Option<terrain::Palette<'a>>,
    pub tilemap: Option<&'a tilemap::Panel>,
    pub placement: Option<PlacementPreview<'a>>,
    pub status: Option<&'a str>,
}

pub fn render(pixels: &mut [u32], frame: Frame<'_>, settings: &UiSettings) {
    let Frame { editor, layout, .. } = frame;
    let format = &settings.theme;
    let scale = layout.scale;
    let stride = layout.header.width as usize;
    let selected_id = editor.selected_id.as_deref();
    let shown = if frame.playing {
        frame.viewport_document
    } else {
        &editor.document
    };
    let file = if frame.playing {
        "Play Mode".to_owned()
    } else {
        file_name(&editor.path)
    };

    toolbar::draw(
        &mut Canvas::new(pixels, stride, layout.header),
        &shown.scene.name,
        &file,
        toolbar::State {
            mode: frame.mode,
            playing: frame.playing,
            dirty: !frame.playing && editor.is_dirty(),
            can_undo: editor.can_undo(),
            can_redo: editor.can_redo(),
            terrain: frame.terrain.is_some() || frame.tilemap.is_some(),
        },
        scale,
        format,
    );
    if let Some(tilemap) = frame.tilemap {
        tilemap.draw(pixels, layout, &editor.document, frame.draft, format);
        draw_footer(pixels, &frame, settings);
        return;
    }
    hierarchy::draw(
        &mut Canvas::new(pixels, stride, layout.hierarchy),
        shown,
        selected_id.filter(|_| !frame.playing),
        frame.hierarchy_offset,
        !frame.playing,
        scale,
        format,
    );
    let mut viewport = Canvas::new(pixels, stride, layout.viewport);
    viewport::draw(
        &mut viewport,
        frame.viewport_document,
        frame.mode,
        frame.projection,
        selected_id.filter(|_| frame.terrain.is_none()),
        scale,
        format,
    );
    if let (Some(encounter), Some(projection)) = (frame.encounter, frame.projection) {
        combat_overlay::draw(&mut viewport, projection, encounter, scale, format);
    }
    if let (Some(melee), Some(projection)) = (frame.melee, frame.projection) {
        melee_overlay::draw(
            &mut viewport,
            projection,
            melee,
            frame.playback,
            scale,
            format,
        );
    }
    if let Some(report) = frame.performance {
        performance_overlay::draw(&mut viewport, report, scale, format);
    }
    if let Some((cell, projection)) = frame
        .terrain
        .and_then(|palette| palette.cursor)
        .zip(frame.projection)
    {
        terrain::draw_cursor(&mut viewport, projection, cell, scale, format);
    }
    if let Some((preview, projection)) = frame.placement.zip(frame.projection) {
        viewport::draw_placement(&mut viewport, projection, preview, scale, format);
    }
    if let Some(project) = frame.project {
        project.draw(
            &mut Canvas::new(pixels, stride, layout.project),
            scale,
            format,
            frame.draft.filter(|draft| {
                matches!(
                    draft.target,
                    inspector::DraftTarget::NewScene | inspector::DraftTarget::NewPrefab
                )
            }),
            editor.selected().is_some(),
        );
    }
    let mut inspector = Canvas::new(pixels, stride, layout.inspector);
    if let Some(panel) = frame.doorways.filter(|_| !frame.playing) {
        panel.draw(
            &mut inspector,
            editor.selected(),
            frame.draft,
            scale,
            format,
        );
    } else if let Some(palette) = frame.terrain {
        terrain::draw_palette(
            &mut inspector,
            &editor.document,
            palette.tool,
            scale,
            format,
        );
    } else {
        inspector::draw(
            &mut inspector,
            editor.selected(),
            frame.component_fields,
            frame.draft,
            inspector::Controls {
                layer: inspector::LayerMenu {
                    layers: &editor.document.scene.render_layers,
                    open: frame.layer_menu_open,
                    offset: frame.layer_menu_offset,
                    enabled: !frame.playing,
                },
                scripts: frame.scripts,
            },
            scale,
            format,
        );
    }

    draw_footer(pixels, &frame, settings);
}

fn draw_footer(pixels: &mut [u32], frame: &Frame<'_>, settings: &UiSettings) {
    let layout = frame.layout;
    let scale = layout.scale;
    let format = &settings.theme;
    let mut footer = Canvas::new(pixels, layout.header.width as usize, layout.footer);
    let status = frame.status.unwrap_or(if frame.playing {
        "Playing the room  |  Scene editing paused"
    } else if frame.draft.is_some() {
        "Enter to apply  |  Esc to cancel"
    } else if let Some(tilemap) = frame.tilemap {
        match tilemap.stage {
            tilemap::Stage::Preview => "Select a tile and edit its properties.",
            tilemap::Stage::Sheet { .. } => "Drag over the PNG to select a sprite region.",
            tilemap::Stage::Picker { .. } => "Choose a PNG or enter its project-relative path.",
        }
    } else if frame
        .project
        .is_some_and(|project| project.pending.is_some())
    {
        "Save or discard changes before switching scenes. Esc cancels."
    } else if frame.layer_menu_open {
        "Choose a render layer or add one. Wheel scrolls the list."
    } else if let Some(panel) = frame.scripts {
        match panel {
            script_panel::Panel::Attached { .. } => "Select an attachment to edit its settings.",
            script_panel::Panel::Picker { .. } => {
                "Choose a script or enter its project-relative path."
            }
            script_panel::Panel::Settings(_) => {
                "Edit a value or use Reset to inherit the script default."
            }
        }
    } else if frame.terrain.is_some() {
        "Drag to paint  |  RMB pan  |  Esc exits Terrain"
    } else if frame.mode == Mode::Scene {
        "Select a shape or a hierarchy row."
    } else {
        "Previewing the room's game camera."
    });
    footer.fill(format.chrome);
    footer.rect(0, 0, footer.width, 1, format.border);
    footer.text(14 * scale, 9 * scale, status, scale, format.ink);
    footer.text(
        14 * scale,
        26 * scale,
        if frame.playing {
            "WASD MOVE   W W DASH   LMB SLASH   F3 PROFILE   F9 EXPORT   ESC STOP"
        } else if frame.placement.is_some() {
            "CLICK PLACE PREFAB   SHIFT SNAP TO GRID   ESC FINISH"
        } else if frame.tilemap.is_some() {
            "CTRL+S SAVE   CTRL+Z UNDO   CTRL+Y REDO   F4 BACK TO MAP"
        } else {
            "RMB PAN   WHEEL ZOOM   TAB VIEW   CTRL+Z UNDO   CTRL+Y REDO   F5 PLAY"
        },
        scale,
        format.muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SceneCamera;
    use crate::editor::Action;
    use ginkgo_game::play::{PlaySession, STEP_INTERVAL};
    use std::path::Path;

    #[test]
    fn viewport_and_hierarchy_select_the_same_id_with_panel_offsets() {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/swamp-test.scene.json");
        let mut editor = Editor::open(source).unwrap();
        let size = [920, 540];
        let settings = UiSettings::default();
        let layout = Layout::new(size, 1.0, &settings);
        let mut camera = SceneCamera::default();
        let viewport = layout.viewport.size();
        camera.zoom_at(viewport, [210.0, 150.0], 2.0);
        camera.pan(viewport, [210.0, 150.0], [230.0, 180.0]);
        let projection = camera.projection(viewport).unwrap();
        let [x, y] = projection.world_to_screen([3.0, 0.0]);
        let pixel = [
            x.floor() + f64::from(layout.viewport.x),
            y.floor() + f64::from(layout.viewport.y),
        ];
        let click = layout.viewport.local(pixel).unwrap();
        let hit = editor.document.pick(projection, click).unwrap().id.clone();
        editor.apply(Action::Select(Some(hit))).unwrap();

        let row = hierarchy::row_at(
            layout.hierarchy,
            layout.scale,
            [
                20.0,
                f64::from(layout.hierarchy.y) + 44.0 + 3.0 * 30.0 + 11.0,
            ],
            0,
        )
        .unwrap();
        let from_hierarchy = editor.document.hierarchy[row].object_index;
        assert_eq!(editor.document.scene.objects[from_hierarchy].id, "cypress");
        assert_eq!(editor.selected_id.as_deref(), Some("cypress"));
        let mut pixels = vec![0; (size[0] * size[1]) as usize];
        render(
            &mut pixels,
            Frame {
                editor: &editor,
                viewport_document: &editor.document,
                layout,
                mode: Mode::Scene,
                playing: false,
                encounter: None,
                melee: None,
                playback: None,
                performance: None,
                projection: Some(projection),
                hierarchy_offset: 0,
                component_fields: &[],
                draft: None,
                layer_menu_open: true,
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
        let index = pixel[1] as usize * size[0] as usize + pixel[0] as usize;
        assert_eq!(pixels[index], 0xA6_C46F);
        let marker = (layout.hierarchy.y + 44 + 3 * 30) as usize * size[0] as usize + 6;
        assert_eq!(pixels[marker], settings.theme.accent);
        let menu_border = (layout.inspector.y + 42) as usize * size[0] as usize
            + (layout.inspector.x + 142) as usize;
        assert_eq!(pixels[menu_border], settings.theme.border);
        assert!(layout.viewport.local([pixel[0], 30.0]).is_none());
    }

    #[test]
    fn inspector_focus_uses_the_same_layout_as_its_fields() {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/swamp-test.scene.json");
        let editor = Editor::open(source).unwrap();
        let object = editor.document.scene.object("cypress").unwrap();
        let layout = Layout::new([1180, 690], 1.0, &UiSettings::default());
        let field = inspector::field_at(
            layout.inspector,
            layout.scale,
            [
                f64::from(layout.inspector.x) + 35.0,
                f64::from(layout.inspector.y) + 140.0,
            ],
            object,
            &[],
        );
        let (field, value) = field.unwrap();
        assert_eq!(field, crate::editor::Field::PositionX);
        assert_eq!(value, "3");
        let mut draft = Draft::new(field, value);
        draft.insert("5");
        assert_eq!(draft.text, "5");
    }

    #[test]
    fn play_hud_draws_cypress_windup_and_updates_health_without_movement() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut editor = Editor::open(project.join("scenes/swamp-test.scene.json")).unwrap();
        editor
            .apply(Action::Select(Some("player-spawn".into())))
            .unwrap();
        editor
            .apply(Action::Edit {
                field: crate::editor::Field::PositionX,
                text: "0".into(),
            })
            .unwrap();
        let mut play = PlaySession::start(&project, &editor.document.scene).unwrap();
        let size = [920, 540];
        let settings = UiSettings::default();
        let layout = Layout::new(size, 1.0, &settings);
        let projection = editor
            .document
            .game_projection(layout.viewport.size())
            .unwrap();
        let mut pixels = vec![0; (size[0] * size[1]) as usize];
        let index = |x, y| {
            ((layout.viewport.y + y) as u32 * size[0] + (layout.viewport.x + x) as u32) as usize
        };
        let performance = Report::default();
        let render_play = |pixels: &mut [u32], play: &PlaySession| {
            render(
                pixels,
                Frame {
                    editor: &editor,
                    viewport_document: &editor.document,
                    layout,
                    mode: Mode::Game,
                    playing: true,
                    encounter: Some(play.encounter()),
                    melee: None,
                    playback: None,
                    performance: Some(&performance),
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
        };

        assert!(
            play.advance(STEP_INTERVAL, [0.0; 2])
                .unwrap()
                .encounter_changed
        );
        render_play(&mut pixels, &play);
        let [x, y] = projection
            .world_to_screen([2.0, -1.75])
            .map(|value| value.round() as i32);
        assert_eq!(pixels[index(x, y)], settings.theme.accent);
        assert_eq!(pixels[index(178, 39)], settings.theme.accent);
        let [width, height] = [layout.viewport.width, layout.viewport.height];
        assert_eq!(
            pixels[index(width - 13, height - 13)],
            settings.theme.border
        );

        for _ in 0..21 {
            let update = play.advance(STEP_INTERVAL, [0.0; 2]).unwrap();
            assert!(!update.scene_changed);
        }
        render_play(&mut pixels, &play);
        assert_eq!(pixels[index(x, y)], settings.theme.error);
        assert_eq!(pixels[index(178, 39)], settings.theme.surface);
    }
}
