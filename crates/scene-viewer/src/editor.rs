use std::error::Error;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use engine_scene::{Scene, SceneError, SceneObject};
use serde_json::Value;

use crate::document::Document;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    PositionX,
    PositionY,
    UnsignedComponent {
        component: &'static str,
        property: &'static str,
    },
}

impl Field {
    pub fn value(self, object: &SceneObject) -> Option<String> {
        match self {
            Self::PositionX => Some(object.transform.position[0].to_string()),
            Self::PositionY => Some(object.transform.position[1].to_string()),
            Self::UnsignedComponent {
                component,
                property,
            } => object
                .components
                .get(component)?
                .get(property)?
                .as_u64()
                .map(|value| value.to_string()),
        }
    }

    fn edit(self, object: &mut SceneObject, text: &str) -> Result<(), Box<dyn Error>> {
        let text = text.trim();
        match self {
            Self::PositionX | Self::PositionY => {
                let value = text
                    .parse::<f32>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or("Enter a finite number for the position.")?;
                let axis = usize::from(self == Self::PositionY);
                object.transform.position[axis] = value;
            }
            Self::UnsignedComponent {
                component,
                property,
            } => {
                let value = text
                    .parse::<u64>()
                    .map_err(|_| "Enter a nonnegative whole number.")?;
                let field = object
                    .components
                    .get_mut(component)
                    .and_then(|data| data.get_mut(property))
                    .filter(|field| field.is_u64())
                    .ok_or("This component field is unavailable.")?;
                *field = Value::from(value);
            }
        }
        Ok(())
    }
}

pub enum Action {
    Select(Option<String>),
    Edit { field: Field, text: String },
    Undo,
    Redo,
    SaveCopy,
    Reload,
}

pub struct Editor {
    pub document: Document,
    pub selected_id: Option<String>,
    pub path: PathBuf,
    base_path: PathBuf,
    saved_scene: Scene,
    history: Vec<ObjectEdit>,
    applied_edits: usize,
}

struct ObjectEdit {
    before: SceneObject,
    after: SceneObject,
}

impl Editor {
    pub fn open(path: PathBuf) -> Result<Self, SceneError> {
        let document = Document::load(&path)?;
        let saved_scene = document.scene.clone();
        Ok(Self {
            document,
            selected_id: None,
            base_path: path.clone(),
            path,
            saved_scene,
            history: Vec::new(),
            applied_edits: 0,
        })
    }

    pub fn selected(&self) -> Option<&SceneObject> {
        self.document.scene.object(self.selected_id.as_deref()?)
    }

    pub fn is_dirty(&self) -> bool {
        self.document.scene != self.saved_scene
    }

    pub fn can_undo(&self) -> bool {
        self.applied_edits > 0
    }

    pub fn can_redo(&self) -> bool {
        self.applied_edits < self.history.len()
    }

    pub fn apply(&mut self, action: Action) -> Result<Option<String>, Box<dyn Error>> {
        match action {
            Action::Select(id) => {
                self.selected_id = id.filter(|id| self.document.scene.object(id).is_some());
                Ok(None)
            }
            Action::Edit { field, text } => {
                let previous = self
                    .selected()
                    .ok_or("Select an object before editing.")?
                    .clone();
                let mut updated = previous.clone();
                field.edit(&mut updated, &text)?;
                if updated != previous {
                    self.replace_object(updated.clone())?;
                    self.history.truncate(self.applied_edits);
                    self.history.push(ObjectEdit {
                        before: previous,
                        after: updated,
                    });
                    self.applied_edits = self.history.len();
                }
                Ok(None)
            }
            Action::Undo => {
                let Some(index) = self.applied_edits.checked_sub(1) else {
                    return Ok(None);
                };
                self.restore_edit(self.history[index].before.clone(), index)?;
                Ok(Some("Undid the last edit.".into()))
            }
            Action::Redo => {
                let Some(edit) = self.history.get(self.applied_edits) else {
                    return Ok(None);
                };
                self.restore_edit(edit.after.clone(), self.applied_edits + 1)?;
                Ok(Some("Redid the last edit.".into()))
            }
            Action::SaveCopy => {
                self.path = save_copy(&self.document.scene, &self.base_path)?;
                self.saved_scene = self.document.scene.clone();
                Ok(Some(format!(
                    "Saved {}. Press R to reopen.",
                    file_name(&self.path)
                )))
            }
            Action::Reload => {
                if self.is_dirty() {
                    return Err("Save a copy or undo your edits before reloading.".into());
                }
                let document = Document::load(&self.path)?;
                self.selected_id = self
                    .selected_id
                    .take()
                    .filter(|id| document.scene.object(id).is_some());
                self.saved_scene = document.scene.clone();
                self.document = document;
                self.history.clear();
                self.applied_edits = 0;
                Ok(Some(format!("Reopened {}.", file_name(&self.path))))
            }
        }
    }

    fn restore_edit(
        &mut self,
        object: SceneObject,
        applied_edits: usize,
    ) -> Result<(), Box<dyn Error>> {
        let id = object.id.clone();
        self.replace_object(object)?;
        self.applied_edits = applied_edits;
        self.selected_id = Some(id);
        Ok(())
    }

