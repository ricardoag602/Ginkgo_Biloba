use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{SceneError, file_error};

pub const DOORWAY_2D_COMPONENT: &str = "engine.doorway_2d";
pub const ARRIVAL_2D_COMPONENT: &str = "engine.arrival_2d";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Doorway2D {
    /// An unlinked doorway can be placed and saved while the room is being built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<RoomDestination>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomDestination {
    pub scene: String,
    /// Optional ID of an arrival marker inside the destination scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrival: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrival2D {}

impl RoomDestination {
    pub(crate) fn validate(&self) -> Result<(), SceneError> {
        let path = &self.scene;
        if !path.to_ascii_lowercase().ends_with(".scene.json")
            || path
                .chars()
                .any(|c| c.is_control() || matches!(c, ':' | '\\'))
            || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(SceneError::Invalid(
                "A doorway needs a project-relative .scene.json path.".into(),
            ));
        }
        if self
            .arrival
            .as_ref()
            .is_some_and(|id| id.trim().is_empty() || id.chars().any(char::is_control))
        {
            return Err(SceneError::Invalid(
                "A doorway arrival needs a valid object ID.".into(),
            ));
        }
        Ok(())
    }

    pub fn resolve(&self, project: &Path) -> Result<PathBuf, SceneError> {
        self.validate()?;
        let root = fs::canonicalize(project).map_err(|error| file_error(project, error))?;
        let path = root.join(&self.scene);
        let resolved = fs::canonicalize(&path).map_err(|error| file_error(&path, error))?;
        if !resolved.starts_with(root) {
            return Err(SceneError::Invalid(
                "Doorway destinations must resolve inside the project.".into(),
            ));
        }
        Ok(resolved)
    }
}
