#!/usr/bin/env bash
# Stage the same native packages beside the host in every Linux build.
set -euo pipefail
dir=${1:?binary directory}
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
for id in drawing agent dictation read-aloud; do
    binary="$dir/rustidian-$id-plugin"
    digest=$(sha256sum "$binary" | cut -c1-12)
    python3 scripts/package-plugin.py --binary "$binary" --output "$dir/plugins/$id" \
        --id "$id" --version "$version-$digest" --notices "${2:?dependency notices}"
done
