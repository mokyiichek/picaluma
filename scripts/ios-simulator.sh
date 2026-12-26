#!/bin/zsh
# Builds Picaluma for the iPhone simulator, with whatever simulator version is installed
# (`tauri ios build` insists on the one matching Xcode's newest SDK).
#
#   scripts/ios-simulator.sh            build; prints the .app's path
#   scripts/ios-simulator.sh <device>   build, install and start on a booted simulator
set -e
cd "${0:A:h}/.."
export IPHONEOS_DEPLOYMENT_TARGET=16.0
npx vite build
cargo build --manifest-path src-tauri/Cargo.toml --lib --target aarch64-apple-ios-sim --features tauri/custom-protocol
apple=src-tauri/gen/apple
out=src-tauri/target/ios-simulator
mkdir -p $apple/Externals/arm64/debug
cp src-tauri/target/aarch64-apple-ios-sim/debug/libpicaluma_lib.a $apple/Externals/arm64/debug/libapp.a
# The same project without the step that calls back into the Tauri command line.
python3 - $apple <<'PY'
import re, sys
s = open(sys.argv[1] + "/project.yml").read()
s = s[: s.index("    preBuildScripts:")].replace("name: picaluma\n", "name: picaluma-simulator\n", 1)
open(sys.argv[1] + "/project.simulator.yml", "w").write(s)
PY
(cd $apple && xcodegen generate --quiet --spec project.simulator.yml)
trap 'rm -rf $apple/project.simulator.yml $apple/picaluma-simulator.xcodeproj' EXIT
xcodebuild -quiet -project $apple/picaluma-simulator.xcodeproj -scheme picaluma_iOS -configuration debug \
  -sdk iphonesimulator -destination "generic/platform=iOS Simulator" -derivedDataPath $out build
app=$out/Build/Products/debug-iphonesimulator/Picaluma.app
echo "built $app"
if [[ -n $1 ]]; then
  xcrun simctl install "$1" $app
  xcrun simctl launch "$1" com.mokyiichek.picaluma
fi
