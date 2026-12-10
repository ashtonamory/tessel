//! Agent input, before it becomes a node or a patch (§6.2).
//!
//! The file format is strict about value shapes and lenient about unknown
//! keys (it keeps them for round trips). For an agent both are traps: a
//! shape error from serde does not say what the right shape is, and a
//! misplaced key (`color` inside a text `style`) is stored, read back by
//! `get_node` and never painted. So before a spec or a patch is parsed:
//!
//! - shorthand whose meaning is certain is rewritten to the file format
//!   (a bare `"#rrggbb"` paint, a CSS-style numeric `line_height`, a number
//!   for `padding`, a text `style.color`);
//! - an unknown key inside `style`, `layout`, `layout_child`, a paint or a
//!   shadow is an error that names the right key;
//! - a new auto-layout frame given no size hugs its content, and a new text
//!   node given a width wraps at it, instead of both collapsing to nothing.
//!
//! What `get_node` returns is always accepted unchanged.

use doc::Node;
use serde_json::{json, Map, Value};

use crate::error::{ErrorCode, ToolError};
use crate::json::file_json;

type Obj = Map<String, Value>;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// A whole node: defaults for what is left out are chosen here.
    Create,
    /// Some props of an existing node; `null` resets a value.
    Patch,
}

const KINDS: [&str; 8] = [
    "frame", "group", "rect", "ellipse", "text", "image", "vector", "instance",
];
const STYLE_KEYS: [&str; 8] = [
    "font_family",
    "font_weight",
    "italic",
    "font_size",
    "line_height",
    "letter_spacing",
    "text_transform",
    "decoration",
];
const LAYOUT_KEYS: [&str; 9] = [
    "direction",
    "wrap",
    "gap",
    "cross_gap",
    "padding",
    "justify",
    "align",
    "width",
    "height",
];
const LAYOUT_CHILD_KEYS: [&str; 8] = [
    "position",
    "width",
    "height",
    "align_self",
    "min_width",
    "max_width",
    "min_height",
    "max_height",
];
const SHADOW_KEYS: [&str; 5] = ["x", "y", "blur", "spread", "color"];
/// Nested objects an `update_node` patch merges into rather than replaces.
const MERGED: [&str; 4] = ["layout", "style", "layout_child", "constraints"];

const PAINT_FORMS: &str = "a paint is {\"type\":\"solid\",\"color\":\"#rrggbb\"}, \
    {\"type\":\"linear_gradient\",\"start\":[0,0],\"end\":[0,1],\"stops\":[{\"offset\":0,\"color\":\"#rrggbb\"}]}, \
    {\"type\":\"radial_gradient\",\"center\":[0.5,0.5],\"radius\":[0.5,0.5],\"stops\":[…]} \
    or {\"type\":\"image\",\"asset\":\"…\"}";
const LINE_HEIGHT_FORMS: &str = "line_height is \"auto\", {\"px\":24} or {\"percent\":120}";

/// Normalise a `create_node` spec and every nested child.
pub fn spec(spec: &mut Obj) -> Result<(), ToolError> {
    node(spec, "node").map_err(ToolError::invalid_args)
}

