#!/bin/sh
# Downloads the speech model bundled with the macOS app (60 MB, not stored in git) and verifies it.
set -eu
FILE=ggml-base.en-q5_1.bin
SHA=4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f
DIR="$(cd "$(dirname "$0")/.." && pwd)/src-tauri/resources/models"
mkdir -p "$DIR"
verify() { echo "$SHA  $1" | shasum -a 256 -c - >/dev/null 2>&1; }
if verify "$DIR/$FILE"; then echo "Speech model already present."; exit 0; fi
curl -fL --retry 3 -o "$DIR/$FILE.part" "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/$FILE"
verify "$DIR/$FILE.part" || { rm -f "$DIR/$FILE.part"; echo "Checksum mismatch, download discarded." >&2; exit 1; }
mv "$DIR/$FILE.part" "$DIR/$FILE"
echo "Speech model ready."
