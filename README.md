# liquid-glass

[![crates.io](https://img.shields.io/crates/v/liquid-glass.svg)](https://crates.io/crates/liquid-glass)
[![docs.rs](https://img.shields.io/docsrs/liquid-glass)](https://docs.rs/liquid-glass)
[![license](https://img.shields.io/crates/l/liquid-glass.svg)](#license)

Native macOS **Liquid Glass** UI elements for Rust apps.

Swift apps get Apple's Liquid Glass look for free. This crate gives the same native AppKit elements to Rust apps, whatever
they draw with. It attaches through [`raw-window-handle`](https://crates.io/crates/raw-window-handle), and has been tested
with winit + softbuffer and with eframe/egui on both its wgpu (Metal) and OpenGL renderers. Other toolkits that expose an
AppKit window handle (tao, iced, Slint, SDL) should work the same way.

![Glass sidebar, toolbar buttons and a card over a winit window](docs/winit-demo.png)

These are Apple's own views (`NSGlassEffectView`, `NSGlassEffectContainerView`, `NSButton` with the glass bezel), not a
shader imitation. They refract what's behind them, adapt to light and dark content, and follow the user's accessibility
settings (Reduce Transparency, Increase Contrast) exactly as they do in Swift apps. No Swift toolchain is needed to build:
the crate is pure Rust on top of [`objc2`](https://crates.io/crates/objc2).

## Elements

| Element          | AppKit                        | What it's for                                                     |
| ---------------- | ----------------------------- | ----------------------------------------------------------------- |
| `GlassView`      | `NSGlassEffectView`           | Panels, cards, sidebars, floating bars. Holds other elements.     |
| `GlassContainer` | `NSGlassEffectContainerView`  | Groups glass so nearby shapes blend and share one light source.   |
| `GlassButton`    | `NSButton`, glass bezel       | Buttons with SF Symbols, tint, prominence and capsule shape.      |
| `Label`          | `NSTextField` (label)         | System-font text that stays readable on glass.                    |
| `Overlay`        | click-through `NSView`        | The layer over your window where elements go.                     |

## Usage

```sh
cargo add liquid-glass
```

```rust
use liquid_glass::{GlassButton, GlassView, Label, MainThreadMarker, Overlay, Prominence, Rect};

// After creating your window, on the main thread:
let mtm = MainThreadMarker::new().unwrap();
let overlay = Overlay::attach(mtm, &window)?;

let card = GlassView::new(mtm);
card.set_corner_radius(24.0);
overlay.add(&card, Rect::new(40.0, 40.0, 360.0, 140.0));

let title = Label::new(mtm, "Hello from Rust");
card.add(&title, Rect::new(20.0, 20.0, 300.0, 24.0));

let play = GlassButton::new(mtm, "Play", || println!("play"));
play.set_symbol("play.fill");
play.set_prominence(Prominence::Primary);
card.add(&play, Rect::new(20.0, 80.0, 110.0, 32.0));

// Keep `overlay`, `card`, `title` and `play` alive in your app state:
// dropping an element removes it from the window.
```

Run the full example:

```sh
cargo run --example winit_demo
```

### How it fits with your renderer

- **Coordinates** are points (not pixels) with a top-left origin, relative to the parent element.
- **Clicks** on glass and on controls go to those elements. Clicks anywhere else go to your window as usual, so your
  game or canvas keeps working around the UI.
- **Layout** is yours: call `set_frame` when the window resizes (see the example).
- **Threading:** every constructor takes a `MainThreadMarker`, since AppKit only runs on the main thread.

## Requirements and fallbacks

- **macOS 26 or later** for Liquid Glass. On older macOS the elements fall back to `NSVisualEffectView` blur and the
  standard button bezel instead of crashing. `is_native_glass_available()` tells you which you got.
- `GlassView::set_interactive` (glass that reacts to the pointer) needs macOS 27 and returns `false` elsewhere.
- **Other platforms:** the crate compiles everywhere, so a cross-platform app can depend on it unconditionally. The UI
  types exist only on macOS; gate their use with `#[cfg(target_os = "macos")]`.
- Build with a recent Xcode (macOS 26 SDK or later). Some system controls only take the glass look when the app is
  linked against the new SDK.

## Roadmap

- Toolbars and titlebar accessories (`NSToolbar` glass items)
- Segmented controls, sliders, switches and pop-up buttons
- Sidebars and split views
- Optional SwiftUI bridge for SwiftUI-only effects (glass morphing transitions)
- Integration examples for eframe, iced, tao and Slint

Contributions are welcome.

## Releasing

`main` is the integration branch, and releases are made with [release-plz](https://release-plz.dev). Commit messages
follow [Conventional Commits](https://www.conventionalcommits.org/) (`fix:`, `feat:`, `feat!:` ...), which is what
release-plz reads to choose the next version.

1. On `main`, run `release-plz update` (install it with `cargo install --locked release-plz`). It bumps `version` in
   `Cargo.toml` and adds the release to `CHANGELOG.md`. While the version is 0.x, a breaking change bumps the minor
   (0.1.0 → 0.2.0) and anything else the patch (0.1.0 → 0.1.1); from 1.0 on, a `feat` bumps the minor and a breaking
   change the major. Read both files, edit if needed, and commit.
2. On a Mac (the AppKit tests in `tests/appkit.rs` need one), run `cargo test --locked`,
   `cargo clippy --locked --all-targets -- -D warnings` and `python3 .github/scripts/test_tag_release.py -v`. These
   don't run in GitHub Actions.
3. Open a PR from `main` into `release`, and merge it once they pass.

The [publish workflow](.github/workflows/publish.yml) then runs `release-plz release`: it publishes that version to
crates.io, tags it `vX.Y.Z`, and creates a GitHub release with its changelog entry. Merges that don't change the version
publish nothing, and the publish workflow never runs from any branch but `release`.

## Related projects

- [`tauri-plugin-liquid-glass`](https://crates.io/crates/tauri-plugin-liquid-glass): Liquid Glass for Tauri windows.
- [`macos-liquid-glass`](https://crates.io/crates/macos-liquid-glass) and
  [`liquid-glass-rs`](https://crates.io/crates/liquid-glass-rs): glass window backgrounds.

This crate focuses on native glass **UI elements** (panels, groups, controls) placed over any Rust renderer.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this crate by you, as
defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
