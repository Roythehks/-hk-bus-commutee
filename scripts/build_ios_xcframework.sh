#!/usr/bin/env bash
# Build commute-ffi for iOS device + simulator and emit Swift bindings.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

OUT_DIR="${OUT_DIR:-$ROOT/ios-artifacts}"
SWIFT_DIR="$OUT_DIR/swift"
HEADERS_DIR="$OUT_DIR/headers"
LIB_NAME="commute_ffi"

mkdir -p "$SWIFT_DIR" "$HEADERS_DIR" "$OUT_DIR/device" "$OUT_DIR/sim"

echo "==> Ensuring iOS Rust targets"
rustup target add aarch64-apple-ios aarch64-apple-ios-sim

echo "==> Building device (aarch64-apple-ios)"
cargo build -p commute-ffi --release --target aarch64-apple-ios

echo "==> Building simulator (aarch64-apple-ios-sim)"
cargo build -p commute-ffi --release --target aarch64-apple-ios-sim

DEVICE_LIB="$ROOT/target/aarch64-apple-ios/release/lib${LIB_NAME}.a"
SIM_LIB="$ROOT/target/aarch64-apple-ios-sim/release/lib${LIB_NAME}.a"

echo "==> Generating Swift bindings"
cargo run -p commute-ffi --bin uniffi-bindgen -- generate \
  --library "$ROOT/target/aarch64-apple-ios/release/lib${LIB_NAME}.a" \
  --language swift \
  --out-dir "$SWIFT_DIR"

# uniffi typically emits commute_ffi.swift, commute_ffiFFI.h, commute_ffiFFI.modulemap
if [[ -f "$SWIFT_DIR/commute_ffiFFI.h" ]]; then
  cp "$SWIFT_DIR/commute_ffiFFI.h" "$HEADERS_DIR/"
fi
if [[ -f "$SWIFT_DIR/commute_ffiFFI.modulemap" ]]; then
  cp "$SWIFT_DIR/commute_ffiFFI.modulemap" "$HEADERS_DIR/module.modulemap"
fi

echo "==> Creating XCFramework"
rm -rf "$OUT_DIR/CommuteFFI.xcframework"
xcodebuild -create-xcframework \
  -library "$DEVICE_LIB" -headers "$HEADERS_DIR" \
  -library "$SIM_LIB" -headers "$HEADERS_DIR" \
  -output "$OUT_DIR/CommuteFFI.xcframework"

mkdir -p "$ROOT/ios/Generated"
cp "$SWIFT_DIR/commute_ffi.swift" "$ROOT/ios/Generated/commute_ffi.swift"

echo "Done. Swift bindings: $SWIFT_DIR"
echo "XCFramework: $OUT_DIR/CommuteFFI.xcframework"
