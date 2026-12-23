import java.util.Properties

plugins {
    id("com.android.application")
    id("com.google.gms.google-services")
}

val versionProps = Properties().apply {
    val file = rootProject.file("version.properties")
    if (file.isFile) {
        file.inputStream().use { load(it) }
    }
}

fun configValue(envName: String, propertyName: String, fallback: String): String =
    System.getenv(envName)?.takeIf { it.isNotBlank() }
        ?: (project.findProperty(propertyName) as String?)?.takeIf { it.isNotBlank() }
        ?: fallback

val appVersionCode = configValue(
    "UNTAMO_VERSION_CODE",
    "untamoVersionCode",
    versionProps.getProperty("VERSION_CODE", "1"),
).toInt()
val appVersionName = configValue(
    "UNTAMO_VERSION_NAME",
    "untamoVersionName",
    versionProps.getProperty("VERSION_NAME", "0.1.0"),
)

val releaseKeystorePath = configValue("UNTAMO_KEYSTORE_PATH", "untamoKeystorePath", "")
val releaseKeystore = if (releaseKeystorePath.isNotBlank()) {
    rootProject.file(releaseKeystorePath)
} else {
    null
}
val hasReleaseSigning = releaseKeystore?.isFile == true

val splitAbisEnabled = configValue("UNTAMO_ABI_SPLITS", "untamoAbiSplits", "false")
    .toBoolean()
val bundledAbis = listOf("arm64-v8a", "armeabi-v7a", "x86_64", "x86")
    .filter { file("src/main/jniLibs/$it").isDirectory }

android {
    namespace = "com.untamo.app"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.untamo.app"
        minSdk = 26
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersionName
    }

    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = releaseKeystore
                storePassword = configValue("UNTAMO_KEYSTORE_PASSWORD", "untamoKeystorePassword", "")
                keyAlias = configValue("UNTAMO_KEY_ALIAS", "untamoKeyAlias", "untamo")
                keyPassword = configValue("UNTAMO_KEY_PASSWORD", "untamoKeyPassword", "")
            }
        }
    }

    buildTypes {
        debug {
            isMinifyEnabled = false
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            } else {
                // Local/test release builds fall back to the debug key so the
                // APK/AAB is installable. Configure UNTAMO_KEYSTORE_PATH for
                // production releases.
                signingConfig = signingConfigs.getByName("debug")
            }
        }
    }

    if (splitAbisEnabled && bundledAbis.isNotEmpty()) {
        splits {
            abi {
                isEnable = true
                reset()
                include(*bundledAbis.toTypedArray())
                isUniversalApk = false
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }
}

dependencies {
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.games:games-activity:4.4.0")
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-session:1.11.1")
    implementation("androidx.work:work-runtime-ktx:2.10.5")
    implementation("com.google.firebase:firebase-messaging:25.1.3")
    implementation("com.google.android.gms:play-services-base:18.11.1")
    val cameraxVersion = "1.5.1"
    implementation("androidx.camera:camera-core:$cameraxVersion")
    implementation("androidx.camera:camera-camera2:$cameraxVersion")
    implementation("androidx.camera:camera-lifecycle:$cameraxVersion")
    implementation("androidx.camera:camera-view:$cameraxVersion")
}
