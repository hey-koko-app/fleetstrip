# FleetStrip

A live status strip for your Mac and the machines around it. FleetStrip drives
USB LCD bar panels such as the **Thermalright Trofeo Vision 11.3"** from macOS,
and shows this Mac next to the other machines you run, such as a cluster of
NVIDIA DGX Sparks.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/fleet-light.png">
  <img src="docs/images/fleet-dark.png" alt="FleetStrip on a 1920 × 400 panel: a Mac mini next to four DGX Sparks and an RTX 5090 PC" width="100%">
</picture>

<sub>This Mac next to five machines on a 1920 × 400 Trofeo Vision panel. Sample data; rendered with <code>fleetstrip snapshot out.png demo</code>.</sub>

[中文说明](README.zh-CN.md)

- **Your Mac**: clock, CPU per core cluster, GPU, memory and memory pressure,
  temperature, power, fan, network and disk.
- **Your fleet**: GPU load, temperature and power, memory and CPU of every
  machine, health alerts, and LLM serving throughput, read over SSH or from
  [sparkDash](#fleet-sources). More than five machines take turns.
- **Falls back by itself**: when the fleet source is not running or no machine
  answers, the Mac fills the whole strip.
- **Widgets you arrange**: every picture is a grid of widgets you can move,
  resize, add and remove by dragging in the floating window, including
  [weather, stocks, your Claude Code sessions, your Claude usage and tokens](#widgets).
- **On your screen too, if you like**: a floating window shows the same strip,
  or a square of widgets, at 75%, 50% or 25%. It stays above other windows
  without taking the focus, snaps to the edges of the screen, and works without
  a panel.
- **Light**: about 2% of one CPU core and about 22 MB of memory while it sends a
  new picture every second (measured on a Mac mini).
- **No drivers, no admin rights**: it talks to the panel from user space and only
  ever reads from the fleet source and the machines. It goes to the internet
  only for weather and stocks widgets, and only once you add one.
- **Your language, your appearance**: English and Simplified Chinese, light and
  dark, each following the system unless you pick one.

> The panel's own software (TRCC) runs on Windows only. On a Mac without
> FleetStrip, the panel just shows its logo.

## Supported panels

| Panel | Status |
|---|---|
| Thermalright Trofeo Vision 11.3" (USB `0416:5408`) | Tested, 1920 × 400 |
| Other Trofeo Vision panels using the same protocol | Untested; may need `output_height` |

The wire format is documented in [docs/protocol.md](docs/protocol.md).

## Fleet sources

- **SSH**: FleetStrip reads each machine itself, so nothing else needs to run.
  List the machines in the settings file (see [Use](#use)). For each one it keeps
  a single `ssh` connection open, using your own `~/.ssh/config` and keys (no
  password prompts), and runs a small read-only script that prints a reading
  every two seconds:
  - Linux (DGX Spark and other NVIDIA machines): `nvidia-smi`, `/proc/stat`,
    `/proc/meminfo`.
  - Windows: `nvidia-smi` and CIM through PowerShell.
  - LLM servers on the ports you list: their Prometheus `/metrics` and
    `/v1/models`, read with `curl` on the machine itself (vLLM, SGLang,
    llama.cpp and others that publish token counters).

  Alerts follow sparkDash's rules for GPU temperature (85 °C warns, 90 °C is
  critical) and available memory (under 3 GB warns, under 1.5 GB is critical).
  A Spark's whole-machine power is sparkDash's estimate: GPU + 20 W.
- **sparkDash** (REST API, `GET /api/sparks` and `GET /api/sparks/:id/metrics`),
  default address `http://127.0.0.1:5555`. Plain http only. Used when no
  machines are listed.

## Requirements

- macOS 13 or later, Apple Silicon. (Temperature sensors are read the Apple
  Silicon way; Intel Macs are untested.)

## Install

Signed release builds are not published yet. To build from source you need
[Rust](https://rustup.rs) and the Xcode command line tools:

```sh
git clone https://github.com/hey-koko-app/fleetstrip.git
cd fleetstrip
scripts/bundle-macos.sh
open target/release/FleetStrip.app
```

Copy `FleetStrip.app` to `/Applications` to keep it. Only one program can drive
the panel at a time, so quit any other panel software first.

## Use

FleetStrip lives in the menu bar. Its menu shows whether the panel and the
machines or sparkDash are connected, and offers:

- **Show Calibration Picture**: three coloured lines on every edge and an arrow
  pointing up, to check the picture fits and is the right way round.
- **Panel Orientation**: horizontal (the default), or vertical for a panel
  standing on its end. Standing, the picture is 400 × 1920: this Mac on top,
  then the fleet's line and one card per machine, one under the other. It
  expects the panel turned a quarter clockwise from lying; turned the other
  way, also choose Rotate Picture 180°.
- **Rotate Picture 180°**: for a panel mounted upside down.
- **Floating Window**: off, the strip (the panel's picture) or a square, at
  75%, 50% or 25% of 1920 × 400 or 400 × 400 points. Drag it anywhere; near an
  edge of the screen it snaps to it. Right-click it (or Control-click) for this
  menu.
- **Edit Layout…**: arrange the widgets; see [Widgets](#widgets).
- **Claude Code**: a macOS notification, or a sound, when a Claude Code session
  replies. Both are off until you choose them.
- **Appearance**: match the system, light or dark.
- **Language**: match the system, English or 简体中文.
- **Edit Settings…**: opens the settings file. Changes apply within a few seconds.
- **Start at Login**.

Settings live in `~/.config/fleetstrip/settings.toml`, read by both the app
and the `fleetstrip` command. (Settings from earlier versions, in
`~/Library/Application Support/FleetStrip`, are copied there once.)

```toml
language = "auto"      # auto, en, zh-Hans
appearance = "auto"    # auto, light, dark

[sparkdash]
enabled = true
address = "http://127.0.0.1:5555"

[display]
orientation = "horizontal"   # horizontal, vertical
rotate_180 = false
output_height = 400

[window]
show = "off"           # off, strip, square
size = 50              # 75, 50, 25
```

To read the machines directly instead of through sparkDash, add one
`[[machines]]` table per machine. When any are listed, sparkDash is not used.

```toml
[[machines]]
name = "DGX-Spark0"        # name on the strip; default: the host name
ssh = "me@spark0.local"    # as ssh takes it: a Host from ~/.ssh/config, user@host
head = true                # the head node of a cluster
llm_ports = [8000]         # LLM servers on this machine

[[machines]]
name = "RTX5090"
ssh = "me@gaming-pc"
os = "windows"             # linux (default) or windows
```

Each machine must accept key login without a prompt: `ssh me@spark0.local true`
should succeed in Terminal first. Windows needs the OpenSSH server.
`fleetstrip snapshot out.png live` reports each machine as online or gives
ssh's error.

## Widgets

Every picture is a grid of nearly square cells: 20 × 4 on the panel lying
down, 4 × 20 standing on its end, and 4 × 4 in the floating window's square.
A widget covers a block of cells in one of the sizes it is made for, and
widgets never overlap. Each picture has two layouts, one for when the fleet has
machines in it and one for this Mac alone; until you change them they are the
pictures shown above.

| Widget | Sizes (columns × rows) |
|---|---|
| Clock | 2×1, 2×2, 4×2, 4×4 |
| CPU | 2×2, 4×2, 3×4, 4×4, 5×4, 4×5 |
| GPU | 2×2, 4×2, 4×3, 3×4, 4×4 |
| Memory | 2×2, 4×2, 3×4, 4×4 |
| Temperature & Power | 4×1, 2×2, 4×2 |
| Network | 2×2, 4×2, 4×3 (with the disk) |
| Disk | 4×1, 2×2 |
| This Mac: the time and its load in one card | 4×4, 5×4, 4×5 |
| Fleet Summary | 4×1, 4×2, and one row 6 to 20 wide |
| Machine: one machine, by name | 2×2, 3×3, 4×3 |
| Other Machines: the rest, taking turns when they do not fit | any, from 2×2 |
| LLM Serving: what the fleet's model servers do | 4×1, 2×2, 4×2, 4×3, 4×4 |
| Weather | 2×2, 4×2, 4×4 |
| Stocks | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Claude Code: the sessions on this Mac, and which have replied | 4×1, 2×2, 4×2, 4×3, 4×4, 4×6, 8×2, 8×3, 8×4 |
| Claude Usage: how much of the plan's 5-hour and weekly limits is used | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Claude Tokens: the tokens Claude Code used on this Mac, today and this week | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Pictures & Videos: a folder of them taking turns, or one file | any, from 2×2 |

To change a layout, choose **Edit Layout…** in the menu. The floating window
opens large with the panel's picture (or the square, if the window shows the
square), and the panel follows each change:

- Drag a widget to move it; drag the dot at its bottom-right corner to resize it.
- Right-click a free cell to add a widget there, or a widget for its size, its
  options (which machine, the city, the symbols) or to remove it.
- The same menu switches to the other pictures and layouts, puts a layout back
  to its default, and ends editing.

What a widget needs (weather, quotes, Claude's usage and tokens, the Claude
Code sessions, pictures and videos) is read only while it is on show: in the
panel's layout while a panel is connected, in the floating window's while the
window is open, or in the layout being edited. A widget only in a layout not on
show reads nothing; when its layout comes on show, its figures take a few
seconds to arrive. This Mac's own readings and the machines of the fleet are
read all the time: they are cheap, and the fleet decides which layout is on
show.

Layouts are kept in the settings file, one table per widget, and can also be
written by hand:

```toml
[[layout.strip.alone]]       # strip, standing or square; fleet or alone
widget = "weather"
city = "Shanghai"            # left out: the city of this Mac's time zone
at = [0, 0]                  # top-left cell: [column, row]
size = [4, 4]                # [columns, rows]

[[layout.strip.alone]]
widget = "stocks"
symbols = ["AAPL", "NVDA", "^GSPC", "600519.SS"]
at = [4, 0]
size = [4, 4]
```

**LLM Serving** sums up the LLM servers of the fleet (the `llm_ports` of each
machine, or sparkDash's): the tokens they generate per second, with a chart of
the last five minutes, and the tokens they read in; the running and queued
requests, a queue lighting the card's border; and, on servers whose `/metrics`
publish them, the mean time to the first token and the share of prompt tokens
served from the cache over the last five minutes, and how full the KV cache is
(vLLM, SGLang, llama.cpp) or how many tokens the running requests hold. The
larger cards list each server with its model and machine.

**Pictures & Videos** shows a folder of pictures and videos, taking turns in
the order of their names (or shuffled), or one file; right-click it while
editing to choose them, how long each picture shows (10 seconds unless you
choose otherwise), and whether pictures fill the card or show whole. Each
picture fades into the next. Pictures are read by macOS itself, with ImageIO
(JPEG, PNG, HEIC, GIF, TIFF, WebP and more), scaled down to the widget and
turned upright as their camera wrote; animated ones (GIF, animated PNG and
WebP) move at their own pace. Videos are read by macOS too, with AVFoundation
(MP4, MOV, M4V; H.264, HEVC, ProRes and the rest macOS plays), decoded in
hardware, scaled to the widget and turned upright, and play to their end at 10
frames a second, without sound; a video alone plays over and over. Formats
macOS does not play (MKV, WebM, AVI and the like) are passed over: convert them
to MP4 to show them. While a picture moves, the panel and the window are drawn
ten times a second instead of once. A folder is read again each time round, so
pictures added to it come up.

```toml
[[layout.strip.alone]]
widget = "media"
path = "~/Pictures/Panel"    # a folder, or one file
seconds = 30                 # each picture; left out, 10
fit = true                   # whole, not cut to fill the card
shuffle = true               # a random order
at = [0, 0]
size = [8, 4]
```

**Weather** comes from [Open-Meteo](https://open-meteo.com), which needs no
key: the place is looked up by name, then its forecast is read every 15
minutes. `[weather] unit` is `auto` (as in Language & Region), `celsius` or
`fahrenheit`.

**Stocks** come from Yahoo Finance's chart service, which needs no key. Symbols
are written as Yahoo writes them: `AAPL`, `^GSPC` (S&P 500), `600519.SS`
(Shanghai), `0700.HK`, `BTC-USD`. The Mac's Stocks app keeps its watchlist
where other apps cannot read it, so the widget has its own list. Quotes are
read every minute while a market is open and every ten minutes otherwise, and
some exchanges' quotes are delayed. `[stocks] rising` is the colour of a rise:
`auto` (red in Chinese, as markets in China show it, green otherwise), `green`
or `red`.

Both are read over https with the system's `curl`, and only while such a
widget is on show.

**Claude Code** lists the Claude Code sessions running on this Mac, in a
terminal, in VS Code or elsewhere, as Claude Code itself records them in
`~/.claude/sessions`: each session's name, its folder, where it runs and
whether it is working. Only those records are read, never a conversation, and
nothing leaves the Mac. A session that stops working has replied: its row and
the widget's border light up, blinking for the first ten seconds, until you
write to it again or click it in the floating window. A click also brings its
app to the front (for an editor, the window with the session's folder). The
menu's **Claude Code** submenu adds a notification or a sound for each reply:

```toml
[claude]
notify = false   # a macOS notification when a session replies
sound = false    # a sound when a session replies
```

The records are Claude Code's own and not documented, so a later version of
Claude Code may change them; sessions FleetStrip cannot read are left out.

**Claude Usage** shows what Claude Code's `/usage` shows on a Pro or Max plan:
how much of the 5-hour window and of the week is used, and of the week of a
single model when the plan has one, with when each starts again. A thin mark
across each bar shows how much of its window has gone by, so a bar that runs
past its mark is using the limit faster than it renews. From 75% a bar turns
amber, from 90% red, and the card's border with it (the marks Claude Code uses).

Claude Code keeps the usage it last heard in `~/.claude.json`; FleetStrip reads
only that entry. To keep it fresh it runs `claude -p /usage` every 5 minutes
while a session on this Mac is working, and every hour otherwise. That
is Claude Code's own command, run with Claude Code's own sign-in: no model is
called, it costs nothing against the limits, it saves no session and runs none
of your hooks. FleetStrip never reads the sign-in itself. It finds `claude`
where its installers put it, on the `PATH`, or as the program a running
session runs (the one inside the VS Code extension, for example). The usage
counts every Claude app on the plan, not only this Mac. When `/usage` brings
nothing new, FleetStrip asks `claude auth status` why: signed out, the widget
says so (`claude -p /usage` then asks for no sign-in and opens nothing); signed
in with an API key, there are no plan limits to show.

**Claude Tokens** counts the tokens Claude Code used on this Mac today and on
each of the last seven days, from the conversations it keeps in
`~/.claude/projects` (subagents' included): input, output, cache writes and
cache reads, and what they would cost at API prices, from the price list
Claude Code keeps in `~/.claude.json`. A plan does not bill by token, so the
cost is only a measure. Only each reply's token counts, model and time are
read, never what was said. The files are read at low priority on a thread of
their own, a week of them at first and then only what is added, every 10
seconds. Claude apps other than Claude Code, and other machines, are not
counted. Most of the tokens are cache reads: each request reads the
conversation so far again from the cache, at a tenth of the price or less.

## Development

```sh
cargo test
cargo run --release -- snapshot out.png live      # draw one picture, no panel needed
cargo run --release -- snapshot out.png busy --lang en --appearance light
cargo run --release -- snapshot out.png demo --vertical   # as drawn for a panel on its end
cargo run --release -- snapshot out.png demo-widgets --edit   # every kind of widget, with the editor's marks
```

The pictures in this README come from the `demo` mode, which uses fixed sample
data only, drawn inside the panel's case:

```sh
cargo run --release -- snapshot docs/images/fleet-dark.png demo --lang en --appearance dark
cargo run --release -- snapshot docs/images/fleet-light.png demo --lang en --appearance light
cargo run --release --example device-frame -- docs/images/fleet-dark.png docs/images/fleet-dark.png
cargo run --release --example device-frame -- docs/images/fleet-light.png docs/images/fleet-light.png
```

Snapshot modes: `local`, `live`, `demo`, `demo-local`, `demo-widgets`, `busy`,
`many`, `few`, `calibration`, and `square` and `demo-square` for the floating
window's square. `local` and `live` use the settings file's layouts (and read
real weather and quotes if they show any); the `demo` modes use the default
layouts, or for `demo-widgets` one with every kind of widget. `--scale 1.5`
draws at that many pixels per unit, as the floating window does. `--vertical`
draws the panel's picture standing, as for a panel on its end. `--edit` adds
what the layout editor shows.

Environment variables for checking a running build:

- `FLEETSTRIP_DUMP=/path/frame.jpg` writes every picture sent to the panel.
- `FLEETSTRIP_TIMING=1` prints how long reading, drawing, encoding and sending take.

Code map:

| Path | What it does |
|---|---|
| `src/panel/` | USB driver for the panel ([nusb](https://crates.io/crates/nusb), pure Rust) |
| `src/metrics/` | Readings of this machine (macOS: Mach, sysctl, IOKit, SMC) |
| `src/fleet/` | Fleet sources (SSH, sparkDash) |
| `src/layout.rs` | The grid, the kinds of widget and their sizes, the default layouts |
| `src/widgets/` | Each widget's card, at each of its sizes |
| `src/screens.rs` | A layout's widgets on a picture, the editor's marks, the calibration picture |
| `src/editor.rs` | What dragging and the editing menu do to a layout |
| `src/feeds/` | Weather (Open-Meteo) and quotes (Yahoo Finance) |
| `src/claude.rs` | The Claude Code sessions on this Mac, and which have replied |
| `src/claude_usage.rs` | How much of the Claude plan's limits is used, as Claude Code's `/usage` hears it |
| `src/claude_tokens.rs` | The tokens Claude Code used on this Mac, counted from its conversations |
| `src/media.rs` | Pictures and videos for the media widget, read with ImageIO and AVFoundation |
| `src/i18n.rs` | Every word the user sees, per language |
| `src/theme.rs` | Light and dark colours |
| `src/render/` | Drawing and text on a CPU canvas ([tiny-skia](https://crates.io/crates/tiny-skia), [rustybuzz](https://crates.io/crates/rustybuzz)) |
| `src/output.rs` | Rotation, padding and JPEG encoding ([mozjpeg](https://crates.io/crates/mozjpeg)) |
| `src/engine.rs` | The once-a-second loop |
| `src/floating.rs` | Size of the floating window and where it snaps (the window itself is in `src/platform/`) |
| `src/app.rs` | Menu bar icon and menu ([tray-icon](https://crates.io/crates/tray-icon)) |
| `src/platform/` | What differs per operating system |

## Translations

All user-facing text lives in [`src/i18n.rs`](src/i18n.rs): one `Strings` table
per language. To add a language, add a table and a `Lang` variant; code
comments and logs stay in English.

## Roadmap

- Signed and notarized release builds, Homebrew cask
- Linux (for example on a DGX Spark itself), then Windows
- More fleet sources

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Thermalright and Trofeo are trademarks of their respective owners. FleetStrip is
an independent project, not affiliated with or endorsed by Thermalright.
