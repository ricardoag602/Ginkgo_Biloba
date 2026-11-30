mod benchmark;
mod diagnostics;
mod document;
mod doorways;
mod editor;
mod play;
mod play_audio;
mod prefabs;
mod project;
mod terrain_edit;
mod textures;
mod tile_image;
mod tilemap_editor;
mod view;
mod workspace;

use std::error::Error;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use diagnostics::Diagnostics;
use document::SceneCamera;
use editor::{Action, Editor, Field};
use engine_core::profile::{self, Sample, UpdateSample};
use engine_scene::world_cell;
use engine_script::ScriptAttachment;
use ginkgo_game::encounter::CYPRESS_COMPONENT;
use ginkgo_game::melee::beat_grid;
use play::PlayPreview;
use play_audio::PlayAudio;
use softbuffer::{Context, Surface};
use view::inspector::{Draft, DraftTarget, FieldSpec, LayerMenu};
use view::{
    Frame, Layout, Mode, UiSettings, hierarchy, inspector, project_panel, script_panel, toolbar,
};
use view::{doorways as doorway_panel, terrain, tilemap};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};
use workspace::{Workspace, discover_scripts, project_root};

const GAME_FIELDS: &[FieldSpec] = &[FieldSpec {
    field: Field::UnsignedComponent {
        component: CYPRESS_COMPONENT,
        property: "windup_ms",
    },
    label: "Windup (ms)",
}];

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if args.next().is_some() {
        return Err("usage: scene-viewer [scene-file | --benchmark]".into());
    }
    if first.as_deref().is_some_and(|arg| arg == "--benchmark") {
        return benchmark::run();
    }
    let project = project_root();
    let workspace = Workspace::new(&project);
    let editor = match first {
        Some(path) => Editor::open(PathBuf::from(path))?,
        None => workspace.reopen(project.join("scenes/swamp-test.scene.json"))?,
    };
    let mut viewer = Viewer::new(editor);
    viewer.bind_workspace(workspace);
    EventLoop::new()?.run_app(&mut viewer)?;
    viewer.failure.map_or(Ok(()), Err)
}

struct Viewer {
    editor: Editor,
    workspace: Option<Workspace>,
    project: Option<project_panel::Panel>,
    doorways: Option<doorway_panel::Panel>,
    prefab_placement: Option<prefabs::PlacementTool>,
    terrain: terrain::Tool,
    tilemap: Option<tilemap::Panel>,
    settings: UiSettings,
    desktop: Option<Desktop>,
    scene_camera: SceneCamera,
    mode: Mode,
    play: Option<PlayPreview>,
    play_audio: Option<PlayAudio>,
    diagnostics: Diagnostics,
    draft: Option<Draft>,
    layer_menu_open: bool,
    layer_menu_offset: usize,
    scripts: Option<script_panel::Panel>,
    hierarchy_offset: usize,
    modifiers: ModifiersState,
    cursor: Option<[f64; 2]>,
    panning: bool,
    close_pending: bool,
    status: Option<String>,
    failure: Option<Box<dyn Error>>,
}

impl Viewer {
    fn new(mut editor: Editor) -> Self {
        let status = editor.take_terrain_warning();
        Self {
            editor,
            workspace: None,
            project: None,
            doorways: None,
            prefab_placement: None,
            terrain: terrain::Tool::default(),
            tilemap: None,
            settings: UiSettings::default(),
            desktop: None,
            scene_camera: SceneCamera::default(),
            mode: Mode::Scene,
            play: None,
            play_audio: None,
            diagnostics: Diagnostics::default(),
            draft: None,
            layer_menu_open: false,
            layer_menu_offset: 0,
            scripts: None,
            hierarchy_offset: 0,
            modifiers: ModifiersState::empty(),
            cursor: None,
            panning: false,
            close_pending: false,
            status,
            failure: None,
        }
    }

    fn layout(&self) -> Option<Layout> {
        let window = &self.desktop.as_ref()?.window;
        let size = window.inner_size();
        let layout = Layout::new(
            [size.width, size.height],
            window.scale_factor(),
            &self.settings,
        );
        Some(self.project_for_view().map_or(layout, |project| {
            layout.with_project(project.open, &self.settings)
        }))
    }

    fn redraw(&self) {
        if let Some(desktop) = &self.desktop {
            desktop.window.request_redraw();
        }
    }

    fn draw(&mut self) -> Result<(), Box<dyn Error>> {
        let playing = self.play.is_some();
        let project = self
            .project
            .as_ref()
            .filter(|_| !playing && self.tilemap.is_none());
        let Some(desktop) = self.desktop.as_mut() else {
            return Ok(());
        };
        let size = desktop.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let layout = Layout::new(
            [size.width, size.height],
            desktop.window.scale_factor(),
            &self.settings,
        );
        let layout = project.map_or(layout, |project| {
            layout.with_project(project.open, &self.settings)
        });
        let viewport = layout.viewport.size();
        let mut sample = (playing && self.diagnostics.enabled())
            .then(|| self.diagnostics.begin_draw(Instant::now()));
        let render_started = sample.as_ref().map(|_| Instant::now());
        let mode = if playing { Mode::Game } else { self.mode };
        let viewport_document = self
            .play
            .as_ref()
            .map_or(&self.editor.document, |play| &play.document);
        let projection = match mode {
            Mode::Scene => self.scene_camera.projection(viewport),
            Mode::Game => viewport_document.game_projection(viewport),
        };
        let terrain = (mode == Mode::Scene && self.terrain.active).then(|| terrain::Palette {
            tool: &self.terrain,
            cursor: self.cursor.and_then(|point| {
                let pixel = layout.viewport.local(point)?;
                world_cell(projection?.screen_to_world(pixel))
            }),
        });
        let placement = self
            .prefab_placement
            .as_ref()
            .filter(|_| mode == Mode::Scene)
            .map(|tool| {
                let position = self.cursor.and_then(|point| {
                    prefabs::placement_position(
                        projection?,
                        layout.viewport.local(point)?,
                        self.modifiers.shift_key(),
                    )
                });
                tool.preview(position)
            });
        let visible = hierarchy::visible_rows(layout.hierarchy, layout.scale);
        self.hierarchy_offset = self
            .hierarchy_offset
            .min(viewport_document.hierarchy.len().saturating_sub(visible));
        desktop.surface.resize(width, height)?;
        let mut pixels = desktop.surface.buffer_mut()?;
        view::render(
            &mut pixels,
            Frame {
                editor: &self.editor,
                viewport_document,
                layout,
                mode,
                playing,
                encounter: self.play.as_ref().map(PlayPreview::encounter),
                melee: self.play.as_ref().map(PlayPreview::melee),
                playback: self
                    .play
                    .as_ref()
                    .filter(|play| play.encounter().health().is_some())
                    .map(|_| match &self.play_audio {
                        Some(audio) if !audio.failed() => audio
                            .position()
                            .and_then(|position| beat_grid().phase(position))
                            .map_or(view::Playback::Starting, view::Playback::Beat),
                        _ => view::Playback::Unavailable,
                    }),
                performance: if playing {
                    self.diagnostics.report()
                } else {
                    None
                },
                projection,
                hierarchy_offset: self.hierarchy_offset,
                component_fields: GAME_FIELDS,
                draft: self.draft.as_ref(),
                layer_menu_open: self.layer_menu_open,
                layer_menu_offset: self.layer_menu_offset,
                scripts: self.scripts.as_ref(),
                doorways: self.doorways.as_ref().filter(|_| !playing),
                project,
                terrain,
                tilemap: self.tilemap.as_ref(),
                placement,
                status: self.status.as_deref(),
            },
            &self.settings,
        );
        if let Some((sample, started)) = sample.as_mut().zip(render_started) {
            sample.render = started.elapsed();
        }
        profile::time(sample.as_mut().map(|sample| &mut sample.present), || {
            desktop.window.pre_present_notify();
            pixels.present()
        })?;
        if let Some(sample) = sample {
            self.diagnostics
                .record(Instant::now(), Sample::Draw(sample));
        }
        Ok(())
    }

