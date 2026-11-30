use engine_scene::{
    ARRIVAL_2D_COMPONENT, DOORWAY_2D_COMPONENT, Doorway2D, RoomDestination, SceneObject,
};

use crate::editor::Field;

use super::inspector::{Draft, DraftTarget, draw_field};
use super::ui::{Canvas, Rect, Theme, button, scrollbar};

const FIRST_ROW: i32 = 68;
const ROW_HEIGHT: i32 = 26;

pub enum Panel {
    Properties,
    Rooms {
        paths: Vec<String>,
        offset: usize,
    },
    Arrivals {
        destination: RoomDestination,
        markers: Vec<Marker>,
        offset: usize,
    },
}

pub struct Marker {
    pub name: String,
    pub id: Option<String>,
}

pub enum Command {
    Back,
    AddDoor,
    AddArrival,
    Edit(Field),
    Rooms,
    Arrivals,
    Unlink,
    Select(usize),
}

pub fn is_route_object(object: &SceneObject) -> bool {
    object.components.contains_key(DOORWAY_2D_COMPONENT)
        || object.components.contains_key(ARRIVAL_2D_COMPONENT)
}

pub fn doorway(object: &SceneObject) -> Option<Doorway2D> {
    object.component(DOORWAY_2D_COMPONENT).ok().flatten()
}

impl Panel {
    pub fn hit(
        &self,
        bounds: Rect,
        scale: i32,
        point: [f64; 2],
        selection: Option<&SceneObject>,
    ) -> Option<Command> {
        let local = bounds.local(point)?;
        if back(bounds.width, scale).local(local).is_some() {
            return Some(Command::Back);
        }
        if let Some((count, offset)) = self.list() {
            let visible = visible(bounds.height, scale);
            let offset = offset.min(count.saturating_sub(visible));
            return (0..visible)
                .find(|&index| row(bounds.width, scale, index).local(local).is_some())
                .map(|index| index + offset)
                .filter(|&index| index < count)
                .map(Command::Select);
        }
        let controls = Properties::new(bounds.width, scale);
        if controls.add_door.local(local).is_some() {
            return Some(Command::AddDoor);
        }
        if controls.add_arrival.local(local).is_some() {
            return Some(Command::AddArrival);
        }
        let object = selection.filter(|object| is_route_object(object))?;
        if let Some(door) = doorway(object) {
            if controls.room.local(local).is_some() {
                return Some(Command::Rooms);
            }
            if door.destination.is_some() {
                if controls.arrival.local(local).is_some() {
                    return Some(Command::Arrivals);
                }
                if controls.clear.local(local).is_some() {
                    return Some(Command::Unlink);
                }
            }
        }
        controls
            .fields(object)
            .find_map(|(rect, _, field)| rect.local(local).map(|_| Command::Edit(field)))
    }

    pub fn scroll(&mut self, height: i32, scale: i32, delta: isize) {
        let (count, offset) = match self {
            Self::Properties => return,
            Self::Rooms { paths, offset } => (paths.len(), offset),
            Self::Arrivals {
                markers, offset, ..
            } => (markers.len(), offset),
        };
        let limit = count.saturating_sub(visible(height, scale));
        *offset = (*offset).min(limit).saturating_add_signed(delta).min(limit);
    }

    fn list(&self) -> Option<(usize, usize)> {
        match self {
            Self::Properties => None,
            Self::Rooms { paths, offset } => Some((paths.len(), *offset)),
            Self::Arrivals {
                markers, offset, ..
            } => Some((markers.len(), *offset)),
        }
    }

