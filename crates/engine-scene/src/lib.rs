//! Versioned 2D scene data and file I/O.

mod validation;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use engine_2d::Affine2;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tempfile::NamedTempFile;
use thiserror::Error;

pub const SCENE_FORMAT_VERSION: u32 = 1;
pub const CAMERA_2D_COMPONENT: &str = "engine.camera_2d";
pub const BOX_COLLIDER_2D_COMPONENT: &str = "engine.box_collider_2d";
pub const SHAPE_2D_COMPONENT: &str = "engine.shape_2d";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    format_version: u32,
    pub name: String,
    pub objects: Vec<SceneObject>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneObject {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default)]
    pub transform: Transform2D,
    /// Named JSON data that the engine, a game, or an editor can interpret.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transform2D {
    /// Position relative to the parent, or to the scene origin for a root object.
    pub position: [f32; 2],
    pub rotation_degrees: f32,
    pub scale: [f32; 2],
}

impl Default for Transform2D {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0],
            rotation_degrees: 0.0,
            scale: [1.0, 1.0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera2D {
    pub zoom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxCollider2D {
    /// Full width and height of a box centered at the object's origin.
    pub size: [f32; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    Diamond,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape2D {
    pub kind: ShapeKind,
    /// Full width and height, centered on the object's origin.
    pub size: [f32; 2],
    pub color: [u8; 3],
}

impl Shape2D {
    /// Tests a point in the object's local coordinates against the visible shape.
    pub fn contains(self, point: [f64; 2]) -> bool {
        let x = (point[0] / (f64::from(self.size[0]) * 0.5)).abs();
        let y = (point[1] / (f64::from(self.size[1]) * 0.5)).abs();
        match self.kind {
            ShapeKind::Rectangle => x <= 1.0 && y <= 1.0,
            ShapeKind::Ellipse => x * x + y * y <= 1.0,
            ShapeKind::Diamond => x + y <= 1.0,
        }
    }
}

#[derive(Debug, Error)]
pub enum SceneError {
    #[error("could not access scene file {path}: {source}")]
    File { path: PathBuf, source: io::Error },
    #[error("invalid scene JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported scene format version {0}, expected {SCENE_FORMAT_VERSION}")]
    UnsupportedVersion(u32),
    #[error("{0}")]
    Invalid(String),
    #[error("invalid component {key} on object {object}: {source}")]
    Component {
        object: String,
        key: String,
        source: serde_json::Error,
    },
}

impl Scene {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format_version: SCENE_FORMAT_VERSION,
            name: name.into(),
            objects: Vec::new(),
        }
    }

    pub fn format_version(&self) -> u32 {
        self.format_version
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, SceneError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|error| file_error(path, error))?;
        Self::from_json(&text)
    }

    pub fn from_json(text: &str) -> Result<Self, SceneError> {
        #[derive(Deserialize)]
        struct Header {
            format_version: u32,
        }

        // Look at the version before interpreting fields that may change in later formats.
        let header: Header = serde_json::from_str(text)?;
        if header.format_version != SCENE_FORMAT_VERSION {
            return Err(SceneError::UnsupportedVersion(header.format_version));
        }

        let scene: Self = serde_json::from_str(text)?;
        scene.validate()?;
        Ok(scene)
    }

    /// Validates and writes a complete copy before replacing the scene at the destination.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), SceneError> {
        let path = path.as_ref();
        self.stage_save(path)?
            .persist(path)
            .map_err(|error| file_error(path, error.error))?;
        Ok(())
    }

    /// Saves a new file and reports an error if the destination already exists.
    pub fn save_new(&self, path: impl AsRef<Path>) -> Result<(), SceneError> {
        let path = path.as_ref();
        self.stage_save(path)?
            .persist_noclobber(path)
            .map_err(|error| file_error(path, error.error))?;
        Ok(())
    }

    fn stage_save(&self, path: &Path) -> Result<NamedTempFile, SceneError> {
        let text = self.to_json()?;
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temporary =
            NamedTempFile::new_in(directory).map_err(|error| file_error(path, error))?;
        temporary
            .write_all(text.as_bytes())
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(|error| file_error(path, error))?;
        Ok(temporary)
    }

    pub fn to_json(&self) -> Result<String, SceneError> {
        self.validate()?;
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        Ok(text)
    }

    pub fn validate(&self) -> Result<(), SceneError> {
        self.hierarchy().map(|_| ())
    }

    /// Resolves parent-relative transforms into world space, in object array order.
    pub fn world_transforms(&self) -> Result<Vec<Affine2>, SceneError> {
        let hierarchy = self.hierarchy()?;
        let mut world = vec![Affine2::IDENTITY; self.objects.len()];
        for index in hierarchy.parent_first {
            let object = &self.objects[index];
            let local = Affine2::from_trs(
                object.transform.position.map(f64::from),
                f64::from(object.transform.rotation_degrees).to_radians(),
                object.transform.scale.map(f64::from),
            );
            let transform =
                hierarchy.parents[index].map_or(local, |parent| world[parent].compose(local));
            if !transform.is_finite() {
                return Err(SceneError::Invalid(format!(
                    "object {} has a non-finite world transform",
                    object.id
                )));
            }
            world[index] = transform;
        }
        Ok(world)
    }

    fn hierarchy(&self) -> Result<validation::Hierarchy, SceneError> {
        if self.format_version != SCENE_FORMAT_VERSION {
            return Err(SceneError::UnsupportedVersion(self.format_version));
        }
        validation::validate_objects(&self.objects)
    }

    pub fn object(&self, id: &str) -> Option<&SceneObject> {
        self.objects.iter().find(|object| object.id == id)
    }

    pub fn object_mut(&mut self, id: &str) -> Option<&mut SceneObject> {
        self.objects.iter_mut().find(|object| object.id == id)
    }
}

impl SceneObject {
    /// Reads a typed component while keeping its original payload for the next save.
    pub fn component<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, SceneError> {
        self.components
            .get(key)
            .map(T::deserialize)
            .transpose()
            .map_err(|source| SceneError::Component {
                object: self.id.clone(),
                key: key.to_owned(),
                source,
            })
    }
}

fn file_error(path: &Path, source: io::Error) -> SceneError {
    SceneError::File {
        path: path.to_owned(),
        source,
    }
}
