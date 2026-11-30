use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::SceneError;

/// Terrain is made from one-world-unit cells on a world-aligned grid.
pub const MAX_TERRAIN_COORD: i32 = 65_535;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Terrain {
    pub palette: Vec<Tile>,
    pub cells: Arc<TileGrid<u16>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tile {
    pub name: String,
    pub color: [u8; 3],
    #[serde(default, skip_serializing_if = "is_false")]
    pub solid: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub transparent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite: Option<TileSprite>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileSprite {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<SpriteRegion>,
    #[serde(default = "white", skip_serializing_if = "is_white")]
    pub tint: [u8; 3],
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_x: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_y: bool,
    /// Clockwise quarter turns after flipping in sprite space.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub quarter_turns: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteRegion {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl SpriteRegion {
    pub fn fits(self, [width, height]: [usize; 2]) -> bool {
        self.width > 0
            && self.height > 0
            && u64::from(self.x) + u64::from(self.width) <= width as u64
            && u64::from(self.y) + u64::from(self.height) <= height as u64
    }
}

impl TileSprite {
    pub fn new(path: String) -> Self {
        Self {
            path,
            region: None,
            tint: white(),
            flip_x: false,
            flip_y: false,
            quarter_turns: 0,
        }
    }

    pub fn is_valid_path(path: &str) -> bool {
        path.to_ascii_lowercase().ends_with(".png")
            && !path
                .chars()
                .any(|c| c.is_control() || matches!(c, ':' | '\\'))
            && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
    }
}

impl Tile {
    pub fn validate(&self) -> Result<(), SceneError> {
        if self.name.trim().is_empty() || self.name.chars().any(char::is_control) {
            return Err(SceneError::Invalid(
                "Each terrain tile needs a name on one line.".into(),
            ));
        }
        if let Some(sprite) = &self.sprite {
            if !TileSprite::is_valid_path(&sprite.path) {
                return Err(SceneError::Invalid(
                    "Tile sprites need a project-relative PNG path.".into(),
                ));
            }
            if sprite.quarter_turns > 3 {
                return Err(SceneError::Invalid(
                    "Tile sprite rotation must be 0 to 3 quarter turns.".into(),
                ));
            }
            if sprite
                .region
                .is_some_and(|region| region.width == 0 || region.height == 0)
            {
                return Err(SceneError::Invalid(
                    "A tile sprite region needs a positive width and height.".into(),
                ));
            }
        }
        Ok(())
    }
}

fn white() -> [u8; 3] {
    [255; 3]
}
fn is_white(value: &[u8; 3]) -> bool {
    *value == white()
}
fn is_zero(value: &u8) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Default for Terrain {
    fn default() -> Self {
        let palette = [
            ("Moss", [41, 77, 59], false),
            ("Mud", [88, 70, 50], false),
            ("Reeds", [71, 103, 66], false),
            ("Deep Water", [26, 59, 78], true),
            ("Stone", [88, 102, 106], true),
        ]
        .into_iter()
        .map(|(name, color, solid)| Tile {
            name: name.into(),
            color,
            solid,
            transparent: false,
            sprite: None,
        })
        .collect();
        Self {
            palette,
            cells: Arc::default(),
        }
    }
}

impl Terrain {
    pub(crate) fn is_default(&self) -> bool {
        self.cells.is_empty() && self.palette == Self::default().palette
    }

    pub fn set(&mut self, cell: [i32; 2], tile: Option<u16>) -> Option<u16> {
        if self.cells.get(cell).copied() == tile {
            return tile;
        }
        Arc::make_mut(&mut self.cells).set(cell, tile)
    }

    pub(crate) fn validate(&self) -> Result<(), SceneError> {
        if self.palette.is_empty() || self.palette.len() > usize::from(u16::MAX) + 1 {
            return Err(SceneError::Invalid(
                "Terrain needs between 1 and 65,536 tile definitions.".into(),
            ));
        }
        for tile in &self.palette {
            tile.validate()?;
        }
        for (cell, tile) in self.cells.iter() {
            if cell
                .into_iter()
                .any(|axis| axis.unsigned_abs() > MAX_TERRAIN_COORD as u32)
                || usize::from(*tile) >= self.palette.len()
            {
                return Err(SceneError::Invalid(format!(
                    "Invalid terrain cell ({}, {}) with palette index {tile}.",
                    cell[0], cell[1]
                )));
            }
        }
        Ok(())
    }
}

/// Sparse rows with ordered columns, so rectangle queries visit only relevant cells.
/// JSON stores row keys first, followed by the occupied column keys in each row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TileGrid<T>(BTreeMap<i32, BTreeMap<i32, T>>);

impl<T> Default for TileGrid<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<T> TileGrid<T> {
    pub fn get(&self, [x, y]: [i32; 2]) -> Option<&T> {
        self.0.get(&y)?.get(&x)
    }

    pub fn set(&mut self, [x, y]: [i32; 2], value: Option<T>) -> Option<T> {
        if let Some(value) = value {
            return self.0.entry(y).or_default().insert(x, value);
        }
        let row = self.0.get_mut(&y)?;
        let previous = row.remove(&x);
        if row.is_empty() {
            self.0.remove(&y);
        }
        previous
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.values().map(BTreeMap::len).sum()
    }

    pub fn iter(&self) -> impl Iterator<Item = ([i32; 2], &T)> {
        self.0
            .iter()
            .flat_map(|(&y, row)| row.iter().map(move |(&x, value)| ([x, y], value)))
    }

    pub fn in_bounds(&self, bounds: CellBounds) -> impl Iterator<Item = ([i32; 2], &T)> + Clone {
        let [left, top] = bounds.min;
        let [right, bottom] = bounds.max;
        self.0.range(top..=bottom).flat_map(move |(&y, row)| {
            row.range(left..=right)
                .map(move |(&x, value)| ([x, y], value))
        })
    }
}

#[derive(Clone, Copy)]
pub struct CellBounds {
    min: [i32; 2],
    max: [i32; 2],
}

impl CellBounds {
    /// Includes every cell that touches the closed world rectangle.
    pub fn covering(min: [f64; 2], max: [f64; 2]) -> Option<Self> {
        let limit = f64::from(MAX_TERRAIN_COORD);
        if !min.into_iter().zip(max).all(|(low, high)| {
            low.is_finite()
                && high.is_finite()
                && low <= high
                && low <= limit + 1.0
                && high >= -limit
        }) {
            return None;
        }
        Some(Self {
            min: min.map(|side| (side.ceil() - 1.0).clamp(-limit, limit) as i32),
            max: max.map(|side| side.floor().clamp(-limit, limit) as i32),
        })
    }
}

pub fn world_cell(point: [f64; 2]) -> Option<[i32; 2]> {
    let cell = point.map(f64::floor);
    let limit = f64::from(MAX_TERRAIN_COORD);
    cell.into_iter()
        .all(|axis| (-limit..=limit).contains(&axis))
        .then(|| cell.map(|axis| axis as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scene;

    #[test]
    fn terrain_round_trips_and_rejects_dangling_palette_indices() {
        let mut scene = Scene::new("Painted room");
        scene.terrain.set([-2, -1], Some(2));
        scene.terrain.set([3, 7], Some(4));
        let json = serde_json::to_string(&scene).unwrap();
        let mut restored = Scene::from_json(&json).unwrap();
        assert_eq!(scene, restored);
        assert_eq!(restored.terrain.cells.get([-2, -1]), Some(&2));
        restored.terrain.set([0, 0], Some(99));
        assert!(restored.validate().is_err());
        restored.terrain.set([0, 0], None);
        restored.terrain.set([i32::MIN, i32::MAX], Some(0));
        assert!(restored.validate().is_err());
    }

    #[test]
    fn a_world_rectangle_queries_nearby_cells_on_both_sides_of_zero() {
        let mut grid = TileGrid::default();
        for cell in [
            [-200, -200],
            [-3, 0],
            [-2, -1],
            [-1, 0],
            [0, 0],
            [0, 1],
            [200, 200],
        ] {
            grid.set(cell, Some(()));
        }
        let area = CellBounds::covering([-1.0, -0.5], [0.25, 1.0]).unwrap();
        let found: Vec<_> = grid.in_bounds(area).map(|(cell, ())| cell).collect();
        assert_eq!(found, [[-2, -1], [-1, 0], [0, 0], [0, 1]]);
        assert_eq!(world_cell([-0.01, -1.1]), Some([-1, -2]));
        assert_eq!(world_cell([f64::INFINITY, 1.0]), None);
    }

    #[test]
    fn tile_sprite_options_round_trip_and_validate_while_older_tiles_keep_their_color() {
        let mut scene = Scene::from_json(
            r#"{
            "format_version": 1, "name": "Legacy", "objects": [],
            "terrain": {"palette": [{"name": "Floor", "color": [9, 17, 23]}]}
        }"#,
        )
        .unwrap();
        let tile = &mut scene.terrain.palette[0];
        assert!(!tile.transparent);
        assert!(tile.sprite.is_none());
        tile.transparent = true;
        let mut sprite = TileSprite::new("assets/tiles/floor.png".into());
        sprite.region = Some(SpriteRegion {
            x: 12,
            y: 7,
            width: 3,
            height: 4,
        });
        sprite.flip_y = true;
        sprite.quarter_turns = 2;
        sprite.tint = [120, 55, 255];
        tile.sprite = Some(sprite);
        assert_eq!(
            Scene::from_json(&serde_json::to_string(&scene).unwrap()).unwrap(),
            scene
        );

        scene.terrain.palette[0].sprite.as_mut().unwrap().path = "../floor.png".into();
        assert!(scene.validate().is_err());
        scene.terrain.palette[0].sprite.as_mut().unwrap().path = "assets/floor.png".into();
        scene.terrain.palette[0]
            .sprite
            .as_mut()
            .unwrap()
            .region
            .as_mut()
            .unwrap()
            .height = 0;
        assert!(scene.validate().is_err());
    }
}
