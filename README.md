# <img src="docs/images/icon.webp" alt="" width="56" align="absmiddle"> FleetStrip

A live status strip for your Mac and the machines around it. FleetStrip drives
USB LCD panels such as the **Thermalright Trofeo Vision 11.3"** from macOS,
Windows or Linux, and shows the computer it runs on next to the other machines
you run, such as a cluster of NVIDIA DGX Sparks.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/fleet-light.webp">
  <img src="docs/images/fleet-dark.webp" alt="FleetStrip on a 1920 × 400 panel: a Mac mini next to four DGX Sparks and an RTX 5090 PC" width="100%">
</picture>

<sub>This Mac next to five machines on a 1920 × 400 Trofeo Vision panel. Sample data.</sub>

[中文说明](README.zh-CN.md) · [Guide](docs/guide.md)

- **Your Mac and your fleet, side by side**: this Mac's CPU, GPU, memory,
  temperature and power next to every machine's GPU, memory and alerts, read
  over SSH. With no fleet, the Mac fills the strip.
- **Widgets you arrange**: drag widgets around a grid to move, resize, add
  and remove them.
- **Desktops**: as many sets of widgets as you like, switched from the menu bar
  or with a swipe on the floating window, or taking turns every few minutes.
- **On your screen too**: a floating window shows the same picture, or a square
  of widgets, and works without a panel.
- **On Windows and Linux as well**, with the same menu, floating window, layout
  editor and settings window. On Linux it runs as a service, also on a machine
  without a screen or anyone logged in, such as a DGX Spark.
- **Light**: about 3% of one CPU core and 40 MB of memory on a Mac mini. No
  drivers, and no admin rights but for one udev rule on Linux.
- **Read-only**: it only ever reads from your machines, and goes online only
  for the widgets that need to, once you add one: weather, sunrise and sunset,
  air quality, stocks, Claude and Codex usage, and a clock's city it does not
  know.
- **English, 简体中文 and 繁體中文, light and dark.**

## Widgets

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/widgets-light.webp">
  <img src="docs/images/widgets-dark.webp" alt="Widgets on the panel: Claude Code sessions, Claude usage and tokens, LLM serving, weather, stocks and a picture" width="100%">
</picture>

<sub>Some of the widgets, in a layout of your own. Sample data.</sub>

Every widget on its own:

<table>
<tr><th colspan="3" align="left">This Mac</th></tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/clock.webp" alt="Clock" width="75%">
<br>Clock
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/analog-clock.webp" alt="Analog Clock" width="36%">
<br>Analog Clock
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/world-clock.webp" alt="World Clock" width="75%">
<br>World Clock
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/cpu.webp" alt="CPU" width="75%">
<br>CPU
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/gpu.webp" alt="GPU" width="75%">
<br>GPU
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/memory.webp" alt="Memory" width="75%">
<br>Memory
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/sensors.webp" alt="Temperature &amp; Power" width="75%">
<br>Temperature &amp; Power
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/network.webp" alt="Network" width="75%">
<br>Network
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/this-mac.webp" alt="This Mac" width="75%">
<br>This Mac
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/disk.webp" alt="Disk" width="36%">
<br>Disk
</td>
<td width="33%"></td>
<td width="33%"></td>
</tr>
<tr><th colspan="3" align="left">Fleet</th></tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/fleet.webp" alt="Fleet Summary" width="75%">
<br>Fleet Summary
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/machines.webp" alt="Other Machines" width="75%">
<br>Other Machines
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/llm.webp" alt="LLM Serving" width="75%">
<br>LLM Serving
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/machine.webp" alt="Machine" width="75%">
<br>Machine
</td>
<td width="33%"></td>
<td width="33%"></td>
</tr>
<tr><th colspan="3" align="left">More</th></tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/claude.webp" alt="Claude Code" width="75%">
<br>Claude Code
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/claude-usage.webp" alt="Claude Usage" width="75%">
<br>Claude Usage
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/claude-tokens.webp" alt="Claude Tokens" width="75%">
<br>Claude Tokens
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/codex.webp" alt="Codex" width="75%">
<br>Codex
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/codex-usage.webp" alt="Codex Usage" width="75%">
<br>Codex Usage
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/codex-tokens.webp" alt="Codex Tokens" width="75%">
<br>Codex Tokens
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/weather.webp" alt="Weather" width="75%">
<br>Weather
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/sun.webp" alt="Sunrise &amp; Sunset" width="75%">
<br>Sunrise &amp; Sunset
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/air-quality.webp" alt="Air Quality" width="75%">
<br>Air Quality
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/stocks.webp" alt="Stocks" width="75%">
<br>Stocks
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/countdown.webp" alt="Countdown" width="75%">
<br>Countdown
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/calendar.webp" alt="Calendar" width="75%">
<br>Calendar
</td>
</tr>
<tr>
<td width="33%" valign="top">
<img src="docs/images/widgets/lunar.webp" alt="Chinese Calendar" width="75%">
<br>Chinese Calendar
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/sky.webp" alt="Night Sky" width="75%">
<br>Night Sky
</td>
<td width="33%" valign="top">
<img src="docs/images/widgets/media.webp" alt="Pictures &amp; Videos" width="75%">
<br>Pictures &amp; Videos
</td>
</tr>
</table>

