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
        versionCode = 11
        versionName = "0.6.0"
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
