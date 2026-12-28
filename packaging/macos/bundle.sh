#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf 'Usage: %s <rust-read executable> <output .app directory>\n' "$0" >&2
    exit 2
fi

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
contents="$2/Contents"
install -d "$contents/MacOS" "$contents/Resources"
install -m755 "$1" "$contents/MacOS/rust-read"
install -m644 "$script_dir/Info.plist" "$contents/Info.plist"
install -m644 "$script_dir/../icons/rust-read.icns" "$contents/Resources/rust-read.icns"
