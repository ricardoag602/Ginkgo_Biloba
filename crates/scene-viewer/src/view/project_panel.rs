use std::io;
use std::rc::Rc;

use engine_2d::Texture2D;

use crate::textures::Textures;
use crate::workspace::{Workspace, discover_files, discover_scripts};

use super::inspector::{Draft, draw_field};
use super::ui::{Canvas, Rect, Theme, button};

const ROW_HEIGHT: i32 = 21;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    Scenes,
    Scripts,
    Assets,
    Prefabs,
}

pub enum SceneRequest {
    Open(String),
    Create(String),
}

pub enum Command {
    Toggle,
    Refresh,
    Category(Category),
    Entry(usize),
    NewScene,
    Doorways,
    Attach,
    NewPrefab,
    PlacePrefab,
    Create,
    SaveAndSwitch,
    DiscardAndSwitch,
    Cancel,
}

#[derive(Default)]
struct Files {
    scenes: Vec<String>,
    scripts: Vec<String>,
    assets: Vec<String>,
    prefabs: Vec<String>,
}

pub struct Panel {
    pub open: bool,
    pub category: Category,
    pub pending: Option<SceneRequest>,
    pub active_scene: Option<String>,
    files: Files,
    selected: Option<usize>,
    offset: usize,
    preview: Option<Rc<Texture2D>>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            open: true,
            category: Category::Scenes,
            pending: None,
            active_scene: None,
            files: Files::default(),
            selected: None,
            offset: 0,
            preview: None,
        }
    }
}

impl Panel {
    pub fn refresh(&mut self, workspace: &Workspace) -> io::Result<()> {
        let root = workspace.root();
        self.files = Files {
            scenes: discover_files(root, "scenes", &[".scene.json"])?,
            scripts: discover_scripts(root)?,
            assets: discover_files(root, "assets", &[".png", ".wav"])?,
            prefabs: discover_files(root, "prefabs", &[".prefab.json"])?,
        };
        self.choose_category(self.category);
        Ok(())
    }

    pub fn choose_category(&mut self, category: Category) {
        self.category = category;
        self.selected = None;
        self.offset = 0;
        self.preview = None;
    }

    pub fn entry(&self, index: usize) -> Option<&str> {
        self.entries().get(index).map(String::as_str)
    }

    pub fn selected(&self) -> Option<&str> {
        self.entry(self.selected?)
    }

    pub fn reveal_entry(&mut self, reference: &str) {
        self.selected = self.entries().iter().position(|path| path == reference);
        if let Some(index) = self.selected {
            self.offset = index;
        }
    }

    pub fn select(&mut self, index: usize, workspace: &Workspace) -> Option<String> {
        self.selected = Some(index);
        self.preview = None;
        let reference = self.entry(index)?.to_owned();
        if self.category == Category::Assets && reference.to_ascii_lowercase().ends_with(".png") {
            if let Ok(mut textures) = Textures::new(workspace.root()) {
                self.preview = textures.get(&reference);
                if let Some(warning) = textures.take_warning() {
                    return Some(warning);
                }
            }
        }
        Some(reference)
    }

    fn entries(&self) -> &[String] {
        match self.category {
            Category::Scenes => &self.files.scenes,
            Category::Scripts => &self.files.scripts,
            Category::Assets => &self.files.assets,
            Category::Prefabs => &self.files.prefabs,
        }
    }

    fn offset(&self, layout: Dock) -> usize {
        self.offset
            .min(self.entries().len().saturating_sub(layout.rows()))
    }

    pub fn scroll(&mut self, delta: isize, bounds: Rect, scale: i32) {
        let dock = Dock::new(bounds, self.preview.is_some(), self.category, scale);
        let limit = self.entries().len().saturating_sub(dock.rows());
        self.offset = self.offset(dock).saturating_add_signed(delta).min(limit);
    }