| Widget | What it shows |
|---|---|
| **This Mac** | The clock (in figures, on a dial, or for a few cities at once), CPU, GPU, memory, temperature and power, network and disk, each on a card of its own or all in one |
| **Fleet** | A summary line, one machine by name, or all the others, taking turns when they do not fit |
| **LLM Serving** | Your model servers: tokens per second, running and queued requests, time to first token, cache hits, tokens read in and written out |
| **Weather** | The forecast for any city, from Open-Meteo |
| **Sunrise & Sunset** | When the sun rises and sets in any city, and where it is now |
| **Air Quality** | The air quality index of any city, its particles and gases, and the day before and after |
| **Stocks** | Quotes for any symbols, from Yahoo Finance |
| **Countdown** | The days until New Year's Day, a festival or a date of your own, to the second on the last day |
| **Calendar** | This month's days, today marked; in Chinese, each day's lunar date, festival or solar term |
| **Chinese Calendar** | The lunar date, the coming solar term and the traditional festivals |
| **Night Sky** | The sky over any city right now: the stars and constellations, the Milky Way, the moon in its phase and the planets |
| **Claude Code** | The Claude Code sessions on this Mac, lighting up when one replies, with a notification or sound if you like |
| **Claude Usage** | How much of your Claude plan's 5-hour and weekly limits is used, and when they reset |
| **Claude Tokens** | The tokens Claude Code used today, this week and in the last 30 days, and what they would cost at API prices |
| **Codex** | The Codex threads on this Mac, in the Codex app, a terminal or VS Code, lighting up when one replies |
| **Codex Usage** | How much of your ChatGPT plan's Codex limits is used, and when they reset |
| **Codex Tokens** | The tokens Codex used today, this week and in the last 30 days, by model |
| **Pictures & Videos** | A folder of photos, animated pictures and videos taking turns |

