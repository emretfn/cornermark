//! `Document` in the Swift app's Codable encoding, the format of a capture's `project.json` and of the F1 render
//! fixtures (`fixtures/golden/render/*.document.json`). Swift's synthesized Codable decides the shape:
//!
//! - points, sizes and rects are arrays: `[x, y]`, `[w, h]`, `[[x, y], [w, h]]`;
//! - an enum case with payload is `{"case": {labels…}}`, unlabelled values under `_0`, `_1`; a case without one is `{"case": {}}`;
//! - an Optional that is nil is left out; every other property must be present when decoding;
//! - a UUID is its uppercase string.
//!
//! `to_swift_json` writes a value the way Foundation's `JSONEncoder` does with `.prettyPrinted` and `.sortedKeys`.

use serde_json::{Map, Number, Value, json};

use crate::document::*;
use crate::geometry::{Point, Rect, Size};

pub type DecodeError = String;

// MARK: Encoding

fn num(v: f64) -> Value {
    Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
}

fn point(p: Point) -> Value {
    json!([num(p.x), num(p.y)])
}

fn size(s: Size) -> Value {
    json!([num(s.width), num(s.height)])
}

fn rect(r: Rect) -> Value {
    json!([point(r.origin), size(r.size)])
}

fn rgba(c: Rgba) -> Value {
    json!({ "r": num(c.r), "g": num(c.g), "b": num(c.b), "a": num(c.a) })
}

fn case(name: &str, payload: Map<String, Value>) -> Value {
    let mut m = Map::new();
    m.insert(name.into(), Value::Object(payload));
    Value::Object(m)
}

fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Map<String, Value> {
    pairs.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.to_owned(), v)).collect()
}

fn kind(k: &AnnotationKind) -> Value {
    match k {
        AnnotationKind::Arrow { from, to, control, style } => case(
            "arrow",
            fields([
                ("from", point(*from)),
                ("to", point(*to)),
                ("control", control.map(point).unwrap_or(Value::Null)),
                ("style", json!(style.raw())),
            ]),
        ),
        AnnotationKind::Line { from, to } => case("line", fields([("from", point(*from)), ("to", point(*to))])),
        AnnotationKind::Rect { rect: r, filled, corner_radius } => {
            case("rect", fields([("_0", rect(*r)), ("filled", json!(filled)), ("cornerRadius", num(*corner_radius))]))
        }
        AnnotationKind::Ellipse { rect: r, filled } => case("ellipse", fields([("_0", rect(*r)), ("filled", json!(filled))])),
        AnnotationKind::Text { origin, string, font_size, style } => case(
            "text",
            fields([("origin", point(*origin)), ("string", json!(string)), ("fontSize", num(*font_size)), ("style", json!(style.raw()))]),
        ),
        AnnotationKind::Counter { center, number, radius } => {
            case("counter", fields([("center", point(*center)), ("number", json!(number)), ("radius", num(*radius))]))
        }
        AnnotationKind::Pencil { points } => case("pencil", fields([("points", points.iter().copied().map(point).collect())])),
        AnnotationKind::Highlighter { points } => case("highlighter", fields([("points", points.iter().copied().map(point).collect())])),
        AnnotationKind::Blur { rect: r, mode } => case("blur", fields([("_0", rect(*r)), ("mode", json!(mode.raw()))])),
        AnnotationKind::Pixelate { rect: r, block_size, seed } => {
            case("pixelate", fields([("_0", rect(*r)), ("blockSize", json!(block_size)), ("seed", json!(seed))]))
        }
        AnnotationKind::Spotlight { rect: r } => case("spotlight", fields([("_0", rect(*r))])),
        AnnotationKind::Image { rect: r, asset } => case("image", fields([("_0", rect(*r)), ("asset", json!(asset))])),
    }
}

fn fill(f: &BackgroundFill) -> Value {
    match f {
        BackgroundFill::None => case("none", Map::new()),
        BackgroundFill::Solid(c) => case("solid", fields([("_0", rgba(*c))])),
        BackgroundFill::Gradient(a, b, angle) => {
            case("gradient", fields([("_0", rgba(*a)), ("_1", rgba(*b)), ("angleDegrees", num(*angle))]))
        }
        BackgroundFill::Image { asset } => case("image", fields([("asset", json!(asset))])),
        BackgroundFill::Builtin { index } => case("builtin", fields([("index", json!(index))])),
    }
}

/// A background style as Swift's Codable writes it (an editor background preset's `style`).
pub fn background_to_json(b: &BackgroundStyle) -> Value {
    Value::Object(fields([
        ("fill", fill(&b.fill)),
        ("padding", num(b.padding)),
        ("alignment", json!(b.alignment.raw())),
        ("aspectRatio", b.aspect_ratio.map(num).unwrap_or(Value::Null)),
        ("autoBalance", json!(b.auto_balance)),
        ("cornerRadius", num(b.corner_radius)),
        ("shadow", json!(b.shadow)),
    ]))
}

