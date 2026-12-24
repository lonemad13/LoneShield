plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val appVersionName = providers.gradleProperty("loneshieldVersion")
    .orElse(providers.environmentVariable("LONESHIELD_VERSION"))
    .orElse("1.0.0")
    .get()

val appVersionCode = providers.gradleProperty("loneshieldVersionCode")
    .orElse(providers.environmentVariable("LONESHIELD_VERSION_CODE"))
    .orElse("10000")
    .get()
    .toIntOrNull() ?: 10000

android {
    namespace = "com.loneshield.android"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.loneshield.android"
        minSdk = 24
        targetSdk = 35
        versionCode = appVersionCode
        versionName = appVersionName

        vectorDrawables {
            useSupportLibrary = true
        }

        // Keep only English & Persian resources (strips 75+ unused AndroidX locales!)
        resourceConfigurations += listOf("en", "fa")
    }

    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    val ksPath = System.getenv("ANDROID_KEYSTORE_PATH")
    val ksPass = System.getenv("ANDROID_KEYSTORE_PASSWORD")
    val ksAlias = System.getenv("ANDROID_KEY_ALIAS")
    val ksKeyPass = System.getenv("ANDROID_KEY_PASSWORD")

    signingConfigs {
        if (!ksPath.isNullOrBlank() && file(ksPath).exists() && !ksPass.isNullOrBlank()) {
            create("release") {
                storeFile = file(ksPath)
                storePassword = ksPass
                keyAlias = ksAlias ?: "loneshield"
                keyPassword = ksKeyPass ?: ksPass
                // minSdk=24 natively supports APK Signature Scheme v2/v3; disabling legacy JAR v1
                // eliminates double-pass full-APK SHA-256 verification and speeds up installs!
                enableV1Signing = false
                enableV2Signing = true
                enableV3Signing = true
            }
        }
    }

    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "armeabi-v7a")
            isUniversalApk = true
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            vcsInfo.include = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
            val relSign = signingConfigs.findByName("release")
            signingConfig = relSign ?: signingConfigs.getByName("debug")
        }
        debug {
            isMinifyEnabled = false
            applicationIdSuffix = ".debug"
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
        freeCompilerArgs += listOf(
            "-opt-in=androidx.compose.material3.ExperimentalMaterial3Api",
            "-opt-in=androidx.compose.foundation.layout.ExperimentalLayoutApi"
        )
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        jniLibs {
            // Compress libbox.so with deflate inside the APK (~59 MB -> ~18 MB, cutting APK size ~68%
            // and drastically speeding up download, staging copy, and Play Protect / OEM install scan).
            useLegacyPackaging = true
        }
        resources {
            excludes += setOf(
                "/META-INF/{AL2.0,LGPL2.1}",
                "/META-INF/versions/**",
                "/META-INF/*.kotlin_module",
                "/META-INF/*.version",
                "/META-INF/version-control-info.textproto",
                "/META-INF/com/android/build/gradle/**",
                "DebugProbesKt.bin",
                "kotlin-tooling-metadata.json",
                "kotlin/**/*.kotlin_builtins",
                // Strip ~1.2 MB of unused BouncyCastle PQC / X.509 lookup tables (we only use Argon2id + XChaCha20-Poly1305)
                "org/bouncycastle/pqc/**",
                "org/bouncycastle/x509/**",
                "org/bouncycastle/asn1/**",
                "org/bouncycastle/math/**",
                "org/bouncycastle/crypto/prng/**",
            )
        }
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

// Skip install-time baseline ArtProfile generation so Android PackageInstaller doesn't block
// the user for 15–25s running synchronous dex2oat AOT compilation during APK install!
tasks.configureEach {
    if (name.contains("ArtProfile")) {
        enabled = false
    }
}

configurations.configureEach {
    // We don't bundle baseline.prof, so skip profileinstaller runtime hook too (faster cold start + lower RAM)
    exclude(group = "androidx.profileinstaller", module = "profileinstaller")
}

dependencies {
    // Official sing-box 1.14.8 gomobile Android core built with `with_low_memory` tag.
    val libboxAar = file("libs/libbox.aar")
    if (libboxAar.exists()) {
        implementation(files(libboxAar))
    } else {
        compileOnly(files("libs/libbox.aar"))
    }

    val composeBom = platform("androidx.compose:compose-bom:2025.01.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")

    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.activity:activity-compose:1.10.0")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")

    // Ultra-lightweight QR generator & scanner (pure Java, works without Google Play Services).
    implementation("com.google.zxing:core:3.5.3")
    val cameraxVersion = "1.4.1"
    implementation("androidx.camera:camera-camera2:$cameraxVersion")
    implementation("androidx.camera:camera-lifecycle:$cameraxVersion")
    implementation("androidx.camera:camera-view:$cameraxVersion") {
        // Only scanning QR frames — omit unused video recording module
        exclude(group = "androidx.camera", module = "camera-video")
    }

    // Clash/Mihomo YAML import parser (SafeConstructor only) & Argon2id/ChaCha20 for 100% .lsbackup compatibility.
    implementation("org.yaml:snakeyaml:2.2")
    implementation("org.bouncycastle:bcprov-jdk18on:1.79")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}
