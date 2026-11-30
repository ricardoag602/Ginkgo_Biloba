use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{
    BUILTIN_LAYERS, RenderLayerDefinition, Scene, SceneError, SceneObject, default_render_layers,
    file_error, has_default_render_layers, stage_file, validation,
};

pub const PREFAB_FORMAT_VERSION: u32 = 1;

/// A field that a component uses as an object ID. The path is a JSON Pointer
/// relative to that component's value, for example `/attack_hitbox`.
pub struct ObjectReference<'a> {
    pub component: &'a str,
    pub path: &'a str,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prefab {
    format_version: u32,
    name: String,
    root: String,
    #[serde(
        default = "default_render_layers",
        skip_serializing_if = "has_default_render_layers"
    )]
    render_layers: Vec<RenderLayerDefinition>,
    objects: Vec<SceneObject>,
}

/// A complete scene edit. The caller can commit the objects and layer table together.
pub struct PrefabPlacement {
    pub root: String,
    pub objects: Vec<SceneObject>,
    pub render_layers: Vec<RenderLayerDefinition>,
}

impl Prefab {
    pub fn capture(
        scene: &Scene,
        root: &str,
        name: &str,
        references: &[ObjectReference<'_>],
    ) -> Result<Self, SceneError> {
        let hierarchy = scene.hierarchy()?;
        let selected = scene
            .objects
            .iter()
            .position(|object| object.id == root)
            .ok_or_else(|| SceneError::Invalid("Select an object to save as a prefab.".into()))?;
        let mut branch = vec![false; scene.objects.len()];
        for index in hierarchy.parent_first {
            branch[index] =
                index == selected || hierarchy.parents[index].is_some_and(|parent| branch[parent]);
        }
        let mut objects = Vec::new();
        let mut used_layers = HashSet::new();
        // Keep file order for objects sharing the same render order.
        for (index, object) in scene.objects.iter().enumerate() {
            if branch[index] {
                let mut object = object.clone();
                if index == selected {
                    object.parent = None;
                    object.transform.position = [0.0; 2];
                }
                used_layers.insert(object.render_layer()?.layer);
                objects.push(object);
            }
        }
        let render_layers = scene
            .render_layers
            .iter()
            .filter(|layer| is_builtin(&layer.id) || used_layers.contains(&layer.id))
            .cloned()
            .collect();
        let prefab = Self {
            format_version: PREFAB_FORMAT_VERSION,
            name: name.trim().to_owned(),
            root: root.to_owned(),
            render_layers,
            objects,
        };
        prefab.validate()?;
        prefab.validate_references(references)?;
        Ok(prefab)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn objects(&self) -> &[SceneObject] {
        &self.objects
    }

    /// Builds a scene at the template origin for tools such as the placement preview.
    pub fn preview_scene(&self) -> Scene {
        let mut scene = Scene::new(&self.name);
        scene.objects.clone_from(&self.objects);
        scene.render_layers.clone_from(&self.render_layers);
        scene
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
        let header: Header = serde_json::from_str(text)?;
        if header.format_version != PREFAB_FORMAT_VERSION {
            return Err(SceneError::Invalid(format!(
                "Unsupported prefab format version {}. Expected {PREFAB_FORMAT_VERSION}.",
                header.format_version
            )));
        }
        let prefab: Self = serde_json::from_str(text)?;
        prefab.validate()?;
        Ok(prefab)
    }

    pub fn save_new(&self, path: impl AsRef<Path>) -> Result<(), SceneError> {
        let path = path.as_ref();
        self.validate()?;
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        stage_file(path, &text)?
            .persist_noclobber(path)
            .map_err(|error| file_error(path, error.error))?;
        Ok(())
    }

    fn validate(&self) -> Result<(), SceneError> {
        if self.format_version != PREFAB_FORMAT_VERSION {
            return Err(SceneError::Invalid(format!(
                "Unsupported prefab format version {}. Expected {PREFAB_FORMAT_VERSION}.",
                self.format_version
            )));
        }
        if self.name.trim().is_empty() || self.name.chars().any(char::is_control) {
            return Err(SceneError::Invalid(
                "A prefab needs a name on one line.".into(),
            ));
        }
        let layer_ids = validation::validate_render_layers(&self.render_layers)?;
        validation::validate_objects(&self.objects, &layer_ids)?;
        let mut roots = self.objects.iter().filter(|object| object.parent.is_none());
        if roots.next().is_none_or(|object| object.id != self.root) || roots.next().is_some() {
            return Err(SceneError::Invalid(
                "A prefab must have one object hierarchy with the declared root.".into(),
            ));
        }
        if self
            .objects
            .iter()
            .any(|object| object.id == self.root && object.transform.position != [0.0; 2])
        {
            return Err(SceneError::Invalid(
                "A prefab root must start at the template origin.".into(),
            ));
        }
        Ok(())
    }

    pub fn validate_references(
        &self,
        references: &[ObjectReference<'_>],
    ) -> Result<(), SceneError> {
        let ids: HashSet<_> = self
            .objects
            .iter()
            .map(|object| object.id.as_str())
            .collect();
        for object in &self.objects {
            for reference in references {
                let value = object
                    .components
                    .get(reference.component)
                    .and_then(|component| component.pointer(reference.path));
                if let Some(value) = value {
                    let target = value.as_str();
                    if target.is_none_or(|target| !ids.contains(target)) {
                        return Err(SceneError::Invalid(format!(
                            "{} has an object link in {}{} outside the prefab. Include the target in the selected hierarchy.",
                            object.name, reference.component, reference.path
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn place(
        &self,
        scene: &Scene,
        position: [f32; 2],
        references: &[ObjectReference<'_>],
    ) -> Result<PrefabPlacement, SceneError> {
        self.validate()?;
        self.validate_references(references)?;
        if !position.into_iter().all(f32::is_finite) {
            return Err(SceneError::Invalid(
                "Place a prefab at finite coordinates.".into(),
            ));
        }
        let (render_layers, layer_ids) = merge_layers(&scene.render_layers, &self.render_layers);
        let existing: HashSet<_> = scene
            .objects
            .iter()
            .map(|object| object.id.as_str())
            .collect();
        let mut free_ids = (1_u64..)
            .map(|number| format!("prefab-{number}"))
            .filter(|candidate| !existing.contains(candidate.as_str()));
        let ids: HashMap<_, _> = self
            .objects
            .iter()
            .map(|object| {
                (
                    object.id.as_str(),
                    free_ids.next().expect("space for another object ID"),
                )
            })
            .collect();
        let root = ids[self.root.as_str()].clone();
        let root_name = unique_name(&self.name, &scene.objects);
        let mut objects = Vec::with_capacity(self.objects.len());
        for source in &self.objects {
            let mut object = source.clone();
            if let Some(parent) = &mut object.parent {
                *parent = ids[parent.as_str()].clone();
            } else {
                object.name.clone_from(&root_name);
                object.transform.position = position;
            }
            for reference in references {
                if let Some(target) = source
                    .components
                    .get(reference.component)
                    .and_then(|component| component.pointer(reference.path))
                    .and_then(serde_json::Value::as_str)
                {
                    let value = object
                        .components
                        .get_mut(reference.component)
                        .and_then(|component| component.pointer_mut(reference.path))
                        .expect("cloned prefab object link");
                    *value = serde_json::Value::String(ids[target].clone());
                }
            }
            let source_layer = source.render_layer()?.layer;
            object.set_render_layer(&layer_ids[&source_layer])?;
            object.id.clone_from(&ids[source.id.as_str()]);
            objects.push(object);
        }
        Ok(PrefabPlacement {
            root,
            objects,
            render_layers,
        })
    }
}

fn is_builtin(id: &str) -> bool {
    BUILTIN_LAYERS.iter().any(|(builtin, _)| *builtin == id)
}

fn unique_name(name: &str, objects: &[SceneObject]) -> String {
    let names: HashSet<_> = objects.iter().map(|object| object.name.as_str()).collect();
    let mut candidates =
        std::iter::once(name.to_owned()).chain((2_u64..).map(|suffix| format!("{name} {suffix}")));
    candidates
        .find(|candidate| !names.contains(candidate.as_str()))
        .expect("space for another object name")
}

fn merge_layers(
    destination: &[RenderLayerDefinition],
    source: &[RenderLayerDefinition],
) -> (Vec<RenderLayerDefinition>, HashMap<String, String>) {
    let mut layers = destination.to_vec();
    let mut ids = HashMap::new();
    let mut previous = None;
    for layer in source {
        let existing = if is_builtin(&layer.id) {
            layers.iter().find(|existing| existing.id == layer.id)
        } else {
            let name = layer.name.trim().to_lowercase();
            layers
                .iter()
                .find(|existing| existing.name.trim().to_lowercase() == name)
        };
        let id = if let Some(existing) = existing {
            existing.id.clone()
        } else {
            let id = std::iter::once(layer.id.clone())
                .chain((2_u64..).map(|suffix| format!("{}-{suffix}", layer.id)))
                .find(|candidate| !layers.iter().any(|existing| &existing.id == candidate))
                .expect("space for another render layer ID");
            let index = previous
                .as_ref()
                .and_then(|previous| layers.iter().position(|existing| &existing.id == previous))
                .map_or(0, |index| index + 1);
            layers.insert(
                index,
                RenderLayerDefinition {
                    id: id.clone(),
                    name: layer.name.clone(),
                },
            );
            id
        };
        ids.insert(layer.id.clone(), id.clone());
        previous = Some(id);
    }
    (layers, ids)
}
