use engine_scene::Terrain;

pub struct Stroke {
    tile: Option<u16>,
    last: Option<[i32; 2]>,
    changes: Vec<CellChange>,
}

struct CellChange {
    cell: [i32; 2],
    before: Option<u16>,
}

impl Stroke {
    pub fn new(tile: Option<u16>) -> Self {
        Self {
            tile,
            last: None,
            changes: Vec::new(),
        }
    }

    pub fn paint_to(
        &mut self,
        end: [i32; 2],
        terrain: &mut Terrain,
        saved: &Terrain,
        dirty_cells: &mut usize,
    ) -> bool {
        let start = self.last.replace(end).unwrap_or(end);
        let count = self.changes.len();
        line(start, end, |cell| {
            let before = terrain.cells.get(cell).copied();
            if before != self.tile {
                write_tile(terrain, saved, dirty_cells, cell, self.tile);
                self.changes.push(CellChange { cell, before });
            }
        });
        count != self.changes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn apply(
        &self,
        terrain: &mut Terrain,
        saved: &Terrain,
        dirty_cells: &mut usize,
        forward: bool,
    ) {
        for change in &self.changes {
            let tile = if forward { self.tile } else { change.before };
            write_tile(terrain, saved, dirty_cells, change.cell, tile);
        }
    }
}

fn write_tile(
    terrain: &mut Terrain,
    saved: &Terrain,
    dirty_cells: &mut usize,
    cell: [i32; 2],
    tile: Option<u16>,
) {
    let previous = terrain.set(cell, tile);
    let saved = saved.cells.get(cell).copied();
    *dirty_cells -= usize::from(previous != saved);
    *dirty_cells += usize::from(tile != saved);
}

// Fill gaps between input events so fast drags paint a continuous trail.
fn line([mut x, mut y]: [i32; 2], [end_x, end_y]: [i32; 2], mut visit: impl FnMut([i32; 2])) {
    let dx = (end_x - x).abs();
    let dy = -(end_y - y).abs();
    let step_x = (end_x - x).signum();
    let step_y = (end_y - y).signum();
    let mut error = dx + dy;
    loop {
        visit([x, y]);
        if x == end_x && y == end_y {
            return;
        }
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += step_x;
        }
        if twice <= dx {
            error += dx;
            y += step_y;
        }
    }
}
