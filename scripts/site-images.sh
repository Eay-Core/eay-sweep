#!/usr/bin/env bash
# Turns the PNGs of the `site_shots` test (see crates/sweep-desktop/src/site_shots.rs) into
# the pictures of site/. Needs cwebp (brew install webp) and macOS's sips.
set -euo pipefail
shots=$(cd "$1" && pwd)
cd "$(dirname "$0")/../site/assets"
mkdir -p app
for page in overview explorer junk duplicates; do
  for theme in dark light; do
    cwebp -quiet -q 82 -resize 2000 0 "$shots/$page-$theme.png" -o "app/$page-$theme.webp"
  done
done
# Only the search panel, and the first card of the Backup page.
cwebp -quiet -q 86 -crop 602 146 1356 550 "$shots/search-dark.png" -o app/search.webp
cwebp -quiet -q 86 -crop 530 288 1040 490 "$shots/backup-dark.png" -o app/backup.webp
# Link preview.
sips -s format jpeg -s formatOptions 82 --resampleWidth 1200 "$shots/overview-dark.png" --out og.jpg >/dev/null
sips --cropOffset 1 1 -c 630 1200 og.jpg >/dev/null
