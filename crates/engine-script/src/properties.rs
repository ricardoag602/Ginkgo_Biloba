use rhai::Dynamic;
use serde::Deserialize;
use serde_json::Value;

use crate::ScriptError;

#[derive(Deserialize)]
pub struct Property {
    pub kind: PropertyKind,
    pub default: Value,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyKind {
    Number,
    Integer,
    Vec2,
    Texture,
    Sound,
}

impl Property {
    /// Parses the text editor's representation and applies the runtime's property checks.
    pub fn parse_text(&self, name: &str, text: &str) -> Result<Value, ScriptError> {
        let text = text.trim();
        let invalid = |reason: &str| ScriptError::Invalid(format!("property {name:?} {reason}"));
        let float = |text: &str| {
            text.trim()
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
        };
        let value = match self.kind {
            PropertyKind::Number => float(text).ok_or_else(|| invalid("needs a finite number"))?,
            PropertyKind::Integer => Value::from(
                text.parse::<i64>()
                    .map_err(|_| invalid("needs an integer"))?,
            ),
            PropertyKind::Vec2 => {
                let text = text
                    .strip_prefix('[')
                    .and_then(|value| value.strip_suffix(']'))
                    .unwrap_or(text);
                let [x, y] = text
                    .split_once(',')
                    .and_then(|(x, y)| Some([float(x)?, float(y)?]))
                    .ok_or_else(|| invalid("needs two finite numbers separated by a comma"))?;
                Value::Array(vec![x, y])
            }
            PropertyKind::Texture | PropertyKind::Sound => Value::from(text.replace('\\', "/")),
        };
        let _ = self.convert(name, &value)?;
        Ok(value)
    }

    pub(crate) fn convert(&self, name: &str, value: &Value) -> Result<Dynamic, ScriptError> {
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
