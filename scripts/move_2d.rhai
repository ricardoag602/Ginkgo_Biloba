// Default settings that each object can override in its scene file.
fn properties() {
    #{
        move_speed: #{ kind: "number", "default": 4.0 },
        size: #{ kind: "vec2", "default": [1.3, 1.3] },
        layer: #{ kind: "integer", "default": 0 },
        texture: #{ kind: "texture", "default": "" },
        move_sound: #{ kind: "sound", "default": "" }
    }
}

fn start(properties) {
    let changes = #{ size: properties.size, layer: properties.layer };
    if properties.texture != "" {
        changes.texture = properties.texture;
    }
    changes
}

fn update(dt, input, properties) {
    let x = input.axis[0];
    let y = input.axis[1];
    let length = sqrt(x * x + y * y);
    if length > 1.0 {
        x /= length;
        y /= length;
    }

    let distance = properties.move_speed * dt;
    let changes = #{ move_by: [x * distance, y * distance] };
    if input.started && length > 0.0 && properties.move_sound != "" {
        changes.play_sound = properties.move_sound;
    }
    changes
}