    fn apply(&mut self, action: Action) -> bool {
        self.layer_menu_open = false;
        let selection_action = matches!(&action, Action::Select(_));
        let previous = self.editor.selected_id.clone();
        let saving = matches!(&action, Action::Save | Action::SaveCopy);
        let save_copy = matches!(&action, Action::SaveCopy);
        let panel_object = self
            .scripts
            .as_ref()
            .and_then(|_| self.editor.selected_id.clone());
        self.close_pending = false;
        let applied = match self.editor.apply(action) {
            Ok(message) => {
                self.status = message.or_else(|| self.editor.take_terrain_warning());
                if selection_action || previous != self.editor.selected_id {
                    if self
                        .editor
                        .selected()
                        .is_some_and(doorway_panel::is_route_object)
                    {
                        self.doorways = Some(doorway_panel::Panel::Properties);
                        self.scripts = None;
                        self.terrain.active = false;
                    } else if self.doorways.is_some() {
                        self.doorways =
                            (!selection_action).then_some(doorway_panel::Panel::Properties);
                    }
                }
                if let Some(panel) = &mut self.tilemap {
                    panel.sync(&self.editor.document);
                }
                if panel_object.is_some() && panel_object != self.editor.selected_id {
                    self.scripts = None;
                } else if let Some(script_panel::Panel::Settings(settings)) = self.scripts.as_ref()
                {
                    if self
                        .editor
                        .selected()
                        .and_then(|object| settings.script(object))
                        .is_none()
                    {
                        self.scripts = Some(script_panel::Panel::Attached { offset: 0 });
                    }
                }
                if saving {
                    println!("Saved scene to {}", self.editor.path.display());
                    self.remember_scene();
                    if save_copy {
                        self.refresh_project();
                    }
                }
                self.terrain
                    .reset_palette(self.editor.document.scene.terrain.palette.len());
                self.reveal_selection();
                true
            }
            Err(error) => {
                self.status = Some(error.to_string());
                false
            }
        };
        self.redraw();
        applied
    }

    fn reveal_selection(&mut self) {
        let Some(layout) = self.layout() else { return };
        let visible = hierarchy::visible_rows(layout.hierarchy, layout.scale);
        let Some(id) = self.editor.selected_id.as_deref() else {
            return;
        };
        let document = &self.editor.document;
        let row = document
            .hierarchy
            .iter()
            .position(|row| document.scene.objects[row.object_index].id == id);
        if let Some(row) = row.filter(|_| visible > 0) {
            self.hierarchy_offset = self
                .hierarchy_offset
                .clamp((row + 1).saturating_sub(visible), row);
        }
    }

    fn commit_field(&mut self) -> bool {
        let Some(mut draft) = self.draft.take() else {
            return true;
        };
        if draft.unchanged() {
            self.status = None;
            self.redraw();
            return true;
        }
        let handled = match draft.target {
            DraftTarget::NewScene => Some(self.create_project_scene(draft.text.trim())),
            DraftTarget::NewPrefab => Some(self.save_project_prefab(draft.text.trim())),
            DraftTarget::TileField(field) => Some(self.set_tile_field(field, &draft.text)),
            _ => None,
        };
        if let Some(applied) = handled {
            if applied {
                return true;
            }
            draft.invalid = true;
            self.draft = Some(draft);
            self.redraw();
            return false;
        }
        let action = match draft.target {
            DraftTarget::Object(field) => Action::Edit {
                field,
                text: draft.text.clone(),
            },
            DraftTarget::NewLayer => Action::CreateLayer(draft.text.clone()),
            DraftTarget::NewScene | DraftTarget::NewPrefab | DraftTarget::TileField(_) => {
                unreachable!("workspace-specific draft already handled")
            }
            DraftTarget::AttachScript => Action::AttachScript(draft.text.clone()),
            DraftTarget::ScriptProperty(index) => {
                let Some(action) = self.script_property_action(index, Some(draft.text.clone()))
                else {
                    self.status = Some("This property is no longer available.".into());
                    self.redraw();
                    return false;
                };
                action
            }
        };
        if self.apply(action) {
            if draft.target == DraftTarget::AttachScript {
                self.scripts = Some(script_panel::Panel::Attached { offset: 0 });
            }
            return true;
        }
        draft.invalid = true;
        self.draft = Some(draft);
        false
    }

    fn script_property_action(&self, index: usize, text: Option<String>) -> Option<Action> {
        let Some(script_panel::Panel::Settings(settings)) = self.scripts.as_ref() else {
            return None;
        };
        settings.script(self.editor.selected()?)?;
        Some(Action::SetScriptProperty {
            attachment: settings.attachment,
            name: settings.field(index)?.name.clone(),
            text,
        })
    }

    fn script_command(&mut self, command: script_panel::Command) {
        use script_panel::{Command, Panel};
        self.status = None;
        match command {
            Command::Toggle => {
                if self.scripts.take().is_none() {
                    self.scripts = Some(Panel::Attached { offset: 0 });
                }
            }
            Command::Browse => match discover_scripts(self.editor.project()) {
                Ok(mut files) => {
                    if let Some(attached) = self
                        .editor
                        .selected()
                        .and_then(|object| ScriptAttachment::on(object).ok())
                    {
                        files.retain(|file| !attached.iter().any(|script| script.refers_to(file)));
                    }
                    self.scripts = Some(Panel::Picker { files, offset: 0 });
                }
                Err(error) => {
                    self.scripts = Some(Panel::Picker {
                        files: Vec::new(),
                        offset: 0,
                    });
                    self.status = Some(format!(
                        "Could not list scripts. Enter Path is available. {error}"
                    ));
                }
            },
            Command::Back => self.scripts = Some(Panel::Attached { offset: 0 }),
            Command::EnterPath => self.draft = Some(Draft::attach_script()),
            Command::Attach(index) => {
                if let Some(Panel::Picker { files, .. }) = self.scripts.as_ref() {
                    let file = files[index].clone();
                    if self.apply(Action::AttachScript(file)) {
                        self.scripts = Some(Panel::Attached { offset: 0 });
                    }
                }
            }
            Command::Remove(index) => {
                if self.apply(Action::RemoveScript(index)) {
                    self.scripts = Some(Panel::Attached { offset: 0 });
                }
            }
            Command::Inspect(index) => {
                let open = || -> Result<script_panel::Settings, Box<dyn Error>> {
                    let object = self.editor.selected().ok_or("Select an object first.")?;
                    let script = ScriptAttachment::on(object)?
                        .into_iter()
                        .nth(index)
                        .ok_or("The script attachment no longer exists.")?;
                    let schema = script.schema(self.editor.project())?;
                    Ok(script_panel::Settings::new(index, script, schema))
                };
                match open() {
                    Ok(settings) => self.scripts = Some(Panel::Settings(settings)),
                    Err(error) => {
                        self.status = Some(format!("Could not read script settings. {error}"))
                    }
                }
            }
            Command::EditProperty(index) => {
                if let (Some(Panel::Settings(settings)), Some(object)) =
                    (self.scripts.as_ref(), self.editor.selected())
                {
                    if let (Some(definition), Some(text)) = (
                        settings
                            .field(index)
                            .and_then(|field| field.definition.as_ref()),
                        settings.value(index, object),
                    ) {
                        self.status = Some(script_panel::input_hint(definition.kind).into());
                        self.draft = Some(Draft::script_property(index, text));
                    }
                }
            }
            Command::ResetProperty(index) => {
                if let Some(action) = self.script_property_action(index, None) {
                    self.apply(action);
                }
            }
        }
        self.redraw();
    }

    fn begin_rename(&mut self) {
        if let Some(object) = self.editor.selected() {
            self.terrain.active = false;
            self.layer_menu_open = false;
            self.status = None;
            self.draft = Some(Draft::new(Field::Name, object.name.clone()));
            self.redraw();
        }
    }

