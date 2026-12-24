# FleetStrip on Windows

On Windows FleetStrip drives the panel and has an icon in the taskbar's corner,
with a menu to switch desktops and panels, show the floating window, edit
layouts, open the settings and quit.

Tried on Windows 11 with an RTX 5090 and the 1280 × 480 Trofeo Vision. That
panel takes no driver and no administrator. Quit the panel's own software
first: only one program can use the panel at a time.

## Install

`FleetStrip-Setup.exe` is the program itself, which by that name asks and
installs: for you alone, into `%LOCALAPPDATA%\Programs\FleetStrip`, the Start
menu and the list of installed apps, without an administrator. Run it again, or a
later one, to update. It is not signed, so Windows may warn before it starts.
There are no downloads yet: it takes building, as below.

From a terminal, also over SSH:

```powershell
fleetstrip install                      # or: install --dir D:\Tools\FleetStrip
fleetstrip quit                         # stops it; so does its menu
fleetstrip uninstall                    # or: uninstall --purge, settings and all
fleetstrip snapshot out.png live        # draws one picture, no panel needed
```

The icon may be behind the arrow in the taskbar's corner at first.

Stop it with `quit` or its menu, not with `taskkill` or the Task Manager: ended
in the middle of a picture, a panel can stop answering until it is unplugged.
Logging out lets the picture on its way finish, too.

**Uninstall** in Settings > Apps, or `fleetstrip uninstall`, takes all of it away
but the settings in `%APPDATA%\FleetStrip`. The program also runs from any folder
without being installed.

## Build

On a Mac or on Linux, with [Rust](https://rustup.rs) and
[llvm-mingw](https://github.com/mstorsjo/llvm-mingw), whose folder `LLVM_MINGW`
is to name:

```sh
LLVM_MINGW=~/llvm-mingw scripts/bundle-windows.sh    # target/release/FleetStrip-Setup.exe
```

On Windows itself it takes Rust with the C++ build tools it asks for, and
`cargo build --release`, which makes `target\release\fleetstrip.exe`; then
`target\release\fleetstrip.exe install`. This is untested so far.

## The floating window

**Floating Window** in the menu shows the panel's picture on your screen, above
other windows; it works without a panel, too.

- Drag it anywhere; near an edge of the screen it snaps to it.
- With the mouse over it, two buttons show on its corners: the upper one turns
  the window off; drag the lower one to resize the window, or click it to choose
  a size.
- Turn the wheel on it to go to the next desktop or the one before.
- Right-click it for the menu.

**Edit Layout…** in either menu opens the desktop shown in this window, large,
to drag its widgets about; the + on its corner opens the gallery to add others,
and a right-click has the rest. It works as the [guide](guide.md#editing-a-layout)
tells of the Mac.

## Keyboard shortcuts

**Ctrl+Alt+Win+←** and **→** go to the desktop before and the next one, whichever
program is in front.

## The settings

**Settings…** in the menu opens a window with the [settings the guide tells
of](guide.md#the-settings-window), but for these differences:

- The fonts offered are those of Windows; **Other…** takes any installed, by its
  name in English.
- **Start at login** starts the program from where it is now: turn it off and on
  again after moving it by hand.
- In the list of desktops, choose one, and the buttons under the list move,
  rename or delete it.

Machines and a few more settings are in `%APPDATA%\FleetStrip\settings.toml`,
which **Edit Settings File…** opens. Changes apply a few seconds after saving,
and the comments on top of the file say what there is to set.

## What is read, and what is not yet

- CPU, memory, network and disks come from Windows itself; NVIDIA GPUs from the
  driver's NVML library, and AMD's and Intel's from the counts Windows keeps of
  them, as Task Manager does. Of several, NVIDIA's is shown, or else the one with
  the most memory. Windows does not tell the watts AMD's and Intel's draw.
- Windows tells the CPU's temperature and its fans' speed to drivers only.
  The temperature, the power and the fan shown are the GPU's.
- Windows counts no load average: the load shown is how many CPUs were busy,
  averaged over the last minute.
- Fonts not installed, such as the Mac's, give way to Segoe UI Variable and
  Microsoft YaHei.
- Pictures in the media widget can be JPEG, PNG, BMP, TIFF and GIF, and HEIC,
  WebP and AVIF where their extensions from the Microsoft Store are installed.
  Animated ones move: GIF, PNG and WebP.
- Videos can be MP4, MOV, MKV, AVI and WMV, and HEVC and WebM where their
  extensions are installed. The CPU decodes them, at about half of one core for
  1920 × 1080 at 30 frames a second; larger ones the GPU, which takes some of its
  memory while they play.
