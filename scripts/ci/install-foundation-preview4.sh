#!/usr/bin/env bash
# Installs one pinned public release into a new directory, without modifying PATH or HOME.
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage: $0 NEW_DIRECTORY" >&2
    exit 2
fi
if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    echo 'Foundation Preview 4 proof smoke requires x86-64 Linux.' >&2
    exit 2
fi
if ! grep -qw avx2 /proc/cpuinfo; then
    echo 'Foundation Preview 4 proof smoke requires AVX2.' >&2
    exit 2
fi

dest=$1
if [[ -e "$dest" || -L "$dest" ]]; then
    echo "Destination already exists: $dest" >&2
    exit 2
fi
mkdir -p -- "$(dirname -- "$dest")"
stage=$(mktemp -d "$(dirname -- "$dest")/.foundation-preview4.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT

release=v0.1.0-preview.4
asset=rattle-x86_64-linux.tar.xz
# Digest of this exact published asset from the release API/SHA256SUMS, not a mutable latest release.
sha=28c8ecdd1abdf68c17d87b962b176458b3c00cf6e19b6eb7bab692b1baa77ef8
if [[ -n ${RATTLE_PREVIEW4_ARCHIVE:-} ]]; then
    archive=$RATTLE_PREVIEW4_ARCHIVE
else
    archive=$stage/$asset
    curl --fail --show-error --silent --location --proto '=https' --proto-redir '=https' \
        --retry 3 --connect-timeout 30 --max-time 600 \
        "https://github.com/rattle-foundation/rattle/releases/download/$release/$asset" -o "$archive"
fi
actual=$(sha256sum -- "$archive")
[[ ${actual%% *} == "$sha" ]] || { echo "Wrong SHA-256 for $asset: ${actual%% *}" >&2; exit 1; }
echo "Verified $asset SHA-256 $sha"
tar --extract --xz --file "$archive" --directory "$stage" --no-same-owner --no-same-permissions
kit=$stage/rattle-x86_64-linux
# The archive hash is the trust pin; the version check also catches accidental layout/version changes.
version=$(PYTHONDONTWRITEBYTECODE=1 "$kit/cargo-rattle" --version)
[[ $version == 'cargo-rattle 0.1.0-preview.4+9e57822798fe' || $version == 'cargo rattle 0.1.0-preview.4+9e57822798fe' ]] || { echo "Unexpected version: $version" >&2; exit 1; }
mv -- "$kit" "$dest"
printf '%s installed at %s\n' "$version" "$dest"
