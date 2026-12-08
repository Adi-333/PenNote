> Note: This project is made using AI assistants (claude and opencode), Only the testing part is done by me

# PenNote

A simple, lightweight pen-based note-taking app written in Rust with [egui](https://github.com/emilk/egui). Draw on A4 pages with a mouse or pen tablet, and export your notes as a PDF.

## Features

- Freehand drawing with pen colors (black, blue, red, green) and adjustable stroke size
- Eraser tool (toggle button or `E` key), with pen upper-button hold-to-erase support
- Multiple A4 pages, arranged in vertical or horizontal tiles
- Zoom (0.25x to 4x) and pan around the canvas
- Page tilt from -180° to 180°
- Save and reopen drafts (`.pennote` files) to continue where you left off
- Export all pages to a PDF

## Controls

| Action | How |
| --- | --- |
| Draw | Left click / pen tip |
| Erase | Press `E` or click **Eraser**; hold pen upper/side button to erase temporarily |
| Undo | `Ctrl + Z` or the **Undo** button |
| Save draft | `Ctrl + S` or the **Save Draft** button |
| Open draft | `Ctrl + O` or the **Open Draft** button |
| Reposition | Click **Reposition** to jump back to the last page you wrote on |
| Pan | Hold `Space` and drag, or hold middle / right mouse button and drag |
| Zoom | Hold `Ctrl` + middle / right mouse button and drag, or use the **Zoom** slider |

## Requirements

- [Rust](https://rustup.rs) 1.85 or newer (the project uses the 2024 edition)
- Linux (X11 or Wayland). It uses OpenGL through `eframe`, so you need working graphics drivers.

## Build and run

```bash
git clone https://github.com/Adi-333/PenNote.git
cd pennote
cargo run --release
```

Or install just the binary (the temporary build files are removed afterward):

```bash
cargo install --git https://github.com/Adi-333/PenNote.git
pennote
```

> The first build downloads and compiles all dependencies, so it takes a few minutes. `cargo build --release` creates a `target/` folder that can use several hundred MB. You can delete it any time with `cargo clean`.

## Project structure

```
pennote/
├── Cargo.toml
├── Cargo.lock
└── src/
    └── main.rs
```

## Built with

- [eframe / egui](https://github.com/emilk/egui) for the GUI
- [printpdf](https://crates.io/crates/printpdf) for PDF export
- [rfd](https://crates.io/crates/rfd) for the native save dialog
- [winit](https://crates.io/crates/winit) for windowing

