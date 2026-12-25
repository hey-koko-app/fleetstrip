# FleetStrip guide

Everything FleetStrip can do and how to set it up. For what FleetStrip is and
how to install it, see the [README](../README.md).

[中文](guide.zh-CN.md)

- [The menu](#the-menu)
- [The settings window](#the-settings-window)
- [The settings file](#the-settings-file)
- [The fleet](#the-fleet)
- [Desktops](#desktops)
- [Widgets and layouts](#widgets-and-layouts)
- [Each widget](#each-widget): [World Clock](#world-clock),
  [LLM Serving](#llm-serving), [Pictures & Videos](#pictures--videos),
  [Weather](#weather), [Sunrise & Sunset](#sunrise--sunset), [Air Quality](#air-quality),
  [Stocks](#stocks), [Countdown](#countdown), [Calendar](#calendar), [Chinese Calendar](#chinese-calendar),
  [Night Sky](#night-sky),
  [Claude Code](#claude-code),
  [Claude Usage](#claude-usage), [Claude Tokens](#claude-tokens),
  [Codex](#codex), [Codex Usage](#codex-usage), [Codex Tokens](#codex-tokens)

## The menu

FleetStrip lives in the menu bar. Its menu shows whether the panel and the
machines are connected, with the panel's model and serial number (cut short
where the line gets long; the settings window has it all), and offers:

- **Panel in Use**, while several panels are plugged in: which of them
  FleetStrip uses; see [Several panels](#several-panels).
- **Desktop**: the desktops, to choose one, and **New Desktop…**; see
  [Desktops](#desktops).
- **Previous Desktop** (⌃⌥⌘←) and **Next Desktop** (⌃⌥⌘→). The shortcuts work
  whichever app is in front.
- **Floating Window**: turns the floating window on, as it last was, or off.
- **Edit Layout…**: arrange the widgets and the desktops; see
  [Widgets and layouts](#widgets-and-layouts).
- **Settings…**: opens the [settings window](#the-settings-window).

Right-click the floating window (or Control-click it) for the same menu.

Only one program can drive the panel at a time, so quit any other panel
software first.

### Several panels

FleetStrip uses one panel at a time. With several plugged in it takes the
first it finds; choose another under **Panel in Use** in the menu, or in the
settings window's **Panel** tab. The change shows at once, and the panel left
gets no more pictures (the 11.3" one goes back to its logo). FleetStrip remembers the one chosen: while that is not
plugged in, it uses another that is, and returns to it when it is back.

Panels differ in size, and so do their layouts. Every desktop has one for each
shape of panel. Until you change it, FleetStrip fits it from the desktop's
1920 × 400 layout: the same widgets in the same order, smaller where they have
to be, without the smallest ones where not all fit. Change it with **Edit
Layout…** while that panel is in use, or choose the panel's picture in the
editor's right-click menu; from then on it stays as you made it, and the other
panels' layouts as they are. **Reset Layout ▸ Follow the 1920 × 400 Layout** in
the same menu gives up your changes and has it follow again.

A desktop you made on another panel has no 1920 × 400 layout yet. That is then
fitted from the one you made, until you change it.

Swapping panels works too: unplug one, plug in another, and FleetStrip goes on
with that one within a few seconds, with its own layouts, brightness and
orientation.

A panel is listed by its USB ID until it was first used, then by its name.

## The settings window

Choose **Settings…** in the menu. Every change applies at once.

**General**

- **Panel**: whether the panel is connected, its model and its serial number, in
  full; select the text to copy it.
- **Language**: match the system, English, 简体中文 or 繁體中文 (as written in
  Taiwan; matching the system, also for Chinese of Hong Kong and Macau).
- **Appearance** of the panel and the floating window: match the system, light
  or dark.
- **Font for letters & digits** and **Font for Chinese**: the fonts every
  widget writes in. For letters and digits: SF Pro Rounded (the default), New
  York, Avenir Next, Helvetica Neue or SF Mono; for Chinese: Yuanti SC
  (rounded, the default), PingFang SC, Hiragino Sans GB, Lantinghei SC, Songti
  SC, Kaiti SC, Hannotate SC or HanziPen SC. **Other…** takes any font installed on this
  Mac, by its family name as Font Book shows it. A font this Mac does not have
  is greyed out; Yuanti SC, Lantinghei SC, Kaiti SC, Hannotate SC and HanziPen
  SC are among the fonts macOS downloads by itself, and Font Book downloads
  them at once. Until a font is there, the default stands in for it. A
  character neither font has, such as Korean, Thai or Arabic, is drawn in the
  font macOS itself would use for it; emoji still show as a box.
- **Start at login**.
- **Edit Settings File…**: opens the [settings file](#the-settings-file), where
  the machines and a few more settings are listed.

**Panel**

Brightness, orientation and rotation are each panel's own once FleetStrip
knows more than one.

- **Panel in Use**: which of the panels plugged in FleetStrip uses; see
  [Several panels](#several-panels).
- **Brightness**: the panel's brightness, a slider from 10% to 100% (90% at
  first); the panel follows as it is dragged. The panel cannot dim its own
  backlight, so FleetStrip darkens the picture itself, as Thermalright's app
  does: black stays as black as the panel shows it, and the panel uses as
  much power.
- **Orientation**: horizontal (the default), or vertical for a panel
  standing on its end. Standing, the 11.3" panel's picture is 400 × 1920: this Mac on top,
  then the fleet's line and one card per machine, one under the other. It
  expects the panel turned a quarter clockwise from lying; turned the other
  way, also choose Rotate picture 180°.
- **Rotate picture 180°**: for a panel mounted upside down.
- **Show Calibration Picture**: three coloured lines on every edge and an arrow
  pointing up, to check the picture fits and is the right way round.

**Floating Window**

- **Show**: off, the strip (the panel's picture) or a square.
- **Size**: 75%, 50% or 25% of 1920 × 400 or 400 × 400 points. The strip has the
  shape of the panel in use, about 400 points high.
- **Opacity**: 100% (the default), 75% or 50%. Less, and what is under the
  window shows through. While you edit a layout the window is always opaque.

The window stays above other windows, except the settings window while you use
that, without taking the focus, and works without a panel. Drag it anywhere; near an edge of the screen it snaps to it. Swipe
sideways on it to go to another desktop. With the mouse over it, a × shows on
its top-right corner, which turns the window off, and a button with a double
arrow on its bottom-right corner: drag it to make the window 75%, 50% or 25%,
or click it to choose one from a menu.

**Desktops**

- **Take turns**: have the desktops come on one after another; see
  [Desktops](#desktops).
- **Desktops**: a list with a line for each desktop, which scrolls when there
  are many. Check the desktops that take turns; click a name to change it, and
  press Return or click elsewhere to keep it, or Esc to leave it as it was; the
  arrows move a desktop up or down, and the bin deletes it, after asking.
  FleetStrip's own two cannot be renamed or deleted.

**Notifications**

- **Claude Code**: a macOS notification, or a sound, when a Claude Code session
  replies. Both are off until you choose them.
- **Codex**: the same when a Codex thread replies.

## The settings file

The settings window writes to `~/.config/fleetstrip/settings.toml`, read by both
the app and the `fleetstrip` command. You can also edit it by hand, with **Edit
Settings File…** in the window's General tab: changes apply within a few
seconds. (Settings from earlier versions, in
`~/Library/Application Support/FleetStrip`, are copied there once.)

```toml
language = "auto"      # auto, en, zh-Hans, zh-Hant
appearance = "auto"    # auto, light, dark

[display]
panel = "0416:5302"          # the panel to use of several, by its id below; left out, the first
orientation = "horizontal"   # horizontal, vertical
rotate_180 = false
output_height = 400          # of the 11.3" panel only; others take their own height
brightness = 90              # 10 to 100 percent
smooth_video = true          # false: videos at 10 frames a second (20 on 1280 × 480), colour kept sharp

[[panels]]             # one per panel known; FleetStrip adds them
id = "0416:5302"
name = "Trofeo Vision 1280 × 480"
size = [1280, 480]
brightness = 60        # this and orientation, rotate_180: for this panel instead of [display]

[window]
show = "off"           # off, strip, square
size = 50              # 75, 50, 25
edit_size = 75         # 100, 75, 50: the same while a layout is edited
opacity = 100          # 100, 75, 50: less shows what is under the window
```

The settings for single widgets are with each widget below.

## The fleet

FleetStrip reads each machine itself over SSH, so nothing else needs to run.
When no machine is listed or none answers, the Fleet desktop gives way to This
Mac (see [Desktops](#desktops)).

Add one `[[machines]]` table per machine:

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

For each machine FleetStrip keeps a single `ssh` connection open, using your
own `~/.ssh/config` and keys (no password prompts), and runs a small read-only
script that prints a reading every two seconds:

- Linux: `nvidia-smi`, or without it `/sys/class/drm` for AMD's and Intel's GPUs; `/proc/stat`,
  `/proc/meminfo`.
- Windows: `nvidia-smi`, or without it the counts Windows keeps of any GPU, and
  CIM, through PowerShell.
- LLM servers on the ports you list: their Prometheus `/metrics` and
  `/v1/models`, read with `curl` on the machine itself (vLLM, SGLang,
  llama.cpp and others that publish token counters).

More than five machines take turns on the strip.

Alerts come from the GPU's temperature (85 °C warns, 90 °C is critical) and
the memory still available (under 3 GB warns, under 1.5 GB is critical). A
Spark's whole-machine power is an estimate: GPU + 20 W.

### Machines behind a head node

When a cluster's machines are wired to its head node (the DGX Spark's CX7
ports, say), the Mac can connect to the head alone and let the head read the
others over that cable. Name the head in `via`, and write `ssh` as the head
reaches the machine, from the head's own `~/.ssh/config`:

```toml
[[machines]]
name = "DGX-Spark0"
ssh = "me@spark0.local"
head = true

[[machines]]
name = "DGX-Spark1"
ssh = "DGX-Spark1"         # a Host in the head's ~/.ssh/config, or user@10.100.208.1
via = "DGX-Spark0"         # the name of the machine to read it through
```

The head must reach each machine by key without a prompt: `ssh DGX-Spark1 true`
should succeed on the head. The Mac then keeps one connection, to the head; the
head runs the same read-only script on each machine with its own `ssh`, and
tries a machine again five seconds after losing it. Both machines must run
Linux. When the head is unreachable, so are the machines behind it.

## Desktops

A desktop is a set of widgets with a name: one layout for the panel lying
down, one for it standing, and one for the floating window's square; panels of
other shapes [have their own](#several-panels). The panel
and the floating window always show the same desktop. FleetStrip comes with
two, **Fleet** (this Mac next to the machines) and **Local** (this Mac
alone); add as many as you like, such as one for your Claude Code sessions and
one for a folder of photos.

- **Switch** with ⌃⌥⌘← and ⌃⌥⌘→ (Control-Option-Command and an arrow key) in
  any app; in the menu, with **Previous Desktop** and **Next Desktop** or by
  name in the **Desktop** submenu; or by swiping sideways with two fingers on
  the floating window (a mouse's wheel works too): fingers to the left, or the
  wheel turned down, for the next one. The old picture moves
  aside and fades as the new one comes in (from the right for the next
  desktop, from the left for the one before), at 25 pictures a second (40 on
  the 1280 × 480 panel), and the
  new desktop's name shows at the bottom for a moment, with a dot for each
  desktop. From a terminal, `fleetstrip desktop next`, `previous` or a desktop's
  name does it as well.
- **Take turns**: in the settings window's **Desktops** tab, have the desktops
  come on one after another, every 5, 10 or 20 minutes, always coming in from
  the right. Uncheck there the desktops that should sit out. Choosing a desktop that sits
  out keeps it on until you choose another; any desktop chosen by hand gets a
  full turn before the next comes. Desktops do not take turns while a layout
  is edited, nor while the screen is locked; once it is unlocked, the desktop
  on show gets a full turn.
- **When no machine answers**, a desktop can give way to another: Fleet gives
  way to Local, as FleetStrip always did, and comes back by itself when the
  machines do. The Desktop submenu says when this happens. Choose it for any
  desktop while editing, under **Desktop ▸ When No Machine Answers, Show**.
- **Add** one with **Desktop ▸ New Desktop…** in the menu: it starts empty and
  opens in the editor, with the window to add widgets beside it.
- **Copy, rename, remove and reorder** desktops while editing a layout, in the
  right-click menu's **Desktop** submenu, which can add one too. Rename,
  reorder and delete them in the settings window's **Desktops** tab as well.
  FleetStrip's own two, Fleet and Local, can be moved but not renamed or
  deleted.

## Widgets and layouts

Every picture is a grid of nearly square cells: 20 × 4 on the panel lying
down, 4 × 20 standing on its end, and 4 × 4 in the floating window's square and
on square panels. A panel of another shape has four rows and as many columns as
its shape asks for, an even number so that widgets of two and four columns fill
it, such as 12 × 4 at 1280 × 480 (two rows on the lowest).
A widget covers a block of cells in one of the sizes it is made for, and
widgets never overlap. Each desktop has its own layout of each picture.

| Widget | Sizes (columns × rows) |
|---|---|
| Clock | 2×1, 2×2, 4×2, 4×4 |
| Analog Clock: the time on a dial, with a second hand, here or in another city | 2×2, 3×3, 4×2, 4×4 |
| World Clock: up to four cities, a dial each | 4×1, 6×1, 8×1, 4×2, 6×2, 8×2, 4×4 |
| CPU | 2×2, 4×2, 3×4, 4×4, 5×4, 4×5 |
| GPU: of a graphics card with memory of its own, also how full that is; at three rows or more its temperature and power, too | 2×2, 4×2, 4×3, 3×4, 4×4 |
| Memory | 2×2, 4×2, 3×4, 4×4 |
| Temperature & Power | 4×1, 2×2, 4×2 |
| Network | 2×2, 4×2, 4×3 (with the disk) |
| Disk | 4×1, 2×2 |
| This Mac: the time and its load in one card | 4×4, 5×4, 4×5 |
| Fleet Summary | 4×1, 4×2, and one row 6 to 20 wide |
| Machine: one machine, by name | 2×2, 3×3, 4×3 |
| Other Machines: the rest, taking turns when they do not fit | any, from 2×2 |
| LLM Serving | 4×1, 2×2, 4×2, 4×3, 4×4 |
| Weather | 2×2, 4×2, 4×4 |
| Sunrise & Sunset | 2×1, 4×1, 2×2, 4×2, 4×4 |
| Air Quality | 2×1, 4×1, 2×2, 4×2, 4×4 |
| Stocks | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Countdown | 2×1, 4×1, 2×2, 4×2 |
| Calendar: this month; on 8×4, the next one too | 2×2, 4×2, 4×4, 8×4 |
| Chinese Calendar | 2×1, 4×1, 2×2, 4×2, 4×4 |
| Night Sky | 2×2, 4×2, 4×4, 8×4 |
| Claude Code | 4×1, 2×2, 4×2, 4×3, 4×4, 4×6, 8×2, 8×3, 8×4 |
| Claude Usage | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Claude Tokens | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Codex | 4×1, 2×2, 4×2, 4×3, 4×4, 4×6, 8×2, 8×3, 8×4 |
| Codex Usage | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Codex Tokens | 2×1, 4×1, 2×2, 4×2, 4×3, 4×4 |
| Pictures & Videos | any, from 2×2 |

### Editing a layout

Choose **Edit Layout…** in the menu. The floating window opens large with the
chosen desktop's picture for the panel (or the square, if the window shows the
square), and the panel follows each change:

- Click the + on the window's top-left corner to add widgets. A window beside
  the layout shows a preview of every widget, with sample data:
  - Drag a preview onto the layout. Where it would land is outlined, and held
    still over other widgets it makes them give way, as when moving one.
  - Or click a preview, and it goes where there is room.
  - Choose another size under a preview to see it, and add it, at that size.
- Drag a widget to move it; drag the dot at its bottom-right corner to resize it.
  Held still over other widgets for half a second, it makes them slide out of
  the way to the nearest free cells, the ones it leaves included, if there is room.
- Drag anywhere off the widgets (a free cell, or the space between and around
  them) to move the window.
- Drag the same button on the window's bottom-right corner to show the layout at
  100%, 75% or 50%, or click it to choose one from a menu. A size the screen has
  no room for is not offered. The next time, editing opens at the size chosen.
- Click the × in the top-right corner of the widget under the mouse to remove it.
- Right-click a widget for its size, its options (which machine, the city or
  cities, the symbols, the date, the pictures) or to remove it. Right-click a
  free cell and choose **Add Widgets…** for the previews: those clicked then go
  near that cell.
- The same menu switches to another desktop or picture, manages the desktops,
  puts the picture back to the Fleet or This Mac layout or empties it, and ends
  editing.
- Click the × on the window's top-right corner to stop editing at once. Each
  change is kept as you make it, so there is nothing to save.

### What is read, and when

What a widget needs (weather, air quality, quotes, the time zones of clocks' cities,
Claude's usage and tokens, the Claude Code sessions, Codex's threads, usage and
tokens, pictures and videos) is read
only while it is on show: on the
desktop shown, in the panel's picture while a panel is connected and in the
floating window's while the window is open, or in the layout being edited. A
widget on no picture on show reads nothing. When you leave a desktop, its
widgets keep reading for five minutes, so that coming back finds them ready;
pictures and videos stop at once, and go on where they were when you come
back. On a desktop that was not shown for longer, figures take a few seconds to
arrive. This Mac's own readings and the machines of the fleet are read all the
time: they are cheap, and whether the machines answer decides what is shown.

### Layouts in the settings file

Desktops and their layouts are kept in the settings file, a table per
desktop followed by one per widget, and can also be written by hand:

```toml
current_desktop = "Markets"  # the desktop chosen

[[desktops]]
name = "Markets"
fallback = "Local"           # shown instead while no machine answers; left out, none
                             # preset = "fleet" or "alone": the layout of pictures not written

[[desktops.strip]]           # strip, standing or square; panels.12x4 for a panel of 12 x 4 cells
widget = "weather"
city = "Shanghai"            # left out: the city of this Mac's time zone
at = [0, 0]                  # top-left cell: [column, row]
size = [4, 4]                # [columns, rows]

[[desktops.strip]]
widget = "stocks"
symbols = ["AAPL", "NVDA", "^GSPC", "600519.SS"]
at = [4, 0]
size = [4, 4]
```

Layouts written by earlier versions (`[[layout.strip.fleet]]`) are moved into
the Fleet and Local desktops the first time the new version runs.

## Each widget

### World Clock

<img src="images/widgets/world-clock.webp" alt="World Clock" width="400">

Up to four cities side by side, each on a dial that is light by day (from 6 in
the morning to 6 in the evening there) and dark by night, with how its day and
time differ from here. While editing, right-click it and choose **Cities…** to
write them, separated by commas; this Mac's own time is shown as its time
zone's city.

A city's time zone is found without the network when it is a well-known city,
in English or Chinese (Beijing, 北京), a city a time zone is named after
(Tokyo, New York), or a time zone written as such (`Asia/Tokyo`, `UTC`); any
other city is looked up once with Open-Meteo's geocoding. The time there then
follows macOS's own time zone rules, summer time included.

The Analog Clock shows another city's time the same way, its name on the dial:
**City…** in its menu.

```toml
[[desktops.strip]]
widget = "world-clock"
cities = ["", "Beijing", "London", "America/New_York"]  # "" is this Mac's time
at = [0, 0]
size = [8, 2]
```

### LLM Serving

<img src="images/widgets/llm.webp" alt="LLM Serving" width="400">

Sums up the LLM servers of the fleet (the `llm_ports` of each machine):

- the tokens they generate per second, with a chart of the last five minutes,
  and the tokens they read in;
- on the 4×2 and larger cards, all the tokens they have read in and written
  out since they started, together (**Total**): from the servers' own counters,
  so it starts again from nought when a server restarts;
- the running and queued requests; a queue lights the card's border;
- on servers whose `/metrics` publish them: the mean time to the first token
  and the share of prompt tokens served from the cache over the last five
  minutes, and how full the KV cache is (vLLM, SGLang, llama.cpp) or how many
  tokens the running requests hold.

The larger cards list each server with its model and machine.

### Pictures & Videos

<img src="images/widgets/media.webp" alt="Pictures &amp; Videos" width="400">

Shows a folder of pictures and videos, taking turns in the order of their names
(or shuffled), or one file. Right-click it while editing to choose them, how
long each picture shows (10 seconds unless you choose otherwise), how they fit
the card and how fast videos play. Each picture fades into the next. A folder
is read again each time round, so pictures added to it come up.

- **Fit**: fill the card, cropping what is wider or taller (the default); show
  each whole, with space beside it or above and below; stretch it to the card;
  or show it whole on a blurred copy of itself that fills the card.
- **Playback Speed**: 2×, 1.5×, 1× (the default), 0.5× or 0.25×, for videos
  and animated pictures. Each widget has its own.
- **Where it was**: a widget not on show (another desktop, or no panel and no
  window) reads nothing, and shown again it goes on from the same picture, and
  in a video from the same moment, with the last picture shown at once. This
  lasts while FleetStrip runs.

```toml
[[desktops.strip]]
widget = "media"
path = "~/Pictures/Panel"    # a folder, or one file
seconds = 30                 # each picture; left out, 10
fit = "blur"                 # "fill" (left out), "whole", "stretch" or "blur"
speed = 0.5                  # videos at half speed; from 0.25 to 2, left out 1
shuffle = true               # a random order
at = [0, 0]
size = [8, 4]
```

- **Pictures** are read by macOS itself, with ImageIO (JPEG, PNG, HEIC, GIF,
  TIFF, WebP and more), scaled down to the widget and turned upright as their
  camera wrote. Animated ones (GIF, animated PNG and WebP) move at their own
  pace.
- **Videos** are read by macOS too, with AVFoundation (MP4, MOV, M4V; H.264,
  HEVC, ProRes and the rest macOS plays), decoded in hardware, scaled to the
  widget and turned upright. They play to their end at 20 frames a second (30 on
  the 1280 × 480 panel), at
  the widget's speed and without sound; a video alone plays over and over.
- Formats macOS does not play (MKV, WebM, AVI and the like) are passed over:
  convert them to MP4 to show them.
- What [Windows](windows.md#what-is-read-and-what-is-not-yet) and
  [Linux](linux.md#what-is-read-and-what-is-not-yet) read differs a little; both
  play MKV and AVI, too.

While a picture moves, the panel and the window are drawn 20 times a second (30
with the 1280 × 480 panel) instead of once, and the panel's pictures keep colour at half resolution
(JPEG 4:2:0), which the panel decodes twice as fast: coloured text softens a
little until the picture stands still again. With `smooth_video = false` in
`[display]`, colour stays at full resolution and pictures move 10 (20)
times a second.

### Weather

<img src="images/widgets/weather.webp" alt="Weather" width="400">

From [Open-Meteo](https://open-meteo.com), which needs no key: the place is
looked up by name, then its forecast is read every 15 minutes. Temperatures are
in °C or °F as the system's Language & Region settings have it; to choose for
one widget, use **Temperature Unit** in its menu while editing the layout. The
settings file sets what widgets without a choice of their own show:

```toml
[weather]
unit = "auto"    # auto (as in Language & Region), celsius, fahrenheit
```

### Sunrise & Sunset

<img src="images/widgets/sun.webp" alt="Sunrise & Sunset" width="400">

When the sun rises and sets, and the sun's way through the day: a curve over
the horizon, lit while the sun is up, with the sun where it is now and its
highest point marked with the time, noon by the sun. A full card
also tells when the sun next rises or sets, how long the day is, and how much
longer or shorter tomorrow is. The largest card (4×4) adds how long the days
are through the year, from January to December, with the longest and the
shortest day marked and their lengths, and today on it. Where the sun does not rise or set
(polar night, midnight sun) it says so. The times come with the weather's
forecast for the same city, from Open-Meteo, so a weather widget for the city
reads nothing more; the year's days are worked out on this Mac from where the
city is.

### Air Quality

<img src="images/widgets/air-quality.webp" alt="Air Quality" width="400">

The air quality index now, in the colour and words of its band, on a gauge of
the six bands; beside it PM2.5, PM10, ozone and nitrogen dioxide; and on a full
card the index each hour from a day ago to a day ahead. From Open-Meteo's
[air quality service](https://open-meteo.com/en/docs/air-quality-api), read
every half hour. The index is the US EPA's AQI; China's index has the same six
bands, whose Chinese names the widget uses.

Both take a city as the weather does: **City…** while editing, or `city` in
the settings file; left out, the city of this Mac's time zone.

### Stocks

<img src="images/widgets/stocks.webp" alt="Stocks" width="400">

From Yahoo Finance's chart service, which needs no key. Symbols are written as
Yahoo writes them: `AAPL`, `^GSPC` (S&P 500), `600519.SS` (Shanghai),
`0700.HK`, `BTC-USD`. The Mac's Stocks app keeps its watchlist where other
apps cannot read it, so the widget has its own list. Quotes are read every
minute while a market is open and every ten minutes otherwise, and some
exchanges' quotes are delayed.

```toml
[stocks]
rising = "auto"  # the colour of a rise: auto (red in Chinese, as markets in China show it, green otherwise), green, red
```

Weather, air quality and quotes are read over https with the system's `curl`, and only while
such a widget is on show.

### Countdown

<img src="images/widgets/countdown.webp" alt="Countdown" width="400">

The days until a date: the next New Year's Day unless you choose another, with
how much of the year has gone on a wide card. On the last day it counts down
the hours, minutes and seconds, on the day it says so, and after a date that
comes once it counts the days since. While editing, right-click it for
**Name…** and **Date…**: a date such as `2027-02-06`, or, to count down to
every year, a month and day such as `12-25`, a festival or solar term by name
(`Spring Festival`, `Mid-Autumn Festival`, `Winter Solstice`, or in Chinese,
`春节` or `春節`, `中秋`, `冬至`), or a lunar date such as `lunar 3-8` (in
Chinese, `农历 3-8` or `農曆 3-8`). A festival or
solar term names the countdown unless you name it.

```toml
widget = "countdown"
title = "Mum's birthday"   # left out: New Year, the festival or term, or Countdown
date = "lunar 3-8"         # left out: New Year's Day
```

### Calendar

<img src="images/widgets/calendar.webp" alt="Calendar" width="400">

This month's days in a grid, a week to a row, today marked, and the weekend in
colour. Weeks start on the day the system's region starts them (System
Settings ▸ General ▸ Language & Region). The 4×2 card puts today beside the
month: its weekday and number, and the next festival or solar term. The 4×4
card fills the first and last weeks with the days of the months around, and
8×4 shows the next month too. In Chinese, every day of the larger cards has
under it its festival or solar term, a festival kept on the same day every year
(New Year's Day, National Day, Christmas and the like; in Traditional Chinese,
none kept in mainland China alone), or else its lunar date,
from the same tables as the Chinese calendar's. Where there is no such line,
in English and on the smaller cards, a small dot under a day marks a festival
(orange) or a solar term (green).

### Chinese Calendar

<img src="images/widgets/lunar.webp" alt="Chinese Calendar" width="400">

Today in the Chinese calendar: the lunar date and the year's stem, branch and
animal, the coming solar term, and the coming traditional festivals (New
Year's Eve, the Spring and Lantern Festivals, Qingming, the Dragon Boat
Festival, Qixi, the Mid-Autumn Festival, Double Ninth, Laba), with how many
days until each. Worked out on this Mac, from the Hong Kong Observatory's
tables of lunar months and solar terms, for the lunar years 1901 to 2099;
`scripts/lunar-tables.py` makes the tables again.

### Night Sky

<img src="images/widgets/sky.webp" alt="Night Sky" width="400">

The sky over a city right now, as a round chart of all of it above the
horizon: the zenith in the middle, north at the top and east on the left, as
when you lie on your back and look up. It shows the stars down to magnitude
5.5, the constellations' figures, the Milky Way, the moon in its phase, the
bright planets and, by day, the sun, in a sky as light or dark as it is there:
the stars come out as the twilight deepens. On the larger cards the planets,
the brightest stars (in white) and the larger constellations (in blue) are
named where there is room, each name on a halo of the sky so that the lines
behind it stop short of its letters.
The wider cards add the moon's phase and how much of it is lit, the next full
and new moons, when the sky is fully dark (the sun 18° down), and which planets
are up and where.

All of it is worked out on this Mac; only the city is looked up, with the
weather's forecast for it, from Open-Meteo. The sun and the moon follow the
Astronomical Almanac's formulas and the planets JPL's orbital elements, to a
small part of a degree. The stars and the constellations' figures come from
[d3-celestial](https://github.com/ofrohn/d3-celestial) by Olaf Frohn, under the
BSD license (see the [third-party notices](third-party-notices.md));
`scripts/sky-tables.py` makes the tables again.

### Claude Code

<img src="images/widgets/claude.webp" alt="Claude Code" width="400">

Lists the Claude Code sessions running on this Mac, in a terminal, in VS Code
or elsewhere, as Claude Code itself records them in `~/.claude/sessions`: each
session's name, its folder, where it runs and whether it is working. Only those
records are read, never a conversation, and nothing leaves the Mac.

A session that stops working has replied: its row and the widget's border light
up, blinking for the first ten seconds, until you write to it again or click it
in the floating window, or for half an hour at most; for five minutes at most
while another session in the same folder works, as when two replied there and
you took up one. A click also brings its app to the front (for an
editor, the window with the session's folder). The settings window's
**Notifications** tab adds a notification or a sound for each reply:

```toml
[claude]
notify = false   # a macOS notification when a session replies
sound = false    # a sound when a session replies
```

The records are Claude Code's own and not documented, so a later version of
Claude Code may change them; sessions FleetStrip cannot read are left out.

### Claude Usage

<img src="images/widgets/claude-usage.webp" alt="Claude Usage" width="400">

Shows what Claude Code's `/usage` shows on a Pro or Max plan: how much of the
5-hour window and of the week is used, and of the week of a single model when
the plan has one, with when each starts again. A thin mark across each bar
shows how much of its window has gone by, so a bar that runs past its mark is
using the limit faster than it renews. From 75% a bar turns amber, from 90%
red, and the card's border with it (the marks Claude Code uses).

Claude Code keeps the usage it last heard in `~/.claude.json`; FleetStrip reads
only that entry. To keep it fresh it runs `claude -p /usage` every 5 minutes
while a session on this Mac is working, and every hour otherwise. That is
Claude Code's own command, run with Claude Code's own sign-in: no model is
called, it costs nothing against the limits, it saves no session and runs none
of your hooks. FleetStrip never reads the sign-in itself. It finds `claude`
where its installers put it, on the `PATH`, or as the program a running session
runs (the one inside the VS Code extension, for example).

The usage counts every Claude app on the plan, not only this Mac. When `/usage`
brings nothing new, FleetStrip asks `claude auth status` why: signed out, the
widget says so (`claude -p /usage` then asks for no sign-in and opens nothing);
signed in with an API key, there are no plan limits to show.

### Claude Tokens

<img src="images/widgets/claude-tokens.webp" alt="Claude Tokens" width="400">

Counts the tokens Claude Code used on this Mac today, on each of the last
seven days and in the last 30 days together, from the conversations it keeps in
`~/.claude/projects` (subagents' included): input, output, cache writes and
cache reads, and what they would cost at API prices, from the price list Claude
Code keeps in `~/.claude.json`. A plan does not bill by token, so the cost is
only a measure. The two smallest cards, 2×1 and 2×2, show today only.

Only each reply's token counts, model and time are read, never what was said.
The files are read at low priority on a thread of their own, 30 days of them at
first and then only what is added, every 10 seconds. Claude apps other than
Claude Code, and other machines, are not counted. Claude Code deletes
conversations not used for 30 days; if its `cleanupPeriodDays` setting is
shorter, the 30 days count only what is still there.

Most of the tokens are cache reads: each request reads the conversation so far
again from the cache, at a tenth of the price or less.

### Codex

<img src="images/widgets/codex.webp" alt="Codex" width="400">

Lists the Codex threads used on this Mac in the last day, in the Codex app, in
a terminal or in VS Code, as Codex itself keeps them: each thread's name,
folder and where it runs come from Codex's database (`~/.codex/state_5.sqlite`,
read with the system's `sqlite3`, read-only), and whether it is working from
the file Codex keeps of each thread, of which only the lines that say a task
started or ended are taken. Nothing of what was said is kept, and nothing
leaves the Mac.

A thread whose task ends has replied, as in the Claude Code widget: its row and
the widget's border light up, blinking for the first ten seconds, until you
give it a new task or click it in the floating window, or for half an hour at
most; for five minutes at most while another thread in the same folder works.
A click also opens the thread in the Codex app. The settings window's
**Notifications** tab adds a notification or a sound for each reply:

```toml
[codex]
notify = false   # a macOS notification when a thread replies
sound = false    # a sound when a thread replies
```

A task with nothing written for half an hour counts as ended: Codex was quit
while it worked. Codex's files are its own and not documented, so a later
version of Codex may change them; threads FleetStrip cannot read are left out.

### Codex Usage

<img src="images/widgets/codex-usage.webp" alt="Codex Usage" width="400">

Shows how much of the ChatGPT plan's Codex limits is used, as Codex shows it:
the 5-hour window and the week on paid plans, 30 days on the free plan, with
when each starts again. The bars, the mark across them and the colours work as
in [Claude Usage](#claude-usage).

FleetStrip asks Codex itself: it runs `codex app-server`, the interface Codex's
own app and editor extensions use, asks which account is signed in and what its
limits are, and stops it; every 5 minutes while a Codex thread on this Mac is
working, and every hour otherwise. Codex answers with its own sign-in:
FleetStrip never reads the sign-in, and no model is called. It finds `codex`
where its installers put it, on the `PATH`, or inside the Codex app. Signed out,
or signed in with an API key, the widget says so. The limits count every Codex
on the plan, not only this Mac.

### Codex Tokens

<img src="images/widgets/codex-tokens.webp" alt="Codex Tokens" width="400">

Counts the tokens Codex used on this Mac today, on each of the last seven days
and in the last 30 days together, from the files Codex keeps of its threads in
`~/.codex/sessions` (and `archived_sessions`): input, output and cache reads, by
model, named as Codex names them. OpenAI counts what a request reads from the
cache as part of its input; here it counts as cache reads only. Codex keeps no
price list, so no cost is shown.

As for Claude Tokens, only each response's token counts, model and time are
read, never what was said, at low priority on a thread of its own.
