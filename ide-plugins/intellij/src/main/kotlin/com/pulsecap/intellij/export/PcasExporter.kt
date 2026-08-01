package com.pulsecap.intellij.export

import com.intellij.openapi.progress.ProgressManager
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.ProjectFileIndex
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VfsUtilCore
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiJavaFile
import com.intellij.psi.PsiManager
import com.intellij.psi.PsiMethod
import com.pulsecap.intellij.model.PcasDocument
import com.pulsecap.intellij.model.PcasProject
import com.pulsecap.intellij.model.PcasScope
import com.pulsecap.intellij.parser.EnvironmentScanner
import com.pulsecap.intellij.parser.PsiSupport
import com.pulsecap.intellij.parser.SpringControllerParser
import com.pulsecap.intellij.settings.PulseCapSettings

internal class PcasExporter(private val project: Project) {
    fun build(roots: List<VirtualFile>): PcasDocument {
        val parser = SpringControllerParser(project)
        val psiManager = PsiManager.getInstance(project)
        val projectRoot = project.basePath?.let { LocalFileSystem.getInstance().findFileByPath(it) }
        val selectedRoots = roots.ifEmpty { listOfNotNull(projectRoot) }
        val javaFiles = collectJavaFiles(selectedRoots)
        val controllers = javaFiles.flatMap { file ->
            ProgressManager.checkCanceled()
            (psiManager.findFile(file) as? PsiJavaFile)?.let(parser::parse).orEmpty()
        }.sortedBy { it.javaRef }
        val scopeKind = when {
            selectedRoots.any { it == projectRoot } -> "project"
            selectedRoots.size == 1 && !selectedRoots.single().isDirectory -> "controller"
            else -> "directory"
        }
        return buildDocument(controllers, scopeKind, if (scopeKind == "project") emptyList() else controllers.map { it.javaRef })
    }

    fun buildMethods(methods: List<PsiMethod>): PcasDocument {
        val methodRefs = methods.map { method -> PsiSupport.javaRef(method) }.toSet()
        val parser = SpringControllerParser(project)
        val controllers = methods
            .mapNotNull { it.containingFile as? PsiJavaFile }
            .distinctBy { it.virtualFile.path }
            .flatMap(parser::parse)
            .mapNotNull { controller ->
                controller.copy(apis = controller.apis.filter { it.javaRef in methodRefs })
                    .takeIf { it.apis.isNotEmpty() }
            }
            .sortedBy { it.javaRef }
        return buildDocument(controllers, "method", methodRefs.sorted())
    }

    private fun buildDocument(
        controllers: List<com.pulsecap.intellij.model.PcasController>,
        scopeKind: String,
        scopeRefs: List<String>,
    ): PcasDocument = PcasDocument(
            project = PcasProject(
                name = project.name,
                root = project.basePath.orEmpty().replace('\\', '/'),
            ),
            scope = PcasScope(
                kind = scopeKind,
                complete = true,
                javaRefs = scopeRefs,
            ),
            responseWrapperTemplate = PulseCapSettings.getInstance()
                .responseWrapperTemplate
                .takeIf(String::isNotBlank),
            environments = EnvironmentScanner(project).scan(),
            controllers = controllers,
        )

    private fun collectJavaFiles(roots: List<VirtualFile>): List<VirtualFile> {
        val index = ProjectFileIndex.getInstance(project)
        val result = linkedSetOf<VirtualFile>()
        roots.forEach { root ->
            if (!root.isDirectory) {
                if (root.extension.equals("java", ignoreCase = true) && index.isInContent(root)) result += root
                return@forEach
            }
            VfsUtilCore.iterateChildrenRecursively(
                root,
                { file -> !file.isDirectory || file.name !in IGNORED_DIRECTORIES },
                { file ->
                    ProgressManager.checkCanceled()
                    if (!file.isDirectory && file.extension.equals("java", ignoreCase = true) && index.isInContent(file)) {
                        result += file
                    }
                    true
                },
            )
        }
        return result.sortedBy(VirtualFile::getPath)
    }

    companion object {
        private val IGNORED_DIRECTORIES = setOf(
            ".git", ".gradle", ".idea", "build", "target", "out", "node_modules",
        )
    }
}
