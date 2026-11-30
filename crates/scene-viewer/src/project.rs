use crate::Viewer;
use crate::document::SceneCamera;
use crate::editor::Action;
use crate::view::Mode;
use crate::view::inspector::{Draft, DraftTarget};
use crate::view::project_panel::{Category, Command, Panel, SceneRequest};
use crate::workspace::Workspace;

impl Viewer {
    pub(crate) fn bind_workspace(&mut self, workspace: Workspace) {
        let mut project = Panel::default();
        project.active_scene = workspace.relative_path(&self.editor.path);
        self.editor.set_project(workspace.root());
        self.status = self.editor.take_terrain_warning().or(self.status.take());
        self.project = Some(project);
        self.workspace = Some(workspace);
        self.refresh_project();
    }

    pub(crate) fn project_for_view(&self) -> Option<&Panel> {
        self.project
            .as_ref()
            .filter(|_| self.play.is_none() && self.tilemap.is_none())
    }

    pub(crate) fn project_drafting(&self) -> bool {
        self.draft.as_ref().is_some_and(|draft| {
            matches!(draft.target, DraftTarget::NewScene | DraftTarget::NewPrefab)
        })
    }

    pub(crate) fn project_pending(&self) -> bool {
        self.project
            .as_ref()
            .is_some_and(|project| project.pending.is_some())
    }

    pub(crate) fn project_modal(&self) -> bool {
        self.project_drafting() || self.project_pending()
    }

    pub(crate) fn refresh_project(&mut self) {
        if let Some((project, workspace)) = self.project.as_mut().zip(self.workspace.as_ref()) {
            if let Err(error) = project.refresh(workspace) {
                self.status = Some(format!("Could not list project files. {error}"));
            }
        }
    }

    pub(crate) fn remember_scene(&mut self) {
        let Some(workspace) = &self.workspace else {
            return;
        };
        if let Some(project) = &mut self.project {
            project.active_scene = workspace.relative_path(&self.editor.path);
        }
        if let Err(error) = workspace.remember(&self.editor.path) {
            eprintln!("Could not remember the active scene. {error}");
            self.status = Some("Could not remember the active scene for restart.".into());
        }
    }

    pub(crate) fn project_command(&mut self, command: Command) {
        self.prefab_placement = None;
        let Some(project) = self.project.as_mut() else {
            return;
        };
        self.status = None;
        match command {
            Command::Toggle => project.open = !project.open,
            Command::Refresh => self.refresh_project(),
            Command::Category(category) => project.choose_category(category),
            Command::Entry(index) if project.category == Category::Scenes => {
                let path = project
                    .entry(index)
                    .filter(|path| project.active_scene.as_deref() != Some(*path))
                    .map(str::to_owned);
                if let Some(path) = path {
                    self.request_scene(SceneRequest::Open(path));
                }
            }
            Command::Entry(index) => {
                if let Some(workspace) = &self.workspace {
                    self.status = project.select(index, workspace);
                }
                if project.category == Category::Prefabs {
                    if let Some(path) = project.selected().map(str::to_owned) {
                        self.inspect_project_prefab(&path);
                    }
                }
            }
            Command::NewScene => self.draft = Some(Draft::new_scene()),
            Command::Doorways => self.toggle_doorways(),
            Command::NewPrefab => {
                if let Some(object) = self.editor.selected() {
                    self.draft = Some(Draft::new_prefab(object.name.clone()));
                }
            }
            Command::PlacePrefab => {
                if let Some(path) = project.selected().map(str::to_owned) {
                    self.arm_project_prefab(&path);
                }
            }
            Command::Attach => {
                if let Some(path) = project.selected().map(str::to_owned) {
                    self.apply(Action::AttachScript(path));
                }
            }
            Command::Create => {
                self.commit_field();
            }
            Command::SaveAndSwitch => {
                if self.apply(Action::Save) {
                    self.finish_scene_switch();
                }
            }
            Command::DiscardAndSwitch => self.finish_scene_switch(),
            Command::Cancel => {
                project.pending = None;
                if self.project_drafting() {
                    self.draft = None;
                }
            }
        }
        self.redraw();
    }