    pub fn hit(
        &self,
        bounds: Rect,
        scale: i32,
        point: [f64; 2],
        drafting: bool,
        has_selection: bool,
    ) -> Option<Command> {
        let local = bounds.local(point)?;
        let dock = Dock::new(bounds, self.preview.is_some(), self.category, scale);
        if drafting || self.pending.is_some() {
            return dock
                .prompt_buttons(drafting)
                .into_iter()
                .find_map(|(rect, _, command)| rect.local(local).map(|_| command));
        }
        if dock.toggle().local(local).is_some() {
            return Some(Command::Toggle);
        }
        if !self.open {
            return None;
        }
        if dock.refresh().local(local).is_some() {
            return Some(Command::Refresh);
        }
        if let Some(command) = dock
            .tabs()
            .into_iter()
            .find_map(|(rect, category, _)| rect.local(local).map(|_| Command::Category(category)))
        {
            return Some(command);
        }
        if let Some(command) =
            self.actions(dock, has_selection)
                .find_map(|(rect, _, command, enabled)| {
                    (enabled && rect.local(local).is_some()).then_some(command)
                })
        {
            return Some(command);
        }
        let [_, y] = dock.list.local(local)?;
        let row = (y / f64::from(ROW_HEIGHT * scale)) as usize;
        (row < dock.rows() && row + self.offset(dock) < self.entries().len())
            .then(|| Command::Entry(row + self.offset(dock)))
    }

    pub fn draw(
        &self,
        canvas: &mut Canvas<'_>,
        scale: i32,
        theme: &Theme,
        draft: Option<&Draft>,
        has_selection: bool,
    ) {
        canvas.fill(theme.panel);
        canvas.rect(0, 0, canvas.width, 1, theme.border);
        let dock = Dock::new(
            Rect::new(0, 0, canvas.width, canvas.height),
            self.preview.is_some(),
            self.category,
            scale,
        );
        let title = if self.open { "Project v" } else { "Project ^" };
        button(canvas, dock.toggle(), title, scale, theme.accent, theme);
        if !self.open {
            return;
        }
        if draft.is_some() || self.pending.is_some() {
            if let Some(draft) = draft {
                let label = if draft.target == super::inspector::DraftTarget::NewPrefab {
                    "Prefab name"
                } else {
                    "Room name"
                };
                canvas.text(8 * scale, 41 * scale, label, scale, theme.muted);
                draw_field(
                    canvas,
                    Rect::new(8 * scale, 56 * scale, canvas.width - 16 * scale, 29 * scale),
                    "",
                    Some(draft),
                    scale,
                    theme,
                );
            } else if let Some(pending) = &self.pending {
                canvas.text(
                    8 * scale,
                    42 * scale,
                    "Unsaved scene changes",
                    scale,
                    theme.ink,
                );
                let destination = match pending {
                    SceneRequest::Open(path) => {
                        format!("Open {}", path.rsplit('/').next().unwrap_or(path))
                    }
                    SceneRequest::Create(name) => format!("Create {name}"),
                };
                canvas.text(8 * scale, 91 * scale, &destination, scale, theme.muted);
            }
            for (rect, label, _) in dock.prompt_buttons(draft.is_some()) {
                button(canvas, rect, label, scale, theme.ink, theme);
            }
            return;
        }
        button(canvas, dock.refresh(), "Refresh", scale, theme.muted, theme);
        for (rect, category, label) in dock.tabs() {
            let ink = if category == self.category {
                theme.accent
            } else {
                theme.ink
            };
            button(canvas, rect, label, scale, ink, theme);
        }
        for (rect, label, _, enabled) in self.actions(dock, has_selection) {
            let ink = if enabled { theme.accent } else { theme.muted };
            button(canvas, rect, label, scale, ink, theme);
        }
        let area = dock.list;
        canvas.rect(
            area.x,
            area.y - 1,
            canvas.width - 16 * scale,
            1,
            theme.border,
        );
        if self.entries().is_empty() {
            let empty = match self.category {
                Category::Scenes => "No scenes in scenes/",
                Category::Scripts => "No Rhai files in scripts/",
                Category::Assets => "No PNG or WAV files in assets/",
                Category::Prefabs => "No prefabs in prefabs/",
            };
            canvas.text(
                area.x + 4 * scale,
                area.y + 8 * scale,
                empty,
                scale,
                theme.muted,
            );
        }
        let offset = self.offset(dock);
        for (row, entry) in self
            .entries()
            .iter()
            .skip(offset)
            .take(dock.rows())
            .enumerate()
        {
            let index = offset + row;
            let y = area.y + row as i32 * ROW_HEIGHT * scale;
            let active = self.active_scene.as_ref() == Some(entry);
            if self.selected == Some(index) || active {
                canvas.rect(area.x, y, area.width, ROW_HEIGHT * scale - 1, theme.surface);
            }
            let relative = entry
                .split_once('/')
                .map_or(entry.as_str(), |(_, tail)| tail);
            let relative = if self.category == Category::Prefabs {
                relative.strip_suffix(".prefab.json").unwrap_or(relative)
            } else {
                relative
            };
            let max = ((area.width - 10 * scale) / (8 * scale)).max(0) as usize;
            let filename = if relative.chars().count() <= max {
                relative
            } else {
                relative.rsplit('/').next().unwrap_or(relative)
            };
            let label: String = filename.chars().take(max).collect();
            let ink = if active { theme.success } else { theme.ink };
            canvas.text(area.x + 5 * scale, y + 7 * scale, &label, scale, ink);
        }
        let count = self.entries().len();
        let visible = dock.rows();
        if visible > 0 && visible < count {
            let track = visible as i32 * ROW_HEIGHT * scale;
            let thumb = ((track as usize * visible / count) as i32).max(8 * scale);
            let shift = (track - thumb) as usize * offset / (count - visible);
            let x = area.x + area.width;
            canvas.rect(x, area.y, 2 * scale, track, theme.border);
            canvas.rect(x, area.y + shift as i32, 2 * scale, thumb, theme.muted);
        }
        if let Some(texture) = &self.preview {
            draw_preview(canvas, dock.preview, texture, scale, theme);
        }
    }