A widget reads its data only while it is on show. The
[guide](docs/guide.md#each-widget) tells where each one's data comes from.

## Supported panels

| Panel | Status |
|---|---|
| Thermalright Trofeo Vision 11.3" (USB `0416:5408`) | Tested, 1920 × 400 |
| Thermalright Trofeo Vision 1280 × 480 (USB `0416:5302`) | Tested |
| Trofeo Vision 9.16", 1920 × 462 (USB `0416:5408`), and panels with USB `0416:5409` | Untested |
| Screens on Thermalright coolers, 240 × 240 to 1600 × 720 (USB `0416:5302`, `0416:5406`, `0418:5303`, `0418:5304`, `87ad:70db`) | Untested |
| Older screens that are USB storage devices (USB `0402:3922`, `87cd:70db`) | Not supported: macOS keeps these to itself |

The untested ones are written from the protocol as others describe it; if you
have one, please tell how it goes. Several can be plugged in: FleetStrip uses
one at a time, and the menu switches between them. Each shape of panel has its
own layouts, fitted from the 1920 × 400 one until you change them.

The panel's own software runs on Windows only; on a Mac without FleetStrip it
just shows its logo. On Windows, quit that software before starting FleetStrip:
only one program can use a panel at a time. The wire formats are in [docs/protocol.md](docs/protocol.md).

## Install

### macOS

You need macOS 13 or later on Apple Silicon. Signed builds are not published
yet; to build from source you need [Rust](https://rustup.rs) and the Xcode
command line tools:

```sh
git clone https://github.com/hey-koko-app/koko-fleetstrip.git
cd koko-fleetstrip
scripts/bundle-macos.sh
open target/release/FleetStrip.app
```

Copy `FleetStrip.app` to `/Applications` to keep it.

### Windows

Tried on Windows 11 with an RTX 5090 and the 1280 × 480 Trofeo Vision, which
takes no driver and no administrator. You need [Rust](https://rustup.rs) and the
C++ build tools it asks for:

```powershell
git clone https://github.com/hey-koko-app/koko-fleetstrip.git
cd koko-fleetstrip
cargo build --release
target\release\fleetstrip.exe install
```

This puts FleetStrip into the Start menu and the list of installed apps, for you
alone, and starts it. The program tried was built on a Mac; a build on Windows
itself is untested. [docs/windows.md](docs/windows.md) has the steps for both,
and what FleetStrip does not read on Windows.

### Linux

Tried on a DGX Spark (Ubuntu 24.04, Arm) with the 1280 × 480 Trofeo Vision. You
need [Rust](https://rustup.rs), a C compiler and `fontconfig`:

```sh
git clone https://github.com/hey-koko-app/koko-fleetstrip.git
cd koko-fleetstrip
scripts/setup-linux.sh install
```

This builds FleetStrip, lets your user open the panel (with `sudo`, once) and
starts it as a service. On a desktop, start **FleetStrip** from the menu of apps
for its menu and windows. `scripts/setup-linux.sh uninstall` takes it away again;
[docs/linux.md](docs/linux.md) has the options and the steps by hand.

## Getting started

On a Mac:

1. FleetStrip lives in the menu bar. Plug in the panel, or choose
   **Floating Window** to see it on screen.
2. To add your machines, choose **Settings… ▸ General ▸ Edit Settings File…**
   and list them. Each needs to accept `ssh` with a key:

   ```toml
   [[machines]]
   name = "DGX-Spark0"
   ssh = "me@spark0.local"
   llm_ports = [8000]       # optional: LLM servers to watch
   ```

3. To arrange the widgets, choose **Edit Layout…**, then drag them; click **+**
   to drag in new ones. For another desktop, choose **Desktop ▸ New Desktop…**.

On Windows, the icon is in the taskbar's corner, and on a Linux desktop in the
bar; the rest is the same.

On Linux without a desktop there is no menu: list your machines, and choose and
place the widgets, in `~/.config/fleetstrip/settings.toml` ([how layouts are
written](docs/guide.md#layouts-in-the-settings-file)). Changes to the file apply
a few seconds after saving.

The [guide](docs/guide.md) covers every setting and widget.

## Development

```sh
cargo test
cargo run --release -- snapshot out.png demo   # draw one picture, no panel needed
```

See [docs/development.md](docs/development.md) for snapshots and a map of the code.

## Roadmap

- Signed and notarized release builds, Homebrew cask
- More fleet sources

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Thermalright and Trofeo are trademarks of their respective owners. FleetStrip is
an independent project, not affiliated with or endorsed by Thermalright.
