use engine_scene::{SpriteRegion, Tile};

use crate::Viewer;
use crate::editor::Action;
use crate::view::inspector::Draft;
use crate::view::terrain::Brush;
use crate::view::tilemap::{Command, Field, Panel, Stage};
use crate::view::{Layout, Mode};
use crate::workspace::discover_files;

impl Viewer {
    pub(crate) fn toggle_tilemap_editor(&mut self) {
        if self.play.is_some() || self.project_modal() || !self.commit_field() {
            return;
        }
        if self.tilemap.is_some() {
            self.close_tilemap_editor();
        } else {
            self.switch_mode(Mode::Scene);
            self.scripts = None;
            self.terrain.active = true;
            let starting_tile = self.terrain.brush.tile().map_or(0, usize::from);
            self.tilemap = Some(Panel::new(starting_tile));
            if let Some(panel) = &mut self.tilemap {
                panel.sync(&self.editor.document);
            }
            self.status = self.editor.take_terrain_warning();
        }
        self.redraw();
    }

    pub(crate) fn close_tilemap_editor(&mut self) {
        if let Some(panel) = self.tilemap.take() {
            self.terrain.brush = Brush::Paint(panel.selected as u16);
            self.status = None;
        }
    }

    pub(crate) fn tilemap_click(&mut self, layout: Layout, point: [f64; 2]) {
        if !self.commit_field() {
            return;
        }
        if let Some(command) = self
            .tilemap
            .as_ref()
            .and_then(|panel| panel.hit(layout, point, &self.editor.document))
        {
            self.tilemap_command(command);
        }
    }

    pub(crate) fn tilemap_escape(&mut self) {
        let Some(panel) = &mut self.tilemap else {
            return;
        };
        if panel.delete_pending {
            panel.delete_pending = false;
        } else if !panel.cancel_crop() {
            if matches!(panel.stage, Stage::Picker { .. }) {
                panel.stage = Stage::Preview;
            } else {
                self.close_tilemap_editor();
            }
        }
        self.status = None;
        self.redraw();
    }

    pub(crate) fn finish_tile_crop(&mut self) {
        if let Some(region) = self.tilemap.as_mut().and_then(Panel::finish_crop) {
            self.set_tile_region(Some(region));
        }
    }

    pub(crate) fn set_tile_field(&mut self, field: Field, text: &str) -> bool {
        let Some(index) = self.tilemap.as_ref().map(|panel| panel.selected) else {
            return false;
        };
        let mut tile = self.editor.document.scene.terrain.palette[index].clone();
        if let Err(error) = field.edit(&mut tile, text) {
            self.status = Some(error.to_string());
            return false;
        }
        let has_sprite = tile.sprite.is_some();
        if !self.apply(Action::SetTile { index, tile }) {
            return false;
        }
        if field == Field::SpritePath {
            if has_sprite {
                self.show_tile_sheet();
            } else if let Some(panel) = &mut self.tilemap {
                panel.stage = Stage::Preview;
            }
        }
        true
    }

    pub(crate) fn tilemap_command(&mut self, command: Command) {
        let Some(panel) = &mut self.tilemap else {
            return;
        };
        let index = panel.selected;
        self.status = None;
        match command {
            Command::Back => self.close_tilemap_editor(),
            Command::Select(index) => self.select_tile(index),
            Command::Add | Command::Copy => {
                let copy = matches!(command, Command::Copy).then_some(index);
                if self.apply(Action::AddTile { copy }) {
                    self.select_tile(self.editor.document.scene.terrain.palette.len() - 1);
                }
            }
            Command::Delete => panel.delete_pending = true,
            Command::CancelDelete => panel.delete_pending = false,
            Command::ConfirmDelete => {
                panel.delete_pending = false;
                if self.apply(Action::DeleteTile(index)) {
                    self.select_tile(
                        index.min(self.editor.document.scene.terrain.palette.len() - 1),
                    );
                }
            }
            Command::Edit(field) => {
                self.draft = Some(Draft::tile_field(
                    field,
                    field.value(&self.editor.document.scene.terrain.palette[index]),
                ));
            }
            Command::ToggleBase => {
                self.edit_selected_tile(|tile| tile.transparent = !tile.transparent)
            }
            Command::ToggleSolid => self.edit_selected_tile(|tile| tile.solid = !tile.solid),
            Command::Browse => {
                if matches!(panel.stage, Stage::Picker { .. }) {
                    self.editor.refresh_terrain_textures();
                }
                match discover_files(self.editor.project(), "assets", &[".png"]) {
                    Ok(files) => panel.stage = Stage::Picker { files, offset: 0 },
                    Err(error) => self.status = Some(format!("Could not list PNG files. {error}")),
                }
            }
            Command::Choose(row) => {
                if let Stage::Picker { files, .. } = &panel.stage {
                    if let Some(path) = files.get(row).cloned() {
                        self.set_tile_field(Field::SpritePath, &path);
                    }
                }
            }
            Command::ClearSprite => self.edit_selected_tile(|tile| tile.sprite = None),
            Command::Preview => {
                panel.stage = Stage::Preview;
                panel.cancel_crop();
            }
            Command::Sheet => self.show_tile_sheet(),
            Command::Crop(pixel) => panel.begin_crop(pixel),
            Command::WholeImage => self.set_tile_region(None),
            Command::FlipX | Command::FlipY | Command::Rotate => self.edit_selected_tile(|tile| {
                if let Some(sprite) = &mut tile.sprite {
                    match command {
                        Command::FlipX => sprite.flip_x = !sprite.flip_x,
                        Command::FlipY => sprite.flip_y = !sprite.flip_y,
                        Command::Rotate => sprite.quarter_turns = (sprite.quarter_turns + 1) % 4,
                        _ => unreachable!("sprite transform command"),
                    }
                }
            }),
        }
        self.redraw();
    }

