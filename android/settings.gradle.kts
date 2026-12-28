// Only the Android and Kotlin plugins, from two places. The app itself has no
// dependencies. gradle/verification-metadata.xml pins every file by checksum.
pluginManagement {
    repositories {
        exclusiveContent {
            forRepository { google() }
            filter {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("androidx\\..*")
                includeGroupByRegex("com\\.google\\.testing.*")
            }
        }
        mavenCentral { content { excludeGroupByRegex("com\\.android.*|androidx\\..*") } }
    }
}

dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        // Only for the build itself: lint, the Kotlin compiler and its library.
        exclusiveContent {
            forRepository { google() }
            filter {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("androidx\\..*")
            }
        }
        mavenCentral { content { excludeGroupByRegex("com\\.android.*|androidx\\..*") } }
    }
}

rootProject.name = "snack"
include(":app", ":core")