    fn switch_mode(&mut self, mode: Mode) {
        self.doorways = None;
        self.prefab_placement = None;
        self.close_tilemap_editor();
        self.editor.finish_terrain_stroke();
        self.layer_menu_open = false;
        self.mode = mode;
        self.panning = false;
        self.close_pending = false;
        self.status = None;
        self.redraw();
    }

    fn toggle_play(&mut self) {
        if self.play.is_some() {
            self.end_play(None);
            return;
        }
        if self.project_modal() || !self.commit_field() {
            return;
        }
        self.prefab_placement = None;
        self.close_tilemap_editor();
        self.editor.finish_terrain_stroke();
        self.scripts = None;
        self.doorways = None;
        self.layer_menu_open = false;
        self.close_pending = false;
        self.panning = false;
        self.status = match PlayPreview::start_from_source(
            &self.editor.document.scene,
            self.editor.project(),
            &self.editor.path,
        ) {
            Ok(mut play) => {
                let mut warning = play.take_texture_warning();
                let metronome = play.uses_rhythm();
                if self.desktop.is_some() && (metronome || play.has_scripts()) {
                    self.play_audio = match PlayAudio::start(self.editor.project(), metronome) {
                        Ok(output) => Some(output),
                        Err(error) => {
                            eprintln!("Could not start Play audio. {error}");
                            if warning.is_none() {
                                warning = Some("Audio output is unavailable.".into());
                            }
                            None
                        }
                    };
                }
                let requests = play.drain_sounds();
                let sound_warning = self
                    .play_audio
                    .as_mut()
                    .and_then(|audio| audio.submit(requests));
                self.play = Some(play);
                if self.diagnostics.enabled() {
                    self.diagnostics.reset(Instant::now());
                }
                warning.or(sound_warning)
            }
            Err(error) => Some(format!("Could not start Play. {error}")),
        };
        self.redraw();
    }

    fn end_play(&mut self, status: Option<String>) {
        self.play = None;
        self.play_audio = None;
        self.status = status;
        self.redraw();
    }

    fn request_close(&mut self, event_loop: &ActiveEventLoop) {
        self.editor.finish_terrain_stroke();
        if !self.close_pending && (self.editor.is_dirty() || self.draft.is_some()) {
            self.close_pending = true;
            self.status = Some("Unsaved edits. Save or close again to discard.".into());
            self.redraw();
        } else {
            event_loop.exit();
        }
    }

    fn key_input(&mut self, event: KeyEvent, event_loop: &ActiveEventLoop) {
        let PhysicalKey::Code(key) = event.physical_key else {
            return;
        };
        let pressed = event.state == ElementState::Pressed;
        if self
            .tilemap
            .as_ref()
            .is_some_and(|panel| panel.delete_pending || panel.cropping())
        {
            if pressed && !event.repeat && key == KeyCode::Escape {
                self.tilemap_escape();
            }
            return;
        }
        if self.project_pending() {
            if pressed && !event.repeat && key == KeyCode::Escape {
                self.project_command(project_panel::Command::Cancel);
            }
            return;
        }
        if self.project_drafting() && self.modifiers.control_key() && key == KeyCode::KeyS {
            return;
        }
        if !event.repeat && pressed {
            match key {
                KeyCode::F3 => {
                    self.diagnostics.toggle(Instant::now());
                    self.status = if self.diagnostics.enabled() && self.play.is_none() {
                        Some("Performance capture armed for Play.".into())
                    } else {
                        None
                    };
                    self.redraw();
                    return;
                }
                KeyCode::F4 => {
                    self.toggle_tilemap_editor();
                    return;
                }
                KeyCode::F5 => {
                    self.toggle_play();
                    return;
                }
                KeyCode::F9 => {
                    self.status = Some(
                        match std::env::current_dir()
                            .and_then(|directory| self.diagnostics.export(&directory))
                        {
                            Ok(path) => {
                                println!("Saved performance capture to {}", path.display());
                                format!("Saved {}", path.file_name().unwrap().to_string_lossy())
                            }
                            Err(error) => format!("Could not export profile. {error}"),
                        },
                    );
                    self.redraw();
                    return;
                }
                _ => {}
            }
        }
        if self.play.is_some() {
            if !event.repeat {
                if pressed && key == KeyCode::Escape {
                    self.end_play(None);
                } else {
                    let pointer = if pressed && key == KeyCode::KeyW {
                        self.layout().and_then(|layout| {
                            Some((layout.viewport.size(), layout.viewport.local(self.cursor?)?))
                        })
                    } else {
                        None
                    };
                    if let Some(play) = self.play.as_mut() {
                        let aim = pointer.and_then(|(size, pixel)| play.aim(size, pixel));
                        play.key_input(key, pressed, Instant::now(), aim);
                    }
                }
            }
            return;
        }
        if !pressed {
            return;
        }
        if key == KeyCode::Escape && self.layer_menu_open {
            self.layer_menu_open = false;
            self.redraw();
            return;
        }
        if self.modifiers.control_key() {
            if event.repeat {
                return;
            }
            match key {
                KeyCode::KeyY | KeyCode::KeyZ
                    if key == KeyCode::KeyY || self.modifiers.shift_key() =>
                {
                    if self.commit_field() {
                        self.apply(Action::Redo);
                    }
                }
                KeyCode::KeyZ => {
                    self.close_pending = false;
                    if self.draft.take().is_some() {
                        self.status = None;
                    } else {
                        self.apply(Action::Undo);
                    }
                    self.redraw();
                }
                KeyCode::KeyS if self.commit_field() => {
                    let save = if self.modifiers.shift_key() {
                        Action::SaveCopy
                    } else {
                        Action::Save
                    };
                    self.apply(save);
                }
                KeyCode::KeyA => {
                    if let Some(draft) = self.draft.as_mut() {
                        draft.select_all();
                        self.redraw();
                    }
                }
                _ => {}
            }
            return;
        }
        if let Some(draft) = &mut self.draft {
            self.close_pending = false;
            self.status = None;
            match key {
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Tab if !event.repeat => {
                    self.commit_field();
                }
                KeyCode::Escape if !event.repeat => self.draft = None,
                KeyCode::Backspace => draft.delete(true),
                KeyCode::Delete => draft.delete(false),
                KeyCode::ArrowLeft => draft.move_caret(draft.caret().saturating_sub(1)),
                KeyCode::ArrowRight => draft.move_caret(draft.caret() + 1),
                KeyCode::Home => draft.move_caret(0),
                KeyCode::End => draft.move_caret(draft.text.chars().count()),
                _ => {
                    if let Some(text) = &event.text {
                        draft.insert(text);
                    }
                }
            }
            self.redraw();
            return;
        }
        if event.repeat {
            return;
        }
        match key {
            KeyCode::F6 => self.toggle_doorways(),
            KeyCode::F2 if self.tilemap.is_some() => {
                self.tilemap_command(tilemap::Command::Edit(tilemap::Field::Name))
            }
            KeyCode::F2 => self.begin_rename(),
            KeyCode::KeyB => self.toggle_terrain(),
            KeyCode::Tab => self.switch_mode(if self.mode == Mode::Scene {
                Mode::Game
            } else {
                Mode::Scene
            }),
            KeyCode::Home => {
                self.editor.finish_terrain_stroke();
                self.scene_camera = SceneCamera::default();
                self.redraw();
            }
            KeyCode::KeyR => {
                self.apply(Action::Reload);
            }
            KeyCode::Escape if self.editor.has_terrain_stroke() => {
                self.editor.cancel_terrain_stroke();
                self.redraw();
            }
            KeyCode::Escape if self.tilemap.is_some() => self.tilemap_escape(),
            KeyCode::Escape if self.doorways.is_some() => {
                self.doorway_command(doorway_panel::Command::Back)
            }
            KeyCode::Escape if self.prefab_placement.take().is_some() => {
                self.status = None;
                self.redraw();
            }
            KeyCode::Escape if self.terrain_active() => self.toggle_terrain(),
            KeyCode::Escape if self.scripts.take().is_some() => self.redraw(),
            KeyCode::Escape => self.request_close(event_loop),
            _ => {}
        }
    }

