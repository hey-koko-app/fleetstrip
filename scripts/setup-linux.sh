#!/usr/bin/env bash
# Installs FleetStrip on Linux from this source tree as a service of your user,
# or takes it away again. docs/linux.md has the same steps by hand.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage:
  scripts/setup-linux.sh install [--dir DIR] [--login] [--boot] [--no-udev]
  scripts/setup-linux.sh uninstall [--dir DIR] [--purge] [--no-udev]

install builds FleetStrip, lets your user open the panel (a udev rule, which
takes sudo) and starts it as a service; on a desktop it is in the menu of apps,
too. Run again, it updates what is there.
uninstall stops it and removes what install made; your settings stay.

  --dir DIR   the folder to install to; left out, the one it is in already,
              else $FLEETSTRIP_DIR, else ~/fleetstrip
  --login     also have it on the desktop whenever you log in to one
  --boot      also start it whenever the machine starts
  --no-udev   leave the udev rule as it is, so nothing takes sudo
  --purge     delete the settings too
EOF
}

name=fleetstrip
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
config=${XDG_CONFIG_HOME:-$HOME/.config}
unit=$config/systemd/user/$name.service
rule=/etc/udev/rules.d/60-fleetstrip.rules
data=${XDG_DATA_HOME:-$HOME/.local/share}
menu_entry=$data/applications/$name.desktop
icon=$data/icons/hicolor/256x256/apps/$name.png
login_entry=$config/autostart/$name.desktop

say() { printf '%s\n' "$*"; }
die() {
  printf 'setup-linux.sh: %s\n' "$*" >&2
  exit 1
}

# Whether systemd runs services for this user, and can be asked.
has_services() { systemctl --user show-environment >/dev/null 2>&1; }

# A service there is, but which cannot be asked about, could neither be found nor stopped.
check_services() {
  [ ! -f "$unit" ] || has_services || die "systemd does not answer here about the service $name: log in as yourself, not with su or sudo, and try again"
}

# The folder the service runs FleetStrip from; nothing if there is no service.
installed_dir() {
  local path
  [ -f "$unit" ] || return 0
  path=$(systemctl --user show "$name" -p ExecStart --value 2>/dev/null | sed -n 's/^{ path=\(.*\) ; argv\[\]=.*/\1/p') || true
  if [ -n "$path" ]; then dirname "$path"; fi
}

build() {
  local cargo
  cargo=$(command -v cargo || true)
  [ -n "$cargo" ] || cargo=$HOME/.cargo/bin/cargo
  [ -x "$cargo" ] || die "Rust is missing: see https://rustup.rs"
  command -v cc >/dev/null || die "a C compiler is missing: on Ubuntu, sudo apt install build-essential"
  command -v fc-list >/dev/null || die "fontconfig is missing: on Ubuntu, sudo apt install fontconfig"
  (cd "$repo" && "$cargo" build --release --locked)
}

let_user_open_panel() {
  if cmp -s "$repo/packaging/linux/60-fleetstrip.rules" "$rule"; then
    say "The udev rule is in place."
  else
    say "The panel belongs to root. A udev rule gives it to the plugdev group; sudo may ask for your password."
    if sudo install -m 644 "$repo/packaging/linux/60-fleetstrip.rules" "$rule" && sudo udevadm control --reload; then
      # For a HID panel already plugged in; one of another kind has to be plugged out and in.
      sudo udevadm trigger --action=add --subsystem-match=hidraw || true
      say "Installed $rule."
    else
      say "The udev rule was not installed: until it is, only root can use the panel."
    fi
  fi
  if ! getent group plugdev >/dev/null; then
    say "There is no plugdev group here, so only somebody logged in at the machine itself can use the panel."
  else
    case " $(id -nG) " in
      *" plugdev "*) ;;
      *) say "You are not in the plugdev group: run 'sudo usermod -aG plugdev $(id -un)', then restart the machine." ;;
    esac
  fi
}

# Puts FleetStrip into the menu of apps, and where there is one or it is asked for, among what starts at login.
add_to_desktop() {
  local text
  text=$(<"$repo/packaging/linux/fleetstrip.desktop")
  text=${text//@FLEETSTRIP_DIR@/"$dir"}
  mkdir -p "$(dirname "$menu_entry")" "$(dirname "$icon")"
  printf '%s\n' "$text" >"$menu_entry"
  install -m 644 "$repo/packaging/linux/fleetstrip.png" "$icon"
  if [ "$login" = yes ]; then
    mkdir -p "$(dirname "$login_entry")"
    printf '%s\n' "$text" >"$login_entry"
  elif [ -f "$login_entry" ]; then
    # Turned on in the settings, maybe from another folder. Whether it is on stays as it is.
    sed -i "s|^Exec=.*|Exec=\"$dir/fleetstrip\"|" "$login_entry"
  fi
}

# Has the service come to this desktop, unless it is there already.
show_here() {
  [ -n "${DISPLAY:-}" ] && [ -z "${SSH_CONNECTION:-}" ] || return 0
  systemctl --user show-environment | grep -q '^DISPLAY=' || "$dir/fleetstrip" || true
}

# Waits a little for the service to say how it gets on with the panel.
report() {
  local pid line=
  for _ in 1 2 3 4 5 6 7 8; do
    sleep 1
    pid=$(systemctl --user show "$name" -p MainPID --value)
    [ "$pid" != 0 ] || continue
    line=$(journalctl --user "_PID=$pid" -o cat --no-pager 2>/dev/null | grep -E '^FleetStrip: (panel |USB error|unexpected)' | tail -n 1) || true
    case $line in *" connected, "*) break ;; esac
  done
  if ! systemctl --user is-active --quiet "$name"; then
    die "the service does not keep running: see journalctl --user -u $name"
  fi
  say "${line:-No panel found yet: once one is plugged in, it is connected to within five seconds.}"
}

