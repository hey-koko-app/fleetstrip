# FleetStrip on Linux

On Linux FleetStrip drives the panel and nothing else: there is no menu, no
floating window and no settings window. It needs no desktop session, so it also
runs on a machine nobody is logged in to, such as a DGX Spark. Everything is set
in `~/.config/fleetstrip/settings.toml`; changes apply a few seconds after
saving, and the comments on top of the file say what there is to set.

Tried on a DGX Spark (DGX OS 7, Ubuntu 24.04) with the 1280 × 480 Trofeo Vision.

## Install

You need [Rust](https://rustup.rs), a C compiler and `fontconfig`. Some widgets
need more, which FleetStrip uses once it is there:

| For | Ubuntu's packages |
|---|---|
| Chinese | `fonts-noto-cjk` |
| Weather, air quality, stocks | `curl` |
| Codex threads | `sqlite3` |
| Videos | `ffmpeg` |
| HEIC pictures, as iPhones take them | `libheif1`, `libheif-plugin-libde265` |

Then, in the source folder:

```sh
scripts/setup-linux.sh install
```

It builds FleetStrip, installs it to `~/fleetstrip`, lets your user open the
panel, which takes `sudo` once, and starts it as a service of your user. Run it
again after `git pull` to update.

| Option | |
|---|---|
| `--dir DIR` | Install to another folder; an update finds it by itself |
| `--boot` | Start it whenever the machine starts, too |
| `--no-udev` | Leave the udev rule alone, so that nothing takes `sudo` |

`journalctl --user -u fleetstrip -f` shows what it says.

## Choosing the desktop

There being no menu, a command chooses the [desktop](guide.md#desktops) shown,
also over SSH. The FleetStrip running changes to it within a second or two:

```sh
~/fleetstrip/fleetstrip desktop            # lists them, the one chosen marked *
~/fleetstrip/fleetstrip desktop next       # or previous
~/fleetstrip/fleetstrip desktop Local      # by name
```

To have them take turns instead, set `minutes` under `[rotation]` in the settings
file.

## Uninstall

```sh
scripts/setup-linux.sh uninstall
```

This stops the service and removes it, the program and the udev rule. The folder
goes only if nothing else is in it. Your settings stay for another time;
`--purge` deletes them too.

If you turned lingering on for FleetStrip only (`--boot` does, where it is off),
`loginctl disable-linger` turns it off; other services of yours may need it.

## By hand

What the script does, step by step. `FLEETSTRIP_DIR` stands for the folder to
install to, any you like:

```sh
FLEETSTRIP_DIR=~/fleetstrip
cargo build --release
mkdir -p "$FLEETSTRIP_DIR"
install -m 755 target/release/fleetstrip "$FLEETSTRIP_DIR/"
```

`"$FLEETSTRIP_DIR/fleetstrip"` runs until Control-C.

USB devices belong to root. A udev rule gives the supported panels to the
`plugdev` group, which your user has to be in (`id` tells):

```sh
sudo cp packaging/linux/60-fleetstrip.rules /etc/udev/rules.d/
sudo udevadm control --reload
sudo udevadm trigger --action=add --subsystem-match=hidraw
```

The last line is for a HID panel already plugged in, such as the 1280 × 480
Trofeo Vision; plug any other out and in again. A FleetStrip already running
connects within five seconds.

As a service of your user, with the folder written into its file:

```sh
mkdir -p ~/.config/systemd/user
sed "s|@FLEETSTRIP_DIR@|$FLEETSTRIP_DIR|" packaging/linux/fleetstrip.service > ~/.config/systemd/user/fleetstrip.service
systemctl --user daemon-reload
systemctl --user start fleetstrip       # now
systemctl --user enable fleetstrip      # and whenever the machine starts
loginctl enable-linger                  # also while you are not logged in
```

And to take it all away; `systemctl --user cat fleetstrip` tells the folder, if
you no longer know:

```sh
systemctl --user disable --now fleetstrip
rm ~/.config/systemd/user/fleetstrip.service
systemctl --user daemon-reload
rm "$FLEETSTRIP_DIR/fleetstrip"
rmdir "$FLEETSTRIP_DIR"                 # refuses if there is anything else in it
sudo rm /etc/udev/rules.d/60-fleetstrip.rules
sudo udevadm control --reload           # the panel is root's again once plugged out and in
rm -r ~/.config/fleetstrip              # the settings
```

## Appearance, language and region

- `appearance = "auto"` follows the desktop, light or dark, while your user is
  logged in to one that tells programs which, as GNOME and KDE do. Without a
  desktop it is dark.
- The language, the day weeks start on and the unit of temperatures come from the
  system's locale, as `locale` lists it. To have others for FleetStrip alone, such
  as weeks from Monday on a system in American English, run
  `systemctl --user edit fleetstrip`, add these lines, and restart the service with
  `systemctl --user restart fleetstrip`:

  ```ini
  [Service]
  Environment=LC_TIME=en_GB.UTF-8
  ```

  The locale has to be installed (`locale -a` lists those that are); weeks start
  on Monday where it is not. `systemctl --user revert fleetstrip` takes the lines
  away again.

## What is read, and what is not yet

- CPU, memory, network, disks, temperatures and fans come from `/proc` and
  `/sys`; NVIDIA GPUs from the driver's NVML library, and AMD's (amdgpu) and
  Intel's (i915, xe) from `/sys`: AMD's in full, of Intel's how busy they are and
  what sensors they have. Power is the GPUs', plus 20 W for the rest on a DGX
  Spark, as the other machines' is estimated.
- Pictures in the media widget can be JPEG, PNG, WebP, GIF, BMP and TIFF; HEIC and
  AVIF with libheif, AVIF also with ffmpeg. Animated ones move: GIF, PNG and WebP.
- Videos are whatever ffmpeg reads, such as MP4, MOV, MKV, WebM and AVI. The CPU
  decodes them, up to 30 frames a second: on a DGX Spark at about 40% of one core
  for 1920 × 1080, and a whole one for 3840 × 2160 or for HDR, whose colours are
  brought to what a panel shows. ffmpeg takes some 140 MB of memory while a video
  plays, and 400 MB for 3840 × 2160.
- There are no notifications or sounds.
