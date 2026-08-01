package com.pulsecap.intellij.gutter

import com.intellij.icons.AllIcons
import com.intellij.openapi.editor.markup.GutterIconRenderer
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiIdentifier
import com.intellij.psi.PsiMethod
import com.intellij.codeInsight.daemon.LineMarkerInfo
import com.intellij.codeInsight.daemon.LineMarkerProvider
import com.pulsecap.intellij.export.PulseCapExportService

class SpringEndpointLineMarkerProvider : LineMarkerProvider {
    override fun getLineMarkerInfo(element: PsiElement): LineMarkerInfo<*>? {
        val identifier = element as? PsiIdentifier ?: return null
        val method = identifier.parent as? PsiMethod ?: return null
        if (method.nameIdentifier != identifier || !isMapped(method)) return null
        return LineMarkerInfo(
            identifier,
            identifier.textRange,
            AllIcons.Actions.Execute,
            { "导出 API 到 PulseCap" },
            { _, _ -> PulseCapExportService.getInstance(method.project).exportMethods(listOf(method)) },
            GutterIconRenderer.Alignment.LEFT,
            { "PulseCap API" },
        )
    }

    private fun isMapped(method: PsiMethod): Boolean = method.modifierList.annotations.any {
        it.qualifiedName in MAPPING_ANNOTATIONS
    }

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
