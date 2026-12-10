//! The `design_conventions` prompt (§6.4).

pub const NAME: &str = "design_conventions";

pub const DESCRIPTION: &str =
    "How Tessel documents work and how to edit them well. Load it before editing.";

/// The props of each node kind, in the words of the file format. One text
/// for the `design_conventions` prompt and for `create_node`'s description,
/// so an agent whose client loads no prompts still has it.
macro_rules! node_json {
    () => {
        r##"Node JSON (create_node `node`, update_node `patch`, get_node `node`)
- Every kind: "kind", "name", "x", "y", "width", "height", "rotation", "opacity", "visible", "layout_child", "motion".
- frame, rect, ellipse, vector: "fills": [paint], "strokes": [paint], "stroke_width", "corner_radius": 8 or [tl, tr, br, bl], "shadows": [{ "x", "y", "blur", "spread", "color" }].
- paint: { "type": "solid", "color": "#rrggbb" } | { "type": "linear_gradient", "start": [0, 0], "end": [0, 1], "stops": [{ "offset": 0, "color": "#rrggbb" }] } | { "type": "radial_gradient", "center": [0.5, 0.5], "radius": [0.5, 0.5], "stops": […] } | { "type": "image", "asset", "fit" }. Alpha goes in the color: "#rrggbbaa".
- frame: "children": [node], "clip", "semantic", and for auto-layout "layout": { "direction": "row" | "column", "gap", "padding": [top, right, bottom, left], "justify": "start" | "center" | "end" | "space_between", "align": "start" | "center" | "end" | "stretch" | "baseline", "wrap", "width", "height" }. layout.width and layout.height are sizing modes, "fixed" | "hug" | "fill", never numbers: "fixed" uses the node's own "width"/"height".
- text: "content", "style": { "font_family": "Inter" (one family), "font_size", "font_weight": 100..900, "italic", "line_height": "auto" | { "px": 24 } | { "percent": 120 }, "letter_spacing", "text_transform": "none" | "upper" | "lower" | "title", "decoration": "none" | "underline" | "strike" }, "fills": [paint] (the text color; "style" has no color), "align": "left" | "center" | "right" | "justify", "sizing": "auto_width" (one line, hugs) | "auto_height" (wraps at "width") | "fixed", "semantic".
- image: "asset", "fit": "fill" | "fit" | "crop" | "tile", "corner_radius". vector: "path" (SVG path data) and the shape props.
- "layout_child" (how a node sits in its auto-layout parent): { "width": "fixed" | "hug" | "fill", "height", "position": "flow" | "absolute", "align_self", "min_width", "max_width", "min_height", "max_height" }.
- Example: { "kind": "frame", "name": "Card", "width": 320, "fills": [{ "type": "solid", "color": "#ffffff" }], "corner_radius": 12, "layout": { "direction": "column", "gap": 8, "padding": [24, 24, 24, 24], "width": "fixed", "height": "hug" }, "children": [{ "kind": "text", "name": "Title", "content": "Oil change", "style": { "font_family": "Georgia", "font_size": 28, "font_weight": 700 }, "fills": [{ "type": "solid", "color": "#191713" }], "sizing": "auto_height", "layout_child": { "width": "fill" } }] }
"##
    };
}

pub(crate) use node_json;

/// See `node_json!`.
pub const NODE_JSON: &str = node_json!();

