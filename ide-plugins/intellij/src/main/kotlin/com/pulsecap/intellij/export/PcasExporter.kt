package com.pulsecap.intellij.export

import com.intellij.openapi.progress.ProgressManager
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.ProjectFileIndex
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VfsUtilCore
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiJavaFile
import com.intellij.psi.PsiClass
import com.intellij.psi.PsiManager
import com.intellij.psi.PsiMethod
import com.pulsecap.intellij.model.PcasDocument
import com.pulsecap.intellij.model.PcasProject
import com.pulsecap.intellij.model.PcasScope
import com.pulsecap.intellij.parser.EnvironmentScanner
import com.pulsecap.intellij.parser.DubboServiceParser
import com.pulsecap.intellij.parser.PsiSupport
import com.pulsecap.intellij.parser.SpringControllerParser
import com.pulsecap.intellij.settings.PulseCapSettings

internal class PcasExporter(private val project: Project) {
    fun build(roots: List<VirtualFile>): List<PcasDocument> {
        val parser = SpringControllerParser(project)
        val dubboParser = DubboServiceParser(project)
        val psiManager = PsiManager.getInstance(project)
        val projectRoot = project.basePath?.let { LocalFileSystem.getInstance().findFileByPath(it) }
        val selectedRoots = roots.ifEmpty { listOfNotNull(projectRoot) }
        val javaFiles = collectJavaFiles(selectedRoots)
        val javaPsiFiles = javaFiles.mapNotNull { file ->
            ProgressManager.checkCanceled()
            psiManager.findFile(file) as? PsiJavaFile
        }
        val controllers = (javaPsiFiles.flatMap(parser::parse) + javaPsiFiles.flatMap(dubboParser::parse))
            .distinctBy { it.javaRef }
            .sortedBy { it.javaRef }
        val scopeKind = when {
            selectedRoots.any { it == projectRoot } -> "project"
            selectedRoots.size == 1 && !selectedRoots.single().isDirectory -> "controller"
            else -> "directory"
        }
        return buildDocuments(controllers, scopeKind)
    }

    fun buildClasses(classes: List<PsiClass>): List<PcasDocument> {
        val parser = SpringControllerParser(project)
        val dubboParser = DubboServiceParser(project)
        val controllers = classes.flatMap { psiClass ->
            listOfNotNull(parser.parseClass(psiClass)) + dubboParser.parseClass(psiClass)
        }
            .distinctBy { it.javaRef }.sortedBy { it.javaRef }
        return buildDocuments(controllers, "controller")
    }

    fun buildMethods(methods: List<PsiMethod>): List<PcasDocument> {
        val methodRefs = methods.map { method -> PsiSupport.javaRef(method) }.toSet()
        val parser = SpringControllerParser(project)
        val dubboParser = DubboServiceParser(project)
        val controllers = methods
            .mapNotNull(PsiMethod::getContainingClass)
            .distinctBy { it.qualifiedName }
            .flatMap { psiClass ->
                listOfNotNull(parser.parseClass(psiClass)) + dubboParser.parseClass(psiClass)
            }
            .mapNotNull { controller ->
                controller.copy(apis = controller.apis.filter { it.methodJavaRef in methodRefs })
                    .takeIf { it.apis.isNotEmpty() }
            }
            .sortedBy { it.javaRef }
        return controllers.flatMap { controller ->
            val selected = controller.apis.filter { it.methodJavaRef in methodRefs }
            buildDocuments(listOf(controller.copy(apis = selected)), "method")
        }
    }

    private fun buildDocuments(
        controllers: List<com.pulsecap.intellij.model.PcasController>,
        scopeKind: String,
    ): List<PcasDocument> = controllers.map { controller ->
        PcasDocument(
            project = PcasProject(
                name = project.name,
                root = project.basePath.orEmpty().replace('\\', '/'),
            ),
            scope = PcasScope(
                kind = scopeKind,
                complete = scopeKind != "method",
                javaRefs = controller.apis.map { it.javaRef },
            ),
            responseWrapperTemplate = PulseCapSettings.getInstance()
                .responseWrapperTemplate
                .takeIf(String::isNotBlank),
            environments = EnvironmentScanner(project).scan(),
            controllers = listOf(controller),
        )
    }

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
