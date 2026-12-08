#!/usr/bin/env bash
# Renders the 0.2 screens on a running emulator in light and dark and saves them
# to brand/screenshots/v02/. Usage: scripts/v02-screenshots.sh [TestMethod]
set -euo pipefail
cd "$(dirname "$0")/../android"
OUT=../brand/screenshots/v02
FILTER=social.hop.ScreenshotTest${1:+#$1}
mkdir -p "$OUT"
./gradlew -q installDebug installDebugAndroidTest
adb shell rm -rf /sdcard/Android/data/social.hop/files/shots || true
for mode in no yes; do
  adb shell cmd uimode night $mode
  adb shell am instrument -w -e class "$FILTER" social.hop.test/androidx.test.runner.AndroidJUnitRunner | grep -E "OK|FAIL|Error|Exception" | head -20 || true
done
adb shell cmd uimode night no
adb pull /sdcard/Android/data/social.hop/files/shots/. "$OUT/" >/dev/null
ls "$OUT"
