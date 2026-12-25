//! brand.json as ffmpeg-skill's decision.load_brand() reads it (the defaults merged under the
//! file's own keys, a key no tool reads refused, `logo`/`font_file` resolved against the file's
//! folder), and the readings graphics and overlay make of it: color_hex(), brand_caption_style()
//! and overlay's layer_defaults().

use crate::py::py_str;
use crate::state::{DieOpts, die, die_with, note};
pub use editing::near::close_match;
use serde_json::{Map, Value, json};
use std::path::Path;

fn input(msg: String, hint: Option<String>) -> ! {
    die_with(
        "input",
        msg,
        DieOpts {
            hint,
            ..Default::default()
        },
    )
}

fn defaults() -> Map<String, Value> {
    let v = json!({
        "font": "DejaVu Sans",
        "font_file": null,
        "colors": {"primary": "FFD200", "text": "FFFFFF", "outline": "000000", "background": "101418", "accent": "1E6F8E"},
        "logo": null,
        "logo_position": "top-right",
        "logo_scale": 160,
        "logo_opacity": 0.9,
        "safe_margin": 48,
        "caption": {"size": 26, "position": "bottom", "animate": "pop", "karaoke": false, "bold": true, "outline": 2},
        "styles": {},
        "lang": null,
        "loudness": {"lufs": -14, "tp": -1},
    });
    v.as_object().unwrap().clone()
}

fn keys(block: &str) -> Vec<&'static str> {
    let mut k: Vec<&str> = match block {
        "" => vec![
            "font",
            "font_file",
            "colors",
            "logo",
            "logo_position",
            "logo_scale",
            "logo_opacity",
            "safe_margin",
            "caption",
            "lang",
            "emoji_assets",
        ],
        "colors" => vec![
            "primary",
            "text",
            "outline",
            "background",
            "accent",
            "upcoming",
        ],
        "styles" => vec!["caption"],
        _ => vec![
            "size",
            "position",
            "animate",
            "karaoke",
            "bold",
            "outline",
            "box",
            "color",
            "font",
            "emoji_assets",
        ],
    };
    k.sort();
    k
}

/// Read, and named in no list: a second name of `caption`, of `color`, and what no tool reads.
const OLD_KEYS: [(&str, &str); 4] = [
    ("", "styles"),
    ("", "loudness"),
    ("caption", "colour"),
    ("styles.caption", "colour"),
];

/// type(value).__name__ of a JSON value.
pub fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

fn check_brand_keys(data: &Map<String, Value>, path: &str) {
    let mut blocks: Vec<(&str, &Map<String, Value>)> = vec![("", data)];
    for name in ["colors", "caption", "styles"] {
        if let Some(Value::Object(o)) = data.get(name) {
            blocks.push((name, o));
        }
    }
    if let Some(Value::Object(st)) = data.get("styles")
        && let Some(Value::Object(c)) = st.get("caption")
    {
        blocks.push(("styles.caption", c));
    }
    for (block, obj) in blocks {
        let known = keys(block);
        for key in obj.keys() {
            if known.contains(&key.as_str()) || OLD_KEYS.contains(&(block, key)) {
                continue;
            }
            let wher = if block.is_empty() {
                key.clone()
            } else {
                format!("{block}.{key}")
            };
            let near = close_match(key, &known);
            input(
                format!(
                    "brand file {path}: unknown key {}{}",
                    serde_json::to_string(&wher).unwrap(),
                    near.map(|n| format!(" (did you mean \"{n}\"?)"))
                        .unwrap_or_default()
                ),
                Some(format!(
                    "the keys read{}: {}",
                    if block.is_empty() {
                        String::new()
                    } else {
                        format!(" in {block}")
                    },
                    known.join(", ")
                )),
            );
        }
    }
    let caption = data.get("caption");
    let old = [
        (data.contains_key("styles"), "styles.caption", "caption"),
        (
            caption.is_some_and(|c| c.get("colour").is_some()),
            "caption.colour",
            "caption.color",
        ),
    ];
    for (there, was, is) in old {
        if there {
            note(format!(
                "brand file {path}: \"{was}\" is read as \"{is}\", its one name now"
            ));
        }
    }
    if data.contains_key("loudness") {
        note(format!(
            "brand file {path}: \"loudness\" is read by no tool and was ignored (a target is ffmpeg-skill loudness -I, export's preset, or a render project's \"loudness\")"
        ));
    }
}

