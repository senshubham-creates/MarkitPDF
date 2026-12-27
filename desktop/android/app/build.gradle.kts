plugins {
    id("com.android.application")
}

// The app itself is the Rust library that scripts/build-android.sh puts in
// src/main/jniLibs, next to PDFium. Run that script, not Gradle, to build.
val version = Regex("(?m)^version = \"(.+)\"")
    .find(file("../../Cargo.toml").readText())!!.groupValues[1]
// Must rise with every build, or phones refuse to update.
val build = System.getenv("MARKITPDF_BUILD")?.toInt() ?: 1

android {
    namespace = "com.markitpdf.app"
    compileSdk = 35
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "com.markitpdf.app"
        minSdk = 28
        targetSdk = 35
        versionCode = build
        versionName = version
    }

    // A phone only installs an update signed with the same key. The key is
    // kept out of the repository; without it the build is signed with this
    // computer's own debug key.
    val keystore = System.getenv("MARKITPDF_KEYSTORE")
    if (keystore != null) {
        signingConfigs.create("release") {
            storeFile = file(keystore)
            storePassword = System.getenv("MARKITPDF_KEYSTORE_PASSWORD")
            keyAlias = "markitpdf"
            keyPassword = System.getenv("MARKITPDF_KEYSTORE_PASSWORD")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.getByName(if (keystore != null) "release" else "debug")
        }
    }

    // Compressed in the APK: half the download, unpacked on installing.
    packaging {
        jniLibs.useLegacyPackaging = true
        dex.useLegacyPackaging = true
    }

    // draw.io, as scripts/fetch-drawio.sh downloads it.
    sourceSets["main"].assets.srcDir("build/drawio-assets")

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // One Kotlin version for the libraries below, which otherwise clash.
    implementation(platform("org.jetbrains.kotlin:kotlin-bom:1.8.22"))
    // The version android-activity (under winit and eframe) is made for.
    implementation("androidx.games:games-activity:4.4.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.core:core:1.15.0")
}