    fn select_tile(&mut self, index: usize) {
        let layout = self.layout();
        if let Some(panel) = &mut self.tilemap {
            panel.select(index, layout);
        }
    }

    fn edit_selected_tile(&mut self, edit: impl FnOnce(&mut Tile)) {
        if let Some(index) = self.tilemap.as_ref().map(|panel| panel.selected) {
            let mut tile = self.editor.document.scene.terrain.palette[index].clone();
            edit(&mut tile);
            self.apply(Action::SetTile { index, tile });
        }
    }

    fn set_tile_region(&mut self, region: Option<SpriteRegion>) {
        self.edit_selected_tile(|tile| {
            if let Some(sprite) = &mut tile.sprite {
                sprite.region = region;
            }
        });
    }

    fn show_tile_sheet(&mut self) {
        let Some(panel) = &mut self.tilemap else {
            return;
        };
        if let Some(sprite) = &self.editor.document.scene.terrain.palette[panel.selected].sprite {
            let path = sprite.path.clone();
            match self.editor.require_tile_texture(&path) {
                Ok(texture) => panel.sheet(path, texture),
                Err(error) => {
                    self.status = Some(format!("Could not open the sprite sheet. {error}"))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use engine_scene::Scene;

    use super::*;
    use crate::editor::Editor;
    use crate::play::PlayPreview;

    fn fixture() -> (tempfile::TempDir, Viewer, Layout) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tiles.scene.json");
        let mut scene = Scene::new("Tiles");
        scene.terrain.set([-1, 0], Some(0));
        scene.terrain.set([0, 0], Some(0));
        scene.terrain.set([1, 0], Some(1));
        scene.terrain.set([2, 0], Some(4));
        scene.save_new(&path).unwrap();
        let mut editor = Editor::open(path).unwrap();
        editor.set_project(directory.path());
        let viewer = Viewer::new(editor);
        let layout = Layout::new([1180, 690], 1.0, &viewer.settings);
        (directory, viewer, layout)
    }

    fn field(viewer: &mut Viewer, text: &str) -> bool {
        viewer.draft.as_mut().unwrap().select_all();
        viewer.draft.as_mut().unwrap().insert(text);
        viewer.commit_field()
    }

    #[test]
    fn tilemap_edits_png_regions_and_colors_then_reopens_them_in_play() {
        let (directory, mut viewer, layout) = fixture();
        let assets = directory.path().join("assets/tiles");
        fs::create_dir_all(&assets).unwrap();
        let mut encoder =
            png::Encoder::new(fs::File::create(assets.join("fixture.png")).unwrap(), 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        let mut png = encoder.write_header().unwrap();
        png.write_image_data(&[
            40, 41, 42, 255, 220, 80, 30, 255, 0, 0, 0, 0, 20, 200, 140, 128,
        ])
        .unwrap();
        png.finish().unwrap();
        let x = f64::from(layout.inspector.x);
        let y = f64::from(layout.inspector.y);
        let stage_x = f64::from(layout.viewport.x);
        let stage_y = f64::from(layout.viewport.y);

        viewer.left_click(layout, [563.0, 28.0]); // Terrain
        viewer.left_click(layout, [x + 183.0, y + 62.0]); // Edit Tiles
        assert!(viewer.tilemap.is_some());
        viewer.left_click(layout, [x + 64.0, y + 110.0]);
        assert!(field(&mut viewer, "#345680"));
        viewer.left_click(layout, [x + 42.0, y + 203.0]); // Choose PNG
        viewer.left_click(layout, [stage_x + 45.0, stage_y + 80.0]); // Fixture
        assert!(matches!(
            viewer.tilemap.as_ref().unwrap().stage,
            Stage::Sheet { .. }
        ));
        viewer.left_click(layout, [x + 60.0, y + 277.0]); // Numeric region
        assert!(!field(&mut viewer, "2, 0, 1, 1"));
        assert!(viewer.draft.as_ref().unwrap().invalid);
        viewer.draft = None;
        viewer.left_click(layout, [stage_x + 470.0, stage_y + 185.0]); // Begin crop at [1, 0]
        viewer
            .tilemap
            .as_mut()
            .unwrap()
            .update_crop(layout, [stage_x + 470.0, stage_y + 450.0]);
        viewer.finish_tile_crop();
        viewer.left_click(layout, [x + 59.0, y + 324.0]); // Tint
        assert!(field(&mut viewer, "#80FFFF"));
        viewer.left_click(layout, [x + 183.0, y + 356.0]); // Rotate
        viewer.left_click(layout, [x + 60.0, y + 148.0]); // Transparent base
        viewer.left_click(layout, [x + 181.0, y + 148.0]); // Solid

        let compact = Layout::new([1200, 705], 1.5, &viewer.settings);
        let panel_x = f64::from(compact.inspector.x);
        let panel_y = f64::from(compact.inspector.y);
        let panel = viewer.tilemap.as_mut().unwrap();
        panel.scroll(
            compact,
            [panel_x + 50.0, panel_y + 50.0],
            20,
            &viewer.editor.document,
        );
        assert!(matches!(
            panel.hit(
                compact,
                [panel_x + 280.0, panel_y + 402.0],
                &viewer.editor.document
            ),
            Some(Command::Rotate)
        ));

        assert!(viewer.apply(Action::CreateObject([3.0, 3.0])));
        assert!(
            viewer.editor.document.tile_image(0).is_some(),
            "object edits preserve tile assets"
        );
        assert!(viewer.apply(Action::Save));
        let reopened = Scene::load(&viewer.editor.path).unwrap();
        for cell in [[-1, 0], [0, 0]] {
            assert_eq!(reopened.terrain.cells.get(cell), Some(&0));
        }
        let tile = &reopened.terrain.palette[0];
        assert_eq!(tile.color, [52, 86, 128]);
        assert!(tile.transparent && tile.solid);
        let sprite = tile.sprite.as_ref().unwrap();
        assert_eq!(
            sprite.region,
            Some(SpriteRegion {
                x: 1,
                y: 0,
                width: 1,
                height: 2
            })
        );
        assert_eq!(sprite.quarter_turns, 1);
        let play = PlayPreview::start_in_project(&reopened, directory.path()).unwrap();
        assert_eq!(
            play.document.tile_image(0).unwrap().sample([0.25; 2]),
            Some([10, 200, 140, 128])
        );
    }

    #[test]
    fn deleting_a_tile_remaps_other_cells_and_can_be_undone_from_the_saved_scene() {
        let (_directory, mut viewer, layout) = fixture();
        viewer.toggle_tilemap_editor();
        let x = f64::from(layout.viewport.x);
        let y = f64::from(layout.viewport.y);

        viewer.left_click(layout, [176.0, y + 80.0]); // Delete in palette
        assert!(viewer.tilemap.as_ref().unwrap().delete_pending);
        viewer.left_click(layout, [x + 125.0, y + 82.0]); // Cancel
        assert!(!viewer.editor.is_dirty());
        viewer.left_click(layout, [176.0, y + 80.0]);
        viewer.left_click(layout, [x + 43.0, y + 82.0]); // Confirm
        let terrain = &viewer.editor.document.scene.terrain;
        assert_eq!(terrain.cells.get([0, 0]), None);
        assert_eq!(terrain.cells.get([1, 0]), Some(&0));
        assert_eq!(terrain.cells.get([2, 0]), Some(&3));
        assert!(viewer.editor.is_dirty());
        viewer.apply(Action::Undo);
        assert!(!viewer.editor.is_dirty());
        assert_eq!(
            viewer.editor.document.scene.terrain.cells.get([0, 0]),
            Some(&0)
        );
        viewer.apply(Action::Redo);
        assert_eq!(viewer.editor.document.scene.terrain.cells.get([0, 0]), None);

        viewer.left_click(layout, [96.0, y + 80.0]); // Copy the selected tile
        let palette = &viewer.editor.document.scene.terrain.palette;
        assert_eq!(palette.last().unwrap().name, "Mud Copy");
        assert_eq!(viewer.tilemap.as_ref().unwrap().selected, palette.len() - 1);
        viewer.left_click(layout, [44.0, y + 80.0]); // + Tile
        assert_eq!(
            viewer
                .editor
                .document
                .scene
                .terrain
                .palette
                .last()
                .unwrap()
                .name,
            "New Tile"
        );
    }
}