    fn cursor_moved(&mut self, point: [f64; 2]) {
        let previous = self.cursor.replace(point);
        if self.prefab_placement.is_some() {
            self.redraw();
        }
        if self.tilemap.as_ref().is_some_and(tilemap::Panel::cropping) {
            if let Some((layout, panel)) = self.layout().zip(self.tilemap.as_mut()) {
                panel.update_crop(layout, point);
                self.redraw();
            }
            return;
        }
        if !self.panning && !self.terrain_active() {
            return;
        }
        let Some(layout) = self.layout() else { return };
        if self.panning {
            if let (Some(from), Some(to)) = (
                previous.and_then(|point| layout.viewport.local(point)),
                layout.viewport.local(point),
            ) {
                self.scene_camera.pan(layout.viewport.size(), from, to);
                self.redraw();
            }
        } else if !self.project_modal() {
            let old = previous.and_then(|point| self.terrain_cell(layout, point));
            let new = self.terrain_cell(layout, point);
            if old != new {
                self.extend_terrain_stroke(new);
                self.redraw();
            }
        }
    }

    fn terrain_active(&self) -> bool {
        self.terrain.active
            && self.play.is_none()
            && self.mode == Mode::Scene
            && self.tilemap.is_none()
    }

    fn terrain_cell(&self, layout: Layout, point: [f64; 2]) -> Option<[i32; 2]> {
        let pixel = layout.viewport.local(point)?;
        let projection = self.scene_camera.projection(layout.viewport.size())?;
        world_cell(projection.screen_to_world(pixel))
    }

    fn toggle_terrain(&mut self) {
        if self.tilemap.is_some() {
            self.close_tilemap_editor();
            self.redraw();
            return;
        }
        self.editor.finish_terrain_stroke();
        self.terrain.active = !self.terrain_active();
        self.scripts = None;
        self.switch_mode(Mode::Scene);
    }

    fn extend_terrain_stroke(&mut self, cell: Option<[i32; 2]>) {
        if let Some(cell) = cell {
            self.editor.paint_terrain_to(cell);
        } else {
            self.editor.finish_terrain_stroke();
        }
    }

    fn mouse_button(&mut self, button: MouseButton, state: ElementState) {
        let point = self.cursor;
        let Some(layout) = self.layout() else { return };
        match (button, state) {
            (MouseButton::Right, state) => {
                self.panning = state == ElementState::Pressed
                    && self.play.is_none()
                    && !self.project_modal()
                    && !self.editor.has_terrain_stroke()
                    && self.tilemap.is_none()
                    && self.mode == Mode::Scene
                    && point
                        .and_then(|point| layout.viewport.local(point))
                        .is_some();
            }
            (MouseButton::Left, ElementState::Pressed) => {
                if let Some(point) = point {
                    self.left_click(layout, point);
                }
            }
            (MouseButton::Left, ElementState::Released) if self.editor.has_terrain_stroke() => {
                self.editor.finish_terrain_stroke();
                self.redraw();
            }
            (MouseButton::Left, ElementState::Released) if self.tilemap.is_some() => {
                self.finish_tile_crop()
            }
            _ => {}
        }
    }

    fn left_click(&mut self, layout: Layout, point: [f64; 2]) {
        let playing = self.play.is_some();
        if self
            .tilemap
            .as_ref()
            .is_some_and(|panel| panel.delete_pending || layout.header.local(point).is_none())
        {
            self.tilemap_click(layout, point);
            return;
        }
        if !playing && (self.project_modal() || layout.project.local(point).is_some()) {
            if self.project_modal() || self.commit_field() {
                if let Some(command) = self.project.as_ref().and_then(|project| {
                    project.hit(
                        layout.project,
                        layout.scale,
                        point,
                        self.project_drafting(),
                        self.editor.selected().is_some(),
                    )
                }) {
                    self.layer_menu_open = false;
                    self.project_command(command);
                }
            }
            return;
        }
        if !playing && self.doorways.is_some() && layout.inspector.local(point).is_some() {
            if self.commit_field() {
                if let Some(command) = self.doorways.as_ref().and_then(|panel| {
                    panel.hit(
                        layout.inspector,
                        layout.scale,
                        point,
                        self.editor.selected(),
                    )
                }) {
                    self.doorway_command(command);
                }
            }
            return;
        }
        if self.terrain_active() && layout.inspector.local(point).is_some() {
            self.editor.finish_terrain_stroke();
            if terrain::Tool::edit_tiles_at(layout.inspector, layout.scale, point) {
                self.toggle_tilemap_editor();
                return;
            }
            self.terrain.hit(
                layout.inspector,
                layout.scale,
                point,
                self.editor.document.scene.terrain.palette.len(),
            );
            self.status = None;
            self.redraw();
            return;
        }
        if !playing {
            self.close_pending = false;
            if !self.commit_field() {
                return;
            }
            let was_open = std::mem::take(&mut self.layer_menu_open);
            let layers = &self.editor.document.scene.render_layers;
            let limit = inspector::layer_scroll_limit(layout.inspector, layout.scale, layers.len());
            self.layer_menu_offset = self.layer_menu_offset.min(limit);
            let menu = LayerMenu {
                layers,
                open: was_open,
                offset: self.layer_menu_offset,
                enabled: true,
            };
            if let Some(command) = inspector::layer_at(
                layout.inspector,
                layout.scale,
                point,
                self.editor.selected(),
                menu,
            ) {
                match command {
                    inspector::LayerCommand::Toggle => {
                        self.layer_menu_open = !was_open;
                        self.status = None;
                        self.redraw();
                    }
                    inspector::LayerCommand::Create => {
                        self.draft = Some(Draft::new_layer());
                        self.status = None;
                        self.redraw();
                    }
                    inspector::LayerCommand::Select(index) => {
                        self.apply(Action::SetRenderLayer(layers[index].id.clone()));
                    }
                }
                return;
            }
            if was_open {
                self.redraw();
            }
        }
        if let Some(command) = toolbar::hit(layout.header, layout.scale, point, playing) {
            match command {
                toolbar::Command::TogglePlay => self.toggle_play(),
                toolbar::Command::View(mode) => self.switch_mode(mode),
                toolbar::Command::Terrain => self.toggle_terrain(),
                toolbar::Command::Undo => {
                    self.apply(Action::Undo);
                }
                toolbar::Command::Redo => {
                    self.apply(Action::Redo);
                }
                toolbar::Command::Save => {
                    self.apply(Action::Save);
                }
                toolbar::Command::SaveCopy => {
                    self.apply(Action::SaveCopy);
                }
            }
            return;
        }
        if playing {
            if let Some(pixel) = layout.viewport.local(point) {
                if let Some(play) = self.play.as_mut() {
                    if let Some(aim) = play.aim(layout.viewport.size(), pixel) {
                        let position = self.play_audio.as_ref().and_then(PlayAudio::position);
                        play.slash(aim, position);
                    }
                }
            }
            return;
        }

        if hierarchy::create_at(layout.hierarchy, layout.scale, point) {
            self.terrain.active = false;
            self.switch_mode(Mode::Scene);
            let center = self
                .scene_camera
                .center
                .map(|value| value.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32);
            if self.apply(Action::CreateObject(center)) {
                self.begin_rename();
            }
            return;
        }

        if let Some(command) = self.editor.selected().and_then(|object| {
            script_panel::hit(
                layout.inspector,
                layout.scale,
                point,
                self.scripts.as_ref(),
                object,
            )
        }) {
            self.script_command(command);
            return;
        }
        if self.scripts.is_some()
            && script_panel::contains_body(layout.inspector, layout.scale, point)
        {
            return;
        }

        if let Some(action) = self.editor.selected().and_then(|object| {
            inspector::hitbox_action_at(layout.inspector, layout.scale, point, object, GAME_FIELDS)
        }) {
            self.apply(action);
            return;
        }

        if let Some((field, value)) = self.editor.selected().and_then(|object| {
            inspector::field_at(layout.inspector, layout.scale, point, object, GAME_FIELDS)
        }) {
            self.status = None;
            self.draft = Some(Draft::new(field, value));
            self.redraw();
            return;
        }

        let document = &self.editor.document;
        if let Some(row) =
            hierarchy::row_at(layout.hierarchy, layout.scale, point, self.hierarchy_offset)
                .and_then(|index| document.hierarchy.get(index))
        {
            let id = document.scene.objects[row.object_index].id.clone();
            self.terrain.active = false;
            self.switch_mode(Mode::Scene);
            self.apply(Action::Select(Some(id)));
            return;
        }

        if self.mode == Mode::Scene && layout.viewport.local(point).is_some() {
            if self.place_armed_prefab(layout, point) {
                return;
            }
            if self.terrain_active() {
                if let Some(cell) = self.terrain_cell(layout, point) {
                    self.panning = false;
                    self.status = None;
                    self.editor
                        .begin_terrain_stroke(cell, self.terrain.brush.tile());
                    self.redraw();
                }
                return;
            }
            let selected = layout
                .viewport
                .local(point)
                .and_then(|local| {
                    let projection = self.scene_camera.projection(layout.viewport.size())?;
                    self.editor.document.pick(projection, local)
                })
                .map(|object| object.id.clone());
            self.apply(Action::Select(selected));
        }
    }

