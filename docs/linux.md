# FleetStrip on Linux

On Linux FleetStrip drives the panel and nothing else: there is no menu, no
floating window and no settings window. It needs no desktop session, so it also
runs on a machine nobody is logged in to, such as a DGX Spark. Everything is set
in `~/.config/fleetstrip/settings.toml`; changes apply a few seconds after
saving, and the comments on top of the file say what there is to set.

Tried on a DGX Spark (DGX OS 7, Ubuntu 24.04) with the 1280 × 480 Trofeo Vision.

## Build

[Rust](https://rustup.rs) and a C compiler are all it takes. `fc-list` and
`fc-match` (package `fontconfig`) find the fonts; for Chinese, install
`fonts-noto-cjk`.

`FLEETSTRIP_DIR` stands for the folder to install to, here and below: any you
like.

```sh
FLEETSTRIP_DIR=~/fleetstrip
cargo build --release
mkdir -p "$FLEETSTRIP_DIR"
install -m 755 target/release/fleetstrip "$FLEETSTRIP_DIR/"
```

## Let your user open the panel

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

## Run

`"$FLEETSTRIP_DIR/fleetstrip"` runs until Control-C. As a service of your user,
with the folder written into its file:

```sh
mkdir -p ~/.config/systemd/user
sed "s|@FLEETSTRIP_DIR@|$FLEETSTRIP_DIR|" packaging/linux/fleetstrip.service > ~/.config/systemd/user/fleetstrip.service
systemctl --user daemon-reload
systemctl --user start fleetstrip       # now
systemctl --user enable fleetstrip      # and whenever the machine starts
loginctl enable-linger                  # also while you are not logged in
journalctl --user -u fleetstrip -f      # what it says
```

## Uninstall

`systemctl --user cat fleetstrip` tells the folder it was installed to, if you
no longer know.

```sh
FLEETSTRIP_DIR=~/fleetstrip             # as when installing
systemctl --user disable --now fleetstrip
rm ~/.config/systemd/user/fleetstrip.service
systemctl --user daemon-reload
rm "$FLEETSTRIP_DIR/fleetstrip"
rmdir "$FLEETSTRIP_DIR"                 # refuses if there is anything else in it
sudo rm /etc/udev/rules.d/60-fleetstrip.rules
sudo udevadm control --reload
```

The panel belongs to root again once it is plugged out and in. Your settings
stay for another time; to be rid of them too:

```sh
rm -r ~/.config/fleetstrip
```

If you turned lingering on for FleetStrip only, `loginctl disable-linger` turns
it off; other services of yours may need it.

## What is read, and what is not yet

- CPU, memory, network, disks, temperatures and fans come from `/proc` and
  `/sys`; NVIDIA GPUs from the driver's NVML library. Power is the GPUs', plus
  20 W for the rest on machines whose GPU shares the system's memory, as the
  other machines' is estimated.
- Pictures in the media widget have to be PNG; videos and animations are not
  read. There are no notifications or sounds.
