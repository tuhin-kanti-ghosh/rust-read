#!/bin/sh
set -eu

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
binary=${1:-"$script_dir/rust-read"}
icon=${2:-"$script_dir/rust-read.png"}
data_dir=${XDG_DATA_HOME:-"$HOME/.local/share"}
installed_binary="$HOME/.local/bin/rust-read"
installed_icon="$data_dir/rust-read/rust-read.png"
launcher="$data_dir/applications/rust-read.desktop"

install -Dm755 "$binary" "$installed_binary"
install -Dm644 "$icon" "$installed_icon"
mkdir -p "$data_dir/applications"

# Exec has its own quoting rules on top of desktop-entry string escaping.
exec_path=$(printf '%s' "$installed_binary" | sed -e 's/[\\"$`]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')
icon_path=$(printf '%s' "$installed_icon" | sed 's/\\/\\\\/g')
try_exec=$(printf '%s' "$installed_binary" | sed 's/\\/\\\\/g')
cat > "$launcher" <<EOF
[Desktop Entry]
Type=Application
Name=Rust Read
GenericName=PDF Reader
Comment=Read and annotate local PDF documents
Exec="$exec_path" %f
TryExec=$try_exec
Icon=$icon_path
Terminal=false
Categories=Office;Viewer;
MimeType=application/pdf;
StartupNotify=true
StartupWMClass=rust-read
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data_dir/applications"
fi
printf 'Rust Read is installed in your application menu.\n'
