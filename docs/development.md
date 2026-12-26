# Developing FleetStrip

You need [Rust](https://rustup.rs) and the Xcode command line tools.

```sh
cargo test
scripts/bundle-macos.sh                           # build target/release/FleetStrip.app
scripts/bundle-windows.sh                         # build target/release/FleetStrip-Setup.exe, for Windows
cargo run --release -- snapshot out.png live      # draw one picture, no panel needed
cargo run --release -- snapshot out.png busy --lang en --appearance light
cargo run --release -- snapshot out.png demo --vertical   # as drawn for a panel on its end
cargo run --release -- snapshot out.png demo-widgets --edit   # the other widgets, with the editor's marks
cargo run --release -- snapshot out.png widget cpu --size 4x4  # one widget alone
```

## Snapshots

`fleetstrip snapshot OUT.png MODE` draws one picture without a panel.

Modes: `local`, `live`, `demo`, `demo-local`, `demo-widgets`, `busy`, `many`,
`few`, `calibration`, and `square` and `demo-square` for the floating window's
square. `local` and `live` use the desktop the settings file shows (and read
real weather and quotes if it shows any); the `demo` modes use fixed sample data
in the default layouts, or for `demo-widgets` a layout of the other widgets.

`widget KIND` draws one widget alone with the sample data, cut out to its card
on a transparent picture. KIND is its name in the settings file (`cpu`,
`claude-usage`); `all` draws every widget, with `{}` in OUT.png standing for
each name.

Options:

- `--lang en|zh-Hans|zh-Hant` and `--appearance light|dark`.
- `--scale 1.5` draws at that many pixels per unit, as the floating window does.
- `--vertical` draws the panel's picture standing, as for a panel on its end.
- `--panel 1280x480` draws the picture for a panel of that many pixels, with the
  layout it has or is fitted for it.
- `--edit` adds what the layout editor shows.
- `--desktop NAME` draws that desktop of the settings file, for `local` and `live`.
- `--size 4x2` draws a single widget at that many columns and rows; left out,
  at the size the README shows it at.

The pictures in the README come from the `demo` and `demo-widgets` modes,
drawn inside the panel's case, from the `widget` mode, each widget alone
and light only, and from `make-icon`, the app icon at 256 pixels. The picture in the media widget is drawn by the snapshot
itself, so no photograph is needed. They are kept as lossless WebP, about half
the size of PNG, made with `cwebp` (`brew install webp`):

```sh
out=$(mktemp -d)
for look in dark light; do
  cargo run --release -- snapshot $out/fleet-$look.png demo --lang en --appearance $look
  cargo run --release -- snapshot $out/widgets-$look.png demo-widgets --lang en --appearance $look
  for name in fleet widgets; do
    cargo run --release --example device-frame -- $out/$name-$look.png $out/$name-$look.png
    cwebp -quiet -lossless -z 9 $out/$name-$look.png -o docs/images/$name-$look.webp
  done
done
cargo run --release -- snapshot "$out/widget-{}.png" widget all --lang en --appearance light --scale 2
for f in $out/widget-*.png; do
  name=$(basename $f .png)
  cwebp -quiet -lossless -z 9 $f -o docs/images/widgets/${name#widget-}.webp
done
cargo run --release --example make-icon -- $out/FleetStrip.iconset
cwebp -quiet -lossless -z 9 $out/FleetStrip.iconset/icon_128x128@2x.png -o docs/images/icon.webp
cargo run --release --example make-icon -- packaging/windows/fleetstrip.ico
cargo run --release --example make-icon -- packaging/linux/fleetstrip.png
```

A new widget gets its pictures from the same loop. It is drawn at 4 × 2 unless
`pictured_size` in `src/snapshot.rs` gives it another size; add a cell for it
to the gallery in both READMEs, in the group its menu puts it in.

## Checking a running build

- `FLEETSTRIP_DUMP=/path/frame.jpg` writes every picture sent to the panel.
- `FLEETSTRIP_TIMING=1` prints how long reading, drawing, encoding and sending take.

The test of Linux's menu and windows skips itself where there is no desktop. To
run it on a machine without a screen, start a GNOME of its own for it, with a home
folder of its own:

```sh
dbus-run-session -- gnome-shell --headless --wayland --virtual-monitor 1920x1080
```

Then `cargo test` with that session's `DISPLAY`, `XAUTHORITY` and
`DBUS_SESSION_BUS_ADDRESS`. On an NVIDIA machine whose GPU your user may not open,
have it draw with Mesa (`__EGL_VENDOR_LIBRARY_FILENAMES` naming
`/usr/share/glvnd/egl_vendor.d/50_mesa.json`): GNOME 46 crashes there once any
window of X's shows.

## Code map

| Path | What it does |
|---|---|
| `src/panel/` | The USB panels: which are plugged in, what each model is (`models.rs`), and a driver for each family ([nusb](https://crates.io/crates/nusb), pure Rust; HID ones through the system); the wire formats are in [protocol.md](protocol.md) |
| `src/metrics/` | Readings of this machine (macOS: Mach, sysctl, IOKit, SMC; Linux: `/proc`, `/sys`, NVML; Windows: Win32, NVML) |
| `src/fleet/` | The other machines, read over SSH |
| `src/layout.rs` | The grid, the kinds of widget and their sizes, the built-in layouts |
| `src/desktop.rs` | Desktops: their layouts, which one is shown, adding, renaming and moving them |
| `src/widgets/` | Each widget's card, at each of its sizes |
| `src/screens.rs` | A layout's widgets on a picture, the editor's marks, the calibration picture |
| `src/editor.rs` | What dragging and the editing menu do to a layout |
| `src/feeds/` | Weather and air quality (Open-Meteo) and quotes (Yahoo Finance) |
| `src/lunar/` | The Chinese calendar: lunar dates, solar terms and festivals, from tables `scripts/lunar-tables.py` makes |
| `src/sky/` | The sky over a place: where the stars, the sun, the moon and the planets stand, and the moon's phases; the stars from tables `scripts/sky-tables.py` makes |
| `src/zones.rs` | Cities' time zones for the clocks, found by name and, failing that, with Open-Meteo's geocoding |
| `src/claude.rs` | The Claude Code sessions on this Mac, and which have replied |
| `src/claude_usage.rs` | How much of the Claude plan's limits is used, as Claude Code's `/usage` hears it |
| `src/claude_tokens.rs` | The tokens Claude Code used on this Mac, counted from its conversations |
| `src/codex.rs` | The Codex threads on this Mac, and which have replied |
| `src/codex_usage.rs` | How much of the ChatGPT plan's Codex limits is used, asked of `codex app-server` |
| `src/codex_tokens.rs` | The tokens Codex used on this Mac, counted from its thread files |
| `src/media.rs` | Pictures and videos for the media widget, taking turns and playing. macOS reads them with ImageIO and AVFoundation, Windows with WIC and Media Foundation, Linux with the [image](https://crates.io/crates/image) crate, libheif and `ffmpeg` (`src/platform/`) |
| `src/i18n.rs` | Every word the user sees, per language |
| `src/theme.rs` | Light and dark colours |
| `src/render/` | Drawing and text on a CPU canvas ([tiny-skia](https://crates.io/crates/tiny-skia), [rustybuzz](https://crates.io/crates/rustybuzz)) |
| `src/output.rs` | Rotation, padding, and JPEG or raw encoding ([mozjpeg](https://crates.io/crates/mozjpeg)) |
| `src/engine.rs` | The once-a-second loop |
| `src/floating.rs` | Size of the floating window and where it snaps (the window itself is in `src/platform/`) |
| `src/settings_window.rs` | What the settings window offers and tells the app (the window itself is in `src/platform/`) |
| `src/app.rs` | Menu bar icon and menu ([tray-icon](https://crates.io/crates/tray-icon)), and what the choices in them and in the settings window do |
| `src/headless.rs` | How FleetStrip starts on Linux: `src/app.rs` where there is a desktop, and otherwise the panel only ([linux.md](linux.md)) |
| `src/platform/` | What differs per operating system; what Windows has is in [windows.md](windows.md). On Linux the menu and the windows are GTK 3's, loaded only where there is a desktop (`linux/gtk.rs`), so that building takes none of it |

## Translations

All user-facing text lives in [`src/i18n.rs`](../src/i18n.rs): one `Strings`
table per language. To add a language, add a table and a `Lang` variant; code
comments and logs stay in English.