    fn mouse_wheel(&mut self, delta: MouseScrollDelta) {
        if self.play.is_some() || self.project_modal() {
            return;
        }
        let Some(layout) = self.layout() else { return };
        let Some(pointer) = self.cursor else { return };
        let steps = match delta {
            MouseScrollDelta::LineDelta(_, vertical) => f64::from(vertical),
            MouseScrollDelta::PixelDelta(position) => position.y / 100.0,
        };
        if !steps.is_finite() {
            return;
        }
        if let Some(panel) = &mut self.tilemap {
            if !panel.delete_pending && !panel.cropping() {
                panel.scroll(
                    layout,
                    pointer,
                    -(steps * 3.0).round() as isize,
                    &self.editor.document,
                );
                self.redraw();
            }
            return;
        }
        self.editor.finish_terrain_stroke();
        if layout.project.local(pointer).is_some() {
            if let Some(project) = self.project.as_mut() {
                project.scroll(
                    -(steps * 3.0).round() as isize,
                    layout.project,
                    layout.scale,
                );
                self.redraw();
            }
        } else if self.terrain_active() && layout.inspector.local(pointer).is_some() {
            self.terrain.scroll(
                -(steps * 3.0).round() as isize,
                layout.inspector.height,
                layout.scale,
                self.editor.document.scene.terrain.palette.len(),
            );
            self.redraw();
        } else if self.doorways.is_some() && layout.inspector.local(pointer).is_some() {
            if let Some(panel) = &mut self.doorways {
                panel.scroll(
                    layout.inspector.height,
                    layout.scale,
                    -(steps * 3.0).round() as isize,
                );
                self.redraw();
            }
        } else if self.layer_menu_open && layout.inspector.local(pointer).is_some() {
            let count = self.editor.document.scene.render_layers.len();
            let limit = inspector::layer_scroll_limit(layout.inspector, layout.scale, count);
            let offset = -(steps * 3.0).round() as isize;
            self.layer_menu_offset = self
                .layer_menu_offset
                .saturating_add_signed(offset)
                .min(limit);
            self.redraw();
        } else if layout.inspector.local(pointer).is_some() && self.scripts.is_some() {
            if let (Some(panel), Some(object)) = (self.scripts.as_mut(), self.editor.selected()) {
                panel.scroll(
                    -(steps * 3.0).round() as isize,
                    layout.inspector,
                    layout.scale,
                    object,
                );
                self.redraw();
            }
        } else if layout.hierarchy.local(pointer).is_some() {
            let visible = hierarchy::visible_rows(layout.hierarchy, layout.scale);
            let limit = self.editor.document.hierarchy.len().saturating_sub(visible);
            let offset = -(steps * 3.0).round() as isize;
            self.hierarchy_offset = self
                .hierarchy_offset
                .saturating_add_signed(offset)
                .min(limit);
            self.redraw();
        } else if self.mode == Mode::Scene {
            if let Some(point) = layout.viewport.local(pointer) {
                self.scene_camera
                    .zoom_at(layout.viewport.size(), point, steps.clamp(-8.0, 8.0));
                self.redraw();
            }
        }
    }
}