pub fn annotation_to_json(a: &Annotation) -> Value {
    json!({
        "id": a.id.to_string(),
        "kind": kind(&a.kind),
        "stroke": { "color": rgba(a.stroke.color), "width": num(a.stroke.width) },
    })
}

pub fn document_to_json(d: &Document) -> Value {
    Value::Object(fields([
        ("base", json!(d.base)),
        ("pixelSize", size(d.pixel_size)),
        ("pointScale", num(d.point_scale)),
        ("crop", d.crop.map(rect).unwrap_or(Value::Null)),
        ("geometry", json!({ "quarterTurns": d.geometry.quarter_turns, "flipH": d.geometry.flip_h, "flipV": d.geometry.flip_v })),
        ("annotations", d.annotations.iter().map(annotation_to_json).collect()),
        ("background", d.background.as_ref().map(background_to_json).unwrap_or(Value::Null)),
        ("outputScale", num(d.output_scale)),
    ]))
}

// MARK: Decoding

fn obj<'a>(v: &'a Value, at: &str) -> Result<&'a Map<String, Value>, DecodeError> {
    v.as_object().ok_or_else(|| format!("{at}: expected an object"))
}

fn req<'a>(m: &'a Map<String, Value>, key: &str, at: &str) -> Result<&'a Value, DecodeError> {
    m.get(key).filter(|v| !v.is_null()).ok_or_else(|| format!("{at}: missing \"{key}\""))
}

fn opt<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    m.get(key).filter(|v| !v.is_null())
}

fn d_f64(v: &Value, at: &str) -> Result<f64, DecodeError> {
    v.as_f64().ok_or_else(|| format!("{at}: expected a number"))
}

fn d_int(v: &Value, at: &str) -> Result<i64, DecodeError> {
    if let Some(i) = v.as_i64() {
        return Ok(i);
    }
    match v.as_f64() {
        Some(f) if f.fract() == 0.0 && f.abs() < 9.2e18 => Ok(f as i64),
        _ => Err(format!("{at}: expected an integer")),
    }
}

fn d_u64(v: &Value, at: &str) -> Result<u64, DecodeError> {
    if let Some(i) = v.as_u64() {
        return Ok(i);
    }
    match v.as_f64() {
        Some(f) if f.fract() == 0.0 && (0.0..1.8e19).contains(&f) => Ok(f as u64),
        _ => Err(format!("{at}: expected an unsigned integer")),
    }
}

fn d_bool(v: &Value, at: &str) -> Result<bool, DecodeError> {
    v.as_bool().ok_or_else(|| format!("{at}: expected a bool"))
}

fn d_str(v: &Value, at: &str) -> Result<String, DecodeError> {
    v.as_str().map(str::to_owned).ok_or_else(|| format!("{at}: expected a string"))
}

fn pair(v: &Value, at: &str) -> Result<(f64, f64), DecodeError> {
    match v.as_array().map(Vec::as_slice) {
        Some([a, b]) => Ok((d_f64(a, at)?, d_f64(b, at)?)),
        _ => Err(format!("{at}: expected [a, b]")),
    }
}

fn d_point(v: &Value, at: &str) -> Result<Point, DecodeError> {
    pair(v, at).map(|(x, y)| Point::new(x, y))
}

fn d_size(v: &Value, at: &str) -> Result<Size, DecodeError> {
    pair(v, at).map(|(w, h)| Size::new(w, h))
}

fn d_rect(v: &Value, at: &str) -> Result<Rect, DecodeError> {
    match v.as_array().map(Vec::as_slice) {
        Some([o, s]) => Ok(Rect::from_origin_size(d_point(o, at)?, d_size(s, at)?)),
        _ => Err(format!("{at}: expected [[x, y], [w, h]]")),
    }
}

fn d_rgba(v: &Value, at: &str) -> Result<Rgba, DecodeError> {
    let m = obj(v, at)?;
    Ok(Rgba::new(d_f64(req(m, "r", at)?, at)?, d_f64(req(m, "g", at)?, at)?, d_f64(req(m, "b", at)?, at)?, d_f64(req(m, "a", at)?, at)?))
}

fn d_raw<T>(v: &Value, at: &str, parse: fn(&str) -> Option<T>) -> Result<T, DecodeError> {
    let s = d_str(v, at)?;
    parse(&s).ok_or_else(|| format!("{at}: unknown case \"{s}\""))
}

