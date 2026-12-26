#!/bin/zsh
# Builds Picaluma for a real iPhone or iPad and installs it, signed with your own Apple team.
#
#   APPLE_TEAM=XXXXXXXXXX scripts/ios-device.sh <device name or UDID>
#   scripts/ios-device.sh --lib       only compile the Rust part
set -e
cd "${0:A:h}/.."
export IPHONEOS_DEPLOYMENT_TARGET=16.0
# Full optimisation without the slow whole-program step, which only store builds need.
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
npx vite build
cargo build --release --manifest-path src-tauri/Cargo.toml --lib --target aarch64-apple-ios --features tauri/custom-protocol
[[ $1 == --lib ]] && exit
: ${APPLE_TEAM:?set APPLE_TEAM to your Apple team id}
apple=src-tauri/gen/apple
out=src-tauri/target/ios-device
mkdir -p $apple/Externals/arm64/release
cp src-tauri/target/aarch64-apple-ios/release/libpicaluma_lib.a $apple/Externals/arm64/release/libapp.a
# The same project without the step that calls back into the Tauri command line.
trap 'rm -rf $apple/project.device.yml $apple/picaluma-device.xcodeproj' EXIT
python3 - $apple <<'PY'
import sys
s = open(sys.argv[1] + "/project.yml").read()
s = s[: s.index("    preBuildScripts:")].replace("name: picaluma\n", "name: picaluma-device\n", 1)
open(sys.argv[1] + "/project.device.yml", "w").write(s)
PY
(cd $apple && xcodegen generate --quiet --spec project.device.yml)
xcodebuild -quiet -project $apple/picaluma-device.xcodeproj -scheme picaluma_iOS -configuration release \
  -sdk iphoneos -destination "generic/platform=iOS" -derivedDataPath $out \
  -allowProvisioningUpdates DEVELOPMENT_TEAM=$APPLE_TEAM CODE_SIGN_STYLE=Automatic build
app=$out/Build/Products/release-iphoneos/Picaluma.app
echo "built $app"
xcrun devicectl device install app --device "$1" $app
xcrun devicectl device process launch --device "$1" com.mokyiichek.picaluma
