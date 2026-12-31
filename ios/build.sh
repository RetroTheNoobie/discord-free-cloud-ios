#!/bin/sh
# Builds the iOS app on a Mac with Xcode and Rust: sh ios/build.sh        -> ios/out/Discord-Free-Cloud.ipa (unsigned; a sideloading tool signs it)
#                                                  sh ios/build.sh test   -> ios/out/sim/FreeCloud.app, for the simulator, with the test steps built in
set -eu
cd "$(dirname "$0")"
if [ "${1:-}" = test ]; then T=aarch64-apple-ios-sim; SDK=iphonesimulator; TRIPLE=arm64-apple-ios15.0-simulator; DIR=out/sim; X="-D TEST Steps.swift"
else T=aarch64-apple-ios; SDK=iphoneos; TRIPLE=arm64-apple-ios15.0; DIR=out/Payload; X=""; fi
A=$DIR/FreeCloud.app
export IPHONEOS_DEPLOYMENT_TARGET=15.0
(cd ../apk && cargo rustc --release --lib --target $T --crate-type staticlib)
rm -rf "$DIR"; mkdir -p "$A"
xcrun -sdk $SDK swiftc -O -swift-version 5 -parse-as-library -module-name FreeCloud -target $TRIPLE -import-objc-header dfc.h \
  $X Core.swift Main.swift "../apk/target/$T/release/libdfc.a" -Xlinker -dead_strip -o "$A/FreeCloud"
strip -x "$A/FreeCloud"
cp Info.plist icon/*.png "$A/"
if [ "$SDK" = iphonesimulator ]; then
  plutil -replace CFBundleSupportedPlatforms -json '["iPhoneSimulator"]' "$A/Info.plist"
  plutil -insert NSAppTransportSecurity -json '{"NSAllowsLocalNetworking":true}' "$A/Info.plist"
fi
plutil -convert binary1 "$A/Info.plist"
codesign -f -s - "$A"
[ "$SDK" = iphonesimulator ] || (cd out && rm -f Discord-Free-Cloud.ipa && zip -qry Discord-Free-Cloud.ipa Payload && ls -l Discord-Free-Cloud.ipa)