fn d_points(v: &Value, at: &str) -> Result<Vec<Point>, DecodeError> {
    v.as_array().ok_or_else(|| format!("{at}: expected an array"))?.iter().map(|p| d_point(p, at)).collect()
}

/// The single key of an enum's object and its payload.
fn enum_case<'a>(v: &'a Value, at: &str) -> Result<(&'a str, &'a Map<String, Value>), DecodeError> {
    let m = obj(v, at)?;
    let mut it = m.iter();
    match (it.next(), it.next()) {
        (Some((k, payload)), None) => Ok((k.as_str(), obj(payload, at)?)),
        _ => Err(format!("{at}: expected one enum case")),
    }
}

fn d_kind(v: &Value) -> Result<AnnotationKind, DecodeError> {
    let (name, p) = enum_case(v, "kind")?;
    let at = name;
    Ok(match name {
        "arrow" => AnnotationKind::Arrow {
            from: d_point(req(p, "from", at)?, at)?,
            to: d_point(req(p, "to", at)?, at)?,
            control: opt(p, "control").map(|c| d_point(c, at)).transpose()?,
            style: d_raw(req(p, "style", at)?, at, ArrowStyle::from_raw)?,
        },
        "line" => AnnotationKind::Line { from: d_point(req(p, "from", at)?, at)?, to: d_point(req(p, "to", at)?, at)? },
        "rect" => AnnotationKind::Rect {
            rect: d_rect(req(p, "_0", at)?, at)?,
            filled: d_bool(req(p, "filled", at)?, at)?,
            corner_radius: d_f64(req(p, "cornerRadius", at)?, at)?,
        },
        "ellipse" => AnnotationKind::Ellipse { rect: d_rect(req(p, "_0", at)?, at)?, filled: d_bool(req(p, "filled", at)?, at)? },
        "text" => AnnotationKind::Text {
            origin: d_point(req(p, "origin", at)?, at)?,
            string: d_str(req(p, "string", at)?, at)?,
            font_size: d_f64(req(p, "fontSize", at)?, at)?,
            style: d_raw(req(p, "style", at)?, at, TextStylePreset::from_raw)?,
        },
        "counter" => AnnotationKind::Counter {
            center: d_point(req(p, "center", at)?, at)?,
            number: d_int(req(p, "number", at)?, at)?,
            radius: d_f64(req(p, "radius", at)?, at)?,
        },
        "pencil" => AnnotationKind::Pencil { points: d_points(req(p, "points", at)?, at)? },
        "highlighter" => AnnotationKind::Highlighter { points: d_points(req(p, "points", at)?, at)? },
        "blur" => AnnotationKind::Blur { rect: d_rect(req(p, "_0", at)?, at)?, mode: d_raw(req(p, "mode", at)?, at, BlurMode::from_raw)? },
        "pixelate" => AnnotationKind::Pixelate {
            rect: d_rect(req(p, "_0", at)?, at)?,
            block_size: d_int(req(p, "blockSize", at)?, at)?,
            seed: d_u64(req(p, "seed", at)?, at)?,
        },
        "spotlight" => AnnotationKind::Spotlight { rect: d_rect(req(p, "_0", at)?, at)? },
        "image" => AnnotationKind::Image { rect: d_rect(req(p, "_0", at)?, at)?, asset: d_str(req(p, "asset", at)?, at)? },
        other => return Err(format!("kind: unknown case \"{other}\"")),
    })
}

fn d_fill(v: &Value) -> Result<BackgroundFill, DecodeError> {
    let (name, p) = enum_case(v, "fill")?;
    let at = name;
    Ok(match name {
        "none" => BackgroundFill::None,
        "solid" => BackgroundFill::Solid(d_rgba(req(p, "_0", at)?, at)?),
        "gradient" => BackgroundFill::Gradient(
            d_rgba(req(p, "_0", at)?, at)?,
            d_rgba(req(p, "_1", at)?, at)?,
            d_f64(req(p, "angleDegrees", at)?, at)?,
        ),
        "image" => BackgroundFill::Image { asset: d_str(req(p, "asset", at)?, at)? },
        "builtin" => BackgroundFill::Builtin { index: d_int(req(p, "index", at)?, at)? },
        other => return Err(format!("fill: unknown case \"{other}\"")),
    })
}

/// Reads [`background_to_json`]'s format.
pub fn background_from_json(v: &Value) -> Result<BackgroundStyle, DecodeError> {
    let at = "background";
    let m = obj(v, at)?;
    Ok(BackgroundStyle {
        fill: d_fill(req(m, "fill", at)?)?,
        padding: d_f64(req(m, "padding", at)?, at)?,
        alignment: d_raw(req(m, "alignment", at)?, at, BackgroundAlignment::from_raw)?,
        aspect_ratio: opt(m, "aspectRatio").map(|v| d_f64(v, at)).transpose()?,
        auto_balance: d_bool(req(m, "autoBalance", at)?, at)?,
        corner_radius: d_f64(req(m, "cornerRadius", at)?, at)?,
        shadow: d_bool(req(m, "shadow", at)?, at)?,
    })
}

