plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

val repoRoot: File = project.projectDir.parentFile.parentFile
val hostTarget = layout.buildDirectory.dir("rustHost")
val hostLibrary = hostTarget.map { it.file("debug/libwispr_android.so") }
val generatedBindings = layout.buildDirectory.dir("generated/uniffi")
val rustJniLibs = layout.buildDirectory.dir("rustJniLibs")
val sherpaArchive = repoRoot.resolve("third_party/sherpa-onnx/sherpa-onnx-v2.0.4-android.tar.bz2")
val rustSources = fileTree(repoRoot) {
    include("Cargo.toml", "Cargo.lock", "crates/**/Cargo.toml", "crates/**/src/**/*.rs", "crates/**/assets/**")
}

android {
    namespace = "online.forked.wisprfree.dictation"
    compileSdk = 36
    ndkVersion = "28.2.13676358"
    defaultConfig {
        minSdk = 33
        consumerProguardFiles("consumer-rules.pro")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
    sourceSets["main"].java.srcDir(generatedBindings.get().asFile)
    sourceSets["main"].jniLibs.srcDir(rustJniLibs.get().asFile)
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }
}

kotlin { jvmToolchain(21) }

dependencies {
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // The aar has no desktop library; unit tests run on the desktop JVM.
    testImplementation("net.java.dev.jna:jna:5.19.1")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.4.1")
}

val fetchSherpaHost by tasks.registering(Exec::class) {
    workingDir(repoRoot)
    commandLine("scripts/fetch-sherpa.sh", "linux")
}

val fetchSherpaAndroid by tasks.registering(Exec::class) {
    workingDir(repoRoot)
    commandLine("scripts/fetch-sherpa.sh", "android")
}

val cargoBuildHost by tasks.registering(Exec::class) {
    dependsOn(fetchSherpaHost)
    workingDir(repoRoot)
    // Its own target directory: generateBindings rebuilds the crate with other features.
    environment("CARGO_TARGET_DIR", hostTarget.get().asFile)
    commandLine("cargo", "build", "--locked", "-p", "wispr-android")
    inputs.files(rustSources)
    outputs.file(hostLibrary)
}

val generateBindings by tasks.registering(Exec::class) {
    dependsOn(cargoBuildHost)
    workingDir(repoRoot)
    commandLine(
        "cargo", "run", "--locked", "-p", "wispr-android", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", hostLibrary.get().asFile, "--language", "kotlin",
        "--config", "android/uniffi.toml", "--out-dir", generatedBindings.get().asFile,
    )
    inputs.file(hostLibrary)
    inputs.file(repoRoot.resolve("android/uniffi.toml"))
    outputs.dir(generatedBindings)
}

val androidLibrary = repoRoot.resolve("target/aarch64-linux-android/release/libwispr_android.so")

val cargoBuildAndroid by tasks.registering(Exec::class) {
    dependsOn(fetchSherpaAndroid)
    workingDir(repoRoot)
    val ndk = androidComponents.sdkComponents.ndkDirectory
    doFirst {
        val bin = ndk.get().asFile.resolve("toolchains/llvm/prebuilt/linux-x86_64/bin")
        environment("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", bin.resolve("aarch64-linux-android33-clang"))
        environment("CC_aarch64_linux_android", bin.resolve("aarch64-linux-android33-clang"))
        environment("AR_aarch64_linux_android", bin.resolve("llvm-ar"))
    }
    commandLine("cargo", "build", "--locked", "--release", "--target", "aarch64-linux-android", "-p", "wispr-android")
    inputs.files(rustSources)
    outputs.file(androidLibrary)
}

val collectJniLibs by tasks.registering(Sync::class) {
    dependsOn(cargoBuildAndroid)
    into(rustJniLibs.map { it.dir("arm64-v8a") })
    from(androidLibrary)
    from(tarTree(sherpaArchive)) {
        include("**/arm64-v8a/libsherpa-onnx-c-api.so", "**/arm64-v8a/libonnxruntime.so")
        eachFile { path = name }
        includeEmptyDirs = false
    }
}

tasks.configureEach {
    if (name.matches(Regex("compile(Debug|Release)Kotlin"))) dependsOn(generateBindings)
    if (name.matches(Regex("merge(Debug|Release)JniLibFolders"))) dependsOn(collectJniLibs)
}

tasks.withType<Test>().configureEach {
    systemProperty("jna.library.path", hostLibrary.get().asFile.parent)
}
