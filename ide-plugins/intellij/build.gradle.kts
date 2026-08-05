plugins {
    kotlin("jvm") version "2.0.21"
    id("org.jetbrains.intellij.platform") version "2.2.1"
}

group = "com.pulsecap"
version = "0.1.0"

repositories {
    mavenCentral()
    intellijPlatform {
        defaultRepositories()
    }
}

dependencies {
    intellijPlatform {
        val localIdeaPath = providers.gradleProperty("localIdeaPath").orNull
        if (localIdeaPath.isNullOrBlank()) {
            intellijIdeaCommunity("2024.3.5")
        } else {
            local(localIdeaPath)
        }
        bundledPlugin("com.intellij.java")
    }
}

kotlin {
    jvmToolchain(17)
}

intellijPlatform {
    pluginConfiguration {
        id = "com.pulsecap.intellij"
        name = "PulseCap API Exporter"
        version = project.version.toString()

        ideaVersion {
            sinceBuild = "233"
            untilBuild = "999.*"
        }
    }
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

tasks {
    compileKotlin {
        compilerOptions {
            jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
        }
    }
}
