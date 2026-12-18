# PixelPro

Pixel art editor written in Rust and egui. The workspace separates the model and editing operations, the file formats, the reusable egui components, and the desktop and web executables.

## Run

```powershell
cargo run
```

`.ppr` is saved as a compressed binary format: it contains layers, frames, effects, tiles, and embedded audio; it skips transparent pixels and encodes the visible ones as sparse runs. On desktop, native dialogs let you open and save `.ppr` projects, import PNG files, add WAV cues, and export PNG, GIF, or spritesheets. On the web, picking a file opens the browser file picker directly and exports download with default names; WAV import and playback remain desktop-only.

## WebAssembly

Install the target with `rustup target add wasm32-unknown-unknown` and Trunk, then run `trunk serve`. Trunk uses `index.html` to build and serve the web app.

## Features

- Pencil, eraser, flood fill, color picker, line, rectangles, ellipse, filled circle, and rectangular selection tools.
- Selection clipboard, cut/copy/paste, horizontal/vertical flip, and region rotation.
- Invert, grayscale, and sepia filters, applied to the selection or the whole canvas.
- Named layers with visibility, interpolated animated opacity, and reordering; frames with duration, FPS, playback, and onion-skinning.
- Non-destructive per-layer effects: invert, grayscale, sepia, brightness, contrast, and posterization.
- WAV cues linked to frames, with audio embedded in projects and played during animation on Windows.
- Tiles created from a selection and configurable grid guides.
- Undo/redo history and persistence of layers, effects, animation, audio, and tiles.

Shortcuts: `B` pencil, `E` eraser, `G` fill, `I` color picker, `L` line, `R` rectangle, `M` selection, `Ctrl+C/X/V` copy/cut/paste, `Ctrl+A` select all, `Del` clear, `Space` play, `Ctrl+S` save, `Ctrl+Z` undo, and `Ctrl+Y` redo.

## Crates

- `pixelpro-core`: project model, layers/frames, opacity animation, effects, history, drawing, selection, filters, and tiles.
- `pixelpro-formats`: `.ppr` binary projects, PNG import, PNG export, animated GIF, and spritesheets.
- `pixelpro-ui`: reusable egui components (tool selector, palette, and headers).
- `pixelpro`: desktop/web app and panel composition.

WAV cues do not mix several sounds and play only on Windows. These features extend the editor, but they do not represent full parity with Pixelorama and do not include all of its formats, tools, and effects.