    pub(crate) fn create_project_scene(&mut self, name: &str) -> bool {
        if let Err(error) = Workspace::validate_scene_name(name) {
            self.status = Some(error.to_string());
            return false;
        }
        self.request_scene(SceneRequest::Create(name.to_owned()))
    }

    fn request_scene(&mut self, request: SceneRequest) -> bool {
        self.editor.finish_terrain_stroke();
        if self.editor.is_dirty() {
            if let Some(project) = &mut self.project {
                project.pending = Some(request);
                self.status = None;
                self.redraw();
                return true;
            }
        }
        self.switch_scene(&request)
    }

    fn finish_scene_switch(&mut self) {
        if let Some(request) = self
            .project
            .as_mut()
            .and_then(|project| project.pending.take())
        {
            if !self.switch_scene(&request) {
                if let SceneRequest::Create(name) = request {
                    let mut draft = Draft::new_scene();
                    draft.insert(&name);
                    draft.invalid = true;
                    self.draft = Some(draft);
                }
            }
        }
    }

    fn switch_scene(&mut self, request: &SceneRequest) -> bool {
        let Some(workspace) = &self.workspace else {
            return false;
        };
        let result = match request {
            SceneRequest::Open(path) => workspace.open_scene(path),
            SceneRequest::Create(name) => workspace.create_scene(name),
        };
        let editor = match result {
            Ok(editor) => editor,
            Err(error) => {
                self.status = Some(format!("Could not switch scenes. {error}"));
                self.redraw();
                return false;
            }
        };
        self.editor = editor;
        self.editor.set_project(workspace.root());
        self.hierarchy_offset = 0;
        self.layer_menu_offset = 0;
        self.scene_camera = SceneCamera::default();
        self.terrain = Default::default();
        self.scripts = None;
        self.draft = None;
        self.switch_mode(Mode::Scene);
        self.status = self.editor.take_terrain_warning();
        if let Some(desktop) = &self.desktop {
            desktop.window.set_title(&format!(
                "Ginkgo Biloba - Scene Editor - {}",
                self.editor.document.scene.name
            ));
        }
        self.remember_scene();
        if matches!(request, SceneRequest::Create(_)) {
            self.refresh_project();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use engine_scene::Scene;
    use engine_script::ScriptAttachment;

    use super::*;
    use crate::editor::Editor;
    use crate::view::Layout;

    fn fixture() -> (tempfile::TempDir, PathBuf, Viewer) {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("scenes");
        fs::create_dir(&folder).unwrap();
        let source = folder.join("swamp.scene.json");
        Scene::new("Swamp").save_new(&source).unwrap();
        let mut viewer = Viewer::new(Editor::open(source.clone()).unwrap());
        viewer.bind_workspace(Workspace::new(directory.path()));
        (directory, source, viewer)
    }

    fn click(viewer: &mut Viewer, x: f64, y: f64) {
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings)
            .with_project(viewer.project.as_ref().unwrap().open, &viewer.settings);
        viewer.left_click(
            layout,
            [
                f64::from(layout.project.x) + x,
                f64::from(layout.project.y) + y,
            ],
        );
    }

    #[test]
    fn prefab_workflow_copies_a_cypress_between_rooms_and_its_attack_uses_its_own_child() {
        use engine_script::SCRIPT_COMPONENT;
        use ginkgo_game::encounter::CYPRESS_COMPONENT;
        use ginkgo_game::play::STEP_INTERVAL;
        use winit::keyboard::ModifiersState;

        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let source_path = root.join("scenes/source.scene.json");
        let arena_path = root.join("scenes/arena.scene.json");
        fs::create_dir(root.join("scenes")).unwrap();
        fs::create_dir(root.join("scripts")).unwrap();
        fs::write(
            root.join("scripts/move_2d.rhai"),
            include_bytes!("../../../scripts/move_2d.rhai"),
        )
        .unwrap();
        let source =
            Scene::from_json(include_str!("../../../scenes/mire-crossing.scene.json")).unwrap();
        source.save_new(&source_path).unwrap();
        let mut arena = source;
        arena.name = "Arena".into();
        arena.terrain = Default::default();
        arena.objects.retain(|object| {
            ["clearing", "game-camera", "player-spawn"].contains(&object.id.as_str())
        });
        let player = arena.object_mut("player-spawn").unwrap();
        player.transform.position = [-4.0, 0.0];
        player.components.remove(SCRIPT_COMPONENT);
        arena.save_new(&arena_path).unwrap();
        let mut viewer = Viewer::new(Editor::open(source_path).unwrap());
        viewer.bind_workspace(Workspace::new(root));
        assert!(viewer.apply(Action::Select(Some("cypress".into()))));
        assert!(viewer.apply(Action::CreateLayer("Canopy".into())));
        let layer = viewer
            .editor
            .document
            .scene
            .render_layers
            .iter()
            .find(|layer| layer.name == "Canopy")
            .unwrap()
            .id
            .clone();
        assert!(viewer.apply(Action::SetRenderLayer(layer.clone())));
        assert!(viewer.apply(Action::Edit {
            field: crate::editor::Field::UnsignedComponent {
                component: CYPRESS_COMPONENT,
                property: "windup_ms"
            },
            text: "50".into()
        }));
        assert!(viewer.apply(Action::AttachScript("scripts/move_2d.rhai".into())));
        click(&mut viewer, 250.0, 44.0); // Prefabs
        click(&mut viewer, 581.0, 44.0); // + Prefab
        viewer.draft.as_mut().unwrap().insert("Marsh Sentinel");
        click(&mut viewer, 32.0, 102.0); // Create
        let asset = root.join("prefabs/marsh-sentinel.prefab.json");
        assert!(asset.is_file());
        assert_eq!(
            viewer.project.as_ref().unwrap().selected(),
            Some("prefabs/marsh-sentinel.prefab.json")
        );

        click(&mut viewer, 33.0, 44.0); // Scenes
        click(&mut viewer, 60.0, 70.0); // Arena
        assert!(viewer.project_pending());
        click(&mut viewer, 112.0, 70.0); // Discard scene edits, keeping the saved prefab
        assert_eq!(viewer.editor.document.scene.name, "Arena");
        click(&mut viewer, 250.0, 44.0); // Prefabs
        click(&mut viewer, 44.0, 70.0); // Marsh Sentinel
        click(&mut viewer, 670.0, 44.0); // Place
        assert!(viewer.prefab_placement.is_some());

        let layout =
            Layout::new([1180, 690], 1.0, &viewer.settings).with_project(true, &viewer.settings);
        let projection = viewer
            .scene_camera
            .projection(layout.viewport.size())
            .unwrap();
        let screen = |world| {
            let [x, y] = projection.world_to_screen(world);
            [
                x + f64::from(layout.viewport.x),
                y + f64::from(layout.viewport.y),
            ]
        };
        viewer.left_click(layout, screen([-1.0, 0.0]));
        let first = viewer.editor.selected().unwrap().id.clone();
        viewer.modifiers = ModifiersState::SHIFT;
        viewer.left_click(layout, screen([4.4, 0.3]));
        let second = viewer.editor.selected().unwrap().id.clone();
        assert_ne!(first, second);
        assert_eq!(
            viewer.editor.selected().unwrap().transform.position,
            [4.0, 0.0]
        );
        assert_eq!(viewer.editor.selected().unwrap().name, "Marsh Sentinel 2");
        for id in [&first, &second] {
            let scene = &viewer.editor.document.scene;
            let parent = scene.object(id).unwrap();
            let child_id = parent.components[CYPRESS_COMPONENT]["attack_hitbox"]
                .as_str()
                .unwrap();
            assert_eq!(
                scene.object(child_id).unwrap().parent.as_deref(),
                Some(id.as_str())
            );
            assert_eq!(parent.render_layer().unwrap().layer, layer);
            assert_eq!(
                ScriptAttachment::on(parent).unwrap()[0].file,
                "scripts/move_2d.rhai"
            );
        }
        viewer.apply(Action::Undo);
        assert_eq!(viewer.editor.selected_id.as_deref(), Some(first.as_str()));
        viewer.apply(Action::Undo);
        assert_eq!(viewer.editor.document.scene, arena);
        viewer.apply(Action::Redo);
        viewer.apply(Action::Redo);
        assert_eq!(viewer.editor.selected_id.as_deref(), Some(second.as_str()));
        let player = engine_scene::Prefab::capture(
            &arena,
            "player-spawn",
            "Explorer",
            ginkgo_game::PREFAB_REFERENCES,
        )
        .unwrap();
        let object_count = viewer.editor.document.scene.objects.len();
        assert!(!viewer.apply(Action::PlacePrefab {
            prefab: std::rc::Rc::new(player),
            position: [0.0; 2],
        }));
        assert_eq!(viewer.editor.document.scene.objects.len(), object_count);
        assert!(viewer.apply(Action::Save));
        fs::remove_file(asset).unwrap();

        let saved = Scene::load(&arena_path).unwrap();
        let mut play = crate::play::PlayPreview::start_in_project(&saved, root).unwrap();
        for _ in 0..6 {
            play.advance(STEP_INTERVAL, None).unwrap();
        }
        assert_eq!(play.encounter().enemies().count(), 2);
        assert_eq!(play.encounter().health().unwrap().current, 80);
    }

    #[test]
    fn project_creates_rooms_and_resolves_dirty_edits_when_switching() {
        let (directory, swamp, mut viewer) = fixture();
        let room = directory.path().join("scenes/tide-pool.scene.json");
        click(&mut viewer, 670.0, 44.0); // + Scene
        viewer.draft.as_mut().unwrap().insert("Tide Pool");
        click(&mut viewer, 36.0, 105.0); // Create
        assert!(room.is_file());
        assert_eq!(viewer.editor.document.scene.name, "Tide Pool");
        assert!(viewer.editor.document.game_projection([700, 400]).is_some());
        viewer.toggle_play();
        assert!(viewer.play.is_some() && viewer.project_for_view().is_none());
        viewer.end_play(None);
        assert!(viewer.project_for_view().is_some());

        assert!(viewer.apply(Action::CreateObject([1.0, 2.0])));
        click(&mut viewer, 50.0, 90.0); // Active Tide Pool
        assert!(viewer.editor.can_undo() && !viewer.project_pending());
        click(&mut viewer, 50.0, 70.0); // Swamp
        assert!(viewer.project_pending());
        click(&mut viewer, 175.0, 70.0); // Cancel
        assert!(viewer.editor.is_dirty() && !viewer.project_pending());
        assert_eq!(Scene::load(&room).unwrap().objects.len(), 1);

        click(&mut viewer, 50.0, 70.0);
        click(&mut viewer, 38.0, 70.0); // Save
        assert_eq!(viewer.editor.document.scene.name, "Swamp");
        assert!(!viewer.editor.can_undo());
        assert_eq!(Scene::load(&room).unwrap().objects.len(), 2);

        assert!(viewer.apply(Action::CreateObject([0.0; 2])));
        click(&mut viewer, 50.0, 90.0); // Tide Pool
        click(&mut viewer, 113.0, 70.0); // Discard
        assert_eq!(viewer.editor.document.scene.name, "Tide Pool");
        assert!(Scene::load(&swamp).unwrap().objects.is_empty());
        let reopened = Workspace::new(directory.path()).reopen(swamp).unwrap();
        assert_eq!(reopened.document.scene, viewer.editor.document.scene);

        click(&mut viewer, 670.0, 44.0);
        viewer.draft.as_mut().unwrap().insert("TIDE POOL");
        assert!(
            !viewer.commit_field(),
            "an existing room must never be overwritten"
        );
        assert!(viewer.draft.as_ref().unwrap().invalid);
        assert_eq!(reopened.document.scene, Scene::load(&room).unwrap());
    }

    #[test]
    fn a_scene_removed_after_listing_preserves_unsaved_work() {
        let (directory, _, mut viewer) = fixture();
        let missing = directory.path().join("scenes/other.scene.json");
        Scene::new("Other").save_new(&missing).unwrap();
        viewer.refresh_project();
        assert!(viewer.apply(Action::CreateObject([1.0, 2.0])));
        fs::remove_file(missing).unwrap();
        click(&mut viewer, 50.0, 70.0); // Other
        click(&mut viewer, 113.0, 70.0); // Discard
        assert!(
            viewer
                .status
                .as_deref()
                .unwrap()
                .contains("Could not switch scenes")
        );
        assert_eq!(viewer.editor.document.scene.name, "Swamp");
        assert!(viewer.editor.is_dirty() && viewer.editor.can_undo());
    }

    #[test]
    fn project_refresh_discovers_nested_assets_and_attaches_a_script() {
        let (directory, _, mut viewer) = fixture();
        let write = |relative: &str, bytes: &[u8]| {
            let file = directory.path().join(relative);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        };
        write(
            "scripts/actors/move.rhai",
            include_bytes!("../../../scripts/move_2d.rhai"),
        );
        write(
            "assets/sprites/explorer.png",
            include_bytes!("../../../assets/sprites/swamp-explorer.png"),
        );
        write(
            "assets/sounds/step.wav",
            include_bytes!("../../../assets/sounds/swamp-step.wav"),
        );
        write("assets/notes.txt", b"This is not a runtime asset.");

        click(&mut viewer, 665.0, 15.0); // Refresh
        click(&mut viewer, 182.0, 44.0); // Assets
        click(&mut viewer, 50.0, 70.0);
        assert_eq!(viewer.status.as_deref(), Some("assets/sounds/step.wav"));
        click(&mut viewer, 50.0, 90.0);
        assert_eq!(
            viewer.status.as_deref(),
            Some("assets/sprites/explorer.png")
        );
        assert!(viewer.project.as_ref().unwrap().entry(2).is_none());

        assert!(viewer.apply(Action::CreateObject([0.0; 2])));
        click(&mut viewer, 108.0, 44.0); // Scripts
        click(&mut viewer, 50.0, 70.0); // actors/move.rhai
        click(&mut viewer, 670.0, 44.0); // Attach
        let attached = ScriptAttachment::on(viewer.editor.selected().unwrap()).unwrap();
        assert_eq!(attached[0].file, "scripts/actors/move.rhai");
        viewer.toggle_play();
        assert!(viewer.play.as_ref().unwrap().has_scripts());
        viewer.end_play(None);
        assert!(viewer.apply(Action::Undo));
        assert!(
            ScriptAttachment::on(viewer.editor.selected().unwrap())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn project_dock_draws_asset_texels_at_default_and_compact_sizes() {
        use crate::view::{Frame, render};
        use crate::workspace::project_root;

        let root = project_root();
        let mut viewer =
            Viewer::new(Editor::open(root.join("scenes/swamp-test.scene.json")).unwrap());
        viewer.bind_workspace(Workspace::new(&root));
        viewer.apply(Action::Select(Some("player-spawn".into())));
        viewer.project_command(Command::Category(Category::Assets));
        let panel = viewer.project.as_ref().unwrap();
        let row = (0..)
            .map_while(|index| panel.entry(index).map(|path| (index, path)))
            .find(|(_, path)| *path == "assets/sprites/swamp-explorer.png")
            .unwrap()
            .0;
        viewer.project_command(Command::Entry(row));

        for (size, display_scale) in [([1180, 690], 1.0), ([1200, 705], 1.5)] {
            let layout = Layout::new(size, display_scale, &viewer.settings)
                .with_project(true, &viewer.settings);
            assert_eq!(layout.viewport.height + layout.viewport.y, layout.project.y);
            let mut pixels = vec![0; (size[0] * size[1]) as usize];
            render(
                &mut pixels,
                Frame {
                    editor: &viewer.editor,
                    viewport_document: &viewer.editor.document,
                    layout,
                    mode: Mode::Scene,
                    playing: false,
                    encounter: None,
                    melee: None,
                    playback: None,
                    performance: None,
                    projection: viewer.scene_camera.projection(layout.viewport.size()),
                    hierarchy_offset: 0,
                    component_fields: &[],
                    draft: None,
                    layer_menu_open: false,
                    layer_menu_offset: 0,
                    scripts: None,
                    doorways: None,
                    project: viewer.project.as_ref(),
                    terrain: None,
                    tilemap: None,
                    placement: None,
                    status: viewer.status.as_deref(),
                },
                &viewer.settings,
            );
            let theme = &viewer.settings.theme;
            let chrome = [
                theme.panel,
                theme.surface,
                theme.chrome,
                theme.border,
                theme.ink,
                theme.muted,
                theme.accent,
                theme.success,
            ];
            let stride = size[0] as usize;
            let dock = layout.project;
            assert!((dock.y..dock.y + dock.height).any(|row| {
                let start = row as usize * stride + dock.x as usize;
                pixels[start..start + dock.width as usize]
                    .iter()
                    .any(|pixel| !chrome.contains(pixel))
            }));
        }
    }
}
