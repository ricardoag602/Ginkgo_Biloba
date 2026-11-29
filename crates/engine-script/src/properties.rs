use rhai::Dynamic;
use serde::Deserialize;
use serde_json::Value;

use crate::ScriptError;

#[derive(Deserialize)]
pub(crate) struct Property {
    kind: PropertyKind,
    pub default: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PropertyKind {
    Number,
    Integer,
    Vec2,
    Texture,
    Sound,
}

impl Property {
    pub fn convert(&self, name: &str, value: &Value) -> Result<Dynamic, ScriptError> {
        let invalid = |reason: &str| ScriptError::Invalid(format!("property {name:?} {reason}"));
        match self.kind {
            PropertyKind::Number => number(value)
                .map(Dynamic::from_float)
                .ok_or_else(|| invalid("needs a finite number")),
            PropertyKind::Integer => value
                .as_i64()
                .map(Dynamic::from_int)
                .ok_or_else(|| invalid("needs an integer")),
            PropertyKind::Vec2 => {
                let Some(entries) = value.as_array().filter(|entries| entries.len() == 2) else {
                    return Err(invalid("needs two numbers"));
                };
                let vector = entries
                    .iter()
                    .map(|entry| {
                        number(entry)
                            .map(Dynamic::from_float)
                            .ok_or_else(|| invalid("needs two finite numbers"))
                    })
                    .collect::<Result<rhai::Array, _>>()?;
                Ok(vector.into())
            }
            PropertyKind::Texture | PropertyKind::Sound => {
                let path = value
                    .as_str()
                    .ok_or_else(|| invalid("needs a file path as text"))?;
                if path.is_empty() {
                    return Ok(String::new().into());
                }
                project_reference(path)
                    .map(Dynamic::from)
                    .map_err(|error| invalid(&error.to_string()))
            }
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|value| value.is_finite())
}

pub(crate) fn project_reference(raw: &str) -> Result<String, ScriptError> {
    let normalized = raw.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.contains(':')
        || normalized.split('/').any(|part| part == "..")
    {
        return Err(ScriptError::Invalid(
            "must be a project-relative file path".into(),
        ));
    }
    Ok(normalized)
}
