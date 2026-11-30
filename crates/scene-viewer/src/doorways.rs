use std::error::Error;

use engine_scene::{ARRIVAL_2D_COMPONENT, RoomDestination, Scene};
use ginkgo_game::play::PLAYER_SPAWN;

use crate::Viewer;
use crate::editor::Action;
use crate::view::Mode;
use crate::view::doorways::{self, Command, Marker, Panel};
use crate::view::inspector::Draft;
use crate::workspace::discover_files;

impl Viewer {
    pub(crate) fn toggle_doorways(&mut self) {
        if self.play.is_some() || self.project_modal() || !self.commit_field() {
            return;
        }
        if self.doorways.take().is_none() {
            self.switch_mode(Mode::Scene);
            self.terrain.active = false;
            self.scripts = None;
            self.doorways = Some(Panel::Properties);
        }
        self.status = None;
        self.redraw();
    }

    pub(crate) fn doorway_command(&mut self, command: Command) {
        self.status = None;
        match command {
            Command::Back => {
                self.doorways = match self.doorways.take() {
                    Some(Panel::Properties) | None => None,
                    _ => Some(Panel::Properties),
                };
            }
            Command::AddDoor | Command::AddArrival => {
                let position = self.scene_camera.center.map(|coordinate| {
                    coordinate.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32
                });
                let action = if matches!(command, Command::AddDoor) {
                    Action::CreateDoorway(position)
                } else {
                    Action::CreateArrival(position)
                };
                self.apply(action);
            }
            Command::Edit(field) => {
                if let Some(value) = self
                    .editor
                    .selected()
                    .and_then(|object| field.value(object))
                {
                    self.draft = Some(Draft::new(field, value));
                }
            }
            Command::Rooms => {
                match discover_files(self.editor.project(), "scenes", &[".scene.json"]) {
                    Ok(paths) => self.doorways = Some(Panel::Rooms { paths, offset: 0 }),
                    Err(error) => {
                        self.status = Some(format!("Could not list destination rooms. {error}"))
                    }
                }
            }
            Command::Arrivals => {
                if let Some(destination) = self
                    .editor
                    .selected()
                    .and_then(doorways::doorway)
                    .and_then(|door| door.destination)
                {
                    self.choose_arrival(destination);
                }
            }
            Command::Unlink => {
                self.apply(Action::LinkDoorway(None));
            }
            Command::Select(index) => match &self.doorways {
                Some(Panel::Rooms { paths, .. }) => {
                    if let Some(path) = paths.get(index).cloned() {
                        self.choose_arrival(RoomDestination {
                            scene: path,
                            arrival: None,
                        });
                    }
                }
                Some(Panel::Arrivals {
                    destination,
                    markers,
                    ..
                }) => {
                    if let Some(marker) = markers.get(index) {
                        let destination = RoomDestination {
                            scene: destination.scene.clone(),
                            arrival: marker.id.clone(),
                        };
                        if self.apply(Action::LinkDoorway(Some(destination))) {
                            self.doorways = Some(Panel::Properties);
                        }
                    }
                }
                _ => {}
            },
        }
        self.redraw();
    }

    fn choose_arrival(&mut self, destination: RoomDestination) {
        let load = || -> Result<Scene, Box<dyn Error>> {
            let path = destination.resolve(self.editor.project())?;
            if self.editor.path.canonicalize().ok().as_ref() == Some(&path) {
                return Ok(self.editor.document.scene.clone());
            }
            Ok(Scene::load(path)?)
        };
        match load() {
            Ok(scene) => {
                let player = scene
                    .objects
                    .iter()
                    .any(|object| object.components.contains_key(PLAYER_SPAWN));
                let mut markers: Vec<_> = scene
                    .objects
                    .iter()
                    .filter(|object| object.components.contains_key(ARRIVAL_2D_COMPONENT))
                    .map(|object| Marker {
                        name: object.name.clone(),
                        id: Some(object.id.clone()),
                    })
                    .collect();
                if player {
                    markers.insert(
                        0,
                        Marker {
                            name: "Player Spawn".into(),
                            id: None,
                        },
                    );
                }
                if markers.is_empty() {
                    self.status = Some(format!("Add an arrival marker to {} first.", scene.name));
                }
                self.doorways = Some(Panel::Arrivals {
                    destination,
                    markers,
                    offset: 0,
                });
            }
            Err(error) => {
                self.status = Some(format!("Could not read the destination room. {error}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use engine_scene::SHAPE_2D_COMPONENT;

    use super::*;
    use crate::view::Layout;
    use crate::workspace::Workspace;

    #[test]
    fn doorway_panel_authors_a_passable_trigger_and_links_a_saved_marker_with_undo() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = Workspace::new(directory.path());
        let first = workspace.create_scene("First").unwrap();
        let path = first.path.clone();
        let mut second = workspace.create_scene("Second").unwrap();
        second.apply(Action::CreateArrival([5.0, 6.0])).unwrap();
        second.apply(Action::Save).unwrap();
        let mut viewer = Viewer::new(first);
        viewer.bind_workspace(workspace);
        let layout =
            Layout::new([1180, 690], 1.0, &viewer.settings).with_project(true, &viewer.settings);
        let project = [f64::from(layout.project.x), f64::from(layout.project.y)];
        let inspector = [f64::from(layout.inspector.x), f64::from(layout.inspector.y)];
        let click = |viewer: &mut Viewer, [x, y]: [f64; 2]| {
            viewer.left_click(layout, [inspector[0] + x, inspector[1] + y])
        };
        viewer.left_click(layout, [project[0] + 580.0, project[1] + 44.0]); // Doorways
        click(&mut viewer, [52.0, 47.0]); // + Door
        let id = viewer.editor.selected_id.clone().unwrap();
        assert!(
            !viewer
                .editor
                .selected()
                .unwrap()
                .components
                .contains_key(SHAPE_2D_COMPONENT)
        );
        assert_eq!(viewer.editor.document.room_guides().count(), 1);

        click(&mut viewer, [64.0, 203.0]); // Choose Room
        click(&mut viewer, [65.0, 104.0]); // second.scene.json
        click(&mut viewer, [65.0, 80.0]); // Arrival 1
        let link = |scene: &Scene| {
            doorways::doorway(scene.object(&id).unwrap())
                .unwrap()
                .destination
        };
        let expected = Some(RoomDestination {
            scene: "scenes/second.scene.json".into(),
            arrival: Some("arrival-1".into()),
        });
        assert_eq!(link(&viewer.editor.document.scene), expected);
        viewer.apply(Action::Undo);
        assert_eq!(link(&viewer.editor.document.scene), None);
        viewer.apply(Action::Redo);
        assert!(viewer.apply(Action::Save));
        assert_eq!(link(&Scene::load(path).unwrap()), expected);
    }
}
