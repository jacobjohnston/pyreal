# Android

Pyreal runs on an Android tablet: `pyreal/android` is the app. It has been played on one device, a
Lenovo Legion Tab (Snapdragon 8 Gen 3, Adreno 750, 2560 by 1600, Android 17), where it holds 50 to
60 frames a second drawn at half size.

It is unfinished and in no release. Its touch interface is compiled only with the `tablet` feature, which
`pyreal/android` turns on, and what the tablet's GPU needs only for Android.

## Build

It needs the Android SDK (platform 35 and build tools), the NDK (r28 or later) with `ANDROID_HOME`
and `ANDROID_NDK_HOME` naming them, a JDK, and:

```sh
rustup target add aarch64-linux-android
cargo install cargo-ndk
```

Then:

```sh
cargo ndk -t arm64-v8a -P 35 build --release -p pyreal-android
pyreal/android/package.sh
adb install -r target/pyreal-android.apk
```

## Game files

The APK holds none. Start the app once, so Android makes its folder, then copy them there:

```sh
F=/sdcard/Android/data/net.projectacx.pyrealtablet/files
adb push client_portal.dat client_cell_1.dat client_local_English.dat client_highres.dat $F/dat/
adb push base-pack.dat $F/base-pack.dat
```

`startup.log` in the same folder says what went wrong when the app does not start.

## Playing by touch

- The left of the screen is a thumbstick wherever the thumb lands. The right turns the camera, and two
  fingers zoom.
- Two taps on the waiting thumbstick turn the player right round. A thumb pushed ahead shows a lock
  above it: let go there, the player runs on, steered by the stick or the camera, until the stick is
  tapped or pulled back.
- Jump and Hop are held to charge the jump. Jump goes with the stick, at a run. Hop is a short jump
  ahead at a walk, as walk, jump and forward together do: begun standing, the player stays there until
  it is let go.
- In a combat stance a thumb straight to the side slides the player that way while backing up, facing
  kept, as the sidestep and back keys together do. It works while a spell is cast.
- The Navigation card leaves out a dungeon patrol or a route that is walked: Patrol, Nav and Stop are on
  the half moon.
- The tab on the left edge opens a half moon with RynthAi's switches and the wheel. Stop stays on the
  screen while the macro runs.
- A finger held on the ground opens the wheel, on a player theirs, and on anything else examines it.
  Change, in the middle of a wheel, sets what each place holds.
- The chat is bare text that a thumb steers through. Filter chooses what it shows.
- Two fingers tapped target the next monster, and three start or stop the macro.

## What differs on a tablet's GPU

- `crates/engine/src/tablet.rs` compiles out effects a tablet leaves off: relief, bounced light, ambient
  occlusion, the sun's shadows and rays. Their settings do nothing there.
- `crates/engine/src/ground_bake.rs` draws the ground's layers once into pictures round the camera, and
  the frame reads those.
- Acid clouds are drawn by their cards: the Adreno driver loses the device on the marched ones.
- The upscaler is always the plain one, and ray queries are off.

Saved passwords are kept in the app's private storage, not encrypted with Android's key store (the TODO in
`pyreal/android/src/lib.rs` says what that would take). No other app reads
that. `PYREAL_ANDROID_DEBUGGABLE=1` before `package.sh` makes an APK whose private files `adb` can read,
passwords included: for development only.