impl ApplicationHandler for Viewer {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.desktop.is_some() {
            return;
        }
        match Desktop::new(event_loop, &self.editor.document.scene.name) {
            Ok(desktop) => {
                self.desktop = Some(desktop);
                self.redraw();
            }
            Err(error) => {
                self.failure = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if !self
            .desktop
            .as_ref()
            .is_some_and(|desktop| desktop.window.id() == id)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                if self.play.is_some() {
                    self.end_play(None);
                }
                self.request_close(event_loop);
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                self.key_input(event, event_loop);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                if self.prefab_placement.is_some() {
                    self.redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_moved([position.x, position.y])
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.panning = false;
                self.editor.finish_terrain_stroke();
                self.redraw();
            }
            WindowEvent::Focused(false) => {
                self.cursor = None;
                self.panning = false;
                self.modifiers = ModifiersState::empty();
                self.editor.finish_terrain_stroke();
                if let Some(panel) = &mut self.tilemap {
                    panel.cancel_crop();
                }
                self.redraw();
                if let Some(play) = self.play.as_mut() {
                    play.clear_input();
                }
            }
            WindowEvent::MouseInput { button, state, .. } => self.mouse_button(button, state),
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(delta),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.editor.finish_terrain_stroke();
                self.redraw();
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw() {
                    self.failure = Some(error);
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(play) = self.play.as_mut() {
            let now = Instant::now();
            let due = now >= play.next_tick();
            let animate_beat = if due {
                let position = self.play_audio.as_ref().and_then(PlayAudio::position);
                play.set_song_position(position);
                position.is_some()
            } else {
                false
            };
            let mut sample = self.diagnostics.enabled().then(UpdateSample::default);
            let result = play.tick(now, sample.as_mut());
            event_loop.set_control_flow(ControlFlow::WaitUntil(play.next_tick()));
            let sound_warning = if due && result.is_ok() {
                let requests = play.drain_sounds();
                self.play_audio
                    .as_mut()
                    .and_then(|audio| audio.submit(requests))
            } else {
                None
            };
            let status = match (
                play.take_room_notice(),
                play.take_texture_warning().or(sound_warning),
            ) {
                (Some(room), Some(warning)) => Some(format!("{room} {warning}")),
                (room, warning) => room.or(warning),
            };
            let status_changed = status.is_some();
            if let Some(status) = status {
                self.status = Some(status);
            }
            if let Some(sample) = sample.filter(|sample| result.is_ok() && sample.fixed_steps > 0) {
                self.diagnostics
                    .record(Instant::now(), Sample::Update(sample));
            }
            let report_updated = self.diagnostics.refresh(now);
            match result {
                Ok(true) => self.redraw(),
                Ok(false) if report_updated || animate_beat || status_changed => self.redraw(),
                Ok(false) => {}
                Err(error) => {
                    self.end_play(Some(format!("Play stopped. {error}")));
                    event_loop.set_control_flow(ControlFlow::Wait);
                }
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

struct Desktop {
    surface: Surface<Arc<Window>, Arc<Window>>,
    window: Arc<Window>,
}

impl Desktop {
    fn new(event_loop: &ActiveEventLoop, name: &str) -> Result<Self, Box<dyn Error>> {
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title(format!("Ginkgo Biloba - Scene Editor - {name}"))
                    .with_inner_size(LogicalSize::new(1180, 690))
                    .with_min_inner_size(LogicalSize::new(800, 470)),
            )?,
        );
        let context = Context::new(Arc::clone(&window))?;
        let surface = Surface::new(&context, Arc::clone(&window))?;
        Ok(Self { surface, window })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_scene::{FOREGROUND_LAYER, GAMEPLAY_LAYER, Scene};

    #[test]
    fn inspector_attaches_and_removes_scripts_and_play_binds_the_saved_attachment() {
        use engine_scene::{SHAPE_2D_COMPONENT, Shape2D};

        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("swamp.scene.json");
        Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json"))
            .unwrap()
            .save_new(&source)
            .unwrap();
        let mut viewer = Viewer::new(Editor::open(source.clone()).unwrap());
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let x = f64::from(layout.inspector.x);
        let y = f64::from(layout.inspector.y);
        viewer.left_click(layout, [162.0, y + 21.0]); // + Object
        let id = viewer.editor.selected_id.clone().unwrap();
        viewer.left_click(layout, [x + 185.0, y + 85.0]); // Scripts
        viewer.left_click(layout, [x + 185.0, y + 126.0]); // + Attach
        let Some(script_panel::Panel::Picker { files, offset }) = viewer.scripts.as_mut() else {
            panic!("script picker should be open")
        };
        *offset = files
            .iter()
            .position(|file| file == "scripts/move_2d.rhai")
            .unwrap();
        viewer.left_click(layout, [x + 60.0, y + 167.0]);

        let attached = ScriptAttachment::on(viewer.editor.selected().unwrap()).unwrap();
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0].file, "scripts/move_2d.rhai");
        assert!(attached[0].properties.is_empty());
        assert!(!viewer.apply(Action::AttachScript(".\\scripts\\move_2d.rhai".into())));
        let play = PlayPreview::start(&viewer.editor.document.scene).unwrap();
        let read_shape = |document: &document::Document| {
            document
                .scene
                .object(&id)
                .unwrap()
                .component::<Shape2D>(SHAPE_2D_COMPONENT)
                .unwrap()
                .unwrap()
        };
        assert_eq!(read_shape(&viewer.editor.document).size, [1.4; 2]);
        assert_eq!(read_shape(&play.document).size, [1.3; 2]);

        viewer.left_click(layout, [x + 205.0, y + 167.0]); // Remove
        assert!(
            ScriptAttachment::on(viewer.editor.selected().unwrap())
                .unwrap()
                .is_empty()
        );
        viewer.apply(Action::Undo);
        assert_eq!(
            ScriptAttachment::on(viewer.editor.selected().unwrap())
                .unwrap()
                .len(),
            1
        );
        viewer.apply(Action::Redo);

        viewer.left_click(layout, [x + 185.0, y + 126.0]); // + Attach
        viewer.left_click(layout, [x + 185.0, y + 126.0]); // Enter Path
        let draft = viewer.draft.as_mut().unwrap();
        assert_eq!(draft.target, DraftTarget::AttachScript);
        draft.insert("../move_2d.rhai");
        assert!(!viewer.commit_field());
        assert!(viewer.draft.as_ref().unwrap().invalid);
        assert!(
            ScriptAttachment::on(viewer.editor.selected().unwrap())
                .unwrap()
                .is_empty()
        );
        let draft = viewer.draft.as_mut().unwrap();
        draft.select_all();
        draft.insert(".\\scripts\\move_2d.rhai");
        assert!(viewer.commit_field());

        viewer.left_click(layout, [1025.0, 29.0]); // Save
        assert!(!viewer.editor.is_dirty());
        let reopened = Editor::open(source).unwrap();
        let attached = ScriptAttachment::on(reopened.document.scene.object(&id).unwrap()).unwrap();
        assert_eq!(attached[0].file, "scripts/move_2d.rhai");
    }
    use std::path::Path;

    #[test]
    fn inspector_edits_and_resets_script_overrides_used_by_play() {
        use engine_scene::{SHAPE_2D_COMPONENT, Shape2D};
        use ginkgo_game::play::STEP_INTERVAL;
        use serde_json::json;

        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("swamp.scene.json");
        Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json"))
            .unwrap()
            .save_new(&source)
            .unwrap();
        let mut viewer = Viewer::new(Editor::open(source.clone()).unwrap());
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let x = f64::from(layout.inspector.x);
        let y = f64::from(layout.inspector.y);
        viewer.left_click(layout, [35.0, y + 44.0 + 2.0 * 30.0 + 12.0]);
        viewer.left_click(layout, [x + 185.0, y + 85.0]); // Scripts
        viewer.left_click(layout, [x + 65.0, y + 167.0]); // move_2d.rhai
        assert!(matches!(
            viewer.scripts,
            Some(script_panel::Panel::Settings(_))
        ));

        viewer.left_click(layout, [x + 65.0, y + 188.0]); // dash_speed
        assert!(viewer.commit_field());
        assert!(!viewer.editor.can_undo());
        let saved_script = |viewer: &Viewer| {
            ScriptAttachment::on(viewer.editor.selected().unwrap())
                .unwrap()
                .remove(0)
        };
        assert!(!saved_script(&viewer).properties.contains_key("dash_speed"));

        viewer.left_click(layout, [x + 65.0, y + 371.0]); // move_speed
        viewer.draft.as_mut().unwrap().insert("NaN");
        assert!(!viewer.commit_field());
        assert!(viewer.draft.as_ref().unwrap().invalid);
        assert_eq!(saved_script(&viewer).properties["move_speed"], json!(5.0));
        let draft = viewer.draft.as_mut().unwrap();
        draft.select_all();
        draft.insert("10");
        assert!(viewer.commit_field());

        viewer.left_click(layout, [x + 65.0, y + 432.0]); // size
        viewer.draft.as_mut().unwrap().insert("2, 2.5");
        assert!(viewer.commit_field());
        viewer.left_click(layout, [x + 65.0, y + 493.0]); // texture
        viewer.draft.as_mut().unwrap().insert(r"assets\player.png");
        assert!(viewer.commit_field());

        let mut play = PlayPreview::start(&viewer.editor.document.scene).unwrap();
        let player = |play: &PlayPreview| {
            play.document
                .scene
                .object("player-spawn")
                .unwrap()
                .transform
                .position
        };
        let shape = play
            .document
            .scene
            .object("player-spawn")
            .unwrap()
            .component::<Shape2D>(SHAPE_2D_COMPONENT)
            .unwrap()
            .unwrap();
        assert_eq!(shape.size, [2.0, 2.5]);
        play.set_key(KeyCode::KeyD, true);
        play.advance(STEP_INTERVAL * 3, None).unwrap();
        assert!((player(&play)[0] + 3.5).abs() < 0.0001);

        viewer.left_click(layout, [x + 208.0, y + 371.0]); // Reset move_speed
        assert!(!saved_script(&viewer).properties.contains_key("move_speed"));
        viewer.apply(Action::Undo);
        assert_eq!(saved_script(&viewer).properties["move_speed"], json!(10.0));
        viewer.apply(Action::Redo);
        assert!(!saved_script(&viewer).properties.contains_key("move_speed"));
        assert_eq!(saved_script(&viewer).properties["layer"], json!(2));

        viewer.left_click(layout, [1025.0, 29.0]); // Save
        let reopened = Editor::open(source).unwrap();
        let script = ScriptAttachment::on(reopened.document.scene.object("player-spawn").unwrap())
            .unwrap()
            .remove(0);
        assert_eq!(script.properties["texture"], json!("assets/player.png"));
        let mut play = PlayPreview::start(&reopened.document.scene).unwrap();
        play.set_key(KeyCode::KeyD, true);
        play.advance(STEP_INTERVAL * 3, None).unwrap();
        assert!((player(&play)[0] + 3.8).abs() < 0.0001);
    }

    #[test]
    fn scene_authoring_controls_persist_objects_names_and_layers_across_restart() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("swamp.scene.json");
        let fallback = directory.path().join("default.scene.json");
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        scene.save_new(&source).unwrap();
        scene.save_new(&fallback).unwrap();
        let mut viewer = Viewer::new(Editor::open(source.clone()).unwrap());
        viewer.workspace = Some(Workspace::new(directory.path()));
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let anchor = f64::from(layout.inspector.x);
        let panel_y = f64::from(layout.inspector.y);
        viewer.left_click(layout, [162.0, panel_y + 21.0]);
        let id = viewer.editor.selected_id.clone().unwrap();
        assert_eq!(viewer.editor.selected().unwrap().name, "New Object");
        assert_eq!(
            viewer.draft.as_ref().unwrap().target,
            DraftTarget::Object(Field::Name)
        );
        viewer.draft.as_mut().unwrap().insert("Lily Pond");
        assert!(viewer.commit_field());

        viewer.left_click(layout, [anchor + 40.0, panel_y + 57.0]);
        let draft = viewer.draft.as_mut().unwrap();
        draft.insert("Étang");
        draft.move_caret(1);
        draft.delete(true);
        draft.insert("É");
        assert!(viewer.commit_field());
        assert_eq!(viewer.editor.selected().unwrap().name, "Étang");
        assert_eq!(viewer.editor.selected_id.as_deref(), Some(id.as_str()));

        viewer.left_click(layout, [anchor + 144.0, panel_y + 20.0]);
        viewer.left_click(layout, [anchor + 144.0, panel_y + 55.0]);
        let draft = viewer.draft.as_mut().unwrap();
        assert_eq!(draft.target, DraftTarget::NewLayer);
        draft.insert("Canopy");
        assert!(viewer.commit_field());
        let layers = &viewer.editor.document.scene.render_layers;
        let layer_id = layers[2].id.clone();
        assert_eq!(layers[2].name, "Canopy");
        assert_eq!(layers[1].id, GAMEPLAY_LAYER);
        assert_eq!(layers[3].id, FOREGROUND_LAYER);
        assert!(!viewer.apply(Action::CreateLayer("canopy".into())));

        viewer.left_click(layout, [anchor + 144.0, panel_y + 20.0]);
        viewer.left_click(layout, [anchor + 144.0, panel_y + 136.0]);
        assert_eq!(
            viewer
                .editor
                .selected()
                .unwrap()
                .render_layer()
                .unwrap()
                .layer,
            layer_id
        );
        viewer.apply(Action::Undo);
        viewer.apply(Action::Undo);
        assert_eq!(viewer.editor.document.scene.render_layers.len(), 3);
        assert_eq!(
            viewer
                .editor
                .selected()
                .unwrap()
                .render_layer()
                .unwrap()
                .layer,
            GAMEPLAY_LAYER
        );
        viewer.apply(Action::Redo);
        viewer.apply(Action::Redo);

        viewer.left_click(layout, [1025.0, 29.0]);
        assert!(!viewer.editor.is_dirty());
        let reopened = Workspace::new(directory.path())
            .reopen(fallback.clone())
            .unwrap();
        assert_eq!(reopened.path, source.canonicalize().unwrap());
        let object = reopened.document.scene.object(&id).unwrap();
        assert_eq!(object.name, "Étang");
        assert_eq!(object.render_layer().unwrap().layer, layer_id);
        assert_eq!(reopened.document.scene.render_layers[2].name, "Canopy");
        assert!(viewer.apply(Action::SaveCopy));
        let reopened_copy = Workspace::new(directory.path()).reopen(fallback).unwrap();
        assert_eq!(
            reopened_copy.path,
            viewer.editor.path.canonicalize().unwrap()
        );
    }

    #[test]
    fn terrain_strokes_paint_erase_undo_and_save_through_the_editor() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("empty.scene.json");
        engine_scene::Scene::new("Empty").save_new(&path).unwrap();
        let mut viewer = Viewer::new(Editor::open(path.clone()).unwrap());
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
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
        let inspector = [f64::from(layout.inspector.x), f64::from(layout.inspector.y)];
        let tile = |viewer: &Viewer, cell| {
            viewer
                .editor
                .document
                .scene
                .terrain
                .cells
                .get(cell)
                .copied()
        };

        viewer.left_click(layout, [563.0, 28.0]); // Terrain
        assert!(viewer.terrain_active());
        viewer.left_click(layout, [inspector[0] + 62.0, inspector[1] + 209.0]); // Stone
        viewer.left_click(layout, screen([-3.5, 1.5]));
        let end = viewer.terrain_cell(layout, screen([2.5, 1.5]));
        viewer.extend_terrain_stroke(end);
        assert!(viewer.editor.is_dirty());
        assert!(viewer.apply(Action::Undo));
        assert!(!viewer.editor.is_dirty());
        assert!(!viewer.editor.can_undo(), "one drag makes one edit");
        assert!(viewer.apply(Action::Redo));
        for x in -4..=2 {
            assert_eq!(tile(&viewer, [x, 1]), Some(4));
        }
        assert!(viewer.apply(Action::Save));
        assert!(!viewer.editor.is_dirty());

        viewer.left_click(layout, [inspector[0] + 66.0, inspector[1] + 61.0]); // Eraser
        viewer.left_click(layout, screen([-0.5, 1.5]));
        assert_eq!(tile(&viewer, [-1, 1]), None);
        viewer.editor.cancel_terrain_stroke();
        assert_eq!(tile(&viewer, [-1, 1]), Some(4));
        assert!(!viewer.editor.is_dirty());
        viewer.left_click(layout, screen([-0.5, 1.5]));
        assert!(viewer.apply(Action::Save));
        assert!(viewer.apply(Action::Undo));
        assert!(viewer.editor.is_dirty() && tile(&viewer, [-1, 1]) == Some(4));
        assert!(viewer.apply(Action::Redo));
        assert!(!viewer.editor.is_dirty());
        let reopened = Editor::open(path).unwrap();
        assert_eq!(reopened.document.scene.terrain.cells.get([-1, 1]), None);
        assert_eq!(reopened.document.scene.terrain.cells.get([-2, 1]), Some(&4));
    }

    #[test]
    fn inspector_hitbox_controls_are_undoable_and_survive_reopening() {
        use engine_scene::{BOX_COLLIDER_2D_COMPONENT, BoxCollider2D};

        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("swamp.scene.json");
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        scene.save_new(&source).unwrap();
        let mut viewer = Viewer::new(Editor::open(source.clone()).unwrap());
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let x = f64::from(layout.inspector.x);
        let y = f64::from(layout.inspector.y);
        let collider = |editor: &Editor| {
            editor
                .selected()
                .unwrap()
                .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)
                .unwrap()
        };

        viewer.left_click(layout, [162.0, y + 21.0]); // + Object
        let id = viewer.editor.selected_id.clone().unwrap();
        assert!(viewer.commit_field());
        assert!(collider(&viewer.editor).is_none());
        viewer.left_click(layout, [x + 70.0, y + 262.0]); // + Hitbox
        let added = collider(&viewer.editor).unwrap();
        assert_eq!(added.size, [1.4; 2]);
        assert!(!added.solid);

        let right = x + f64::from(layout.inspector.width);
        viewer.left_click(layout, [right - 54.0, y + 236.0]); // Solid
        assert!(collider(&viewer.editor).unwrap().solid);
        viewer.apply(Action::Undo);
        assert_eq!(collider(&viewer.editor), Some(added));
        viewer.apply(Action::Undo);
        assert!(collider(&viewer.editor).is_none());
        viewer.apply(Action::Redo);
        viewer.apply(Action::Redo);

        viewer.left_click(layout, [1025.0, 29.0]); // Save
        let mut reopened = Editor::open(source).unwrap();
        reopened.apply(Action::Select(Some(id))).unwrap();
        assert_eq!(
            collider(&reopened),
            Some(BoxCollider2D {
                solid: true,
                ..added
            })
        );
    }

