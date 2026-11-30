use std::error::Error;
use std::rc::Rc;

use engine_2d::{Aabb, CameraProjection};
use engine_scene::{BOX_COLLIDER_2D_COMPONENT, BoxCollider2D, Prefab, SHAPE_2D_COMPONENT, Shape2D};

use crate::Viewer;
use crate::editor::Action;
use crate::view::project_panel::Category;
use crate::view::{Layout, Mode};

pub struct PlacementTool {
    prefab: Rc<Prefab>,
    bounds: Vec<Aabb>,
}

#[derive(Clone, Copy)]
pub struct PlacementPreview<'a> {
    pub position: Option<[f32; 2]>,
    pub bounds: &'a [Aabb],
}

impl PlacementTool {
    fn new(prefab: Prefab) -> Result<Self, Box<dyn Error>> {
        prefab.validate_references(ginkgo_game::PREFAB_REFERENCES)?;
        let scene = prefab.preview_scene();
        let poses = scene.world_transforms()?;
        let mut bounds = Vec::new();
        for (object, pose) in prefab.objects().iter().zip(poses) {
            let size = if let Some(shape) = object.component::<Shape2D>(SHAPE_2D_COMPONENT)? {
                Some(shape.size)
            } else {
                object
                    .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)?
                    .map(|collider| collider.size)
            };
            bounds.extend(size.and_then(|size| Aabb::from_local_box(size, pose)));
        }
        Ok(Self {
            prefab: Rc::new(prefab),
            bounds,
        })
    }

    pub fn preview(&self, position: Option<[f32; 2]>) -> PlacementPreview<'_> {
        PlacementPreview {
            position,
            bounds: &self.bounds,
        }
    }
}

pub fn placement_position(
    projection: CameraProjection,
    pixel: [f64; 2],
    snap: bool,
) -> Option<[f32; 2]> {
    let position = projection.screen_to_world(pixel).map(|value| {
        let value = if snap { value.round() } else { value };
        value as f32
    });
    position.into_iter().all(f32::is_finite).then_some(position)
}

impl Viewer {
    pub(crate) fn save_project_prefab(&mut self, name: &str) -> bool {
        let save = || -> Result<(Option<String>, String), Box<dyn Error>> {
            let workspace = self
                .workspace
                .as_ref()
                .ok_or("Open the Project dock first.")?;
            let selected = self
                .editor
                .selected()
                .ok_or("Select an object to save as a prefab.")?;
            let prefab = Prefab::capture(
                &self.editor.document.scene,
                &selected.id,
                name,
                ginkgo_game::PREFAB_REFERENCES,
            )?;
            let path = workspace.save_prefab(&prefab)?;
            Ok((workspace.relative_path(&path), prefab.name().to_owned()))
        };
        match save() {
            Ok((path, name)) => {
                self.status = Some(format!("Saved prefab {name}."));
                self.refresh_project();
                if let Some((project, path)) = self.project.as_mut().zip(path) {
                    project.choose_category(Category::Prefabs);
                    project.reveal_entry(&path);
                }
                self.redraw();
                true
            }
            Err(error) => {
                self.status = Some(format!("Could not save prefab. {error}"));
                false
            }
        }
    }

    pub(crate) fn inspect_project_prefab(&mut self, reference: &str) {
        if let Some(workspace) = &self.workspace {
            self.status = Some(match workspace.load_prefab(reference) {
                Ok(prefab) => format!("{}  |  {} objects", prefab.name(), prefab.objects().len()),
                Err(error) => format!("Could not read prefab. {error}"),
            });
        }
    }

    pub(crate) fn arm_project_prefab(&mut self, reference: &str) {
        let Some(workspace) = &self.workspace else {
            return;
        };
        match workspace
            .load_prefab(reference)
            .and_then(PlacementTool::new)
        {
            Ok(tool) => {
                self.switch_mode(Mode::Scene);
                self.terrain.active = false;
                self.scripts = None;
                self.status = Some(format!("Place {} in the viewport.", tool.prefab.name()));
                self.prefab_placement = Some(tool);
            }
            Err(error) => self.status = Some(format!("Could not prepare prefab. {error}")),
        }
        self.redraw();
    }

    pub(crate) fn place_armed_prefab(&mut self, layout: Layout, point: [f64; 2]) -> bool {
        let Some(tool) = &self.prefab_placement else {
            return false;
        };
        let position = layout
            .viewport
            .local(point)
            .zip(self.scene_camera.projection(layout.viewport.size()))
            .and_then(|(pixel, projection)| {
                placement_position(projection, pixel, self.modifiers.shift_key())
            });
        if let Some(position) = position {
            self.apply(Action::PlacePrefab {
                prefab: Rc::clone(&tool.prefab),
                position,
            });
        }
        true
    }
}
