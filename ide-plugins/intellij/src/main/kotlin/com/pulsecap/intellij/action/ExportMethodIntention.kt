package com.pulsecap.intellij.action

import com.intellij.codeInsight.intention.PsiElementBaseIntentionAction
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.project.Project
import com.intellij.psi.PsiClass
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiMethod
import com.intellij.psi.util.PsiTreeUtil
import com.pulsecap.intellij.export.PulseCapExportService
import com.pulsecap.intellij.parser.DubboServiceParser

class ExportMethodIntention : PsiElementBaseIntentionAction() {
    override fun getFamilyName(): String = "PulseCap"

    override fun getText(): String = "导出 API 到 PulseCap"

    override fun isAvailable(project: Project, editor: Editor?, element: PsiElement): Boolean =
        findMappedMethod(project, element) != null

    override fun invoke(project: Project, editor: Editor?, element: PsiElement) {
        val method = findMappedMethod(project, element) ?: return
        PulseCapExportService.getInstance(project).exportMethods(listOf(method))
    }

    private fun findMappedMethod(project: Project, element: PsiElement): PsiMethod? {
        val method = PsiTreeUtil.getParentOfType(element, PsiMethod::class.java, false) ?: return null
        return method.takeIf { isMapped(it) || isDubbo(project, it) }
    }

    private fun isMapped(method: PsiMethod): Boolean = method.modifierList.annotations.any {
        it.qualifiedName in MAPPING_ANNOTATIONS
    }

    private fun isDubbo(project: Project, method: PsiMethod): Boolean = method.containingClass
        ?.takeIf { psiClass -> psiClass.isInterface }
        ?.let(DubboServiceParser(project)::isServiceClass) == true

    companion object {
        private val MAPPING_ANNOTATIONS = setOf(
            "org.springframework.web.bind.annotation.RequestMapping",
            "org.springframework.web.bind.annotation.GetMapping",
            "org.springframework.web.bind.annotation.PostMapping",
            "org.springframework.web.bind.annotation.PutMapping",
            "org.springframework.web.bind.annotation.DeleteMapping",
            "org.springframework.web.bind.annotation.PatchMapping",
        )
    }
}