    #[test]
    fn inspector_layer_menu_updates_picking_and_saves_with_undo_and_redo() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("swamp.scene.json");
        let mut scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        scene.object_mut("player-spawn").unwrap().transform.position = [3.0, 0.0];
        scene.save_new(&source).unwrap();

        let mut viewer = Viewer::new(Editor::open(source.clone()).unwrap());
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let point = [
            f64::from(layout.inspector.x) + 143.0,
            f64::from(layout.inspector.y),
        ];
        let projection = viewer
            .scene_camera
            .projection(layout.viewport.size())
            .unwrap();
        let overlap = projection.world_to_screen([3.0, 0.0]);
        assert_eq!(
            viewer.editor.document.pick(projection, overlap).unwrap().id,
            "cypress"
        );
        let y = f64::from(layout.hierarchy.y);
        viewer.left_click(layout, [35.0, y + 44.0 + 2.0 * 30.0 + 12.0]);
        assert_eq!(viewer.editor.selected_id.as_deref(), Some("player-spawn"));
        viewer.left_click(layout, [point[0], point[1] + 20.0]);
        assert!(viewer.layer_menu_open);
        viewer.left_click(layout, [point[0], point[1] + 136.0]);
        assert!(!viewer.layer_menu_open);
        assert_eq!(
            viewer.editor.document.pick(projection, overlap).unwrap().id,
            "player-spawn"
        );
        assert_eq!(
            viewer
                .editor
                .selected()
                .unwrap()
                .render_layer()
                .unwrap()
                .layer,
            FOREGROUND_LAYER
        );
        viewer.apply(Action::Undo);
        assert_eq!(
            viewer.editor.document.pick(projection, overlap).unwrap().id,
            "cypress"
        );
        viewer.apply(Action::Redo);
        assert_eq!(
            viewer.editor.document.pick(projection, overlap).unwrap().id,
            "player-spawn"
        );