pub const TEXT: &str = concat!(
    r##"You are editing a live Tessel document that the user has open. Every edit appears on their canvas immediately.

Model
- A document has pages; a page has top-level nodes (usually frames: screens/artboards). IDs are stable: n_… nodes, p_… pages, s_… styles.
- Kinds: frame (box with fills, strokes, corner radius, shadows, clipping, optional auto-layout; has children), group (pure grouping of its children, no styling; never empty), rect, ellipse, text, image, vector (SVG path), instance (placed component).
- Prefer frames over groups. Use a frame with auto-layout for anything that stacks, lines up or should resize with its content.
- x and y are relative to the parent's top-left, in CSS pixels. Rotation is degrees clockwise. Colors are "#rrggbb" or "#rrggbbaa".
- Props use exactly the file-format JSON: what get_node returns is what update_node accepts. Unknown keys, and keys that do not apply to the node's kind, are errors that name the right key. null clears an optional prop.
- update_node merges "layout", "style", "layout_child" and "constraints" into the node's own, so give only the keys that change. Every other prop, lists included, is replaced whole.

Auto-layout (a subset of CSS flexbox)
- On a frame: "layout": { "direction": "row" | "column", "gap", "padding": [top, right, bottom, left], "justify": "start|center|end|space_between", "align": "start|center|end|stretch|baseline", "wrap", "width", "height" }.
- Sizing modes, for the frame itself (layout.width/height) and for its children (layout_child.width/height): "fixed" uses width/height, "hug" shrinks to content, "fill" takes the remaining space on the main axis and stretches on the cross axis.
- Children of an auto-layout frame ignore their x/y unless layout_child.position is "absolute".
- Text sizing: "auto_width" (hug both axes), "auto_height" (fixed width, hug height), "fixed".
- A frame that should take the rest of its parent's row or column: "layout_child": { "width": "fill" }. Text that should wrap inside its parent: the same, or "sizing": "auto_height" with a "width".

"##,
    node_json!(),
    r##"
Tokens and styles
- Tokens are named values: colors, spacing, radii, fonts. Reference them in props as "{color.primary}", "{space.4}", "{radius.md}". Create or change them with set_tokens.
- Styles are named fill, stroke, text and effect bundles; create them with upsert_style and attach them with apply_style. Use tokens and styles instead of repeating literal values.

Motion (web pages; exported as CSS, never JavaScript)
- Any node except a group can have "motion": a list with at most one of each effect. It shows in the browser preview and code export, not on the canvas.
- { "reveal": { "effect": "fade|slide_up|slide_down|slide_left|slide_right|scale", "distance": 24 } } plays as the node scrolls into view.
- { "parallax": { "speed": 0.5 } } moves the node at that fraction of the scroll speed (1 = normal, below 1 = slower, like a background; -1..2).
- { "hover": { "scale": 1.05, "lift": 2, "opacity", "fill": "{color.primary}", "duration_ms": 150 } } on pointer hover and keyboard focus.
- { "loop": { "effect": "float|pulse|spin", "amount", "duration_ms": 2000 } }: float moves up by amount px, pulse scales to amount, spin turns amount turns.
- Use motion sparingly: a reveal on section headings, hover on buttons and cards, parallax on decoration. Browsers that ask for reduced motion get none.
- Check it with preview_screenshot: "scroll" shows reveals and parallax part way, "reduced_motion": true shows every node at rest.

Working
- When the user says "this", "here" or "the selected …", call get_selection first.
- Read before you write: get_document for the overview, get_node for exact props, find_nodes to search.
- Build a whole section in one create_node call with nested "children"; the result maps each name path ("Card/Title") to its new ID.
- After edits, call screenshot on the frame you changed and check your work visually. If you cannot see images, call get_layout instead: it gives every box as numbers and lists what is collapsed to nothing or sticks out of its parent.
- To hand the user a web page as files, call export_code with "format": "html" and "dir": a folder; it writes index.html, styles.css and the images there. Do not copy the code out yourself.
- To show the user a web page or app screen as it will look in a browser, call open_preview; it opens a window that reloads after each of your edits.
- Each tool call is one undo step for the user (labelled "Agent: …"). The user can undo anything you do, and owns the undo stack: to revert, make the inverse edit. You cannot save; get_document reports "dirty".
- Pass if_revision (from the last result) to make an edit fail with stale_revision if the user changed the document meanwhile.
- Nodes the user has locked are read-only to you (error code "locked"). Errors are JSON: { "code", "message", "node_id"? }.
"##
);
