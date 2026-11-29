mod document;
mod editor;
mod view;

use std::error::Error;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use document::SceneCamera;
use editor::{Action, Editor, Field};
use softbuffer::{Context, Surface};
use view::inspector::{Draft, FieldSpec};
use view::{Frame, Layout, Mode, UiSettings, hierarchy, inspector, toolbar};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

const GAME_FIELDS: &[FieldSpec] = &[FieldSpec {
    field: Field::UnsignedComponent {
        component: "ginkgo.cypress",
        property: "windup_ms",
    },
    label: "Windup (ms)",
}];

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().map(PathBuf::from).unwrap_or_else(|| {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/swamp-test.scene.json")
    });
    if args.next().is_some() {
        return Err("usage: scene-viewer [scene-file]".into());
    }
    let mut viewer = Viewer::new(Editor::open(path)?);
    EventLoop::new()?.run_app(&mut viewer)?;
    viewer.failure.map_or(Ok(()), Err)
}

struct Viewer {
    editor: Editor,
    settings: UiSettings,
    desktop: Option<Desktop>,
    scene_camera: SceneCamera,
    mode: Mode,
    draft: Option<Draft>,
    hierarchy_offset: usize,
    modifiers: ModifiersState,
    cursor: Option<[f64; 2]>,
    panning: bool,
    close_pending: bool,
    status: Option<String>,
    failure: Option<Box<dyn Error>>,
}

impl Viewer {
    fn new(editor: Editor) -> Self {
        Self {
            editor,
            settings: UiSettings::default(),
            desktop: None,
            scene_camera: SceneCamera::default(),
            mode: Mode::Scene,
            draft: None,
            hierarchy_offset: 0,
            modifiers: ModifiersState::empty(),
            cursor: None,
            panning: false,
            close_pending: false,
            status: None,
            failure: None,
        }
    }

    fn layout(&self) -> Option<Layout> {
        let window = &self.desktop.as_ref()?.window;
        let size = window.inner_size();
        Some(Layout::new(
            [size.width, size.height],
            window.scale_factor(),
            &self.settings,
        ))
    }

    fn redraw(&self) {
        if let Some(desktop) = &self.desktop {
            desktop.window.request_redraw();
        }
    }

    fn draw(&mut self) -> Result<(), Box<dyn Error>> {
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
        let viewport = layout.viewport.size();
        let projection = match self.mode {
            Mode::Scene => self.scene_camera.projection(viewport),
            Mode::Game => self.editor.document.game_projection(viewport),
        };
        let visible = hierarchy::visible_rows(layout.hierarchy, layout.scale);
        self.hierarchy_offset = self
            .hierarchy_offset
            .min(self.editor.document.hierarchy.len().saturating_sub(visible));
        desktop.surface.resize(width, height)?;
        let mut pixels = desktop.surface.buffer_mut()?;
        view::render(
            &mut pixels,
            Frame {
                editor: &self.editor,
                layout,
                mode: self.mode,
                projection,
                hierarchy_offset: self.hierarchy_offset,
                component_fields: GAME_FIELDS,
                draft: self.draft.as_ref(),
                status: self.status.as_deref(),
            },
            &self.settings,
        );
        desktop.window.pre_present_notify();
        pixels.present()?;
        Ok(())
    }