/// Normalise an `update_node` patch for `node`, then merge its `layout`,
/// `style`, `layout_child` and `constraints` objects over the node's current
/// ones, so `{ "style": { "font_size": 20 } }` changes the size and keeps
/// the family. Inside those objects `null` resets a value to its default.
pub fn patch(patch: &mut Obj, node: &Node) -> Result<(), ToolError> {
    if patch.contains_key("kind") {
        return Err(invalid_patch(
            "patch: a node's `kind` cannot change; delete the node and create another",
        ));
    }
    props(patch, node.kind.tag(), Mode::Patch, "patch").map_err(invalid_patch)?;
    let current = file_json(node);
    for key in MERGED {
        let Some(Value::Object(new)) = patch.get_mut(key) else {
            continue;
        };
        let mut merged = match current.get(key) {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        for (k, v) in std::mem::take(new) {
            if v.is_null() {
                merged.remove(&k);
            } else {
                merged.insert(k, v);
            }
        }
        *new = merged;
    }
    Ok(())
}

fn invalid_patch(message: impl Into<String>) -> ToolError {
    ToolError::new(ErrorCode::InvalidPatch, message)
}

fn node(o: &mut Obj, at: &str) -> Result<(), String> {
    let kind = match o.get("kind") {
        Some(Value::String(k)) if KINDS.contains(&k.as_str()) => k.clone(),
        Some(k) => {
            return Err(format!(
                "{at}: unknown kind {k}; `kind` is one of {}",
                KINDS.join(", ")
            ))
        }
        None if o.contains_key("type") => {
            return Err(format!(
                "{at}: the key is `kind`, not `type`: one of {}",
                KINDS.join(", ")
            ))
        }
        None => return Err(format!("{at}: missing `kind`: one of {}", KINDS.join(", "))),
    };
    props(o, &kind, Mode::Create, at)?;
    if let Some(Value::Array(children)) = o.get_mut("children") {
        for (i, c) in children.iter_mut().enumerate() {
            let at = format!("{at}.children[{i}]");
            match c {
                Value::Object(c) => node(c, &at)?,
                _ => return Err(format!("{at}: expected a node object")),
            }
        }
    }
    Ok(())
}

fn props(o: &mut Obj, kind: &str, mode: Mode, at: &str) -> Result<(), String> {
    if kind == "frame" {
        lift_layout_keys(o, at)?;
    }
    for key in o.keys() {
        if let Some(hint) = misplaced(key, kind) {
            return Err(format!("{at}: unknown key `{key}`; {hint}"));
        }
    }
    paints(o, "fills", at)?;
    paints(o, "strokes", at)?;
    shadows(o, at)?;
    motion(o);
    if let Some(Value::Object(lc)) = o.get("layout_child") {
        known_keys(
            lc,
            &LAYOUT_CHILD_KEYS,
            &format!("{at}.layout_child"),
            |_| None,
        )?;
    }
    size_modes(o, "layout_child", at)?;
    if kind == "text" {
        text(o, mode, at)?;
    }
    if kind == "frame" {
        layout(o, mode, at)?;
    }
    Ok(())
}

/// Auto-layout keys written on the frame itself, as CSS puts them on the
/// element, belong in its `layout`.
fn lift_layout_keys(o: &mut Obj, at: &str) -> Result<(), String> {
    for key in [
        "direction",
        "gap",
        "cross_gap",
        "padding",
        "justify",
        "wrap",
        "align",
    ] {
        let Some(v) = o.remove(key) else {
            continue;
        };
        let layout = o.entry("layout").or_insert_with(|| json!({}));
        match layout {
            Value::Object(l) if !l.contains_key(key) => {
                l.insert(key.into(), v);
            }
            _ => {
                return Err(format!(
                "{at}: unknown key `{key}`; it goes inside `layout`, which this node already gives"
            ))
            }
        }
    }
    Ok(())
}

/// A hint for a top-level key that is a common guess at another key. `None`
/// for real keys and for unknown ones with nothing better to say (the parser
/// then lists every key).
fn misplaced(key: &str, kind: &str) -> Option<String> {
    let text = kind == "text";
    let hint = match key {
        "type" => "the node kind is `kind`".into(),
        "fill" | "background" | "background_color" | "color" if text => {
            "the text color is `fills`: [{\"type\":\"solid\",\"color\":\"#rrggbb\"}]".into()
        }
        "fill" | "background" | "background_color" | "color" => {
            "use `fills`: [{\"type\":\"solid\",\"color\":\"#rrggbb\"}]".into()
        }
        "stroke" | "border" | "border_color" => {
            "use `strokes`: [{\"type\":\"solid\",\"color\":\"#rrggbb\"}] and `stroke_width`".into()
        }
        "border_width" => "use `stroke_width`".into(),
        "radius" | "border_radius" => "use `corner_radius`".into(),
        "shadow" | "box_shadow" => {
            "use `shadows`: [{\"x\":0,\"y\":4,\"blur\":12,\"color\":\"#00000033\"}]".into()
        }
        "text" | "value" | "characters" if text => "the words go in `content`".into(),
        "text_align" => "use `align`".into(),
        "font" => "use `style`: {\"font_family\":\"Inter\",\"font_size\":16}".into(),
        k if STYLE_KEYS.contains(&k) => format!("put `{k}` inside `style`"),
        "direction" | "gap" | "cross_gap" | "padding" | "justify" | "wrap" => {
            "that is an auto-layout key: only a frame has `layout`".into()
        }
        "sizing" if !text => "`sizing` is for text; a frame sizes with `width`/`height` and \
             `layout`: {\"width\":\"hug\"} or `layout_child`: {\"width\":\"fill\"}"
            .into(),
        "align_items" | "justify_content" | "flex_direction" => {
            "auto-layout is `layout`: {\"direction\":\"row\",\"justify\":\"start\",\"align\":\"start\"}"
                .into()
        }
        k if k.chars().any(|c| c.is_ascii_uppercase()) => {
            let snake = snake_case(k);
            match misplaced(&snake, kind) {
                Some(h) => h,
                None => format!("keys are snake_case: `{snake}`"),
            }
        }
        _ => return None,
    };
    Some(hint)
}

fn snake_case(key: &str) -> String {
    let mut out = String::new();
    for c in key.chars() {
        if c.is_ascii_uppercase() {
            if !out.is_empty() {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Every key of `o` is in `known`, or the error says which are and, where
/// `hint` knows the key, what was meant.
fn known_keys(
    o: &Obj,
    known: &[&str],
    at: &str,
    hint: impl Fn(&str) -> Option<String>,
) -> Result<(), String> {
    for key in o.keys() {
        if known.contains(&key.as_str()) {
            continue;
        }
        let snake = snake_case(key);
        let what = if let Some(h) = hint(key) {
            h
        } else if known.contains(&snake.as_str()) {
            format!("keys are snake_case: `{snake}`")
        } else {
            format!("its keys are {}", known.join(", "))
        };
        return Err(format!("{at}: unknown key `{key}`; {what}"));
    }
    Ok(())
}

// -- Paints and shadows -----------------------------------------------------

fn paints(o: &mut Obj, key: &str, at: &str) -> Result<(), String> {
    let Some(v) = o.get_mut(key) else {
        return Ok(());
    };
    if v.is_null() {
        return Ok(());
    }
    if !v.is_array() {
        *v = json!([v.take()]);
    }
    let mut width = None;
    for (i, p) in v
        .as_array_mut()
        .expect("made an array")
        .iter_mut()
        .enumerate()
    {
        paint(p, &format!("{at}.{key}[{i}]"), key == "strokes", &mut width)?;
    }
    if let Some(w) = width {
        match o.get("stroke_width") {
            Some(have) if *have != w => {
                return Err(format!(
                    "{at}.strokes: a stroke paint has no `width`; the node's `stroke_width` sets it"
                ))
            }
            _ => {
                o.insert("stroke_width".into(), w);
            }
        }
    }
    Ok(())
}

fn paint(p: &mut Value, at: &str, stroke: bool, width: &mut Option<Value>) -> Result<(), String> {
    if let Value::String(color) = p {
        *p = json!({ "type": "solid", "color": color });
        return Ok(());
    }
    let Value::Object(m) = p else {
        return Err(format!("{at}: {PAINT_FORMS}"));
    };
    if !m.contains_key("type") {
        let ty = if m.contains_key("color") {
            "solid"
        } else if m.contains_key("asset") {
            "image"
        } else if m.contains_key("center") {
            "radial_gradient"
        } else if m.contains_key("stops") {
            "linear_gradient"
        } else {
            return Err(format!("{at}: missing `type`; {PAINT_FORMS}"));
        };
        m.insert("type".into(), json!(ty));
    }
    // A stroke's width is the node's; CSS habits put it on the paint.
    if stroke {
        if let Some(w) = m.remove("width") {
            *width = Some(w);
        }
    }
    let known: &[&str] = match m.get("type").and_then(Value::as_str) {
        Some("solid") => &["type", "color"],
        Some("linear_gradient") => &["type", "start", "end", "stops"],
        Some("radial_gradient") => &["type", "center", "radius", "stops"],
        Some("image") => &["type", "asset", "fit"],
        _ => return Err(format!("{at}: unknown paint type; {PAINT_FORMS}")),
    };
    known_keys(m, known, at, |k| match k {
        "opacity" | "alpha" => Some("put the alpha in the color: \"#rrggbbaa\"".into()),
        _ => None,
    })
}

fn shadows(o: &mut Obj, at: &str) -> Result<(), String> {
    let Some(v) = o.get_mut("shadows") else {
        return Ok(());
    };
    if v.is_object() {
        *v = json!([v.take()]);
    }
    let Value::Array(list) = v else {
        return Ok(());
    };
    for (i, s) in list.iter().enumerate() {
        if let Value::Object(s) = s {
            known_keys(
                s,
                &SHADOW_KEYS,
                &format!("{at}.shadows[{i}]"),
                |k| match k {
                    "offset_x" | "dx" => Some("the offset is `x`".into()),
                    "offset_y" | "dy" => Some("the offset is `y`".into()),
                    "radius" => Some("the blur radius is `blur`".into()),
                    "opacity" | "alpha" => Some("put the alpha in the color: \"#rrggbbaa\"".into()),
                    _ => None,
                },
            )?;
        }
    }
    Ok(())
}

/// `motion` is a list of single-effect objects; accept one object holding
/// one or several effects.
fn motion(o: &mut Obj) {
    if let Some(Value::Object(m)) = o.get_mut("motion") {
        let list: Vec<Value> = std::mem::take(m)
            .into_iter()
            .map(|(k, v)| json!({ k: v }))
            .collect();
        o.insert("motion".into(), Value::Array(list));
    }
}

// -- Text -------------------------------------------------------------------

fn text(o: &mut Obj, mode: Mode, at: &str) -> Result<(), String> {
    if let Some(Value::Object(mut style)) = o.remove("style") {
        let at = format!("{at}.style");
        // The CSS habit: a text's color is its fill.
        if let Some(color) = style.remove("color") {
            if o.contains_key("fills") {
                return Err(format!(
                    "{at}: a text style has no `color`; the text color is the node's `fills`, \
                     which this node already gives"
                ));
            }
            if !color.is_null() {
                o.insert("fills".into(), json!([color]));
                paints(o, "fills", at.trim_end_matches(".style"))?;
            }
        }
        known_keys(&style, &STYLE_KEYS, &at, |k| match k {
            "align" | "text_align" => Some("`align` goes on the text node, beside `style`".into()),
            "text_decoration" => Some("use `decoration`".into()),
            "font_style" => Some("use `italic`: true".into()),
            "family" | "font" => Some("use `font_family`".into()),
            "size" => Some("use `font_size`".into()),
            "weight" => Some("use `font_weight`".into()),
            "uppercase" => Some("use `text_transform`: \"upper\"".into()),
            _ => None,
        })?;
        if let Some(lh) = style.get_mut("line_height") {
            line_height(lh, &at)?;
        }
        if let Some(w) = style.get_mut("font_weight") {
            font_weight(w);
        }
        // One family name, not a CSS stack: the export adds the fallbacks.
        if let Some(Value::String(family)) = style.get_mut("font_family") {
            let first = family.split(',').next().unwrap_or_default();
            let bare = first.trim().trim_matches(['\'', '"']).trim().to_string();
            if !bare.is_empty() {
                *family = bare;
            }
        }
        o.insert("style".into(), Value::Object(style));
    }
    // A width with no sizing means "wrap at this width"; the format's
    // default (`auto_width`) would ignore the width and run on one line.
    if mode == Mode::Create && o.contains_key("width") && !o.contains_key("sizing") {
        o.insert("sizing".into(), json!("auto_height"));
    }
    Ok(())
}

/// A number is CSS's: a multiple of the font size, or (too large for one)
/// pixels. Also `"120%"` and `"24px"`.
fn line_height(v: &mut Value, at: &str) -> Result<(), String> {
    let from_number = |n: f64| {
        if n <= 10.0 {
            json!({ "percent": (n * 10000.0).round() / 100.0 })
        } else {
            json!({ "px": n })
        }
    };
    let wrong = || format!("{at}.line_height: {LINE_HEIGHT_FORMS}");
    match v {
        Value::Null => {}
        Value::Number(n) => *v = from_number(n.as_f64().ok_or_else(wrong)?),
        Value::String(s) => {
            let s = s.trim().to_string();
            if s == "auto" || s == "normal" {
                *v = json!("auto");
            } else if let Some(Ok(n)) = s.strip_suffix('%').map(str::parse::<f64>) {
                *v = json!({ "percent": n });
            } else if let Some(Ok(n)) = s.strip_suffix("px").map(str::parse::<f64>) {
                *v = json!({ "px": n });
            } else if let Ok(n) = s.parse::<f64>() {
                *v = from_number(n);
            } else {
                return Err(wrong());
            }
        }
        Value::Object(m) => {
            let one_number = m.len() == 1 && m.values().all(Value::is_number);
            if !one_number || !(m.contains_key("px") || m.contains_key("percent")) {
                return Err(wrong());
            }
        }
        _ => return Err(wrong()),
    }
    Ok(())
}

fn font_weight(v: &mut Value) {
    let Value::String(s) = v else {
        return;
    };
    let n = match s.trim() {
        "normal" | "regular" => Some(400),
        "medium" => Some(500),
        "semibold" => Some(600),
        "bold" => Some(700),
        other => other.parse::<u16>().ok(),
    };
    if let Some(n) = n {
        *v = json!(n);
    }
}

// -- Auto-layout ------------------------------------------------------------

fn layout(o: &mut Obj, mode: Mode, at: &str) -> Result<(), String> {
    size_modes(o, "layout", at)?;
    let sized = (o.contains_key("width"), o.contains_key("height"));
    let Some(Value::Object(l)) = o.get_mut("layout") else {
        return Ok(());
    };
    let at = format!("{at}.layout");
    known_keys(l, &LAYOUT_KEYS, &at, |k| match k {
        "align_items" => Some("use `align`".into()),
        "justify_content" => Some("use `justify`".into()),
        "flex_direction" => Some("use `direction`".into()),
        "row_gap" | "column_gap" => Some("use `gap` (and `cross_gap` when wrapping)".into()),
        _ => None,
    })?;
    // CSS spellings of the same values.
    for key in ["direction", "justify", "align"] {
        if let Some(Value::String(s)) = l.get_mut(key) {
            let css = s.replace('-', "_");
            let css = css.strip_prefix("flex_").unwrap_or(&css);
            if css != s.as_str() {
                *s = css.to_string();
            }
        }
    }
    match l.get_mut("padding") {
        Some(p @ (Value::Number(_) | Value::String(_))) => {
            *p = json!([p.clone(), p.clone(), p.clone(), p.clone()]);
        }
        Some(Value::Array(p)) if p.len() == 2 => {
            let (v, h) = (p[0].clone(), p[1].clone());
            *p = vec![v.clone(), h.clone(), v, h];
        }
        Some(Value::Array(p)) if p.len() != 4 => {
            return Err(format!(
                "{at}.padding: give [top, right, bottom, left], [vertical, horizontal] or one number"
            ));
        }
        _ => {}
    }
    // The format's default is `fixed`, which with no size is 0 px: the
    // frame and everything in it would be invisible.
    if mode == Mode::Create {
        if !sized.0 && !l.contains_key("width") {
            l.insert("width".into(), json!("hug"));
        }
        if !sized.1 && !l.contains_key("height") {
            l.insert("height".into(), json!("hug"));
        }
    }
    Ok(())
}

/// `width` and `height` inside `layout` or `layout_child` are sizing modes.
/// A number there can only mean "fixed at this size", which is the node's
/// own `width`/`height` with the mode `fixed`.
fn size_modes(o: &mut Obj, key: &str, at: &str) -> Result<(), String> {
    for axis in ["width", "height"] {
        let Some(Value::Object(inner)) = o.get_mut(key) else {
            return Ok(());
        };
        let at = format!("{at}.{key}.{axis}");
        let size = match inner.get(axis) {
            None | Some(Value::Null) => continue,
            Some(Value::String(s)) if ["fixed", "hug", "fill"].contains(&s.as_str()) => continue,
            Some(n @ Value::Number(_)) => n.clone(),
            Some(_) => {
                return Err(format!(
                    "{at}: is \"fixed\", \"hug\" or \"fill\"; a size in px goes in the node's \
                     own `{axis}` (with \"fixed\")"
                ))
            }
        };
        inner.insert(axis.into(), json!("fixed"));
        match o.get(axis) {
            Some(have) if *have != size => {
                return Err(format!(
                    "{at}: is \"fixed\", \"hug\" or \"fill\"; this node's own `{axis}` already \
                     gives its size"
                ))
            }
            _ => {
                o.insert(axis.into(), size);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc::{Id, NodeKind};

    fn made(v: Value) -> Value {
        let mut o = v.as_object().unwrap().clone();
        spec(&mut o).unwrap();
        Value::Object(o)
    }

    fn refused(v: Value) -> String {
        let mut o = v.as_object().unwrap().clone();
        spec(&mut o).unwrap_err().message
    }

    #[test]
    fn file_format_json_passes_unchanged() {
        let v = json!({
            "kind": "frame", "name": "Card", "width": 320, "height": 200,
            "fills": [{ "type": "solid", "color": "#ffffff" }],
            "strokes": [{ "type": "solid", "color": "{color.line}" }],
            "stroke_width": 2,
            "shadows": [{ "x": 0, "y": 4, "blur": 12, "color": "#00000033" }],
            "layout": { "direction": "column", "gap": 8, "padding": [16, 16, 16, 16],
                        "width": "fixed", "height": "hug" },
            "motion": [{ "reveal": { "effect": "fade" } }],
            "children": [{
                "kind": "text", "content": "Hi", "sizing": "auto_height", "width": 200,
                "style": { "font_family": "Inter", "font_size": 20, "line_height": { "px": 24 } },
                "fills": [{ "type": "solid", "color": "#111111" }],
                "layout_child": { "width": "fill" }
            }]
        });
        assert_eq!(made(v.clone()), v);
    }

    #[test]
    fn shorthand_becomes_file_format() {
        let v = made(json!({
            "kind": "frame",
            "fills": "#f4efe6",
            "strokes": [{ "color": "#191713", "width": 2 }],
            "shadows": { "y": 4, "blur": 12, "color": "#00000033" },
            "motion": { "reveal": { "effect": "fade" }, "hover": { "lift": 2 } },
            "layout": { "direction": "column", "justify": "space-between",
                        "align": "flex-start", "padding": [24, 48] },
            "children": [{
                "kind": "text", "content": "Repairs", "width": 430,
                "style": { "color": "#191713", "font_family": "'Playfair Display', Georgia, serif",
                           "font_weight": "bold", "line_height": 0.96 }
            }]
        }));
        assert_eq!(v["fills"], json!([{ "type": "solid", "color": "#f4efe6" }]));
        assert_eq!(
            v["strokes"],
            json!([{ "type": "solid", "color": "#191713" }])
        );
        assert_eq!(v["stroke_width"], json!(2));
        assert!(v["shadows"].is_array());
        let motion = v["motion"].as_array().unwrap();
        assert_eq!(motion.len(), 2);
        assert!(motion.contains(&json!({ "hover": { "lift": 2 } })));
        let l = &v["layout"];
        assert_eq!(l["justify"], "space_between");
        assert_eq!(l["align"], "start");
        assert_eq!(l["padding"], json!([24, 48, 24, 48]));
        // No size given: hug, not the format's 0 px `fixed`.
        assert_eq!((&l["width"], &l["height"]), (&json!("hug"), &json!("hug")));
        let t = &v["children"][0];
        assert_eq!(t["fills"], json!([{ "type": "solid", "color": "#191713" }]));
        assert_eq!(t["sizing"], "auto_height");
        assert_eq!(
            t["style"],
            json!({ "font_family": "Playfair Display", "font_weight": 700,
                    "line_height": { "percent": 96.0 } })
        );
    }

    #[test]
    fn layout_keys_on_a_frame_move_into_its_layout() {
        let v = made(
            json!({ "kind": "frame", "width": 300, "direction": "column", "gap": 12,
                             "align": "center", "layout": { "padding": 8 } }),
        );
        assert_eq!(
            v["layout"],
            json!({ "padding": [8, 8, 8, 8], "direction": "column", "gap": 12,
                    "align": "center", "height": "hug" })
        );
        assert!(v.get("gap").is_none());
    }

    #[test]
    fn line_heights() {
        let lh = |v: Value| {
            let mut v = v;
            line_height(&mut v, "s").map(|_| v)
        };
        assert_eq!(lh(json!(1.5)).unwrap(), json!({ "percent": 150.0 }));
        assert_eq!(lh(json!(28)).unwrap(), json!({ "px": 28.0 }));
        assert_eq!(lh(json!("120%")).unwrap(), json!({ "percent": 120.0 }));
        assert_eq!(lh(json!("24px")).unwrap(), json!({ "px": 24.0 }));
        assert_eq!(lh(json!("normal")).unwrap(), json!("auto"));
        assert_eq!(
            lh(json!({ "percent": 96 })).unwrap(),
            json!({ "percent": 96 })
        );
        let e = lh(json!({ "unit": "percent", "value": 96 })).unwrap_err();
        assert!(e.contains("{\"percent\":120}"), "{e}");
    }

    #[test]
    fn a_number_as_a_sizing_mode_is_the_nodes_size() {
        let v = made(json!({ "kind": "frame", "layout": { "width": 430 },
                             "layout_child": { "height": 60 } }));
        assert_eq!(v["width"], 430);
        assert_eq!(v["layout"]["width"], "fixed");
        assert_eq!(v["height"], 60);
        assert_eq!(v["layout_child"]["height"], "fixed");
        let e = refused(json!({ "kind": "frame", "layout": { "width": { "fixed": 430 } } }));
        assert!(
            e.contains("node.layout.width") && e.contains("\"hug\""),
            "{e}"
        );
        let e = refused(json!({ "kind": "frame", "width": 100, "layout": { "width": 430 } }));
        assert!(e.contains("already"), "{e}");
    }

    #[test]
    fn wrong_keys_say_the_right_one() {
        for (v, want) in [
            (json!({ "type": "frame" }), "`kind`, not `type`"),
            (json!({ "kind": "box" }), "one of frame, group"),
            (json!({ "kind": "frame", "fill": "#fff" }), "use `fills`"),
            (
                json!({ "kind": "text", "color": "#fff" }),
                "text color is `fills`",
            ),
            (
                json!({ "kind": "text", "fontSize": 24 }),
                "put `font_size` inside `style`",
            ),
            (json!({ "kind": "text", "text": "Hi" }), "`content`"),
            (
                json!({ "kind": "rect", "gap": 8 }),
                "only a frame has `layout`",
            ),
            (
                json!({ "kind": "frame", "sizing": "hug" }),
                "`sizing` is for text",
            ),
            (
                json!({ "kind": "frame", "gap": 8, "layout": { "gap": 4 } }),
                "already gives",
            ),
            (
                json!({ "kind": "frame", "layout": { "align_items": "center" } }),
                "use `align`",
            ),
            (
                json!({ "kind": "frame", "layout": { "spacing": 8 } }),
                "its keys are direction",
            ),
            (
                json!({ "kind": "text", "style": { "text_align": "center" } }),
                "beside `style`",
            ),
            (
                json!({ "kind": "text", "style": { "fontSize": 24 } }),
                "`font_size`",
            ),
            (
                json!({ "kind": "rect", "fills": [{ "type": "solid", "color": "#fff", "opacity": 0.5 }] }),
                "#rrggbbaa",
            ),
            (
                json!({ "kind": "rect", "fills": [{ "hex": "#fff" }] }),
                "\"type\":\"solid\"",
            ),
            (
                json!({ "kind": "rect", "shadows": [{ "offset_y": 4, "color": "#000000" }] }),
                "offset is `y`",
            ),
            (
                json!({ "kind": "frame", "children": [{ "kind": "text", "style": { "size": 9 } }] }),
                "node.children[0].style",
            ),
        ] {
            let e = refused(v.clone());
            assert!(e.contains(want), "{v}: {e}");
        }
    }

    fn text_node() -> Node {
        serde_json::from_value(json!({
            "id": Id::new(doc::IdKind::Node), "kind": "text", "content": "Hi",
            "style": { "font_family": "Georgia", "font_size": 24, "letter_spacing": 2 }
        }))
        .unwrap()
    }

    #[test]
    fn a_patch_merges_nested_objects() {
        let node = text_node();
        let mut p =
            json!({ "style": { "font_size": 32, "letter_spacing": null, "color": "#c2451d" } });
        let p = p.as_object_mut().unwrap();
        patch(p, &node).unwrap();
        assert_eq!(
            p["style"],
            json!({ "font_family": "Georgia", "font_weight": 400, "font_size": 32 })
        );
        assert_eq!(p["fills"], json!([{ "type": "solid", "color": "#c2451d" }]));
        let mut probe = node.clone();
        doc::NodePatch::from_json(Value::Object(p.clone()))
            .unwrap()
            .apply_to(&mut probe)
            .unwrap();
        let NodeKind::Text(t) = &probe.kind else {
            panic!("a text node")
        };
        assert_eq!(
            (t.style.font_family.as_str(), t.style.font_size),
            ("Georgia", 32.0)
        );
        assert_eq!(t.style.letter_spacing, 0.0);
    }

    #[test]
    fn a_patch_cannot_change_kind_and_reports_invalid_patch() {
        let node = text_node();
        let mut p = json!({ "kind": "rect" });
        let e = patch(p.as_object_mut().unwrap(), &node).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidPatch);
        let mut p = json!({ "style": { "weight": 700 } });
        let e = patch(p.as_object_mut().unwrap(), &node).unwrap_err();
        assert!(e.message.contains("patch.style") && e.message.contains("`font_weight`"));
    }
}
