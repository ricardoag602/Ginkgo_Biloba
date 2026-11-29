pub mod hierarchy;
pub mod inspector;
pub mod toolbar;
mod ui;
mod viewport;

use engine_2d::CameraProjection;

use crate::editor::{Editor, file_name};

use self::inspector::{Draft, FieldSpec};
use self::ui::Canvas;
pub use self::ui::{Layout, UiSettings};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Scene,
    Game,
}

pub struct Frame<'a> {
    pub editor: &'a Editor,
    pub layout: Layout,
    pub mode: Mode,
    pub projection: Option<CameraProjection>,
    pub hierarchy_offset: usize,
    pub component_fields: &'a [FieldSpec],
    pub draft: Option<&'a Draft>,
    pub status: Option<&'a str>,
}

pub fn render(pixels: &mut [u32], frame: Frame<'_>, settings: &UiSettings) {
    let Frame { editor, layout, .. } = frame;
    let format = &settings.theme;
    let scale = layout.scale;
    let stride = layout.header.width as usize;
    let selected_id = editor.selected_id.as_deref();

    toolbar::draw(
        &mut Canvas::new(pixels, stride, layout.header),
        &editor.document.scene.name,
        &file_name(&editor.path),
        toolbar::State {
            mode: frame.mode,
            dirty: editor.is_dirty(),
            can_undo: editor.can_undo(),
            can_redo: editor.can_redo(),
        },
        scale,
        format,
    );
    hierarchy::draw(
        &mut Canvas::new(pixels, stride, layout.hierarchy),
        &editor.document,
        selected_id,
        frame.hierarchy_offset,
        scale,
        format,
    );
    viewport::draw(
        &mut Canvas::new(pixels, stride, layout.viewport),
        &editor.document,
        frame.mode,
        frame.projection,
        selected_id,
        scale,
        format,
    );
    inspector::draw(
        &mut Canvas::new(pixels, stride, layout.inspector),
        editor.selected(),
        frame.component_fields,
        frame.draft,
        scale,
        format,
    );

    let mut footer = Canvas::new(pixels, stride, layout.footer);
    let status = frame.status.unwrap_or(if frame.draft.is_some() {
        "Enter to apply  |  Esc to cancel"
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
        "RMB PAN   WHEEL ZOOM   TAB VIEW   CTRL+Z UNDO   CTRL+Y REDO   R REOPEN",
        scale,
        format.muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SceneCamera;
    use crate::editor::Action;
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
                layout,
                mode: Mode::Scene,
                projection: Some(projection),
                hierarchy_offset: 0,
                component_fields: &[],
                draft: None,
                status: None,
            },
            &settings,
        );
        let index = pixel[1] as usize * size[0] as usize + pixel[0] as usize;
        assert_eq!(pixels[index], 0xA6_C46F);
        let marker = (layout.hierarchy.y + 44 + 3 * 30) as usize * size[0] as usize + 6;
        assert_eq!(pixels[marker], settings.theme.accent);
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
}