    fn replace_object(&mut self, updated: SceneObject) -> Result<(), Box<dyn Error>> {
        let mut scene = self.document.scene.clone();
        let destination = scene
            .object_mut(&updated.id)
            .ok_or("The scene object no longer exists.")?;
        *destination = updated;
        self.document = Document::from_scene(scene)?;
        Ok(())
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn save_copy(scene: &Scene, source: &Path) -> Result<PathBuf, SceneError> {
    let name = file_name(source);
    let stem = name
        .strip_suffix(".scene.json")
        .or_else(|| name.strip_suffix(".json"))
        .unwrap_or(&name);
    for index in 1..=u64::MAX {
        let name = if index == 1 {
            format!("{stem}-edited.scene.json")
        } else {
            format!("{stem}-edited-{index}.scene.json")
        };
        let destination = source.with_file_name(name);
        match scene.save_new(&destination) {
            Ok(()) => return Ok(destination),
            Err(SceneError::File { source, .. }) if source.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(SceneError::Invalid(
        "Could not find a free copy name.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SceneCamera;

    const SWAMP: &str = include_str!("../../../scenes/swamp-test.scene.json");
    const WINDUP: Field = Field::UnsignedComponent {
        component: "ginkgo.cypress",
        property: "windup_ms",
    };

    #[test]
    fn select_move_undo_redo_and_save_then_reopen_the_cypress() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("swamp.scene.json");
        let original = Scene::from_json(SWAMP).unwrap();
        original.save_new(&source).unwrap();
        let copy_name = source.with_file_name("swamp-edited.scene.json");
        original.save_new(&copy_name).unwrap();
        let mut editor = Editor::open(source.clone()).unwrap();
        let projection = SceneCamera::default().projection([720, 480]).unwrap();
        let clicked = editor
            .document
            .pick(projection, projection.world_to_screen([3.0, 0.0]))
            .unwrap();
        editor
            .apply(Action::Select(Some(clicked.id.clone())))
            .unwrap();
        assert_eq!(editor.selected().unwrap().id, "cypress");

        editor
            .apply(Action::Edit {
                field: Field::PositionX,
                text: "5".into(),
            })
            .unwrap();
        assert_eq!(editor.selected().unwrap().transform.position, [5.0, 0.0]);
        assert_eq!(
            editor
                .document
                .pick(projection, projection.world_to_screen([5.0, 0.0]))
                .unwrap()
                .id,
            "cypress"
        );
        editor.apply(Action::Undo).unwrap();
        assert_eq!(editor.selected().unwrap().transform.position, [3.0, 0.0]);
        assert!(!editor.is_dirty());

        editor
            .apply(Action::Select(Some("north-wall".into())))
            .unwrap();
        editor.apply(Action::Redo).unwrap();
        assert_eq!(editor.selected().unwrap().id, "cypress");
        assert_eq!(editor.selected().unwrap().transform.position, [5.0, 0.0]);
        assert!(editor.is_dirty() && !editor.can_redo());
        assert!(
            editor
                .apply(Action::Edit {
                    field: WINDUP,
                    text: "-10".into()
                })
                .is_err()
        );
        assert_eq!(
            WINDUP.value(editor.selected().unwrap()).as_deref(),
            Some("350")
        );
        editor
            .apply(Action::Edit {
                field: WINDUP,
                text: "500".into(),
            })
            .unwrap();
        editor.apply(Action::Undo).unwrap();
        editor.apply(Action::Undo).unwrap();
        assert_eq!(editor.selected().unwrap().transform.position, [3.0, 0.0]);
        assert!(!editor.is_dirty());
        editor.apply(Action::Redo).unwrap();
        assert_eq!(editor.selected().unwrap().transform.position, [5.0, 0.0]);
        assert_eq!(
            WINDUP.value(editor.selected().unwrap()).as_deref(),
            Some("350")
        );
        editor.apply(Action::Redo).unwrap();
        assert_eq!(
            WINDUP.value(editor.selected().unwrap()).as_deref(),
            Some("500")
        );
        assert!(editor.apply(Action::Reload).is_err());
        editor.apply(Action::SaveCopy).unwrap();
        assert_eq!(file_name(&editor.path), "swamp-edited-2.scene.json");
        assert_eq!(Scene::load(&source).unwrap(), original);
        assert_eq!(Scene::load(&copy_name).unwrap(), original);
        editor.apply(Action::Reload).unwrap();
        let cypress = editor.selected().unwrap();
        assert_eq!(cypress.transform.position, [5.0, 0.0]);
        assert_eq!(WINDUP.value(cypress).as_deref(), Some("500"));
        assert!(!editor.is_dirty() && !editor.can_undo() && !editor.can_redo());
    }

    #[test]
    fn valid_new_edit_replaces_the_redo_branch() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("swamp.scene.json");
        Scene::from_json(SWAMP).unwrap().save_new(&source).unwrap();
        let mut editor = Editor::open(source).unwrap();
        editor
            .apply(Action::Select(Some("cypress".into())))
            .unwrap();

        editor
            .apply(Action::Edit {
                field: Field::PositionX,
                text: "5".into(),
            })
            .unwrap();
        editor.apply(Action::Undo).unwrap();
        editor
            .apply(Action::Edit {
                field: Field::PositionX,
                text: "3.0".into(),
            })
            .unwrap();
        assert!(
            editor
                .apply(Action::Edit {
                    field: Field::PositionX,
                    text: "invalid".into()
                })
                .is_err()
        );
        assert!(editor.can_redo());

        editor
            .apply(Action::Edit {
                field: WINDUP,
                text: "500".into(),
            })
            .unwrap();
        assert!(!editor.can_redo());
        assert!(editor.apply(Action::Redo).unwrap().is_none());
        assert_eq!(editor.selected().unwrap().transform.position, [3.0, 0.0]);
        assert_eq!(
            WINDUP.value(editor.selected().unwrap()).as_deref(),
            Some("500")
        );
    }
}
