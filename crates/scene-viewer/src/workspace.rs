use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::editor::Editor;
use engine_scene::{CAMERA_2D_COMPONENT, Prefab, Scene, SceneError, SceneObject, Transform2D};

pub fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn resolve_asset(root: &Path, reference: &str, extension: &str) -> io::Result<PathBuf> {
    let path = fs::canonicalize(root.join(reference))?;
    if !path.starts_with(root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Asset must resolve inside the project",
        ));
    }
    if !path
        .extension()
        .and_then(|suffix| suffix.to_str())
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Choose a .{extension} file"),
        ));
    }
    Ok(path)
}

pub fn discover_scripts(project: &Path) -> io::Result<Vec<String>> {
    discover_files(project, "scripts", &[".rhai"])
}

pub fn discover_files(project: &Path, folder: &str, suffixes: &[&str]) -> io::Result<Vec<String>> {
    let project = fs::canonicalize(project)?;
    let mut paths = Vec::new();
    let mut pending = vec![project.join(folder)];
    while let Some(directory) = pending.pop() {
        if fs::symlink_metadata(&directory).is_ok_and(|entry| entry.is_symlink()) {
            continue;
        }
        let entries = match fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                if let Some(relative) = path.strip_prefix(&project).ok().and_then(Path::to_str) {
                    let lower = relative.to_ascii_lowercase();
                    if suffixes.iter().any(|suffix| lower.ends_with(suffix)) {
                        paths.push(relative.replace('\\', "/"));
                    }
                }
            }
        }
    }
    paths.sort_unstable();
    Ok(paths)
}

pub struct Workspace {
    session_file: PathBuf,
}

impl Workspace {
    pub fn new(project: &Path) -> Self {
        Self {
            session_file: project.join(".ginkgo-editor.json"),
        }
    }

    pub fn root(&self) -> &Path {
        self.session_file
            .parent()
            .expect("workspace session has a directory")
    }

    pub fn relative_path(&self, path: &Path) -> Option<String> {
        let root = fs::canonicalize(self.root()).ok()?;
        let path = fs::canonicalize(path).ok()?;
        Some(path.strip_prefix(root).ok()?.to_str()?.replace('\\', "/"))
    }

    pub fn open_scene(&self, reference: &str) -> Result<Editor, Box<dyn std::error::Error>> {
        let root = fs::canonicalize(self.root())?;
        let path = resolve_asset(&root, reference, "json")?;
        Editor::open(path).map_err(Into::into)
    }

    pub fn validate_scene_name(name: &str) -> io::Result<String> {
        asset_stem(name, "room")
    }

    pub fn save_prefab(&self, prefab: &Prefab) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let stem = asset_stem(prefab.name(), "prefab")?;
        let path = self
            .asset_directory("prefabs")?
            .join(format!("{stem}.prefab.json"));
        match prefab.save_new(&path) {
            Ok(()) => Ok(path),
            Err(SceneError::File { source, .. })
                if source.kind() == io::ErrorKind::AlreadyExists =>
            {
                Err("A prefab with that file name already exists. Choose another name.".into())
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn load_prefab(&self, reference: &str) -> Result<Prefab, Box<dyn std::error::Error>> {
        if !reference.starts_with("prefabs/")
            || !reference.to_ascii_lowercase().ends_with(".prefab.json")
        {
            return Err("Choose a prefab from the Project dock.".into());
        }
        let root = fs::canonicalize(self.root())?;
        let path = resolve_asset(&root, reference, "json")?;
        if !path.starts_with(root.join("prefabs")) {
            return Err("The prefab must resolve inside the prefabs folder.".into());
        }
        Ok(Prefab::load(path)?)
    }

    fn asset_directory(&self, folder: &str) -> io::Result<PathBuf> {
        let root = fs::canonicalize(self.root())?;
        let path = root.join(folder);
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let directory = fs::canonicalize(path)?;
        if !directory.starts_with(&root) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Asset folder must resolve inside the project.",
            ));
        }
        Ok(directory)
    }

    pub fn create_scene(&self, name: &str) -> Result<Editor, Box<dyn std::error::Error>> {
        let name = name.trim();
        let stem = Self::validate_scene_name(name)?;
        let path = self
            .asset_directory("scenes")?
            .join(format!("{stem}.scene.json"));
        let mut scene = Scene::new(name);
        scene.objects.push(SceneObject {
            id: "game-camera".into(),
            name: "Game Camera".into(),
            parent: None,
            transform: Transform2D::default(),
            components: [(
                CAMERA_2D_COMPONENT.into(),
                serde_json::json!({ "zoom": 1.0 }),
            )]
            .into(),
        });
        scene.save_new(&path)?;
        Ok(Editor::open(path)?)
    }

    pub fn reopen(&self, fallback: PathBuf) -> Result<Editor, SceneError> {
        match self.last_scene() {
            Ok(Some(path)) => match Editor::open(path) {
                Ok(editor) => return Ok(editor),
                Err(error) => eprintln!("Could not reopen the last saved scene. {error}"),
            },
            Ok(None) => {}
            Err(error) => eprintln!("Could not read the editor session. {error}"),
        }
        Editor::open(fallback)
    }

    fn last_scene(&self) -> io::Result<Option<PathBuf>> {
        let text = match fs::read(&self.session_file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        serde_json::from_slice(&text)
            .map(Some)
            .map_err(io::Error::other)
    }

    pub fn remember(&self, path: &Path) -> io::Result<()> {
        let path = fs::canonicalize(path)?;
        let mut file = tempfile::NamedTempFile::new_in(self.root())?;
        serde_json::to_writer(&mut file, &path).map_err(io::Error::other)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(&self.session_file)
            .map_err(|error| error.error)?;
        Ok(())
    }
}

fn asset_stem(name: &str, kind: &str) -> io::Result<String> {
    let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
    if name.chars().any(char::is_control) || name.len() > 96 {
        return Err(invalid(format!(
            "Use a {kind} name of up to 96 bytes on one line."
        )));
    }
    let stem = name
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    if stem.is_empty() {
        return Err(invalid(format!(
            "Enter a {kind} name with a letter or number."
        )));
    }
    if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || stem.strip_prefix("com").is_some_and(is_device_number)
        || stem.strip_prefix("lpt").is_some_and(is_device_number)
    {
        return Err(invalid(
            "Choose a name other than a reserved device name.".to_owned(),
        ));
    }
    Ok(stem)
}

fn is_device_number(suffix: &str) -> bool {
    matches!(suffix.as_bytes(), [b'1'..=b'9'])
}