    fn apply(&mut self, action: Action) -> bool {
        let saving = matches!(&action, Action::SaveCopy);
        self.close_pending = false;
        let applied = match self.editor.apply(action) {
            Ok(message) => {
                self.status = message;
                if saving {
                    println!("Saved scene copy to {}", self.editor.path.display());
                }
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
        if self.apply(Action::Edit {
            field: draft.field,
            text: draft.text.clone(),
        }) {
            return true;
        }
        draft.invalid = true;
        self.draft = Some(draft);
        false
    }

    fn switch_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.panning = false;
        self.close_pending = false;
        self.status = None;
        self.redraw();
    }

    fn request_close(&mut self, event_loop: &ActiveEventLoop) {
        if !self.close_pending && (self.editor.is_dirty() || self.draft.is_some()) {
            self.close_pending = true;
            self.status = Some("Unsaved edits. Save Copy or close again to discard.".into());
            self.redraw();
        } else {
            event_loop.exit();
        }
    }

    fn key_pressed(&mut self, event: KeyEvent, event_loop: &ActiveEventLoop) {
        let PhysicalKey::Code(key) = event.physical_key else {
            return;
        };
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
                KeyCode::KeyS if self.modifiers.shift_key() && self.commit_field() => {
                    self.apply(Action::SaveCopy);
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
                KeyCode::End => draft.move_caret(draft.text.len()),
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
            KeyCode::Tab => self.switch_mode(if self.mode == Mode::Scene {
                Mode::Game
            } else {
                Mode::Scene
            }),
            KeyCode::Home => {
                self.scene_camera = SceneCamera::default();
                self.redraw();
            }
            KeyCode::KeyR => {
                self.apply(Action::Reload);
            }
            KeyCode::Escape => self.request_close(event_loop),
            _ => {}
        }
    }

    fn cursor_moved(&mut self, point: [f64; 2]) {
        let previous = self.cursor.replace(point);
        if !self.panning {
            return;
        }
        let Some(layout) = self.layout() else { return };
        if let (Some(from), Some(to)) = (
            previous.and_then(|point| layout.viewport.local(point)),
            layout.viewport.local(point),
        ) {
            self.scene_camera.pan(layout.viewport.size(), from, to);
            self.redraw();
        }
    }

    fn mouse_button(&mut self, button: MouseButton, state: ElementState) {
        let point = self.cursor;
        let Some(layout) = self.layout() else { return };
        match (button, state) {
            (MouseButton::Right, state) => {
                self.panning = state == ElementState::Pressed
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
            _ => {}
        }
    }

    fn left_click(&mut self, layout: Layout, point: [f64; 2]) {
        self.close_pending = false;
        if !self.commit_field() {
            return;
        }
        if let Some(command) = toolbar::hit(layout.header, layout.scale, point) {
            match command {
                toolbar::Command::View(mode) => self.switch_mode(mode),
                toolbar::Command::Undo => {
                    self.apply(Action::Undo);
                }
                toolbar::Command::Redo => {
                    self.apply(Action::Redo);
                }
                toolbar::Command::SaveCopy => {
                    self.apply(Action::SaveCopy);
                }
            }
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
            self.switch_mode(Mode::Scene);
            self.apply(Action::Select(Some(id)));
            return;
        }

        if self.mode == Mode::Scene && layout.viewport.local(point).is_some() {
            let selected = layout
                .viewport
                .local(point)
                .and_then(|local| {
                    let projection = self.scene_camera.projection(layout.viewport.size())?;
                    document.pick(projection, local)
                })
                .map(|object| object.id.clone());
            self.apply(Action::Select(selected));
        }
    }

    fn mouse_wheel(&mut self, delta: MouseScrollDelta) {
        let Some(layout) = self.layout() else { return };
        let Some(pointer) = self.cursor else { return };
        let steps = match delta {
            MouseScrollDelta::LineDelta(_, vertical) => f64::from(vertical),
            MouseScrollDelta::PixelDelta(position) => position.y / 100.0,
        };
        if !steps.is_finite() {
            return;
        }
        if layout.hierarchy.local(pointer).is_some() {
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
            WindowEvent::CloseRequested => self.request_close(event_loop),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                self.key_pressed(event, event_loop);
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_moved([position.x, position.y])
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.panning = false;
            }
            WindowEvent::Focused(false) => {
                self.cursor = None;
                self.panning = false;
                self.modifiers = ModifiersState::empty();
            }
            WindowEvent::MouseInput { button, state, .. } => self.mouse_button(button, state),
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(delta),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.redraw(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw() {
                    self.failure = Some(error);
                    event_loop.exit();
                }
            }
            _ => {}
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
    use engine_scene::Scene;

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
        assert_eq!(draft.field, GAME_FIELDS[0].field);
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

        viewer.left_click(layout, [949.0, 29.0]);
        assert_eq!(
            GAME_FIELDS[0]
                .field
                .value(viewer.editor.selected().unwrap())
                .as_deref(),
            Some("350")
        );
        assert!(viewer.editor.can_redo() && viewer.editor.is_dirty());
        viewer.left_click(layout, [1022.0, 29.0]);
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
