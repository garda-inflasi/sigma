import groovy.json.JsonSlurper

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

/** What Dart gets with --dart-define-from-file: the settings in git and, over them, the ones only on this machine. */
fun flavorConfig(flavor: String): Map<String, String> =
    listOf("$flavor.json", "$flavor.local.json")
        .map { file("../../config/$it") }
        .filter { it.exists() }
        .flatMap { (JsonSlurper().parse(it) as Map<*, *>).entries }
        .associate { "${it.key}" to "${it.value}" }

android {
    namespace = "id.gardainflasi.lapangan"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        // java.time on Android 9, for scheduled notifications.
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        // Provisional until decision K9: a store ID can never be changed.
        applicationId = "id.gardainflasi.lapangan"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = 28
        targetSdk = 36
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    buildFeatures {
        resValues = true
    }

    flavorDimensions += "environment"
    productFlavors {
        create("dev") {
            applicationIdSuffix = ".dev"
            manifestPlaceholders["appLabel"] = "Garda Dev"
        }
        create("staging") {
            applicationIdSuffix = ".staging"
            manifestPlaceholders["appLabel"] = "Garda Staging"
        }
        create("prod") {
            manifestPlaceholders["appLabel"] = "Garda Lapangan"
        }
        configureEach {
            val config = flavorConfig(name)
            // Without a site the links belong to nobody: .invalid can never exist.
            manifestPlaceholders["publicHost"] = config["PUBLIC_HOST"].orEmpty().ifEmpty { "unset.invalid" }
            // Firebase starts from these before Dart runs, when a notification arrives while the app is closed.
            mapOf(
                "google_app_id" to "FIREBASE_ANDROID_APP_ID",
                "google_api_key" to "FIREBASE_ANDROID_API_KEY",
                "gcm_defaultSenderId" to "FIREBASE_SENDER_ID",
                "project_id" to "FIREBASE_PROJECT_ID",
            ).forEach { (resource, key) ->
                config[key]?.takeIf { it.isNotEmpty() }?.let { resValue("string", resource, it) }
            }
        }
    }

    buildTypes {
        release {
            // Debug keys until the store keys exist (task 12).
            signingConfig = signingConfigs.getByName("debug")
        }
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.4")
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