    fn actions(
        &self,
        dock: Dock,
        has_selection: bool,
    ) -> impl Iterator<Item = (Rect, &'static str, Command, bool)> {
        let primary = match self.category {
            Category::Scenes => Some((dock.action(0), "+ Scene", Command::NewScene, true)),
            Category::Scripts if has_selection && self.selected.is_some() => {
                Some((dock.action(0), "Attach", Command::Attach, true))
            }
            Category::Prefabs => Some((
                dock.action(0),
                "Place",
                Command::PlacePrefab,
                self.selected.is_some(),
            )),
            _ => None,
        };
        let secondary = match self.category {
            Category::Prefabs => Some((
                dock.action(1),
                "+ Prefab",
                Command::NewPrefab,
                has_selection,
            )),
            Category::Scenes => Some((dock.action(1), "Doorways", Command::Doorways, true)),
            _ => None,
        };
        [primary, secondary].into_iter().flatten()
    }
}

#[derive(Clone, Copy)]
struct Dock {
    width: i32,
    scale: i32,
    list: Rect,
    preview: Rect,
    narrow: bool,
}

impl Dock {
    fn new(bounds: Rect, preview: bool, category: Category, scale: i32) -> Self {
        let width = bounds.width;
        let action_threshold = if matches!(category, Category::Prefabs | Category::Scenes) {
            463
        } else {
            373
        };
        let narrow = width < action_threshold * scale;
        let list_y = if narrow { 88 } else { 61 } * scale;
        let preview_width = if preview {
            (105 * scale).min(width / 3)
        } else {
            0
        };
        let list = Rect::new(
            8 * scale,
            list_y,
            width - 16 * scale - preview_width,
            bounds.height - list_y - 4 * scale,
        );
        let preview = Rect::new(
            list.x + list.width + 4 * scale,
            list_y + 4 * scale,
            preview_width - 4 * scale,
            list.height - 4 * scale,
        );
        Self {
            width,
            scale,
            list,
            preview,
            narrow,
        }
    }

