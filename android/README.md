# Wispr Free Android binding

The `:dictation` Android library loads `libwispr_android.so` through UniFFI and JNA. Tauri's generated Android Gradle project includes this module as `:dictation`. Its Gradle task builds the Rust `wispr-android` crate for `aarch64-linux-android`, runs `scripts/fetch-sherpa.sh android`, and packages the verified libraries. UniFFI Kotlin bindings are generated in `dictation/build/generated/uniffi` during the build and are not committed.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml` and Cargo.
- JDK 21.
- Android SDK with platform 36 and NDK `28.2.13676358`, found through `ANDROID_HOME` or `sdk.dir` in `local.properties`.

## Commands

The Tauri Gradle project in `app/src-tauri/gen/android` is committed; do not run `tauri android init` again. From the repository root, run:

```sh
(cd android && ./gradlew :dictation:testDebugUnitTest)
(cd app && pnpm tauri android build --apk --target aarch64)
scripts/check-apk.sh app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk
(cd app/src-tauri/gen/android && ./gradlew :app:testUniversalDebugUnitTest)
```

The last command tests the app's own Kotlin (`SystemPlugin`). It needs the Tauri sources that the APK build generates, so it runs after it.

The `:dictation` Gradle tasks build the Rust binding and generate the Kotlin UniFFI bindings; no generated binding source is committed. The standalone `android/` build files use the same AGP and Kotlin versions as the Tauri Android template.

For a local signed release, copy `app/src-tauri/gen/android/keystore.properties.example` to `keystore.properties` and fill in the Tauri Android signing properties (`keyAlias`, `password`, `storeFile`). Keep the properties file and key private. With no complete properties file, release builds remain unsigned; debug builds use Android's debug key.

The generated `FieldSnapshot` and `Decision` Kotlin data classes include text in `toString()`. Never log either value.

Rust accepts PCM as little-endian, 16 kHz mono PCM16 bytes. `AudioBuffer` truncates input beyond its existing two-minute cap.
