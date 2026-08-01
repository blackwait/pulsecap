package com.pulsecap.intellij.action

import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.CommonDataKeys
import com.intellij.openapi.vfs.VirtualFile
import com.pulsecap.intellij.export.PulseCapExportService

class ExportPulseCapApiAction : AnAction() {
    override fun update(event: AnActionEvent) {
        val selected = event.getData(CommonDataKeys.VIRTUAL_FILE_ARRAY).orEmpty()
        event.presentation.isEnabledAndVisible =
            event.project != null && selected.isNotEmpty() && selected.all(::isSupportedSelection)
    }

    override fun actionPerformed(event: AnActionEvent) {
        val project = event.project ?: return
        val roots = event.getData(CommonDataKeys.VIRTUAL_FILE_ARRAY).orEmpty().toList()
        PulseCapExportService.getInstance(project).exportFiles(roots)
    }

    private fun isSupportedSelection(file: VirtualFile): Boolean =
        file.isDirectory || file.extension.equals("java", ignoreCase = true)
}
