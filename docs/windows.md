# FleetStrip on Windows

On Windows FleetStrip drives the panel and has an icon in the taskbar's corner,
with a menu to switch desktops and panels, open the settings file and quit.
There is no floating window, layout editor or settings window yet: everything
else is set in `%APPDATA%\FleetStrip\settings.toml`. Changes apply a few seconds
after saving, and the comments on top of the file say what there is to set.

Tried on Windows 11 with an RTX 5090 and the 1280 × 480 Trofeo Vision. That
panel takes no driver and no administrator. Quit the panel's own software
first: only one program can use the panel at a time.

## Build and run

So far the program has been built on a Mac, as described below; on Windows
itself, this is untested. You need [Rust](https://rustup.rs) and the C++ build
tools it asks for. In the source folder:

```powershell
cargo build --release
```

`target\release\fleetstrip.exe` is all there is to it: put it in any folder and
start it. The icon may be behind the arrow in the taskbar's corner at first.

```powershell
fleetstrip quit                         # stops it, also from SSH; or use its menu
fleetstrip snapshot out.png live        # draws one picture, no panel needed
```

Stop it that way, not with `taskkill` or the Task Manager: ended in the middle
of a picture, a panel can stop answering until it is unplugged. Logging out lets
the picture on its way finish, too.

To remove FleetStrip, quit it and delete the program and
`%APPDATA%\FleetStrip`; it writes nothing else.

To build it on a Mac instead, with
[llvm-mingw](https://github.com/mstorsjo/llvm-mingw) on the `PATH`:

```sh
rustup target add x86_64-pc-windows-gnullvm
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export AR_x86_64_pc_windows_gnullvm=llvm-ar
RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --target x86_64-pc-windows-gnullvm
```

## What is read, and what is not yet

- CPU, memory, network and disks come from Windows itself; NVIDIA GPUs from the
  driver's NVML library. Other GPUs are not read.
- Windows tells the CPU's temperature and the fans' speed to drivers only.
  The temperature shown is the GPU's, power is what the GPU draws, and there is
  no fan speed.
- Windows counts no load average: the load shown is how many CPUs were busy,
  averaged over the last minute.
- Fonts not installed, such as the Mac's, give way to Segoe UI Variable and
  Microsoft YaHei.
- Pictures in the media widget have to be PNG; videos and animations are not
  read. There are no notifications or sounds, and the widget of Codex threads
  stays empty.
