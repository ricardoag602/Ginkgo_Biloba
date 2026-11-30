use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use engine_2d::Texture2D;
use engine_scene::TileSprite;

use crate::tile_image::TileImage;
use crate::workspace::resolve_asset;

pub struct Textures {
    root: PathBuf,
    entries: HashMap<String, Option<Rc<Texture2D>>>,
    warning: Option<String>,
}

impl Textures {
    pub fn new(root: &Path) -> io::Result<Self> {
        Ok(Self {
            root: fs::canonicalize(root)?,
            entries: HashMap::new(),
            warning: None,
        })
    }

    pub fn get(&mut self, reference: &str) -> Option<Rc<Texture2D>> {
        if let Some(texture) = self.entries.get(reference) {
            return texture.clone();
        }
        let texture = match self.load(reference) {
            Ok(texture) => Some(Rc::new(texture)),
            Err(error) => {
                eprintln!("Could not load texture {reference}. {error}");
                self.warning = Some(format!(
                    "Could not load texture {reference}. Showing a placeholder."
                ));
                None
            }
        };
        self.entries.insert(reference.to_owned(), texture.clone());
        texture
    }

    fn load(&self, reference: &str) -> io::Result<Texture2D> {
        Texture2D::decode_png(BufReader::new(File::open(resolve_asset(
            &self.root, reference, "png",
        )?)?))
    }

    pub fn require(&mut self, reference: &str) -> io::Result<Rc<Texture2D>> {
        if let Some(Some(texture)) = self.entries.get(reference) {
            return Ok(Rc::clone(texture));
        }
        let texture = Rc::new(self.load(reference)?);
        self.entries
            .insert(reference.to_owned(), Some(Rc::clone(&texture)));
        Ok(texture)
    }

    pub fn tile(&mut self, sprite: &TileSprite) -> Option<TileImage> {
        let texture = self.get(&sprite.path)?;
        let image = TileImage::new(sprite, texture);
        if image.is_none() {
            self.warning = Some(format!("Tile region exceeds the size of {}.", sprite.path));
        }
        image
    }

    pub fn take_warning(&mut self) -> Option<String> {
        self.warning.take()
    }
}
