use std::error::Error;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use engine_2d::Texture2D;
use engine_scene::{
    ARRIVAL_2D_COMPONENT, Arrival2D, BOX_COLLIDER_2D_COMPONENT, BoxCollider2D,
    DOORWAY_2D_COMPONENT, Doorway2D, GAMEPLAY_LAYER, Prefab, PrefabPlacement,
    RenderLayerDefinition, RoomDestination, SHAPE_2D_COMPONENT, Scene, SceneError, SceneObject,
    Shape2D, ShapeKind, Terrain, Tile, TileGrid, Transform2D,
};
use engine_script::{SCRIPT_COMPONENT, ScriptAttachment};
use serde_json::Value;

use crate::document::Document;
use crate::terrain_edit::Stroke;
use crate::textures::Textures;
use crate::workspace::project_root;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    PositionX,
    PositionY,
    ColliderWidth,
    ColliderHeight,
    UnsignedComponent {
        component: &'static str,
        property: &'static str,
    },
}

impl Field {
    pub fn value(self, object: &SceneObject) -> Option<String> {
        match self {
            Self::Name => Some(object.name.clone()),
            Self::PositionX => Some(object.transform.position[0].to_string()),
            Self::PositionY => Some(object.transform.position[1].to_string()),
            Self::ColliderWidth | Self::ColliderHeight => {
                let collider = object
                    .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)
                    .ok()??;
                let axis = usize::from(self == Self::ColliderHeight);
                Some(collider.size[axis].to_string())
            }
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
            Self::Name => object.name = authored_name(text)?.to_owned(),
            Self::PositionX | Self::PositionY => {
                let value = text
                    .parse::<f32>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or("Enter a finite number for the position.")?;
                let axis = usize::from(self == Self::PositionY);
                object.transform.position[axis] = value;
            }
            Self::ColliderWidth | Self::ColliderHeight => {
                let value = text
                    .parse::<f32>()
                    .ok()
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .ok_or("Enter a positive, finite hitbox dimension.")?;
                let axis = usize::from(self == Self::ColliderHeight);
                let dimension = object
                    .components
                    .get_mut(BOX_COLLIDER_2D_COMPONENT)
                    .and_then(|collider| collider.get_mut("size"))
                    .and_then(|size| size.get_mut(axis))
                    .ok_or("This object has no hitbox dimension to edit.")?;
                *dimension = Value::from(value);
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
    Edit {
        field: Field,
        text: String,
    },
    SetRenderLayer(String),
    AddHitbox,
    SetSolid(bool),
    AttachScript(String),
    RemoveScript(usize),
    SetScriptProperty {
        attachment: usize,
        name: String,
        text: Option<String>,
    },
    CreateObject([f32; 2]),
    CreateDoorway([f32; 2]),
    CreateArrival([f32; 2]),
    LinkDoorway(Option<RoomDestination>),
    PlacePrefab {
        prefab: Rc<Prefab>,
        position: [f32; 2],
    },
    CreateLayer(String),
    SetTile {
        index: usize,
        tile: Tile,
    },
    AddTile {
        copy: Option<usize>,
    },
    DeleteTile(usize),
    Undo,
    Redo,
    Save,
    SaveCopy,
    Reload,
}

pub struct Editor {
    pub document: Document,
    pub selected_id: Option<String>,
    pub path: PathBuf,
    base_path: PathBuf,
    project: PathBuf,
    saved_scene: Scene,
    history: Vec<SceneEdit>,
    applied_edits: usize,
    terrain_stroke: Option<Stroke>,
    dirty_tiles: usize,
    tile_textures: Option<Textures>,
}

enum SceneEdit {
    Object {
        before: SceneObject,
        after: SceneObject,
    },
    AddObjects {
        objects: Vec<SceneObject>,
        index: usize,
        root: String,
        layers: Option<[Vec<RenderLayerDefinition>; 2]>,
        previous_selection: Option<String>,
    },
    AddLayer {
        layer: RenderLayerDefinition,
        index: usize,
    },
    Terrain(Stroke),
    Palette {
        before: Vec<Tile>,
        after: Vec<Tile>,
        remapped: Option<[Arc<TileGrid<u16>>; 2]>,
    },
}

impl SceneEdit {
    fn apply(
        &self,
        document: &mut Document,
        saved: &Scene,
        dirty_tiles: &mut usize,
        forward: bool,
    ) -> Result<(), SceneError> {
        if let Self::Terrain(stroke) = self {
            stroke.apply(
                &mut document.scene.terrain,
                &saved.terrain,
                dirty_tiles,
                forward,
            );
            return Ok(());
        }
        if let Self::Palette {
            before,
            after,
            remapped,
        } = self
        {
            let terrain = &mut document.scene.terrain;
            if let Some(remapped) = remapped {
                terrain.cells = Arc::clone(&remapped[usize::from(forward)]);
                *dirty_tiles = different_cells(terrain, &saved.terrain);
            }
            terrain
                .palette
                .clone_from(if forward { after } else { before });
            return Ok(());
        }
        let mut scene = document.scene.clone();
        match self {
            Self::Object { before, after } => {
                let object = if forward { after } else { before };
                let destination = scene.object_mut(&object.id).ok_or_else(|| {
                    SceneError::Invalid("The scene object no longer exists.".into())
                })?;
                *destination = object.clone();
            }
            Self::AddObjects {
                objects,
                index,
                layers,
                ..
            } => {
                if forward {
                    scene
                        .objects
                        .splice(*index..*index, objects.iter().cloned());
                } else {
                    scene.objects.drain(*index..*index + objects.len());
                }
                if let Some(layers) = layers {
                    scene
                        .render_layers
                        .clone_from(&layers[usize::from(forward)]);
                }
            }
            Self::AddLayer { layer, index } => {
                if forward {
                    scene.render_layers.insert(*index, layer.clone());
                } else {
                    scene.render_layers.remove(*index);
                }
            }
            Self::Terrain(_) | Self::Palette { .. } => {
                unreachable!("terrain edits are applied in place")
            }
        }
        let mut rebuilt = Document::from_scene(scene)?;
        rebuilt.terrain_images = std::mem::take(&mut document.terrain_images);
        *document = rebuilt;
        Ok(())
    }

    fn select(&self, selected: &mut Option<String>, forward: bool) {
        match self {
            Self::Object { after, .. } => *selected = Some(after.id.clone()),
            Self::AddObjects {
                root,
                previous_selection,
                ..
            } => {
                *selected = if forward {
                    Some(root.clone())
                } else {
                    previous_selection.clone()
                }
            }
            Self::AddLayer { .. } | Self::Terrain(_) | Self::Palette { .. } => {}
        }
    }
}

impl Editor {
    pub fn open(path: PathBuf) -> Result<Self, SceneError> {
        let document = Document::load(&path)?;
        let saved_scene = document.scene.clone();
        let mut editor = Self {
            document,
            selected_id: None,
            base_path: path.clone(),
            path,
            project: project_root(),
            saved_scene,
            history: Vec::new(),
            applied_edits: 0,
            terrain_stroke: None,
            dirty_tiles: 0,
            tile_textures: None,
        };
        editor.load_terrain_images();
        Ok(editor)
    }

    pub fn selected(&self) -> Option<&SceneObject> {
        self.document.scene.object(self.selected_id.as_deref()?)
    }

    pub fn project(&self) -> &Path {
        &self.project
    }

    pub fn set_project(&mut self, root: &Path) {
        if self.project != root {
            self.project = root.to_path_buf();
            self.refresh_terrain_textures();
        }
    }

    pub fn require_tile_texture(&mut self, path: &str) -> io::Result<Rc<Texture2D>> {
        if !engine_scene::TileSprite::is_valid_path(path) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Use a project-relative PNG path.",
            ));
        }
        if self.tile_textures.is_none() {
            self.tile_textures = Some(Textures::new(&self.project)?);
        }
        self.tile_textures
            .as_mut()
            .expect("tile texture cache")
            .require(path)
    }

    pub fn refresh_terrain_textures(&mut self) {
        self.tile_textures = None;
        self.load_terrain_images();
    }

    pub fn take_terrain_warning(&mut self) -> Option<String> {
        self.tile_textures.as_mut()?.take_warning()
    }

    fn load_terrain_images(&mut self) {
        if self
            .document
            .scene
            .terrain
            .palette
            .iter()
            .any(|tile| tile.sprite.is_some())
        {
            if self.tile_textures.is_none() {
                self.tile_textures = Textures::new(&self.project).ok();
            }
            if let Some(textures) = &mut self.tile_textures {
                self.document.load_terrain_images(textures);
                return;
            }
        }
        self.document.terrain_images.clear();
    }

    pub fn is_dirty(&self) -> bool {
        let scene = &self.document.scene;
        self.dirty_tiles != 0
            || scene.format_version() != self.saved_scene.format_version()
            || scene.name != self.saved_scene.name
            || scene.objects != self.saved_scene.objects
            || scene.render_layers != self.saved_scene.render_layers
            || scene.terrain.palette != self.saved_scene.terrain.palette
    }

    pub fn can_undo(&self) -> bool {
        self.applied_edits > 0
            || self
                .terrain_stroke
                .as_ref()
                .is_some_and(|stroke| !stroke.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.applied_edits < self.history.len()
            && self.terrain_stroke.as_ref().is_none_or(Stroke::is_empty)
    }

    pub fn has_terrain_stroke(&self) -> bool {
        self.terrain_stroke.is_some()
    }

    pub fn begin_terrain_stroke(&mut self, cell: [i32; 2], tile: Option<u16>) {
        self.finish_terrain_stroke();
        if tile.is_none_or(|tile| {
            self.document
                .scene
                .terrain
                .palette
                .get(usize::from(tile))
                .is_some()
        }) {
            self.terrain_stroke = Some(Stroke::new(tile));
            self.paint_terrain_to(cell);
        }
    }

    pub fn paint_terrain_to(&mut self, cell: [i32; 2]) -> bool {
        self.terrain_stroke.as_mut().is_some_and(|stroke| {
            stroke.paint_to(
                cell,
                &mut self.document.scene.terrain,
                &self.saved_scene.terrain,
                &mut self.dirty_tiles,
            )
        })
    }

    pub fn finish_terrain_stroke(&mut self) {
        if let Some(stroke) = self
            .terrain_stroke
            .take()
            .filter(|stroke| !stroke.is_empty())
        {
            self.record_edit(SceneEdit::Terrain(stroke));
        }
    }

    pub fn cancel_terrain_stroke(&mut self) {
        if let Some(stroke) = self.terrain_stroke.take() {
            stroke.apply(
                &mut self.document.scene.terrain,
                &self.saved_scene.terrain,
                &mut self.dirty_tiles,
                false,
            );
        }
    }

    pub fn apply(&mut self, action: Action) -> Result<Option<String>, Box<dyn Error>> {
        self.finish_terrain_stroke();
        match action {
            Action::Select(id) => {
                self.selected_id = id.filter(|id| self.document.scene.object(id).is_some());
                Ok(None)
            }
            Action::Edit { field, text } => self.edit_selected(|object| field.edit(object, &text)),
            Action::SetRenderLayer(layer) => self.edit_selected(|object| {
                object.set_render_layer(&layer)?;
                Ok(())
            }),
            Action::AddHitbox => self.edit_selected(|object| {
                if !object.components.contains_key(BOX_COLLIDER_2D_COMPONENT) {
                    let size = object
                        .component::<Shape2D>(SHAPE_2D_COMPONENT)?
                        .map_or([1.0; 2], |shape| shape.size);
                    let collider = BoxCollider2D { size, solid: false };
                    object.components.insert(
                        BOX_COLLIDER_2D_COMPONENT.into(),
                        serde_json::to_value(collider)?,
                    );
                }
                Ok(())
            }),
            Action::SetSolid(solid) => self.edit_selected(|object| {
                let collider = object
                    .components
                    .get_mut(BOX_COLLIDER_2D_COMPONENT)
                    .ok_or("Add a hitbox before setting it solid.")?;
                if collider
                    .get("solid")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    != solid
                {
                    collider["solid"] = Value::Bool(solid);
                }
                Ok(())
            }),
            Action::AttachScript(file) => {
                let project = self.project.clone();
                self.edit_selected(|object| {
                    let script = ScriptAttachment::from_file(&project, file.trim())?;
                    if ScriptAttachment::on(object)?
                        .iter()
                        .any(|attached| attached.refers_to(&script.file))
                    {
                        return Err(
                            "This script is already attached to the selected object.".into()
                        );
                    }
                    object
                        .components
                        .entry(SCRIPT_COMPONENT.into())
                        .or_insert_with(|| Value::Array(Vec::new()))
                        .as_array_mut()
                        .ok_or("The object's script attachments must be a list.")?
                        .push(serde_json::to_value(script)?);
                    Ok(())
                })?;
                Ok(Some("Script attached. Start Play to run it.".into()))
            }
            Action::RemoveScript(index) => {
                self.edit_selected(|object| {
                    let entries = object
                        .components
                        .get_mut(SCRIPT_COMPONENT)
                        .and_then(Value::as_array_mut)
                        .filter(|entries| index < entries.len())
                        .ok_or("The script attachment no longer exists.")?;
                    entries.remove(index);
                    if entries.is_empty() {
                        object.components.remove(SCRIPT_COMPONENT);
                    }
                    Ok(())
                })?;
                Ok(Some("Script detached.".into()))
            }
            Action::SetScriptProperty {
                attachment,
                name,
                text,
            } => {
                let project = self.project.clone();
                self.edit_selected(|object| {
                    let mut scripts = ScriptAttachment::on(object)?;
                    let script = scripts
                        .get_mut(attachment)
                        .ok_or("The script attachment no longer exists.")?;
                    if let Some(text) = text {
                        let schema = script.schema(&project)?;
                        let property = schema
                            .get(&name)
                            .ok_or("The script no longer declares this property.")?;
                        let value = property.parse_text(&name, &text)?;
                        if script.properties.get(&name) == Some(&value) {
                            return Ok(());
                        }
                        script.properties.insert(name, value);
                    } else if script.properties.remove(&name).is_none() {
                        return Ok(());
                    }
                    let entry = object
                        .components
                        .get_mut(SCRIPT_COMPONENT)
                        .and_then(|entries| entries.get_mut(attachment))
                        .ok_or("The script attachment no longer exists.")?;
                    *entry = serde_json::to_value(script)?;
                    Ok(())
                })
            }
            Action::CreateObject(position) => {
                let scene = &self.document.scene;
                let id = next_id("object", |id| scene.object(id).is_some());
                let shape = Shape2D {
                    kind: ShapeKind::Rectangle,
                    size: [1.4, 1.4],
                    color: [121, 172, 162],
                };
                let object = SceneObject {
                    id,
                    name: "New Object".into(),
                    parent: None,
                    transform: Transform2D {
                        position,
                        ..Transform2D::default()
                    },
                    components: [(SHAPE_2D_COMPONENT.into(), serde_json::to_value(shape)?)].into(),
                };
                self.add_objects(object.id.clone(), vec![object], None)?;
                Ok(None)
            }
            Action::CreateDoorway(position) => {
                let collider = BoxCollider2D {
                    size: [1.0, 2.0],
                    solid: false,
                };
                self.add_room_object(
                    "doorway",
                    "Doorway",
                    position,
                    [
                        (
                            DOORWAY_2D_COMPONENT.into(),
                            serde_json::to_value(Doorway2D::default())?,
                        ),
                        (
                            BOX_COLLIDER_2D_COMPONENT.into(),
                            serde_json::to_value(collider)?,
                        ),
                    ]
                    .into(),
                )?;
                Ok(None)
            }
            Action::CreateArrival(position) => {
                self.add_room_object(
                    "arrival",
                    "Arrival",
                    position,
                    [(
                        ARRIVAL_2D_COMPONENT.into(),
                        serde_json::to_value(Arrival2D::default())?,
                    )]
                    .into(),
                )?;
                Ok(None)
            }
            Action::LinkDoorway(destination) => self.edit_selected(|object| {
                let door = object
                    .components
                    .get_mut(DOORWAY_2D_COMPONENT)
                    .ok_or("Select a doorway first.")?;
                *door = serde_json::to_value(Doorway2D { destination })?;
                Ok(())
            }),
            Action::PlacePrefab { prefab, position } => {
                use ginkgo_game::play::PLAYER_SPAWN;

                let scene = &self.document.scene;
                let prefab_spawns = prefab
                    .objects()
                    .iter()
                    .filter(|object| object.components.contains_key(PLAYER_SPAWN))
                    .count();
                if prefab_spawns > 0
                    && prefab_spawns
                        + scene
                            .objects
                            .iter()
                            .filter(|object| object.components.contains_key(PLAYER_SPAWN))
                            .count()
                        > 1
                {
                    return Err("This room can have only one Player Spawn.".into());
                }
                let PrefabPlacement {
                    root,
                    objects,
                    render_layers,
                } = prefab.place(scene, position, ginkgo_game::PREFAB_REFERENCES)?;
                let layers = (render_layers != scene.render_layers).then_some(render_layers);
                self.add_objects(root, objects, layers)?;
                Ok(Some(format!("Placed {}.", prefab.name())))
            }
            Action::CreateLayer(text) => {
                let name = authored_name(&text)?;
                let layers = &self.document.scene.render_layers;
                let anchor = self
                    .selected()
                    .map(SceneObject::render_layer)
                    .transpose()?
                    .map(|placement| placement.layer);
                let anchor = anchor.as_deref().unwrap_or(GAMEPLAY_LAYER);
                let index = layers
                    .iter()
                    .position(|layer| layer.id == anchor)
                    .expect("validated layer ID")
                    + 1;
                let id = next_id("layer", |id| layers.iter().any(|layer| layer.id == id));
                self.commit(SceneEdit::AddLayer {
                    layer: RenderLayerDefinition {
                        id,
                        name: name.to_owned(),
                    },
                    index,
                })?;
                Ok(Some(format!("Added {name}. Choose it from Render Layer.")))
            }
            Action::SetTile { index, tile } => {
                let mut after = self.document.scene.terrain.clone();
                let previous = after.palette.get_mut(index).ok_or("Select a tile first.")?;
                if *previous == tile {
                    return Ok(None);
                }
                tile.validate()?;
                if let Some(sprite) = &tile.sprite {
                    let source = (sprite.path.as_str(), sprite.region);
                    if previous
                        .sprite
                        .as_ref()
                        .map(|old| (old.path.as_str(), old.region))
                        != Some(source)
                    {
                        let texture = self.require_tile_texture(&sprite.path)?;
                        if sprite
                            .region
                            .is_some_and(|region| !region.fits(texture.size()))
                        {
                            return Err("The sprite region must fit inside the PNG.".into());
                        }
                    }
                }
                *previous = tile;
                self.commit_palette(after)?;
                Ok(None)
            }
            Action::AddTile { copy } => {
                let mut after = self.document.scene.terrain.clone();
                if after.palette.len() > usize::from(u16::MAX) {
                    return Err("This room's tile palette is full.".into());
                }
                let tile = if let Some(index) = copy {
                    let mut tile = after
                        .palette
                        .get(index)
                        .ok_or("Select a tile first.")?
                        .clone();
                    tile.name.push_str(" Copy");
                    tile
                } else {
                    Tile {
                        name: "New Tile".into(),
                        color: [75, 114, 93],
                        solid: false,
                        transparent: false,
                        sprite: None,
                    }
                };
                after.palette.push(tile);
                self.commit_palette(after)?;
                Ok(None)
            }
            Action::DeleteTile(index) => {
                let mut after = self.document.scene.terrain.clone();
                if after.palette.len() == 1 || index >= after.palette.len() {
                    return Err("Keep at least one tile in the palette.".into());
                }
                after.palette.remove(index);
                if after
                    .cells
                    .iter()
                    .any(|(_, &entry)| usize::from(entry) >= index)
                {
                    let mut remapped = TileGrid::default();
                    for (cell, &tile) in after.cells.iter() {
                        match usize::from(tile).cmp(&index) {
                            std::cmp::Ordering::Less => remapped.set(cell, Some(tile)),
                            std::cmp::Ordering::Greater => remapped.set(cell, Some(tile - 1)),
                            std::cmp::Ordering::Equal => None,
                        };
                    }
                    after.cells = Arc::new(remapped);
                }
                self.commit_palette(after)?;
                Ok(None)
            }
            Action::Undo => {
                let Some(index) = self.applied_edits.checked_sub(1) else {
                    return Ok(None);
                };
                let edit = &self.history[index];
                edit.apply(
                    &mut self.document,
                    &self.saved_scene,
                    &mut self.dirty_tiles,
                    false,
                )?;
                edit.select(&mut self.selected_id, false);
                self.applied_edits = index;
                if matches!(edit, SceneEdit::Palette { .. }) {
                    self.load_terrain_images();
                }
                Ok(Some("Undid the last edit.".into()))
            }
            Action::Redo => {
                let Some(edit) = self.history.get(self.applied_edits) else {
                    return Ok(None);
                };
                edit.apply(
                    &mut self.document,
                    &self.saved_scene,
                    &mut self.dirty_tiles,
                    true,
                )?;
                edit.select(&mut self.selected_id, true);
                self.applied_edits += 1;
                if matches!(edit, SceneEdit::Palette { .. }) {
                    self.load_terrain_images();
                }
                Ok(Some("Redid the last edit.".into()))
            }
            Action::Save => {
                if Scene::load(&self.path)? != self.saved_scene {
                    return Err(
                        "The scene changed on disk. Use Save Copy to keep your edits.".into(),
                    );
                }
                self.document.scene.save(&self.path)?;
                self.saved_scene = self.document.scene.clone();
                self.dirty_tiles = 0;
                Ok(Some(format!("Saved {}.", file_name(&self.path))))
            }
            Action::SaveCopy => {
                self.path = save_copy(&self.document.scene, &self.base_path)?;
                self.saved_scene = self.document.scene.clone();
                self.dirty_tiles = 0;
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
                self.refresh_terrain_textures();
                Ok(Some(format!("Reopened {}.", file_name(&self.path))))
            }
        }
    }

    fn edit_selected(
        &mut self,
        edit: impl FnOnce(&mut SceneObject) -> Result<(), Box<dyn Error>>,
    ) -> Result<Option<String>, Box<dyn Error>> {
        let previous = self
            .selected()
            .ok_or("Select an object before editing.")?
            .clone();
        let mut updated = previous.clone();
        edit(&mut updated)?;
        if updated != previous {
            self.commit(SceneEdit::Object {
                before: previous,
                after: updated,
            })?;
        }
        Ok(None)
    }

    fn commit(&mut self, edit: SceneEdit) -> Result<(), SceneError> {
        edit.apply(
            &mut self.document,
            &self.saved_scene,
            &mut self.dirty_tiles,
            true,
        )?;
        edit.select(&mut self.selected_id, true);
        self.record_edit(edit);
        Ok(())
    }

    fn add_objects(
        &mut self,
        root: String,
        objects: Vec<SceneObject>,
        layers: Option<Vec<RenderLayerDefinition>>,
    ) -> Result<(), SceneError> {
        let scene = &self.document.scene;
        self.commit(SceneEdit::AddObjects {
            objects,
            index: scene.objects.len(),
            root,
            layers: layers.map(|after| [scene.render_layers.clone(), after]),
            previous_selection: self.selected_id.clone(),
        })
    }

    fn add_room_object(
        &mut self,
        prefix: &str,
        name: &str,
        position: [f32; 2],
        components: std::collections::BTreeMap<String, Value>,
    ) -> Result<(), SceneError> {
        let id = next_id(prefix, |id| self.document.scene.object(id).is_some());
        let number = id
            .strip_prefix(prefix)
            .and_then(|suffix| suffix.strip_prefix('-'))
            .unwrap_or("1");
        let object = SceneObject {
            id: id.clone(),
            name: format!("{name} {number}"),
            parent: None,
            transform: Transform2D {
                position,
                ..Transform2D::default()
            },
            components,
        };
        self.add_objects(id, vec![object], None)
    }

    fn record_edit(&mut self, edit: SceneEdit) {
        self.history.truncate(self.applied_edits);
        self.history.push(edit);
        self.applied_edits = self.history.len();
    }

    fn commit_palette(&mut self, after: Terrain) -> Result<(), SceneError> {
        let before = &self.document.scene.terrain;
        let remapped = (!Arc::ptr_eq(&before.cells, &after.cells))
            .then(|| [Arc::clone(&before.cells), after.cells]);
        self.commit(SceneEdit::Palette {
            before: before.palette.clone(),
            after: after.palette,
            remapped,
        })?;
        self.load_terrain_images();
        Ok(())
    }
}

fn different_cells(current: &Terrain, saved: &Terrain) -> usize {
    if Arc::ptr_eq(&current.cells, &saved.cells) {
        return 0;
    }
    let changed_or_added = current
        .cells
        .iter()
        .filter(|(cell, tile)| saved.cells.get(*cell) != Some(*tile))
        .count();
    let removed = saved
        .cells
        .iter()
        .filter(|(cell, _)| current.cells.get(*cell).is_none())
        .count();
    changed_or_added + removed
}

fn authored_name(text: &str) -> Result<&str, Box<dyn Error>> {
    let name = text.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err("Enter a name on one line.".into());
    }
    Ok(name)
}

fn next_id(prefix: &str, mut exists: impl FnMut(&str) -> bool) -> String {
    (1..)
        .map(|index: u64| format!("{prefix}-{index}"))
        .find(|id| !exists(id))
        .expect("space for another scene ID")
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
