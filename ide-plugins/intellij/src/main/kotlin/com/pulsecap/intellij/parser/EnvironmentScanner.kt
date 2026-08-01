package com.pulsecap.intellij.parser

import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VfsUtilCore
import com.intellij.openapi.vfs.VirtualFile
import com.pulsecap.intellij.model.PcasEnvironment

internal class EnvironmentScanner(private val project: Project) {
    fun scan(): List<PcasEnvironment> {
        val root = project.basePath
            ?.let { LocalFileSystem.getInstance().findFileByPath(it) }
            ?: return emptyList()
        val files = mutableListOf<VirtualFile>()
        VfsUtilCore.iterateChildrenRecursively(
            root,
            { file -> !file.isDirectory || file.name !in IGNORED_DIRECTORIES },
            { file ->
                if (!file.isDirectory && APPLICATION_FILE.matches(file.name)) files += file
                true
            },
        )
        return files.sortedBy(VirtualFile::getPath).flatMap { parseFile(root, it) }
    }

    private fun parseFile(root: VirtualFile, file: VirtualFile): List<PcasEnvironment> {
        val text = runCatching { VfsUtilCore.loadText(file) }.getOrNull() ?: return emptyList()
        val source = VfsUtilCore.getRelativePath(file, root) ?: file.path
        val fileProfile = file.nameWithoutExtension
            .removePrefix("application")
            .removePrefix("-")
            .takeIf(String::isNotBlank)
        return text.split(Regex("(?m)^\\s*---\\s*(?:#.*)?$"))
            .mapIndexedNotNull { index, document ->
                val values = flattenYaml(document)
                val profile = values["spring.config.activate.on-profile"]
                    ?: values["spring.profiles.active"]
                    ?: fileProfile
                val port = scalar(values["server.port"] ?: "8080")
                val contextPath = normalizeContextPath(
                    scalar(
                        values["server.servlet.context-path"]
                            ?: values["server.context-path"]
                            ?: "",
                    ),
                )
                val profileName = profile?.let(::scalar)?.takeIf(String::isNotBlank)
                val name = profileName ?: if (index == 0) "default" else "default-${index + 1}"
                PcasEnvironment(
                    name = name,
                    profile = profileName,
                    source = source,
                    variables = linkedMapOf(
                        "baseUrl" to "http://localhost:$port$contextPath",
                        "serverPort" to port,
                        "contextPath" to contextPath,
                    ),
                )
            }
            .distinctBy { Triple(it.name, it.source, it.variables) }
    }

    private fun flattenYaml(document: String): Map<String, String> {
        val values = linkedMapOf<String, String>()
        val parents = mutableListOf<Pair<Int, String>>()
        document.lineSequence().forEach { rawLine ->
            if (rawLine.isBlank() || rawLine.trimStart().startsWith('#')) return@forEach
            val line = stripComment(rawLine)
            val indent = line.indexOfFirst { !it.isWhitespace() }.takeIf { it >= 0 } ?: return@forEach
            val content = line.trim()
            if (content.startsWith('-')) return@forEach
            val separator = content.indexOf(':')
            if (separator <= 0) return@forEach
            val key = content.substring(0, separator).trim().trim('"', '\'')
            val value = content.substring(separator + 1).trim()
            while (parents.isNotEmpty() && parents.last().first >= indent) parents.removeLast()
            val fullKey = (parents.map { it.second } + key).joinToString(".")
            if (value.isBlank()) {
                parents += indent to key
            } else {
                values[fullKey] = value.trim().trim('"', '\'')
            }
        }
        return values
    }

    private fun stripComment(line: String): String {
        var quote: Char? = null
        line.forEachIndexed { index, char ->
            when {
                quote == null && (char == '\'' || char == '"') -> quote = char
                quote == char -> quote = null
                quote == null && char == '#' -> return line.substring(0, index)
            }
        }
        return line
    }

    private fun scalar(value: String): String {
        val placeholder = PLACEHOLDER.matchEntire(value.trim())
        return placeholder?.groupValues?.get(2)?.takeIf(String::isNotBlank)
            ?: placeholder?.groupValues?.get(1)
            ?: value.trim()
    }

    private fun normalizeContextPath(path: String): String {
        val normalized = path.trim().trim('/')
        return if (normalized.isBlank()) "" else "/$normalized"
    }

    companion object {
        private val APPLICATION_FILE = Regex("application(?:-[^.]+)?\\.ya?ml", RegexOption.IGNORE_CASE)
        private val PLACEHOLDER = Regex("\\$\\{([^}:]+)(?::([^}]*))?}")
        private val IGNORED_DIRECTORIES = setOf(
            ".git", ".gradle", ".idea", "build", "target", "out", "node_modules",
        )
    }
}
