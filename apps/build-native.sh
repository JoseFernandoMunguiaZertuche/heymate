#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release -p heymate-core
case "$(uname -s)" in
  Darwin)
    dest=target/HeyMate.app/Contents/MacOS
    mkdir -p "$dest"
    swiftc -swift-version 5 -O apps/macos/main.swift -o "$dest/HeyMate"
    cp target/release/heymate-core "$dest/"
    cp apps/macos/Info.plist "$dest/../"
    ;;
  Linux)
    dest=target/HeyMate-linux
    mkdir -p "$dest"
    cp target/release/heymate-core apps/linux/heymate.py "$dest/"
    python3 -m py_compile "$dest/heymate.py"
    ;;
  *) echo "Build on macOS or Linux." >&2; exit 1 ;;
esac
