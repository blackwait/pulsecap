package com.pulsecap.intellij.export

import com.intellij.notification.NotificationGroupManager
import com.intellij.notification.NotificationType
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ReadAction
import com.intellij.openapi.application.WriteAction
import com.intellij.openapi.components.Service
import com.intellij.openapi.ide.CopyPasteManager
import com.intellij.openapi.progress.ProgressIndicator
import com.intellij.openapi.progress.Task
import com.intellij.openapi.project.DumbService
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.Messages
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiClass
import com.intellij.psi.PsiMethod
import com.pulsecap.intellij.model.PcasDocument
import com.pulsecap.intellij.settings.PulseCapSettings
import com.pulsecap.intellij.transport.ImportDiffItem
import com.pulsecap.intellij.transport.ImportPreview
import com.pulsecap.intellij.transport.PulseCapClient
import com.pulsecap.intellij.transport.PulseCapProject
import java.awt.datatransfer.StringSelection
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path

@Service(Service.Level.PROJECT)
class PulseCapExportService(private val project: Project) {
    fun exportFiles(roots: List<VirtualFile>) = submit { PcasExporter(project).build(roots) }

    fun exportClasses(classes: List<PsiClass>) = submit { PcasExporter(project).buildClasses(classes) }

    fun exportMethods(methods: List<PsiMethod>) = submit { PcasExporter(project).buildMethods(methods) }

    private fun submit(build: () -> List<PcasDocument>) {
        val output = project.basePath?.let(Path::of)?.resolve(OUTPUT_FILE)
        if (output == null) {
            notify("无法确定项目根目录", NotificationType.ERROR)
            return
        }
        object : Task.Backgroundable(project, "正在导出 PulseCap API", true) {
            override fun run(indicator: ProgressIndicator) {
                try {
                    indicator.text = "等待索引完成"
                    DumbService.getInstance(project).waitForSmartMode()
                    indicator.text = "解析 Spring Controller"
                    val documents = ReadAction.compute<List<PcasDocument>, RuntimeException>(build)
                    if (documents.isEmpty()) {
                        notify("未发现 Spring Controller 或 Dubbo 服务", NotificationType.INFORMATION)
                        return
                    }
                    deliver(output, documents)
                } catch (error: Exception) {
                    notify("导出失败：${error.message ?: error.javaClass.simpleName}", NotificationType.ERROR)
                }
            }
        }.queue()
    }

    private fun deliver(output: Path, documents: List<PcasDocument>) {
        val payloads = documents.map { JsonWriter.write(it) + "\n" }
        val settings = PulseCapSettings.getInstance()
        if (settings.token.isBlank()) {
            writeFallback(output, payloads)
            notify("未配置配对 token，已写入导出文件并复制到剪贴板", NotificationType.WARNING)
            return
        }
        try {
            val client = PulseCapClient(settings.token, settings.port)
            val projectRoot = project.basePath.orEmpty()
            val targetProjectId = resolveTargetProject(client, settings, projectRoot) ?: return
            val targetedPayloads = payloads.map { client.withProjectId(it, targetProjectId) }
            val previews = targetedPayloads.map { json -> json to client.preview(json) }
            val preview = ImportPreview(
                added = previews.sumOf { it.second.added },
                changed = previews.sumOf { it.second.changed },
                removed = previews.sumOf { it.second.removed },
                unchanged = previews.sumOf { it.second.unchanged },
                items = previews.flatMap { it.second.items },
            )
            val selected = selectChanges(preview) ?: return
            if (selected.isEmpty()) {
                if (preview.added + preview.changed + preview.removed > 0) {
                    notify("没有选中需要导入的变更", NotificationType.INFORMATION)
                    return
                }
                previews.forEach { (json, _) -> client.apply(json, emptyList()) }
                settings.rememberProject(projectRoot, targetProjectId)
                notify("接口无变化，已记住目标项目", NotificationType.INFORMATION)
                return
            }
            val applied = previews.sumOf { (json, itemPreview) ->
                val refs = itemPreview.items.map(ImportDiffItem::javaRef).filter(selected::contains)
                client.apply(json, refs)
            }
            settings.rememberProject(projectRoot, targetProjectId)
            notify("已同步 $applied 个 API 变更", NotificationType.INFORMATION)
        } catch (error: Exception) {
            writeFallback(output, payloads)
            notify(
                "连接 PulseCap 失败，已写入导出文件并复制到剪贴板：${error.message}",
                NotificationType.WARNING,
            )
        }
    }

    private fun writeFallback(output: Path, payloads: List<String>) {
        val targetFiles = if (payloads.size == 1) {
            listOf(output to payloads.single())
        } else {
            val directory = output.parent.resolve(".pcap-api")
            Files.createDirectories(directory)
            payloads.mapIndexed { index, json ->
                directory.resolve("controller-${index + 1}.pcap-api.json") to json
            }
        }
        targetFiles.forEach { (file, json) -> Files.writeString(file, json, StandardCharsets.UTF_8) }
        val clipboardText = payloads.joinToString("\n")
        ApplicationManager.getApplication().invokeLater {
            WriteAction.run<RuntimeException> {
                targetFiles.forEach { (file, _) ->
                    LocalFileSystem.getInstance().refreshAndFindFileByNioFile(file)
                }
            }
            CopyPasteManager.getInstance().setContents(StringSelection(clipboardText))
        }
    }

    private fun selectChanges(preview: ImportPreview): List<String>? {
        var selected: List<String>? = null
        ApplicationManager.getApplication().invokeAndWait {
            val dialog = ImportDiffDialog(project, preview)
            if (dialog.showAndGet()) selected = dialog.selectedJavaRefs
        }
        return selected
    }

    private fun resolveTargetProject(
        client: PulseCapClient,
        settings: PulseCapSettings,
        projectRoot: String,
    ): String? {
        val projects = client.listProjects()
        if (projects.isEmpty()) {
            ApplicationManager.getApplication().invokeAndWait {
                Messages.showWarningDialog(
                    project,
                    "PulseCap 中还没有项目，请先在客户端创建项目后重新导出。",
                    "需要创建 PulseCap 项目",
                )
            }
            return null
        }
        val remembered = settings.projectMapping(projectRoot)
        if (projects.any { it.id == remembered }) return remembered

        var selected: PulseCapProject? = null
        ApplicationManager.getApplication().invokeAndWait {
            val index = Messages.showChooseDialog(
                project,
                "请选择当前 Java 工程要导入到的 PulseCap 项目",
                "选择 PulseCap 项目",
                Messages.getQuestionIcon(),
                projects.map(PulseCapProject::name).toTypedArray(),
                projects.first().name,
            )
            if (index >= 0) selected = projects[index]
        }
        return selected?.id
    }

    private fun notify(content: String, type: NotificationType) {
        NotificationGroupManager.getInstance()
            .getNotificationGroup(NOTIFICATION_GROUP)
            .createNotification(content, type)
            .notify(project)
    }

    companion object {
        private const val OUTPUT_FILE = ".pcap-api.json"
        private const val NOTIFICATION_GROUP = "PulseCap Notifications"

        fun getInstance(project: Project): PulseCapExportService =
            project.getService(PulseCapExportService::class.java)
    }
}
