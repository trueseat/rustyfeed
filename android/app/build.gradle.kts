plugins {
    id("com.android.application")
}

android {
    namespace = "dev.rustyhome.feed"
    compileSdk = 35

    defaultConfig {
        applicationId = "dev.rustyhome.feed"
        // Matches the rustyhome launcher's minSdk.
        minSdk = 26
        targetSdk = 35
        // Literal version info (F-Droid checkupdates reads these,
        // never runs Gradle). Scheme mirrors rustyhome:
        // versionCode = major*10000 + minor*100 + patch.
        versionCode = 100
        versionName = "0.1.0"
    }

    // Release signing from environment only (CI secrets); the
    // keystore and passwords are never in the repo. Distinct
    // FEED_* variables: this companion has its own signing key,
    // separate from the launcher's. Without the env vars the
    // release build is UNSIGNED (never debug-signed) so
    // F-Droid-style reproducible builds can sign afterwards.
    // See docs/RELEASE.md.
    signingConfigs {
        create("release") {
            val keystorePath = System.getenv("FEED_KEYSTORE_PATH")
            if (!keystorePath.isNullOrBlank()) {
                storeFile = file(keystorePath)
                storePassword = System.getenv("FEED_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("FEED_KEY_ALIAS") ?: "rustyfeed"
                keyPassword = System.getenv("FEED_KEY_PASSWORD")
                    ?: System.getenv("FEED_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            if (!System.getenv("FEED_KEYSTORE_PATH").isNullOrBlank()) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
        debug {
            isDebuggable = true
        }
    }

    buildFeatures {
        // ILauncherOverlay / ILauncherOverlayCallback AIDL.
        aidl = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // No dependency-info blob in the APK (reproducibility; F-Droid).
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    lint {
        abortOnError = false
        checkReleaseBuilds = false
    }
}

// No dependencies: framework APIs only. No AndroidX, no network
// stack beyond HttpURLConnection, nothing that could phone home.
dependencies {
}