install_all() {
  local old
  check_services
  old=$(installed_dir)
  dir=${dir:-${old:-${FLEETSTRIP_DIR:-$HOME/fleetstrip}}}
  full_dir
  [ ! -d "$dir/fleetstrip" ] || die "$dir/fleetstrip is a folder: did you mean --dir $dir/fleetstrip?"
  build
  mkdir -p "$dir"
  install -m 755 "${CARGO_TARGET_DIR:-$repo/target}/release/fleetstrip" "$dir/fleetstrip"
  say "Installed $dir/fleetstrip."
  if [ -n "$old" ] && [ "$old" != "$dir" ]; then
    say "The one installed before is still at $old/fleetstrip."
  fi
  add_to_desktop
  [ "$udev" = no ] || let_user_open_panel
  if ! has_services; then
    say "systemd runs no services for you here: start $dir/fleetstrip yourself."
    return
  fi
  local text
  text=$(<"$repo/packaging/linux/fleetstrip.service")
  mkdir -p "$(dirname "$unit")"
  printf '%s\n' "${text//@FLEETSTRIP_DIR@/"$dir"}" >"$unit"
  systemctl --user daemon-reload
  if [ "$boot" = yes ]; then
    systemctl --user enable "$name"
    # Without lingering, services of a user run only while that user is logged in.
    if [ "$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null)" != yes ]; then
      loginctl enable-linger || say "It starts once you log in: 'sudo loginctl enable-linger $(id -un)' has it start with the machine."
    fi
  fi
  systemctl --user restart "$name"
  say "Started the service $name. Settings: $config/fleetstrip/settings.toml"
  show_here
  report
}

uninstall_all() {
  check_services
  dir=${dir:-$(installed_dir)}
  dir=${dir:-${FLEETSTRIP_DIR:-$HOME/fleetstrip}}
  full_dir
  if [ -f "$unit" ]; then
    # It stops once the picture on its way to the panel is sent.
    systemctl --user disable --now "$name"
    rm "$unit"
    systemctl --user daemon-reload
    systemctl --user reset-failed "$name" 2>/dev/null || true
    say "Removed the service $name."
  fi
  rm -f "$menu_entry" "$icon" "$login_entry"
  if [ -f "$dir/fleetstrip" ]; then
    rm "$dir/fleetstrip"
    say "Removed $dir/fleetstrip."
    # Only an empty folder goes: there may be other things in it.
    rmdir "$dir" 2>/dev/null || say "Kept the folder $dir, which has other things in it."
  else
    say "No FleetStrip in $dir. If it is elsewhere, say where with --dir."
  fi
  if [ "$udev" = yes ] && [ -e "$rule" ]; then
    say "Removing the udev rule; sudo may ask for your password."
    if sudo rm "$rule" && sudo udevadm control --reload; then
      say "Removed $rule. The panel belongs to root again once it is plugged out and in."
    else
      say "The udev rule is still at $rule."
    fi
  fi
  if [ ! -d "$config/fleetstrip" ]; then
    :
  elif [ "$purge" = yes ]; then
    rm -r "$config/fleetstrip"
    say "Deleted the settings in $config/fleetstrip."
  else
    say "Kept the settings in $config/fleetstrip."
  fi
}

# Makes `dir` a full path, which the service needs.
full_dir() {
  # As in --dir=~/fleetstrip, where the shell leaves it.
  case $dir in "~") dir=$HOME ;; "~/"*) dir=$HOME/${dir#"~/"} ;; esac
  case $dir in /*) ;; *) dir=$PWD/$dir ;; esac
  while [ "$dir" != / ] && [ "${dir%/}" != "$dir" ]; do dir=${dir%/}; done
  case $dir in *[\"\\%\$]* | *$'\n'*) die "a folder with \", \\, % or \$ in its name does not work for the service: $dir" ;; esac
}

command=
dir=
login=no boot=no udev=yes purge=no
while [ $# -gt 0 ]; do
  case $1 in
    install | uninstall)
      [ -z "$command" ] || die "one of install and uninstall, please"
      command=$1
      ;;
    --dir)
      [ $# -ge 2 ] && [ -n "$2" ] || die "--dir needs a folder"
      dir=$2
      shift
      ;;
    --dir=?*) dir=${1#--dir=} ;;
    --login) login=yes ;;
    --boot) boot=yes ;;
    --no-udev) udev=no ;;
    --purge) purge=yes ;;
    -h | --help)
      usage
      exit
      ;;
    *) die "what is '$1'? See --help" ;;
  esac
  shift
done
if [ -z "$command" ]; then
  usage >&2
  exit 2
fi
[ "$command" = install ] || [ "$login$boot" = nono ] || die "--login and --boot are for install"
[ "$command" = uninstall ] || [ "$purge" = no ] || die "--purge is for uninstall"
[ "$(uname -s)" = Linux ] || die "this is for Linux; on a Mac, use scripts/bundle-macos.sh"
[ "$(id -u)" != 0 ] || die "run it as yourself, without sudo: it asks for that where it is needed"
"${command}_all"
