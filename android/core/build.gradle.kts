// Everything that needs no Android: the engine's interface, events, and the
// arithmetic of panels, scrolling and zooming. android/test.sh tests it.
plugins { id("org.jetbrains.kotlin.jvm") }

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin { compilerOptions { jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17; allWarningsAsErrors = true } }

tasks.register("testClasspath") {
    dependsOn("testClasses")
    val files = sourceSets["test"].runtimeClasspath
    doLast { println("CLASSPATH=" + files.asPath) }
}
