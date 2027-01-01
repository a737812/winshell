plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "io.win"
    compileSdk = 34

    defaultConfig {
        applicationId = "io.win"
        minSdk = 24
        targetSdk = 34
        versionCode = 36
        versionName = "0.9.3"
    }

    signingConfigs {
        create("winshell") {
            storeFile = file("../keystore/release.jks")
            storePassword = "winshell2026"
            keyAlias = "winshell"
            keyPassword = "winshell2026"
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    androidResources {
        noCompress += listOf("gz", "tgz", "wcp", "pkg")
    }

    sourceSets {
        getByName("main") {
            assets.srcDirs("src/main/assets")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("winshell")
        }
        debug {
            signingConfig = signingConfigs.getByName("winshell")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    // Shizuku：终端里 `shizuku request` / `shizuku <命令>` 的授权与执行通道
    implementation("dev.rikka.shizuku:api:13.1.5")
    // XServer（移植自 Vessel/Winlator）依赖
    implementation("androidx.collection:collection:1.4.0")
    implementation("androidx.annotation:annotation:1.8.0")
    implementation("androidx.core:core:1.13.1")
}
