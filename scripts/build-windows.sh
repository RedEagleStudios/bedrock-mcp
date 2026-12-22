#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET=x86_64-pc-windows-gnu
CRATES=(-p bedrock-agent -p bedrock-unstable -p bedrock-inject)

host_can_build() {
  command -v x86_64-w64-mingw32-gcc >/dev/null &&
    rustc --print target-libdir --target "$TARGET" 2>/dev/null | xargs test -d
}

if host_can_build; then
  cargo build --release --target "$TARGET" "${CRATES[@]}" --manifest-path "$ROOT/Cargo.toml"
  exit 0
fi

command -v docker >/dev/null || {
  echo "Install the $TARGET Rust target and x86_64-w64-mingw32-gcc, or Docker." >&2
  exit 1
}
IMAGE=bedrock-mcp-windows-build
docker build -q -t "$IMAGE" -f "$ROOT/scripts/windows-build.Dockerfile" "$ROOT/scripts" >/dev/null
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/bedrock-mcp/cargo"
mkdir -p "$CACHE"
docker run --rm -u "$(id -u):$(id -g)" \
  -v "$ROOT:/work" -v "$CACHE:/cargo" -e CARGO_HOME=/cargo -w /work "$IMAGE" \
  cargo build --release --target "$TARGET" "${CRATES[@]}" --target-dir target/windows
mkdir -p "$ROOT/target/$TARGET/release"
cp "$ROOT/target/windows/$TARGET/release/bedrock_agent.dll" \
  "$ROOT/target/windows/$TARGET/release/bedrock_unstable.dll" \
  "$ROOT/target/windows/$TARGET/release/bedrock-inject.exe" \
  "$ROOT/target/$TARGET/release/"
