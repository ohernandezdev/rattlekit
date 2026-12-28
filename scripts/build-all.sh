#!/usr/bin/env bash
# Builds rattle-ls and rattle-lint for every system, the VS Code packages that bundle rattle-ls, and
# the archives for a GitHub release, all on one x86-64 Linux computer. Publishes nothing.
#
#   scripts/build-all.sh                    everything, in dist/
#   scripts/build-all.sh linux-x64 ...      only these VS Code platforms (and their archives)
#
# It needs rustup with Rust 1.101.0 (the same version as CI and the license inventory), npm,
# uv (for cargo-zigbuild and Zig, which link for macOS and ARM64 Linux without
# their SDKs) and cargo-xwin (which downloads Microsoft's CRT and SDK, under their license, to link
# for Windows). Env: JOBS (default: half the cores), NICE (default 15).
# NATIVE_MUSL=1 uses the local Rust musl target on a matching x86-64 Linux host (no Zig).
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
ext="$root/editors/vscode"
dist="$root/dist"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target}
case "$CARGO_TARGET_DIR" in /*) ;; *) CARGO_TARGET_DIR="$root/$CARGO_TARGET_DIR" ;; esac
jobs=${JOBS:-$(($(nproc) / 2))}
[ "$jobs" -gt 0 ] || jobs=1
low=(nice -n "${NICE:-15}")
version=$(node -p 'require(process.argv[1]).version' "$ext/package.json")

die() { echo "error: $*" >&2; exit 1; }

# VS Code's platform -> Rust's target. Alpine's packages have the same static programs as Linux's.
declare -A rust=(
  [linux-x64]=x86_64-unknown-linux-musl
  [alpine-x64]=x86_64-unknown-linux-musl
  [linux-arm64]=aarch64-unknown-linux-musl
  [alpine-arm64]=aarch64-unknown-linux-musl
  [darwin-x64]=x86_64-apple-darwin
  [darwin-arm64]=aarch64-apple-darwin
  [win32-x64]=x86_64-pc-windows-msvc
  [win32-arm64]=aarch64-pc-windows-msvc
)
all=(linux-x64 linux-arm64 alpine-x64 alpine-arm64 darwin-x64 darwin-arm64 win32-x64 win32-arm64)
platforms=("$@")
[ $# -gt 0 ] || platforms=("${all[@]}")
for p in "${platforms[@]}"; do [ -n "${rust[$p]:-}" ] || die "unknown platform '$p'; one of: ${all[*]}"; done

cargo_version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")
[ "$cargo_version" = "$version" ] || die "Cargo.toml has version $cargo_version, and the extension $version"
required_rust=1.101.0
actual_rust=$(rustc --version | awk '{print $2}')
[ "$actual_rust" = "$required_rust" ] || die "Use Rust $required_rust (CI and license inventory); rustup toolchain install $required_rust --profile minimal and set RUSTUP_TOOLCHAIN=$required_rust"

# The license audit inventories the standard libraries for every supported target even when
# building one platform. Download those components only, not unrequested linkers or SDKs.
for t in $(printf '%s\n' "${rust[@]}" | sort -u); do
  rustup target list --installed | grep -qx "$t" || rustup target add "$t"
done

# ---- The programs: one cargo run for each linker, with its targets built side by side.
zig=() xwin=() native=()
host=$(rustc -vV | sed -n 's/^host: //p')
for t in $(printf '%s\n' "${platforms[@]}" | while read -r p; do echo "${rust[$p]}"; done | sort -u); do
  case "$t" in
    *windows*) xwin+=(--target "$t") ;;
    x86_64-unknown-linux-musl)
      if [ "${NATIVE_MUSL:-0}" = 1 ] && [[ "$host" == x86_64-unknown-linux-* ]]; then
        native+=(--target "$t")
      else
        zig+=(--target "$t")
      fi ;;
    *) zig+=(--target "$t") ;;
  esac
done
cd "$root"
packages=(-p rattle-ls -p rattle-lint)
logs=$(mktemp -d)
# Panic messages name source files; leave this computer's folders out of them.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$root=/rattlekit --remap-path-prefix=$HOME=/home"
trap 'rm -rf "$logs"' EXIT
echo "==> building for ${zig[*]//--target/} ${xwin[*]//--target/} ${native[*]//--target/}"
# Side by side, each in a target folder of its own, since cargo locks it.
pids=()
if [ ${#native[@]} -gt 0 ]; then
  CARGO_TARGET_DIR="$CARGO_TARGET_DIR/native" "${low[@]}" cargo build \
    --release --locked -j "$jobs" "${native[@]}" "${packages[@]}" >"$logs/native" 2>&1 &
  pids+=("$!:native")
fi
if [ ${#zig[@]} -gt 0 ]; then
  # Without a minimum, the linker stamps the newest macOS, and older ones may refuse the program.
  MACOSX_DEPLOYMENT_TARGET=11.0 "${low[@]}" uvx --from cargo-zigbuild==0.25.1 --with ziglang cargo-zigbuild zigbuild \
    --release --locked -j "$jobs" "${zig[@]}" "${packages[@]}" >"$logs/zig" 2>&1 &
  pids+=("$!:zig")
fi
if [ ${#xwin[@]} -gt 0 ]; then
  # A static CRT: a clean Windows has no VCRUNTIME140.dll.
  CARGO_TARGET_DIR="$CARGO_TARGET_DIR/windows" XWIN_ACCEPT_LICENSE=1 RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static" \
    "${low[@]}" cargo xwin build --release --locked -j "$jobs" "${xwin[@]}" "${packages[@]}" >"$logs/xwin" 2>&1 &
  pids+=("$!:xwin")
fi
for p in "${pids[@]}"; do
  wait "${p%%:*}" || { cat "$logs/${p#*:}" >&2; die "the ${p#*:} build failed"; }
done
release_of() {
  case "$1" in
    *windows*) echo "$CARGO_TARGET_DIR/windows/$1/release" ;;
    x86_64-unknown-linux-musl)
      if [ ${#native[@]} -gt 0 ]; then echo "$CARGO_TARGET_DIR/native/$1/release"
      else echo "$CARGO_TARGET_DIR/$1/release"; fi ;;
    *) echo "$CARGO_TARGET_DIR/$1/release" ;;
  esac
}

# ---- The VS Code packages.
rm -rf "$dist"
mkdir -p "$dist"
echo "==> packaging the extension"
cd "$ext"
# No install scripts: the build needs none (esbuild ships its binary as a package).
npm ci --ignore-scripts --no-audit --no-fund
npm test
npm run -s build
# The licenses of what the lock files bring in, which have to go with it.
node "$root/scripts/licenses.mjs" --check
package_one() {
  local p=$1 bin=$2 work vsix
  work=$(mktemp -d)
  git -C "$root" ls-files -z editors/vscode | (cd "$root" && xargs -0 cp --parents -t "$work")
  # What the build made, and the grammars that it copies from ../textmate.
  cp -r "$root/editors/textmate" "$work/editors/"
  cp "$root/THIRD_PARTY_LICENSES.txt" "$work/"
  cd "$work/editors/vscode"
  ln -s "$ext/node_modules" node_modules
  mkdir server
  case "$p" in
    win32-*) install -m 755 "$bin/rattle-ls.exe" server/rattle-ls.exe ;;
    *) install -m 755 "$bin/rattle-ls" server/rattle-ls ;;
  esac
  vsix="$dist/rattle-language-support-$p-$version.vsix"
  ./node_modules/.bin/vsce package --target "$p" --out "$vsix" >"$logs/$p" 2>&1 || { cat "$logs/$p" >&2; exit 1; }
  cd "$root"
  rm -rf "$work"
  node "$root/scripts/check-vsix.mjs" "$vsix"
}
pids=()
for p in "${platforms[@]}"; do
  (package_one "$p" "$(release_of "${rust[$p]}")") &
  pids+=("$!")
done
for pid in "${pids[@]}"; do wait "$pid" || die "packaging failed"; done

# ---- The archives for a release: both programs and the licenses.
echo "==> archives"
for t in $(printf '%s\n' "${platforms[@]}" | while read -r p; do echo "${rust[$p]}"; done | sort -u); do
  name="rattlekit-$version-$t"
  work=$(mktemp -d)
  mkdir "$work/$name"
  cp "$root/LICENSE" "$root/NOTICE" "$root/THIRD_PARTY_LICENSES.txt" "$work/$name/"
  case "$t" in
    *windows*)
      cp "$(release_of "$t")/"rattle-{ls,lint}.exe "$work/$name/"
      (cd "$work" && zip -qr -X "$dist/$name.zip" "$name")
      ;;
    *)
      install -m 755 "$(release_of "$t")/"rattle-{ls,lint} "$work/$name/"
      tar -C "$work" --owner=0 --group=0 --numeric-owner -czf "$dist/$name.tar.gz" "$name"
      ;;
  esac
  rm -rf "$work"
done
cd "$dist"
sha256sum -- * >SHA256SUMS
echo "==> dist/"
ls -l
