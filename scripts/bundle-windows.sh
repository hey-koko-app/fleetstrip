#!/usr/bin/env bash
# Builds FleetStrip for Windows on a Mac or on Linux, as
# target/release/FleetStrip-Setup.exe: the program, which by that name installs
# itself. Needs llvm-mingw (https://github.com/mstorsjo/llvm-mingw) on the PATH,
# or its folder in LLVM_MINGW.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

target=x86_64-pc-windows-gnullvm
[ -z "${LLVM_MINGW:-}" ] || export PATH=$LLVM_MINGW/bin:$PATH
if ! command -v x86_64-w64-mingw32-clang >/dev/null; then
  echo "bundle-windows.sh: llvm-mingw is missing: see https://github.com/mstorsjo/llvm-mingw" >&2
  exit 1
fi
rustup target list --installed | grep -qx "$target" || rustup target add "$target"

export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export AR_x86_64_pc_windows_gnullvm=llvm-ar
# Without DLLs of the compiler's own beside the program.
export RUSTFLAGS="-C target-feature=+crt-static"
cargo build --release --locked --target "$target"

out=${CARGO_TARGET_DIR:-target}
mkdir -p "$out/release"
cp "$out/$target/release/fleetstrip.exe" "$out/release/FleetStrip-Setup.exe"
echo "$out/release/FleetStrip-Setup.exe"
