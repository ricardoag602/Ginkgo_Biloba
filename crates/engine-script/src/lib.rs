//! Behavior scripts attached to scene objects.

mod properties;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use engine_scene::{Scene, SceneError, SceneObject};
use properties::project_reference;
pub use properties::{Property, PropertyKind};
use rhai::{AST, CallFnOptions, Dynamic, Engine, FuncArgs, Scope};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub const SCRIPT_COMPONENT: &str = "engine.scripts";

/// One script file and the settings this object overrides.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptAttachment {
    pub file: String,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
}

impl ScriptAttachment {
    pub fn on(object: &SceneObject) -> Result<Vec<Self>, SceneError> {
        Ok(object.component(SCRIPT_COMPONENT)?.unwrap_or_default())
    }

    /// Reads declared properties using the same compilation path as Play.
    pub fn schema(
        &self,
        project_root: impl AsRef<Path>,
    ) -> Result<BTreeMap<String, Property>, ScriptError> {
        let root = canonical_path(project_root.as_ref())?;
        let (file, path) = resolve_script(&root, &self.file)?;
        Ok(compile(&script_engine(), &path, &file)?.properties)
    }

    /// Compares an existing attachment with a normalized project-relative path.
    pub fn refers_to(&self, file: &str) -> bool {
        self.file
            .replace('\\', "/")
            .split('/')
            .filter(|component| !component.is_empty() && *component != ".")
            .eq(file.split('/'))
    }

    /// Prepares a project-relative attachment using the script's property defaults.
    pub fn from_file(project_root: impl AsRef<Path>, file: &str) -> Result<Self, ScriptError> {
        let root = canonical_path(project_root.as_ref())?;
        let (_, path) = resolve_script(&root, file)?;
        if !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rhai"))
        {
            return Err(ScriptError::Invalid("Choose a .rhai script file".into()));
        }
        let file = path
            .strip_prefix(&root)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(|| {
                ScriptError::Invalid("Script path must be representable as text".into())
            })?
            .replace('\\', "/");
        compile(&script_engine(), &path, &file)?;
        Ok(Self {
            file,
            properties: BTreeMap::new(),
        })
    }
}

/// Input the game supplies for the object it is updating.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ObjectInput {
    pub axis: [f64; 2],
    pub started: bool,
    pub dash: bool,
    /// Maximum dash displacement this step in parent-local units. Negative means unrestricted.
    pub dash_limit: f64,
    pub sweep_step: [f64; 2],
}

/// Changes a script requests for its own object. The game applies these to live state.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ObjectEffects {
    pub move_by: [f64; 2],
    pub size: Option<[f64; 2]>,
    pub layer: Option<i32>,
    pub texture: Option<String>,
    pub play_sound: Option<String>,
}