        let play = PlayPreview::start(&viewer.editor.document.scene).unwrap();
        let camera = play
            .document
            .game_projection(layout.viewport.size())
            .unwrap();
        assert_eq!(
            play.document
                .pick(camera, camera.world_to_screen([3.0, 0.0]))
                .unwrap()
                .id,
            "player-spawn"
        );
        viewer.apply(Action::SaveCopy);
        viewer.apply(Action::Reload);
        assert_eq!(
            viewer
                .editor
                .selected()
                .unwrap()
                .render_layer()
                .unwrap()
                .layer,
            FOREGROUND_LAYER
        );
        assert_eq!(Scene::load(source).unwrap(), scene);
    }

    #[test]
    fn hierarchy_exposes_the_slam_hitbox_and_inspector_resizes_it() {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/swamp-test.scene.json");
        let mut viewer = Viewer::new(Editor::open(source).unwrap());
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let y = f64::from(layout.hierarchy.y);
        viewer.left_click(layout, [35.0, y + 44.0 + 4.0 * 30.0 + 12.0]);
        assert_eq!(viewer.editor.selected_id.as_deref(), Some("cypress-slam"));
        let bounds_before = viewer.editor.document.collider("cypress-slam").unwrap();
        let x = f64::from(layout.inspector.x);
        viewer.left_click(layout, [x + 35.0, y + 260.0]);
        let draft = viewer.draft.as_mut().unwrap();
        assert_eq!(draft.target, DraftTarget::Object(Field::ColliderWidth));
        draft.insert("3");
        assert!(viewer.commit_field());
        let bounds_after = viewer.editor.document.collider("cypress-slam").unwrap();
        assert_eq!(bounds_after.corners()[0], [0.5, -1.75]);
        viewer.apply(Action::Undo);
        assert_eq!(
            viewer.editor.document.collider("cypress-slam"),
            Some(bounds_before)
        );
    }

    #[test]
    fn play_moves_the_live_room_and_stop_preserves_the_authored_spawn() {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/swamp-test.scene.json");
        let mut viewer = Viewer::new(Editor::open(source).unwrap());
        viewer.apply(Action::Select(Some("player-spawn".into())));
        viewer.draft = Some(Draft::new(Field::PositionX, "-2".into()));
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let play_button = [648.0, 29.0];

        viewer.left_click(layout, play_button);
        let play = viewer.play.as_mut().unwrap();
        let spawn = |document: &document::Document| {
            document
                .scene
                .object("player-spawn")
                .unwrap()
                .transform
                .position
        };
        assert_eq!(spawn(&play.document), [-2.0, 0.0]);
        let size = layout.viewport.size();
        let camera = play.document.game_projection(size).unwrap();
        play.set_key(KeyCode::KeyD, true);
        for _ in 0..12 {
            assert!(play.tick(play.next_tick(), None).unwrap());
        }
        play.set_key(KeyCode::KeyD, false);
        assert!(!play.tick(play.next_tick(), None).unwrap());
        let [x, y] = spawn(&play.document);
        assert!((x + 1.0).abs() < 0.00001);
        assert_eq!(y, 0.0);
        let player_pixel = camera.world_to_screen([f64::from(x), f64::from(y)]);
        assert_eq!(
            play.document.pick(camera, player_pixel).unwrap().id,
            "player-spawn"
        );
        assert!(viewer.editor.document.pick(camera, player_pixel).is_none());

        viewer.left_click(layout, [882.0, 29.0]); // Undo is disabled during Play.
        assert_eq!(spawn(&viewer.editor.document), [-2.0, 0.0]);
        viewer.left_click(layout, play_button);
        assert!(viewer.play.is_none());
        assert!(viewer.mode == Mode::Scene);
        assert!(viewer.editor.is_dirty() && viewer.editor.can_undo());

        viewer.left_click(layout, play_button);
        let play = viewer.play.as_mut().unwrap();
        assert_eq!(spawn(&play.document), [-2.0, 0.0]);
        assert!(!play.tick(play.next_tick(), None).unwrap());
        viewer.left_click(layout, play_button);
        viewer.left_click(layout, [882.0, 29.0]);
        assert_eq!(spawn(&viewer.editor.document), [-4.0, 0.0]);
        assert!(!viewer.editor.is_dirty() && viewer.editor.can_redo());
    }

    #[test]
    fn toolbar_saves_the_focused_value_and_redoes_the_edit() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("swamp.scene.json");
        let original =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        original.save_new(&source).unwrap();
        let mut viewer = Viewer::new(Editor::open(source.clone()).unwrap());
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        let hierarchy_origin = f64::from(layout.hierarchy.y);
        viewer.left_click(layout, [26.0, hierarchy_origin + 145.0]);
        assert_eq!(viewer.editor.selected_id.as_deref(), Some("cypress"));

        let inspector_origin = [f64::from(layout.inspector.x), f64::from(layout.inspector.y)];
        viewer.left_click(
            layout,
            [inspector_origin[0] + 35.0, inspector_origin[1] + 260.0],
        );
        let draft = viewer.draft.as_mut().unwrap();
        assert_eq!(draft.target, DraftTarget::Object(GAME_FIELDS[0].field));
        draft.insert("500");
        viewer.left_click(layout, [1110.0, 29.0]);
        assert!(viewer.draft.is_none());
        assert_ne!(viewer.editor.path, source);
        let copy = Scene::load(&viewer.editor.path).unwrap();
        assert_eq!(
            GAME_FIELDS[0]
                .field
                .value(copy.object("cypress").unwrap())
                .as_deref(),
            Some("500")
        );
        assert_eq!(Scene::load(source).unwrap(), original);

        viewer.left_click(layout, [882.0, 29.0]);
        assert_eq!(
            GAME_FIELDS[0]
                .field
                .value(viewer.editor.selected().unwrap())
                .as_deref(),
            Some("350")
        );
        assert!(viewer.editor.can_redo() && viewer.editor.is_dirty());
        viewer.left_click(layout, [955.0, 29.0]);
        assert_eq!(
            GAME_FIELDS[0]
                .field
                .value(viewer.editor.selected().unwrap())
                .as_deref(),
            Some("500")
        );
        assert!(!viewer.editor.can_redo() && !viewer.editor.is_dirty());
    }
}