pub fn annotation_from_json(v: &Value) -> Result<Annotation, DecodeError> {
    let at = "annotation";
    let m = obj(v, at)?;
    let id = d_str(req(m, "id", at)?, at)?;
    let stroke = obj(req(m, "stroke", at)?, "stroke")?;
    Ok(Annotation {
        id: Uuid::parse(&id).ok_or_else(|| format!("{at}: bad id \"{id}\""))?,
        kind: d_kind(req(m, "kind", at)?)?,
        stroke: Stroke {
            color: d_rgba(req(stroke, "color", "stroke")?, "stroke")?,
            width: d_f64(req(stroke, "width", "stroke")?, "stroke")?,
        },
    })
}

pub fn document_from_json(v: &Value) -> Result<Document, DecodeError> {
    let at = "document";
    let m = obj(v, at)?;
    let g = obj(req(m, "geometry", at)?, "geometry")?;
    Ok(Document {
        base: d_str(req(m, "base", at)?, at)?,
        pixel_size: d_size(req(m, "pixelSize", at)?, at)?,
        point_scale: d_f64(req(m, "pointScale", at)?, at)?,
        crop: opt(m, "crop").map(|c| d_rect(c, "crop")).transpose()?,
        geometry: Geometry {
            quarter_turns: d_int(req(g, "quarterTurns", "geometry")?, "geometry")?,
            flip_h: d_bool(req(g, "flipH", "geometry")?, "geometry")?,
            flip_v: d_bool(req(g, "flipV", "geometry")?, "geometry")?,
        },
        annotations: req(m, "annotations", at)?
            .as_array()
            .ok_or_else(|| format!("{at}: annotations must be an array"))?
            .iter()
            .map(annotation_from_json)
            .collect::<Result<_, _>>()?,
        background: opt(m, "background").map(background_from_json).transpose()?,
        output_scale: d_f64(req(m, "outputScale", at)?, at)?,
    })
}

// MARK: Writing

/// `value` as Foundation's `JSONEncoder` writes it with `[.prettyPrinted, .sortedKeys]`: two-space indent, `" : "`
/// between key and value, an empty container as an opening bracket, a blank line and the closing one, integral doubles
/// without a fraction. `escape_slashes` is false for `.withoutEscapingSlashes` (the F1 fixtures), true otherwise (the
/// app's project files). No trailing newline.
pub fn to_swift_json(value: &Value, escape_slashes: bool) -> String {
    let mut out = String::new();
    write_value(&mut out, value, 0, escape_slashes);
    out
}

fn write_value(out: &mut String, v: &Value, indent: usize, slashes: bool) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => write_number(out, n),
        Value::String(s) => write_string(out, s, slashes),
        Value::Array(items) => {
            out.push('[');
            out.push('\n');
            if items.is_empty() {
                out.push('\n');
            }
            for (i, item) in items.iter().enumerate() {
                push_indent(out, indent + 2);
                write_value(out, item, indent + 2, slashes);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, indent);
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            out.push('\n');
            if map.is_empty() {
                out.push('\n');
            }
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for (i, k) in keys.iter().enumerate() {
                push_indent(out, indent + 2);
                write_string(out, k, slashes);
                out.push_str(" : ");
                write_value(out, &map[*k], indent + 2, slashes);
                if i + 1 < keys.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(out, indent);
            out.push('}');
        }
    }
}

fn push_indent(out: &mut String, n: usize) {
    out.extend(std::iter::repeat_n(' ', n));
}

fn write_number(out: &mut String, n: &Number) {
    if let Some(i) = n.as_i64() {
        out.push_str(&i.to_string());
    } else if let Some(u) = n.as_u64() {
        out.push_str(&u.to_string());
    } else if let Some(f) = n.as_f64() {
        out.push_str(&swift_double(f));
    }
}

/// A finite Double as Swift's `description` prints it, which `JSONEncoder` writes: shortest
/// round-trip digits, no fraction on an integral value, and an exponent (`1e-05`,
/// `1.2345678901234568e+17`) below 1e-4 and from 1e16 on.
pub fn swift_double(f: f64) -> String {
    if f == 0.0 {
        return if f.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let scientific = format!("{f:e}");
    let (mantissa, exp) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if (-4..16).contains(&exp) {
        format!("{f}")
    } else {
        format!("{mantissa}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

fn write_string(out: &mut String, s: &str, slashes: bool) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' if slashes => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