    fn control(self, x: i32, y: i32, width: i32) -> Rect {
        Rect::new(
            x * self.scale,
            y * self.scale,
            width * self.scale,
            22 * self.scale,
        )
    }

    fn toggle(self) -> Rect {
        self.control(8, 4, 95)
    }

    fn refresh(self) -> Rect {
        self.trailing(4, 76)
    }

    fn tabs(self) -> [(Rect, Category, &'static str); 4] {
        let compact = self.width < 300 * self.scale;
        let mut x = 8;
        [
            (Category::Scenes, "Scenes", "Rooms", 42),
            (Category::Scripts, "Scripts", "Code", 35),
            (Category::Assets, "Assets", "Media", 42),
            (Category::Prefabs, "Prefabs", "Prefab", 50),
        ]
        .map(|(category, label, short, narrow)| {
            let width = if compact { narrow } else { 67 };
            let rect = self.control(x, 33, width);
            x += width + 5;
            (rect, category, if compact { short } else { label })
        })
    }

    fn prompt_buttons(self, drafting: bool) -> Vec<(Rect, &'static str, Command)> {
        if drafting {
            return vec![
                (self.control(8, 95, 76), "Create", Command::Create),
                (self.control(90, 95, 76), "Cancel", Command::Cancel),
            ];
        }
        let width = ((self.width / self.scale - 26) / 3).clamp(0, 68);
        vec![
            (self.control(8, 60, width), "Save", Command::SaveAndSwitch),
            (
                self.control(13 + width, 60, width),
                "Discard",
                Command::DiscardAndSwitch,
            ),
            (
                self.control(18 + width * 2, 60, width),
                "Cancel",
                Command::Cancel,
            ),
        ]
    }

    fn action(self, slot: usize) -> Rect {
        let width = if slot == 0 { 68 } else { 84 };
        let mut rect = self.trailing(if self.narrow { 60 } else { 33 }, width);
        rect.x -= slot as i32 * 74 * self.scale;
        rect
    }

    fn trailing(self, y: i32, width: i32) -> Rect {
        let mut rect = self.control(0, y, width);
        rect.x = self.width - rect.width - 8 * self.scale;
        rect
    }

    fn rows(self) -> usize {
        (self.list.height / (ROW_HEIGHT * self.scale)).max(0) as usize
    }
}

fn draw_preview(
    canvas: &mut Canvas<'_>,
    area: Rect,
    texture: &Texture2D,
    scale: i32,
    theme: &Theme,
) {
    let [width, height] = texture.size();
    let factor = (f64::from(area.width) / width as f64)
        .min(f64::from(area.height - 14 * scale) / height as f64);
    let w = (width as f64 * factor) as i32;
    let h = (height as f64 * factor) as i32;
    let left = area.x + (area.width - w) / 2;
    let checker = 6 * scale;
    for y in 0..h {
        for x in 0..w {
            let background = if (x / checker + y / checker) % 2 == 0 {
                theme.surface
            } else {
                theme.chrome
            };
            canvas.pixel(left + x, area.y + y, background);
            let uv = [f64::from(x) / f64::from(w), f64::from(y) / f64::from(h)];
            if let Some(texel) = texture.sample(uv) {
                canvas.blend_pixel(left + x, area.y + y, texel);
            }
        }
    }
    canvas.text(
        area.x,
        area.y + h + 4 * scale,
        &format!("{width} x {height}"),
        scale,
        theme.muted,
    );
}
