# Changelog

## Unreleased

- **Agents that guess.** A small local model lost half its calls to shapes it
  had to guess. `create_node`'s description now lists the props of every node
  kind. Edits accept shorthand whose meaning is certain (`"#rrggbb"` for a
  solid paint, `color` in a text `style`, a numeric `line_height`, one number
  for `padding`, a number where a sizing mode goes), and refuse a wrong key
  with the right one in the message; a key misplaced inside `style`, `layout`
  or a paint used to be stored and never painted. A new auto-layout frame
  given no size hugs its content instead of collapsing to 0 px, and new text
  given a `width` wraps at it. `update_node` merges `layout`, `style`,
  `layout_child` and `constraints` instead of resetting the keys a patch
  leaves out. The new `get_layout` tool gives every box as numbers and lists
  what is 0 px or sticks out of its parent, for models that cannot see a
  screenshot. `export_code` takes a `dir` and writes the files there instead
  of returning their contents.
- **Motion.** Layers can have scroll reveals, parallax, hover effects and
  loops (inspector > Motion, or `motion` in an agent's patch). They are
  exported as CSS (HTML, Tailwind and React; no JavaScript, off for reduced
  motion) and play in the preview, which gains a Reduce motion button. The
  new `preview_screenshot` tool captures the page in headless Chromium at a
  viewport size and scroll position.
- **Clipping frames export as `overflow: clip`** instead of `overflow:
  hidden`. They look the same, but are no longer scroll containers, which
  scroll-driven motion needs.
- **Preview in the browser.** View > Preview in browser (Ctrl+Shift+P) shows
  the selection's frame as a web page, its HTML + CSS export, in a Chromium
  app window with Phone, Tablet, Desktop, Frame width and Fit window
  viewports. It reloads after every edit, yours or an agent's, and keeps the
  scroll position. The new `open_preview` tool lets an agent open it (headless
  mode returns the URL). The page is served from memory on `127.0.0.1` under
  a random address.
- **Blank canvas on some graphics drivers.** Tessel checks that the GPU can
  draw the canvas and, where it cannot (nouveau on older NVIDIA GPUs), offers
  to restart with software rendering and remembers the choice.

- **Headless.** `tessel render FILE` renders a design file to PNG, JPEG or
  SVG with no window, with an optional layer map (`--layers`) of every
  visible layer's box in the image's pixels. `tessel mcp --headless --root
  DIR` serves the agent tools on the design files in one folder, adds
  `list_documents`, `open_document`, `new_document` and `import_image`, and
  saves each edit at once. Both fall back to software rendering (Mesa's
  lavapipe) where no GPU works.
- **Templates and fonts, headless.** `--templates DIR` lets `new_document`
  start from a copy of a template (listed by `list_documents` with a
  description); `--fonts DIR` uses a folder's fonts as if installed.
- **Pixel art.** `import_image` takes `scale` (2 to 12): the image is enlarged
  with nearest neighbour, so every pixel stays a crisp square at any size.
- **`create_node` refuses unknown keys**, as `update_node` always has. A
  misplaced key (`font_size` beside `style` instead of in it) used to be kept
  and silently ignored.

## 0.1.0

The first release. See [docs/SPEC.md](docs/SPEC.md) for the full design.

- **Canvas and editing.** Pan and zoom canvas with rectangle, ellipse, frame
  and text tools; select, marquee, move, resize and rotate; snapping with
  smart guides and distances; groups, z-order, copy, paste and duplicate;
  multiple pages; layers panel with rename, hide, lock and reparent.
- **Inspector.** Position, size, rotation, fills (solid and gradients),
  strokes, corner radius, opacity, drop shadows and text properties, with
  values that can be typed, dragged or bound to a token or style.
- **Images and SVG.** Insert images from a file or the clipboard (clipboard
  paste works on X11 only), stored beside the document by hash; import SVG as
  layers.
- **Tokens, styles and auto-layout.** Color, number, radius and font tokens;
  reusable fill, stroke, text and effect styles; flexbox auto-layout on taffy
  with on-canvas padding and gap handles.
- **Components.** Create components from a selection, place instances with
  overrides, edit a master (all instances update), detach instances.
- **History and recovery.** Undo and redo with labelled steps, an Activity
  panel, autosave and recovery, and reload when the file changes on disk.
- **Agents (MCP).** Each window runs an MCP server on a local unix socket,
  reached through the `tessel mcp` stdio bridge, with 20 tools for reading,
  editing, selecting, screenshots and export, plus the `design_conventions`
  prompt. Each agent call is one undo step; "Agents may edit" makes a
  document read-only to agents.
- **Export.** PNG (1x to 3x) and SVG; code as HTML + CSS, Tailwind v3 or v4,
  or React (TSX); tokens as CSS variables or a Tailwind theme.
- **Hardening.** Strict checks on `export_file` paths and the socket
  directory, limits on asset reads and component expansion, read-only opening
  of documents with problems, and sanitized exported code. See
  [SECURITY.md](SECURITY.md).
- **Desktop integration.** Desktop entry, icon, MIME type for
  `*.tessel.json`, and install and uninstall scripts.
- **Panels.** Dock, hide or pop out the left and right side panels.
