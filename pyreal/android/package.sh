#!/usr/bin/env bash
# Packages libpyreal.so as an APK signed with a debug key: target/pyreal-android.apk. docs/ANDROID.md says how to build.
# PYREAL_ANDROID_DEBUGGABLE=1 makes one whose private files (settings, saved passwords) adb can read, for development.
set -euo pipefail
: "${ANDROID_HOME:?the Android SDK}" "${ANDROID_NDK_HOME:?the Android NDK, r28 or later}"
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
app=$here/app
lib=${1:-$root/target/aarch64-linux-android/release/libpyreal.so}
out=$root/target/pyreal-android.apk
tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
jar=$ANDROID_HOME/platforms/android-35/android.jar
cxx=$(ls "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so | head -1)
key=${PYREAL_ANDROID_KEYSTORE:-$HOME/.android/debug.keystore}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [[ ! -f $key ]]; then
    mkdir -p "$(dirname "$key")"
    keytool -genkeypair -keystore "$key" -alias androiddebugkey -storepass android -keypass android \
        -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10000
fi
"$tools/aapt2" compile --dir "$app/res" -o "$work/res.zip"
"$tools/aapt2" link "$work/res.zip" -o "$work/base.apk" --manifest "$app/AndroidManifest.xml" -I "$jar" \
    ${PYREAL_ANDROID_DEBUGGABLE:+--debug-mode}
mkdir -p "$work/classes" "$work/dex" "$work/lib/arm64-v8a"
find "$app/java" -name '*.java' -print0 | xargs -0 javac -nowarn --release 11 -classpath "$jar" -d "$work/classes"
find "$work/classes" -name '*.class' -print0 | xargs -0 "$tools/d8" --lib "$jar" --min-api 30 --output "$work/dex"
(cd "$work/dex" && zip -q -0 "$work/base.apk" classes.dex)
cp "$lib" "$work/lib/arm64-v8a/libpyreal.so"
cp "$cxx" "$work/lib/arm64-v8a/"
# Stored, on 16 KB pages: Android loads the libraries straight from the APK.
(cd "$work" && zip -q -0 -r base.apk lib)
"$tools/zipalign" -P 16 -f 4 "$work/base.apk" "$work/aligned.apk"
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android --out "$out" "$work/aligned.apk"
rm -f "$out.idsig"
echo "$out"
