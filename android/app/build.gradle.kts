import java.util.Properties

plugins { id("com.android.application") }

val oldestSdk = 30
val ndkRelease = "30.0.16248370"

android {
    namespace = "org.snack.snack"
    compileSdk { version = release(37) { minorApiLevel = 2 } }
    buildToolsVersion = "37.0.0"
    ndkVersion = ndkRelease

    defaultConfig {
        applicationId = "org.snack.snack"
        minSdk = oldestSdk
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.9"
    }

    // Your own key, if there is one; see README.md. Without it the release
    // stays unsigned.
    val signing = rootProject.file("signing.properties")
    if (signing.exists()) {
        val values = Properties().apply { signing.inputStream().use { load(it) } }
        signingConfigs.create("own") {
            storeFile = rootProject.file(values.getProperty("storeFile"))
            storePassword = values.getProperty("storePassword")
            keyAlias = values.getProperty("keyAlias")
            keyPassword = values.getProperty("keyPassword")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "keep.pro")
            signingConfig = signingConfigs.findByName("own")
            // Nothing about the checkout it was built from.
            vcsInfo.include = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // A block that only Google can read does not belong in the app.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    packaging {
        resources.excludes += listOf("**/*.kotlin_builtins", "**/*.kotlin_module", "META-INF/**", "kotlin/**", "DebugProbesKt.bin")
        // build-rust.sh strips it already.
        jniLibs.keepDebugSymbols += "**/libsnack.so"
    }

    lint {
        warningsAsErrors = true
        checkReleaseBuilds = true
        // English only, and most texts come from the engine.
        disable += "SetTextI18n"
        // For the layout editor. All views here are made in code.
        disable += "ViewConstructor"
    }
}

kotlin { compilerOptions { allWarningsAsErrors = true } }

dependencies { implementation(project(":core")) }

// Kotlin's library asks for annotations that nothing needs when it runs.
configurations.configureEach { if (name.endsWith("RuntimeClasspath")) exclude(group = "org.jetbrains", module = "annotations") }

/** Cargo knows best whether there is anything to do, so this always asks it. */
abstract class BuildEngine : DefaultTask() {
    @get:Inject abstract val commands: ExecOperations
    @get:Internal abstract val script: RegularFileProperty
    @get:Input abstract val minimum: Property<Int>
    @get:Input abstract val ndk: Property<String>
    @get:Internal abstract val sdk: DirectoryProperty
    @get:OutputDirectory abstract val output: DirectoryProperty

    @TaskAction fun build() {
        commands.exec {
            commandLine("sh", script.get().asFile.path, output.get().asFile.path)
            environment("MIN_SDK", minimum.get())
            environment("NDK_VERSION", ndk.get())
            environment("ANDROID_HOME", sdk.get().asFile.path)
        }
    }
}

val buildEngine = tasks.register<BuildEngine>("buildEngine") {
    script = rootProject.file("build-rust.sh")
    minimum = oldestSdk
    ndk = ndkRelease
    sdk = androidComponents.sdkComponents.sdkDirectory
    outputs.upToDateWhen { false }
}

androidComponents.onVariants { variant -> variant.sources.jniLibs?.addGeneratedSourceDirectory(buildEngine, BuildEngine::output) }