    pub(super) fn draw(
        &self,
        canvas: &mut Canvas<'_>,
        selection: Option<&SceneObject>,
        draft: Option<&Draft>,
        scale: i32,
        theme: &Theme,
    ) {
        canvas.fill(theme.panel);
        canvas.rect(0, 0, 1, canvas.height, theme.border);
        let title = match self {
            Self::Properties => "DOORWAYS",
            Self::Rooms { .. } => "DESTINATION",
            Self::Arrivals { .. } => "ARRIVAL",
        };
        canvas.text(14 * scale, 17 * scale, title, scale, theme.accent);
        button(
            canvas,
            back(canvas.width, scale),
            if matches!(self, Self::Properties) {
                "Close"
            } else {
                "Back"
            },
            scale,
            theme.ink,
            theme,
        );
        if let Some((count, offset)) = self.list() {
            let visible = visible(canvas.height, scale);
            let offset = offset.min(count.saturating_sub(visible));
            let label = if matches!(self, Self::Rooms { .. }) {
                "Choose a saved room"
            } else {
                "Choose where to arrive"
            };
            canvas.text(14 * scale, 49 * scale, label, scale, theme.muted);
            for index in 0..visible.min(count.saturating_sub(offset)) {
                let item = match self {
                    Self::Properties => unreachable!("list mode"),
                    Self::Rooms { paths, .. } => paths[index + offset]
                        .strip_prefix("scenes/")
                        .unwrap_or(&paths[index + offset]),
                    Self::Arrivals { markers, .. } => &markers[index + offset].name,
                };
                let rect = row(canvas.width, scale, index);
                canvas.rect(rect.x, rect.y, rect.width, rect.height, theme.surface);
                canvas.text(
                    rect.x + 5 * scale,
                    rect.y + 8 * scale,
                    item,
                    scale,
                    theme.ink,
                );
            }
            if count == 0 {
                canvas.text(14 * scale, 82 * scale, "No entries", scale, theme.muted);
            }
            scrollbar(
                canvas,
                Rect::new(
                    canvas.width - 6 * scale,
                    FIRST_ROW * scale,
                    2 * scale,
                    visible as i32 * ROW_HEIGHT * scale,
                ),
                offset,
                visible,
                count,
                theme,
            );
            return;
        }
        let controls = Properties::new(canvas.width, scale);
        button(canvas, controls.add_door, "+ Door", scale, theme.ink, theme);
        button(
            canvas,
            controls.add_arrival,
            "+ Arrival",
            scale,
            theme.ink,
            theme,
        );
        let Some(object) = selection.filter(|object| is_route_object(object)) else {
            canvas.text(
                14 * scale,
                82 * scale,
                "Select a doorway or",
                scale,
                theme.muted,
            );
            canvas.text(
                14 * scale,
                99 * scale,
                "an arrival marker.",
                scale,
                theme.muted,
            );
            return;
        };
        for (rect, label, field) in controls.fields(object) {
            if let Some(value) = field.value(object) {
                canvas.text(rect.x, rect.y - 11 * scale, label, scale, theme.muted);
                draw_field(
                    canvas,
                    rect,
                    &value,
                    draft.filter(|draft| draft.target == DraftTarget::Object(field)),
                    scale,
                    theme,
                );
            }
        }
        if let Some(door) = doorway(object) {
            let room = door
                .destination
                .as_ref()
                .map_or("Choose Room", |destination| {
                    destination
                        .scene
                        .rsplit('/')
                        .next()
                        .unwrap_or(&destination.scene)
                });
            let room = fit(
                room.strip_suffix(".scene.json").unwrap_or(room),
                controls.room.width,
                scale,
            );
            button(canvas, controls.room, &room, scale, theme.accent, theme);
            if let Some(destination) = door.destination {
                let label = destination
                    .arrival
                    .map_or("At Player Spawn".into(), |id| format!("At {id}"));
                let label = fit(&label, controls.arrival.width, scale);
                button(canvas, controls.arrival, &label, scale, theme.ink, theme);
                button(canvas, controls.clear, "Clear", scale, theme.muted, theme);
            }
        }
    }
}

fn fit(text: &str, width: i32, scale: i32) -> String {
    text.chars()
        .take(((width - 8 * scale) / (8 * scale)).max(0) as usize)
        .collect()
}

struct Properties {
    add_door: Rect,
    add_arrival: Rect,
    name: Rect,
    position: [Rect; 2],
    size: [Rect; 2],
    room: Rect,
    clear: Rect,
    arrival: Rect,
}

impl Properties {
    fn new(width: i32, scale: i32) -> Self {
        let content = width - 28 * scale;
        let at = |x, y, w, h| Rect::new(14 * scale + x, y * scale, w, h * scale);
        let pair = |y, h| {
            let half = (content - 6 * scale) / 2;
            [at(0, y, half, h), at(half + 6 * scale, y, half, h)]
        };
        let [add_door, add_arrival] = pair(38, 23);
        Self {
            add_door,
            add_arrival,
            name: at(0, 77, content, 26),
            position: pair(119, 24),
            size: pair(161, 24),
            room: at(0, 192, content - 54 * scale, 24),
            clear: at(content - 49 * scale, 192, 49 * scale, 24),
            arrival: at(0, 222, content, 24),
        }
    }

    fn fields(&self, object: &SceneObject) -> impl Iterator<Item = (Rect, &'static str, Field)> {
        let is_door = object.components.contains_key(DOORWAY_2D_COMPONENT);
        [
            (self.name, "Name", Field::Name),
            (self.position[0], "Position X", Field::PositionX),
            (self.position[1], "Position Y", Field::PositionY),
            (self.size[0], "Width", Field::ColliderWidth),
            (self.size[1], "Height", Field::ColliderHeight),
        ]
        .into_iter()
        .take(if is_door { 5 } else { 3 })
    }
}

fn back(width: i32, scale: i32) -> Rect {
    Rect::new(width - 71 * scale, 8 * scale, 57 * scale, 24 * scale)
}

fn visible(height: i32, scale: i32) -> usize {
    ((height / scale - FIRST_ROW) / ROW_HEIGHT).max(0) as usize
}

fn row(width: i32, scale: i32, index: usize) -> Rect {
    Rect::new(
        14 * scale,
        (FIRST_ROW + index as i32 * ROW_HEIGHT) * scale,
        width - 28 * scale,
        24 * scale,
    )
}