#[derive(Debug, Error)]
pub enum ScriptError {
    #[error(transparent)]
    Scene(#[from] SceneError),
    #[error("could not access script path {path}: {source}")]
    File { path: PathBuf, source: io::Error },
    #[error("{0}")]
    Invalid(String),
    #[error("script {file}, {function}: {message}")]
    Evaluation {
        file: String,
        function: &'static str,
        message: String,
    },
    #[error("object {id}, script {file}: {source}")]
    Attachment {
        id: String,
        file: String,
        source: Box<ScriptError>,
    },
}

pub struct ScriptRuntime {
    engine: Engine,
    objects: HashMap<String, Vec<BoundScript>>,
}

struct CompiledScript {
    ast: AST,
    properties: BTreeMap<String, Property>,
    has_start: bool,
    has_update: bool,
}

struct BoundScript {
    file: String,
    script: Rc<CompiledScript>,
    properties: Dynamic,
}

impl ScriptRuntime {
    /// Loads files from the project, compiles each unique file once, and binds object settings.
    pub fn load(project_root: impl AsRef<Path>, scene: &Scene) -> Result<Self, ScriptError> {
        scene.validate()?;
        let root = canonical_path(project_root.as_ref())?;
        let engine = script_engine();
        let mut compiled = HashMap::new();
        let mut objects = HashMap::new();
        for object in &scene.objects {
            let attachments = ScriptAttachment::on(object)?;
            if attachments.is_empty() {
                continue;
            }
            let scripts = attachments
                .into_iter()
                .map(|attachment| {
                    bind_attachment(&engine, &root, &mut compiled, &attachment).map_err(|source| {
                        ScriptError::Attachment {
                            id: object.id.clone(),
                            file: attachment.file,
                            source: Box::new(source),
                        }
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            objects.insert(object.id.clone(), scripts);
        }
        Ok(Self { engine, objects })
    }

    /// Gets the startup requests for an object in attachment order.
    pub fn start(&self, object_id: &str) -> Result<Vec<ObjectEffects>, ScriptError> {
        self.objects
            .get(object_id)
            .into_iter()
            .flatten()
            .filter(|bound| bound.script.has_start)
            .map(|bound| self.effects(object_id, bound, "start", (bound.properties.clone(),)))
            .collect()
    }

    /// Evaluates an object's update hooks. Objects without attached scripts return no effects.
    pub fn update(
        &self,
        object_id: &str,
        elapsed: Duration,
        input: ObjectInput,
    ) -> Result<Vec<ObjectEffects>, ScriptError> {
        let Some(scripts) = self.objects.get(object_id) else {
            return Ok(Vec::new());
        };
        if !input
            .axis
            .into_iter()
            .chain(input.sweep_step)
            .chain([input.dash_limit])
            .all(f64::is_finite)
        {
            return Err(ScriptError::Invalid(
                "script movement input must be finite".into(),
            ));
        }
        let input = rhai::serde::to_dynamic(input).map_err(|error| {
            ScriptError::Invalid(format!("could not pass script input: {error}"))
        })?;
        scripts
            .iter()
            .filter(|bound| bound.script.has_update)
            .map(|bound| {
                self.effects(
                    object_id,
                    bound,
                    "update",
                    (
                        elapsed.as_secs_f64(),
                        input.clone(),
                        bound.properties.clone(),
                    ),
                )
            })
            .collect()
    }

    fn effects(
        &self,
        object_id: &str,
        binding: &BoundScript,
        function: &'static str,
        args: impl FuncArgs,
    ) -> Result<ObjectEffects, ScriptError> {
        let result = call(
            &self.engine,
            &binding.script.ast,
            &binding.file,
            function,
            args,
        )
        .and_then(validate_effects);
        result.map_err(|source| ScriptError::Attachment {
            id: object_id.into(),
            file: binding.file.clone(),
            source: Box::new(source),
        })
    }
}

fn bind_attachment(
    engine: &Engine,
    root: &Path,
    cache: &mut HashMap<PathBuf, Rc<CompiledScript>>,
    attachment: &ScriptAttachment,
) -> Result<BoundScript, ScriptError> {
    let (file, path) = resolve_script(root, &attachment.file)?;
    let script = match cache.entry(path) {
        std::collections::hash_map::Entry::Occupied(entry) => Rc::clone(entry.get()),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let compiled = Rc::new(compile(engine, entry.key(), &file)?);
            entry.insert(Rc::clone(&compiled));
            compiled
        }
    };
    for name in attachment.properties.keys() {
        if !script.properties.contains_key(name) {
            return Err(ScriptError::Invalid(format!("unknown property {name:?}")));
        }
    }
    let properties = script
        .properties
        .iter()
        .map(|(name, definition)| {
            let value = attachment
                .properties
                .get(name)
                .unwrap_or(&definition.default);
            let value = definition.convert(name, value)?;
            Ok((name.as_str().into(), value))
        })
        .collect::<Result<rhai::Map, ScriptError>>()?;
    Ok(BoundScript {
        file,
        script,
        properties: properties.into(),
    })
}

fn script_engine() -> Engine {
    let mut engine = Engine::new();
    engine
        .set_max_operations(20_000)
        .set_max_array_size(256)
        .set_max_map_size(128)
        .set_max_string_size(16_384)
        .set_fail_on_invalid_map_property(true);
    engine
}

fn resolve_script(root: &Path, reference: &str) -> Result<(String, PathBuf), ScriptError> {
    let file = project_reference(reference)?;
    let path = canonical_path(&root.join(&file))?;
    if !path.starts_with(root) {
        return Err(ScriptError::Invalid(
            "script file resolves outside the project".into(),
        ));
    }
    Ok((file, path))
}

fn compile(engine: &Engine, path: &Path, name: &str) -> Result<CompiledScript, ScriptError> {
    let source = fs::read_to_string(path).map_err(|source| ScriptError::File {
        path: path.into(),
        source,
    })?;
    let ast = engine
        .compile(&source)
        .map_err(|error| evaluation_error(name, "compile", error))?;
    let has_function = |name, arity| {
        ast.iter_functions()
            .any(|function| function.name == name && function.params.len() == arity)
    };
    let has_start = has_function("start", 1);
    let has_update = has_function("update", 3);
    if !has_start && !has_update {
        return Err(ScriptError::Invalid(
            "define start(properties) or update(dt, input, properties)".into(),
        ));
    }
    let properties = call::<BTreeMap<String, Property>>(engine, &ast, name, "properties", ())?;
    for (name, property) in &properties {
        let _ = property.convert(name, &property.default)?;
    }
    Ok(CompiledScript {
        ast,
        properties,
        has_start,
        has_update,
    })
}

fn call<T: DeserializeOwned>(
    engine: &Engine,
    ast: &AST,
    file: &str,
    function: &'static str,
    args: impl FuncArgs,
) -> Result<T, ScriptError> {
    let result = engine
        .call_fn_with_options::<Dynamic>(
            CallFnOptions::new().eval_ast(false),
            &mut Scope::new(),
            ast,
            function,
            args,
        )
        .map_err(|error| evaluation_error(file, function, error))?;
    rhai::serde::from_dynamic(&result).map_err(|error| evaluation_error(file, function, error))
}

fn validate_effects(mut effects: ObjectEffects) -> Result<ObjectEffects, ScriptError> {
    if !effects.move_by.into_iter().all(f64::is_finite) {
        return Err(ScriptError::Invalid(
            "move_by must contain finite coordinates".into(),
        ));
    }
    if effects.size.is_some_and(|size| {
        !size
            .into_iter()
            .all(|value| value.is_finite() && value > 0.0)
    }) {
        return Err(ScriptError::Invalid(
            "size must contain positive, finite dimensions".into(),
        ));
    }
    for reference in [&mut effects.texture, &mut effects.play_sound]
        .into_iter()
        .flatten()
    {
        *reference = project_reference(reference)?;
    }
    Ok(effects)
}

fn canonical_path(path: &Path) -> Result<PathBuf, ScriptError> {
    path.canonicalize().map_err(|source| ScriptError::File {
        path: path.into(),
        source,
    })
}

fn evaluation_error(
    file: &str,
    function: &'static str,
    error: impl std::fmt::Display,
) -> ScriptError {
    ScriptError::Evaluation {
        file: file.into(),
        function,
        message: error.to_string(),
    }
}
