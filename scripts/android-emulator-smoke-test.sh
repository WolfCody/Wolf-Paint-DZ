#!/bin/sh
# POSIX Android NativeActivity smoke test. Run as one script so compound commands
# are parsed together by /usr/bin/sh instead of as separate action-runner lines.
set -eu

PACKAGE="com.dzekiwolf.wolfpaintdz"
ACTIVITY="com.dzekiwolf.wolfpaintdz.WolfPaintNativeActivity"
COMPONENT="$PACKAGE/$ACTIVITY"

if [ -z "${DZP_PURE_RUST_X86_64_APK:-}" ] || [ ! -s "$DZP_PURE_RUST_X86_64_APK" ]; then
    echo "::error::The x86_64 Pure Rust APK was not found"
    exit 1
fi

adb install -r "$DZP_PURE_RUST_X86_64_APK"
adb logcat -c

if START_OUTPUT="$(adb shell am start -W -n "$COMPONENT" 2>&1)"; then
    printf '%s\\n' "$START_OUTPUT"
else
    printf '%s\\n' "$START_OUTPUT"
    adb logcat -d -v brief
    exit 1
fi
if ! printf '%s\\n' "$START_OUTPUT" | grep -q "Status: ok"; then
    echo "::error::Android did not report a successful NativeActivity launch"
    adb logcat -d -v brief
    exit 1
fi

# Read the emulator's actual resolution. The configured test skin is 320x640;
# fixed 540x900 taps were outside that screen and never exercised app input.
DISPLAY_SIZE="$(adb shell wm size 2>/dev/null | sed -n 's/.*: \\([0-9][0-9]*x[0-9][0-9]*\\).*/\\1/p' | tail -n 1)"
if [ -z "$DISPLAY_SIZE" ]; then
    DISPLAY_SIZE="320x640"
fi
SCREEN_WIDTH="${DISPLAY_SIZE%x*}"
SCREEN_HEIGHT="${DISPLAY_SIZE#*x}"
TAP_X=$((SCREEN_WIDTH / 2))
TAP_Y=$((SCREEN_HEIGHT * 3 / 4))
echo "Emulator display: $DISPLAY_SIZE; test tap: $TAP_X,$TAP_Y"

wait_for_process() {
    attempt=0
    while [ "$attempt" -lt 30 ]; do
        PID="$(adb shell pidof "$PACKAGE" 2>/dev/null | tr -d '\\r' || true)"
        if [ -n "$PID" ]; then
            return 0
        fi
        attempt=$((attempt + 1))
        sleep 1
    done
    return 1
}

if ! wait_for_process; then
    echo "::error::Pure Rust NativeActivity process did not stay alive after launch"
    adb logcat -d -v brief
    exit 1
fi

sleep 8
adb shell input tap "$TAP_X" "$TAP_Y"
sleep 2
if ! wait_for_process; then
    echo "::error::Pure Rust NativeActivity exited after the input smoke test"
    adb logcat -d -v brief
    exit 1
fi

# Exercise Android pause/resume so the EGL surface/context can be recreated.
adb shell input keyevent KEYCODE_HOME
sleep 2
if RESUME_OUTPUT="$(adb shell am start -W -n "$COMPONENT" 2>&1)"; then
    printf '%s\\n' "$RESUME_OUTPUT"
else
    printf '%s\\n' "$RESUME_OUTPUT"
    adb logcat -d -v brief
    exit 1
fi
if ! printf '%s\\n' "$RESUME_OUTPUT" | grep -q "Status: ok"; then
    echo "::error::NativeActivity did not report successful resume"
    adb logcat -d -v brief
    exit 1
fi

sleep 2
if ! wait_for_process; then
    echo "::error::Pure Rust NativeActivity did not survive Android background/resume"
    adb logcat -d -v brief
    exit 1
fi
adb shell input tap "$TAP_X" "$TAP_Y"
sleep 2

CRASH_LOG="$(adb logcat -d -v brief | grep -E 'FATAL EXCEPTION|Fatal signal [0-9]+' || true)"
if [ -n "$CRASH_LOG" ]; then
    echo "::error::Android runtime reported a fatal exception or native signal"
    printf '%s\\n' "$CRASH_LOG"
    exit 1
fi

echo "Pure Rust NativeActivity remained alive after launch, in-bounds input and background/resume on API 35." | tee -a "$GITHUB_STEP_SUMMARY"
