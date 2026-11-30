//! Versioned 2D scene data and file I/O.

mod doorway;
mod prefab;
mod terrain;
mod transforms;
mod validation;

pub use doorway::{
    ARRIVAL_2D_COMPONENT, Arrival2D, DOORWAY_2D_COMPONENT, Doorway2D, RoomDestination,
};
pub use prefab::{ObjectReference, PREFAB_FORMAT_VERSION, Prefab, PrefabPlacement};
pub use terrain::{
    CellBounds, MAX_TERRAIN_COORD, SpriteRegion, Terrain, Tile, TileGrid, TileSprite, world_cell,
};
pub use transforms::WorldTransforms;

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
pub const RENDER_LAYER_2D_COMPONENT: &str = "engine.render_layer_2d";
pub const BACKGROUND_LAYER: &str = "background";
pub const GAMEPLAY_LAYER: &str = "gameplay";
pub const FOREGROUND_LAYER: &str = "foreground";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    format_version: u32,
    pub name: String,
    /// Draw order from back to front. Older scenes use the three built-in layers.
    #[serde(
        default = "default_render_layers",
        skip_serializing_if = "has_default_render_layers"
    )]
    pub render_layers: Vec<RenderLayerDefinition>,
    #[serde(default, skip_serializing_if = "Terrain::is_default")]
    pub terrain: Terrain,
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
    /// Blocks movement when enabled. Existing hitboxes are passable by default.
    #[serde(default)]
    pub solid: bool,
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RenderLayerDefinition {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderLayer2D {
    pub layer: String,
    /// Higher values draw later within this layer.
    pub order: i32,
}

impl Default for RenderLayer2D {
    fn default() -> Self {
        Self {
            layer: GAMEPLAY_LAYER.into(),
            order: 0,
        }
    }
}

const BUILTIN_LAYERS: [(&str, &str); 3] = [
    (BACKGROUND_LAYER, "Background"),
    (GAMEPLAY_LAYER, "Gameplay"),
    (FOREGROUND_LAYER, "Foreground"),
];

fn default_render_layers() -> Vec<RenderLayerDefinition> {
    BUILTIN_LAYERS
        .into_iter()
        .map(|(id, name)| RenderLayerDefinition {
            id: id.into(),
            name: name.into(),
        })
        .collect()
}

fn has_default_render_layers(layers: &[RenderLayerDefinition]) -> bool {
    layers.len() == BUILTIN_LAYERS.len()
        && layers
            .iter()
            .zip(BUILTIN_LAYERS)
            .all(|(layer, (id, name))| layer.id == id && layer.name == name)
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
            render_layers: default_render_layers(),
            terrain: Terrain::default(),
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
        stage_file(path, &self.to_json()?)
    }

    pub fn to_json(&self) -> Result<String, SceneError> {
        self.validate()?;
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        Ok(text)
    }

    pub fn validate(&self) -> Result<(), SceneError> {
        self.terrain.validate()?;
        self.hierarchy().map(|_| ())
    }

    /// Resolves parent-relative transforms into world space, in object array order.
    pub fn world_transforms(&self) -> Result<Vec<Affine2>, SceneError> {
        let hierarchy = self.hierarchy()?;
        let mut world = vec![Affine2::IDENTITY; self.objects.len()];
        for index in hierarchy.parent_first {
            world[index] = transforms::resolve(
                &self.objects[index],
                hierarchy.parents[index].map(|parent| world[parent]),
            )?;
        }
        Ok(world)
    }

    fn hierarchy(&self) -> Result<validation::Hierarchy, SceneError> {
        if self.format_version != SCENE_FORMAT_VERSION {
            return Err(SceneError::UnsupportedVersion(self.format_version));
        }
        let layer_ids = validation::validate_render_layers(&self.render_layers)?;
        validation::validate_objects(&self.objects, &layer_ids)
    }

    pub fn object(&self, id: &str) -> Option<&SceneObject> {
        self.objects.iter().find(|object| object.id == id)
    }

    pub fn object_mut(&mut self, id: &str) -> Option<&mut SceneObject> {
        self.objects.iter_mut().find(|object| object.id == id)
    }
}

fn stage_file(path: &Path, text: &str) -> Result<NamedTempFile, SceneError> {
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

impl SceneObject {
    pub fn render_layer(&self) -> Result<RenderLayer2D, SceneError> {
        if self
            .components
            .get(RENDER_LAYER_2D_COMPONENT)
            .is_some_and(|value| !value.is_object())
        {
            return Err(SceneError::Invalid(format!(
                "{RENDER_LAYER_2D_COMPONENT} on {} must be an object",
                self.id
            )));
        }
        Ok(self
            .component(RENDER_LAYER_2D_COMPONENT)?
            .unwrap_or_default())
    }

    pub fn set_render_layer(&mut self, layer: &str) -> Result<(), SceneError> {
        if self.render_layer()?.layer != layer {
            let component = self
                .components
                .entry(RENDER_LAYER_2D_COMPONENT.into())
                .or_insert_with(|| Value::Object(Default::default()));
            component["layer"] = Value::from(layer);
        }
        Ok(())
    }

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
