use engine_2d::{Aabb, CameraProjection};

use crate::document::{Document, PlacedShape, RoomGuide};
use crate::prefabs::PlacementPreview;

use super::Mode;
use super::ui::{Canvas, Theme};

pub fn draw(
    canvas: &mut Canvas<'_>,
    document: &Document,
    mode: Mode,
    projection: Option<CameraProjection>,
    selected_id: Option<&str>,
    scale: i32,
    theme: &Theme,
) {
    canvas.fill(theme.viewport);
    let Some(projection) = projection else {
        canvas.text(
            20 * scale,
            24 * scale,
            "No usable game camera",
            scale,
            theme.muted,
        );
        return;
    };

    super::terrain::draw_map(
        canvas,
        projection,
        &document.scene.terrain,
        &document.terrain_images,
    );
    if mode == Mode::Scene {
        draw_grid(canvas, projection, theme);
    }
    let mut selection_bounds = None;
    for shape in &document.shapes {
        let bounds = draw_shape(canvas, projection, shape);
        let object = &document.scene.objects[shape.object_index];
        if mode == Mode::Scene && selected_id == Some(object.id.as_str()) {
            selection_bounds = bounds;
        }
    }
    if let Some([left, top, right, bottom]) = selection_bounds {
        canvas.outline(
            left - 3,
            top - 3,
            right - left + 6,
            bottom - top + 6,
            theme.accent,
        );
    }
    if mode == Mode::Scene {
        if let Some(bounds) = selected_id.and_then(|id| document.collider(id)) {
            draw_bounds(canvas, projection, bounds, scale, theme.accent);
        }
        for (object, guide) in document.room_guides() {
            let ink = if selected_id == Some(object.id.as_str()) {
                theme.accent
            } else {
                theme.success
            };
            match guide {
                RoomGuide::Doorway(bounds) => draw_bounds(canvas, projection, bounds, scale, ink),
                RoomGuide::Arrival(world) => {
                    let [x, y] = projection.world_to_screen(world);
                    let r = f64::from(5 * scale);
                    let corners = [[x, y - r], [x + r, y], [x, y + r], [x - r, y]];
                    for (a, b) in corners.into_iter().zip(corners.into_iter().cycle().skip(1)) {
                        canvas.line(a, b, scale, ink);
                    }
                }
            }
        }
    }
}

pub(super) fn draw_bounds(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    bounds: Aabb,
    thickness: i32,
    color: u32,
) {
    let corners = bounds
        .corners()
        .map(|point| projection.world_to_screen(point.map(f64::from)));
    for (start, end) in corners.into_iter().zip(corners.into_iter().cycle().skip(1)) {
        canvas.line(start, end, thickness, color);
    }
}

pub(super) fn draw_placement(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    preview: PlacementPreview<'_>,
    scale: i32,
    theme: &Theme,
) {
    let Some(position) = preview.position.map(|position| position.map(f64::from)) else {
        return;
    };
    for bounds in preview.bounds {
        let corners = bounds.corners().map(|[x, y]| {
            projection.world_to_screen([position[0] + f64::from(x), position[1] + f64::from(y)])
        });
        for (start, end) in corners.into_iter().zip(corners.into_iter().cycle().skip(1)) {
            canvas.line(start, end, scale, theme.success);
        }
    }
    let [x, y] = projection.world_to_screen(position);
    let radius = f64::from(6 * scale);
    canvas.line([x - radius, y], [x + radius, y], scale, theme.accent);
    canvas.line([x, y - radius], [x, y + radius], scale, theme.accent);
}

fn draw_grid(canvas: &mut Canvas<'_>, projection: CameraProjection, theme: &Theme) {
    // The free scene camera is axis-aligned.
    let min = projection.screen_to_world([0.0; 2]);
    let max = projection.screen_to_world([f64::from(canvas.width), f64::from(canvas.height)]);
    let step = if max[0] - min[0] > f64::from(canvas.width) / 13.0 {
        5
    } else {
        1
    };
    let step_units = step as f64;
    let x_start = (min[0] / step_units).ceil() as i64;
    let x_end = (max[0] / step_units).floor() as i64;
    for column in x_start..=x_end {
        let grid_x = column.saturating_mul(step);
        let x = projection.world_to_screen([grid_x as f64, 0.0])[0].round() as i32;
        canvas.rect(x, 0, 1, canvas.height, grid_color(grid_x, theme));
    }
    let y_start = (min[1] / step_units).ceil() as i64;
    let y_end = (max[1] / step_units).floor() as i64;
    for row in y_start..=y_end {
        let grid_y = row.saturating_mul(step);
        let y = projection.world_to_screen([0.0, grid_y as f64])[1].round() as i32;
        canvas.rect(0, y, canvas.width, 1, grid_color(grid_y, theme));
    }
}

fn grid_color(line: i64, theme: &Theme) -> u32 {
    if line == 0 {
        theme.border
    } else if line % 5 == 0 {
        theme.major_grid
    } else {
        theme.grid
    }
}

fn draw_shape(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    object: &PlacedShape,
) -> Option<[i32; 4]> {
    if !object.is_visible() {
        return None;
    }
    let [half_width, half_height] = object.shape.size.map(|size| f64::from(size) * 0.5);
    let corners = [
        [-half_width, -half_height],
        [half_width, -half_height],
        [half_width, half_height],
        [-half_width, half_height],
    ];
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for local in corners {
        let world = object.local_to_world.transform_point(local);
        let screen = projection.world_to_screen(world);
        if !screen.into_iter().all(f64::is_finite) {
            return None;
        }
        for axis in 0..2 {
            min[axis] = min[axis].min(screen[axis]);
            max[axis] = max[axis].max(screen[axis]);
        }
    }
    let left = min[0].floor().clamp(0.0, f64::from(canvas.width)) as i32;
    let right = max[0].ceil().clamp(0.0, f64::from(canvas.width)) as i32;
    let top = min[1].floor().clamp(0.0, f64::from(canvas.height)) as i32;
    let bottom = max[1].ceil().clamp(0.0, f64::from(canvas.height)) as i32;
    if left >= right || top >= bottom {
        return None;
    }

    if let Some(texture) = object.texture.as_ref() {
        let screen_to_uv = object
            .world_to_uv()?
            .compose(projection.screen_to_world_transform());
        for y in top..bottom {
            for x in left..right {
                let point = [f64::from(x) + 0.5, f64::from(y) + 0.5];
                if let Some(texel) = texture.sample(screen_to_uv.transform_point(point)) {
                    canvas.blend_pixel(x, y, texel);
                }
            }
        }
        return Some([left, top, right, bottom]);
    }

    let [red, green, blue] = object.shape.color.map(u32::from);
    let color = red << 16 | green << 8 | blue;
    for y in top..bottom {
        for x in left..right {
            let world = projection.screen_to_world([f64::from(x) + 0.5, f64::from(y) + 0.5]);
            if object.contains_shape(world) {
                canvas.pixel(x, y, color);
            }
        }
    }
    Some([left, top, right, bottom])
}
