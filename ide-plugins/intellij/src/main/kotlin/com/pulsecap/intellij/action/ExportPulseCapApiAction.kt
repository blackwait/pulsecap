package com.pulsecap.intellij.action

import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.ActionPlaces
import com.intellij.openapi.actionSystem.CommonDataKeys
import com.intellij.openapi.actionSystem.LangDataKeys
import com.intellij.openapi.actionSystem.PlatformCoreDataKeys
import com.intellij.openapi.module.Module
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.ModuleRootManager
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.psi.PsiClass
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiJavaFile
import com.intellij.psi.PsiPackage
import com.intellij.psi.util.PsiTreeUtil
import com.intellij.psi.search.GlobalSearchScope
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.ide.util.treeView.AbstractTreeNode
import com.pulsecap.intellij.export.PulseCapExportService
import com.pulsecap.intellij.parser.SpringControllerParser
import com.pulsecap.intellij.parser.DubboServiceParser

class ExportPulseCapApiAction : AnAction() {
    override fun update(event: AnActionEvent) {
        event.presentation.isEnabledAndVisible = resolveSelection(event)?.isNotEmpty() == true
    }

    override fun actionPerformed(event: AnActionEvent) {
        val project = event.project ?: return
        val selection = resolveSelection(event) ?: return
        val service = PulseCapExportService.getInstance(project)
        if (selection.classes.isNotEmpty()) {
            service.exportClasses(selection.classes)
        } else {
            service.exportFiles(selection.roots)
        }
    }

    private fun resolveSelection(event: AnActionEvent): ExportSelection? {
        val project = event.project ?: return null
        val editor = event.getData(CommonDataKeys.EDITOR)
        val psiFile = event.getData(CommonDataKeys.PSI_FILE)
        if (editor != null && psiFile != null) {
            val element = psiFile.findElementAt(editor.caretModel.offset) ?: psiFile
            val parser = SpringControllerParser(project)
            val dubboParser = DubboServiceParser(project)
            val controller = containingClasses(element).firstOrNull { parser.isControllerClass(it) || dubboParser.isServiceClass(it) }
            return controller?.let { ExportSelection(classes = listOf(it)) }
        }

        val roots = linkedSetOf<VirtualFile>()
        event.getData(CommonDataKeys.VIRTUAL_FILE)
            ?.takeIf(::isSupportedSelection)
            ?.let(roots::add)
        event.getData(CommonDataKeys.VIRTUAL_FILE_ARRAY).orEmpty()
            .filterTo(roots, ::isSupportedSelection)
        event.getData(LangDataKeys.PSI_ELEMENT_ARRAY).orEmpty().forEach { element ->
            when (element) {
                is PsiJavaFile -> roots += element.virtualFile
                is com.intellij.psi.PsiDirectory -> roots += element.virtualFile
                is PsiPackage -> roots += element.getDirectories(GlobalSearchScope.projectScope(project))
                    .map { it.virtualFile }
            }
        }
        val modules = linkedSetOf<Module>()
        event.getData(LangDataKeys.MODULE_CONTEXT)?.let(modules::add)
        event.getData(LangDataKeys.MODULE_CONTEXT_ARRAY).orEmpty().forEach(modules::add)
        selectedValues(event).forEach { selected ->
            when (selected) {
                is Module -> modules += selected
                is Project -> projectRoot(project)?.let(roots::add)
            }
        }
        modules.flatMapTo(roots) { module ->
            ModuleRootManager.getInstance(module).contentRoots.asIterable()
        }
        if (roots.isEmpty() && event.place == ActionPlaces.PROJECT_VIEW_POPUP) {
            event.getData(PlatformCoreDataKeys.PROJECT_FILE_DIRECTORY)
                ?.takeIf(VirtualFile::isDirectory)
                ?.let(roots::add)
                ?: projectRoot(project)?.let(roots::add)
        }
        return ExportSelection(roots = roots.toList().distinctBy(VirtualFile::getPath))
            .takeIf(ExportSelection::isNotEmpty)
    }

    private fun selectedValues(event: AnActionEvent): Sequence<Any> = sequence {
        event.getData(PlatformCoreDataKeys.SELECTED_ITEM)?.let { yield(unwrapNode(it)) }
        event.getData(PlatformCoreDataKeys.SELECTED_ITEMS).orEmpty()
            .forEach { yield(unwrapNode(it)) }
    }.distinct()

    private fun unwrapNode(value: Any): Any = (value as? AbstractTreeNode<*>)?.value ?: value

    private fun projectRoot(project: Project): VirtualFile? = project.basePath
        ?.let { LocalFileSystem.getInstance().findFileByPath(it) }

    private fun containingClasses(element: PsiElement): Sequence<PsiClass> = sequence {
        var current = PsiTreeUtil.getParentOfType(element, PsiClass::class.java, false)
        while (current != null) {
            yield(current)
            current = PsiTreeUtil.getParentOfType(current, PsiClass::class.java, true)
        }
    }

    private fun isSupportedSelection(file: VirtualFile): Boolean =
        file.isDirectory || file.extension.equals("java", ignoreCase = true)

    private data class ExportSelection(
        val roots: List<VirtualFile> = emptyList(),
        val classes: List<PsiClass> = emptyList(),
    ) {
        fun isNotEmpty(): Boolean = roots.isNotEmpty() || classes.isNotEmpty()
    }
}
