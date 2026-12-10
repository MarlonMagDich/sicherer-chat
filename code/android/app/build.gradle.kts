// Android app „Sicherer Chat“ (BA-24): Jetpack Compose on the Rust core (crates/klient via UniFFI).
// The core library and the Kotlin bindings come from `bash build/android.sh` (code/).
plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// FCM (D-22) without google-services.json: the Firebase client values come from Gradle
// properties / env (CI from the vault). Empty → push stays off in this build.
fun wert(name: String): String =
    (project.findProperty(name) as String?) ?: System.getenv(name) ?: ""

android {
    namespace = "de.marlonmagdich.chat"
    ndkVersion = "30.0.16248370" // strips libklient.so; same NDK as build/android.sh in CI
    buildToolsVersion = "36.1.0" // pinned for the reproducible build (build/Dockerfile.android)
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "de.marlonmagdich.chat"
        minSdk = 28
        targetSdk = 36
        // Release builds: number of commits (build/android_release.sh), reproducible from the source.
        versionCode = wert("VERSION_CODE").ifEmpty { "1" }.toInt()
        versionName = "0.1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
        buildConfigField("String", "FCM_PROJEKT", "\"${wert("FCM_PROJEKT")}\"")
        buildConfigField("String", "FCM_APP_ID", "\"${wert("FCM_APP_ID")}\"")
        buildConfigField("String", "FCM_API_KEY", "\"${wert("FCM_API_KEY")}\"")
        buildConfigField("String", "FCM_ABSENDER", "\"${wert("FCM_ABSENDER")}\"")
        // Play Integrity: Google Cloud project number (0 = attestation off, server sees a warning).
        buildConfigField("long", "INTEGRITY_PROJEKT", (wert("INTEGRITY_PROJEKT").ifEmpty { "0" }) + "L")
        // UI tests talk to a local test server instead of the onion service (never in release).
        buildConfigField("String", "TESTSERVER", "\"${wert("CHAT_TESTSERVER")}\"")
        // Passkeys need assetlinks.json with the release signing key on the website (BA-25).
        buildConfigField("boolean", "PASSKEYS", wert("CHAT_PASSKEYS").ifEmpty { "false" })
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            buildConfigField("String", "TESTSERVER", "\"\"")
            // Reproducible build (BA-25 T06): no VCS file with checkout details in the APK.
            vcsInfo.include = false
        }
    }

    // The dependency block is encrypted with a Google key per build and would break the
    // byte-identical rebuild (BA-25 T06).
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs.useLegacyPackaging = false
    }

    testOptions {
        animationsDisabled = true
        // Robolectric screen tests (BildschirmTest) render the real screens on the JVM.
        unitTests.isIncludeAndroidResources = true
    }
}

kotlin {
    compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.icons)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.lifecycle.process)
    implementation(libs.core.ktx)
    implementation(libs.fragment.ktx)
    implementation(libs.biometric)
    implementation(libs.camera.camera2)
    implementation(libs.camera.lifecycle)
    implementation(libs.camera.view)
    implementation(libs.credentials)
    implementation(libs.credentials.play)
    implementation(libs.mlkit.barcode)
    implementation(libs.play.integrity)
    implementation(libs.firebase.messaging)
    implementation(libs.coroutines.android)
    implementation(libs.zxing.core)
    implementation("${libs.jna.android.get()}@aar")

    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(platform(libs.compose.bom))
    testImplementation(libs.compose.ui.test.junit4)
    // Host JNA (desktop natives) for the host libklient in JVM tests.
    testImplementation(libs.jna.jvm)
    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.junit)
    androidTestImplementation(libs.test.runner)
    debugImplementation(libs.compose.ui.test.manifest)
}

// JVM tests load the host core library (code/target/release/libklient.so, `cargo build -p klient --release`).
tasks.withType<Test>().configureEach {
    maxHeapSize = "1536m"
    systemProperty("jna.library.path", rootProject.file("../target/release").absolutePath)
    systemProperty("bildschirme", layout.buildDirectory.dir("bildschirme").get().asFile.absolutePath)
    systemProperty("robolectric.graphicsMode", "NATIVE")
    systemProperty("robolectric.pixelCopyRenderMode", "hardware")
}