/// load_brand(path): the brand document (the defaults when no path), with `_stated` (what the file
/// said) and `_path`.
pub fn load_brand(path: Option<&str>) -> Value {
    let mut brand = defaults();
    brand.insert("_stated".into(), json!({}));
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Value::Object(brand);
    };
    if !Path::new(path).exists() {
        input(
            format!("brand file {}: {path}", crate::runner::absent_word(path)),
            None,
        );
    }
    if let Err(e) = std::fs::File::open(path) {
        let msg = crate::os::strerror(&e);
        input(format!("brand file {path} cannot be read: {msg}"), None)
    }
    let data = crate::pyjson::read_json(path)
        .unwrap_or_else(|e| input(format!("brand file is not valid JSON: {e}"), None));
    let Value::Object(data) = data else {
        input(
            format!(
                "brand file {path} must be a JSON object {{...}}, got {}",
                type_name(&data)
            ),
            None,
        )
    };
    let styles_caption = match data.get("styles") {
        Some(Value::Object(s)) => s.get("caption").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let defaults = defaults();
    let mut items: Vec<(String, Value)> =
        data.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    items.push(("styles.caption".into(), styles_caption));
    for (key, value) in &items {
        if value.is_null() {
            continue;
        }
        if (defaults.get(key).is_some_and(Value::is_object) || key == "styles.caption")
            && !value.is_object()
        {
            input(
                format!(
                    "brand file {path}: \"{key}\" must be an object {{...}}, got {}",
                    type_name(value)
                ),
                None,
            );
        }
        if ["logo", "font_file", "font"].contains(&key.as_str()) && !value.is_string() {
            input(
                format!(
                    "brand file {path}: \"{key}\" must be a string, got {}",
                    type_name(value)
                ),
                None,
            );
        }
    }
    check_brand_keys(&data, path);
    let base = crate::runner::realpath(path);
    let base = crate::runner::dirname(&base);
    for (k, v) in &data {
        if v.is_null() && brand.get(k).is_some_and(Value::is_object) {
            continue;
        }
        if let (Value::Object(new), Some(Value::Object(old))) = (v, brand.get_mut(k)) {
            for (kk, vv) in new {
                old.insert(kk.clone(), vv.clone());
            }
        } else {
            brand.insert(k.clone(), v.clone());
        }
    }
    for key in ["logo", "font_file"] {
        if let Some(Value::String(p)) = brand.get(key)
            && !p.is_empty()
            && !crate::os::isabs(p)
        {
            let joined = crate::os::path_child(&base, p);
            brand.insert(key.into(), json!(joined));
        }
        if let Some(Value::String(p)) = brand.get(key) {
            crate::planfile::reads(p);
        }
    }
    brand.insert("_path".into(), json!(path));
    brand.insert("_stated".into(), Value::Object(data));
    Value::Object(brand)
}

/// The colour of letters and boxes, by name or by digits, as RRGGBB.
pub fn color_hex(value: &Value) -> String {
    let raw = py_str(value);
    if let Some(c) = editing::colours::read(&raw) {
        return format!("{c:06X}");
    }
    let near = crate::color::near_colour(&raw);
    let meant = near.map_or(String::new(), |n| format!(" (did you mean {n}?)"));
    die(format!(
        "'{raw}' is no colour{meant}: give a name (yellow, navy) or six hex digits (FFD200, #ffd200)"
    ))
}

/// brand_caption_style(brand): `caption` updated with `styles.caption`, `colour` read as `color`.
pub fn brand_caption_style(brand: &Value) -> Map<String, Value> {
    let mut style = brand["caption"].as_object().cloned().unwrap_or_default();
    if let Some(extra) = brand["styles"]["caption"].as_object() {
        for (k, v) in extra {
            style.insert(k.clone(), v.clone());
        }
    }
    if style.contains_key("colour") && !style.contains_key("color") {
        let c = style.remove("colour").unwrap();
        style.insert("color".into(), c);
    }
    style.remove("colour");
    style
}

/// A brand's entry that has to be a text, None where it says nothing. `name`: where it stands in the file.
pub fn text_of(brand: &Value, value: &Value, name: &str) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        v => unusable(
            brand,
            name,
            &format!("must be a string, got {}", type_name(v)),
        ),
    }
}

/// An entry of a brand that no tool can do anything with.
pub fn unusable(brand: &Value, name: &str, why: &str) -> ! {
    let path = brand["_path"].as_str().unwrap_or("");
    input(format!("brand file {path}: \"{name}\" {why}"), None)
}

/// A brand's entry that has to be a number; a text that reads as one is one.
pub fn number_of(brand: &Value, value: &Value, name: &str) -> f64 {
    let read = match value {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => crate::state::parse_py_float(s),
        _ => None,
    };
    read.filter(|n| n.is_finite()).unwrap_or_else(|| {
        let got = crate::compact(value);
        unusable(brand, name, &format!("must be a number, got {got}"))
    })
}

/// As `number_of`, without what is after the point.
pub fn whole_of(brand: &Value, value: &Value, name: &str) -> i128 {
    number_of(brand, value, name) as i128
}
