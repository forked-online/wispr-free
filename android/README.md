# Wispr Free Android binding

The `:dictation` Android library loads `libwispr_android.so` through UniFFI and JNA. UniFFI Kotlin bindings are generated in `dictation/build/generated/uniffi` during the build and are not committed.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml` and Cargo.
- JDK 21.
- Android SDK with platform 36 and NDK `28.2.13676358`, found through `ANDROID_HOME` or `sdk.dir` in `local.properties`.

## Commands

From this directory, run `./gradlew :dictation:testDebugUnitTest` for the desktop JVM UniFFI/JNA smoke test and `./gradlew :dictation:assembleRelease` to build the arm64 Android library. Gradle runs `scripts/fetch-sherpa.sh` first and packs the verified sherpa-onnx and ONNX Runtime libraries into the AAR.

The generated `FieldSnapshot` and `Decision` Kotlin data classes include text in `toString()`. Never log either value.

Rust accepts PCM as little-endian, 16 kHz mono PCM16 bytes. `AudioBuffer` truncates input beyond its existing two-minute cap.
