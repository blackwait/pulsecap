package com.pulsecap.intellij.export

import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.DialogWrapper
import com.intellij.ui.components.JBLabel
import com.intellij.ui.components.JBScrollPane
import com.pulsecap.intellij.transport.ImportDiffItem
import com.pulsecap.intellij.transport.ImportPreview
import java.awt.BorderLayout
import java.awt.Dimension
import javax.swing.JComponent
import javax.swing.JPanel
import javax.swing.JTable
import javax.swing.table.AbstractTableModel

internal class ImportDiffDialog(
    project: Project,
    private val preview: ImportPreview,
) : DialogWrapper(project) {
    private val model = DiffTableModel(preview.items)

    init {
        title = "PulseCap 导入预览"
        setOKButtonText("导入选中项")
        init()
    }

    val selectedJavaRefs: List<String>
        get() = model.rows.filter(DiffRow::selected).map { it.item.javaRef }

    override fun createCenterPanel(): JComponent = JPanel(BorderLayout(0, 8)).apply {
        add(
            JBLabel(
                "新增 ${preview.added}，变更 ${preview.changed}，移除 ${preview.removed}，" +
                    "未变化 ${preview.unchanged}",
            ),
            BorderLayout.NORTH,
        )
        val table = JTable(model).apply {
            preferredScrollableViewportSize = Dimension(720, 360)
            fillsViewportHeight = true
            columnModel.getColumn(0).preferredWidth = 48
            columnModel.getColumn(1).preferredWidth = 72
            columnModel.getColumn(2).preferredWidth = 200
            columnModel.getColumn(3).preferredWidth = 400
        }
        add(JBScrollPane(table), BorderLayout.CENTER)
    }

    private data class DiffRow(val item: ImportDiffItem, var selected: Boolean)

    private class DiffTableModel(items: List<ImportDiffItem>) : AbstractTableModel() {
        val rows = items
            .sortedWith(compareBy<ImportDiffItem>({ it.javaRef }, { it.name }, { it.kind }))
            .map { item -> DiffRow(item, true) }

        override fun getRowCount(): Int = rows.size
        override fun getColumnCount(): Int = 4
        override fun getColumnName(column: Int): String = listOf("选择", "类型", "接口", "java_ref")[column]
        override fun getColumnClass(columnIndex: Int): Class<*> =
            if (columnIndex == 0) java.lang.Boolean::class.java else String::class.java

        override fun isCellEditable(rowIndex: Int, columnIndex: Int): Boolean = columnIndex == 0

        override fun getValueAt(rowIndex: Int, columnIndex: Int): Any {
            val row = rows[rowIndex]
            return when (columnIndex) {
                0 -> row.selected
                1 -> kindName(row.item.kind)
                2 -> row.item.name
                else -> row.item.javaRef
            }
        }

        override fun setValueAt(value: Any?, rowIndex: Int, columnIndex: Int) {
            if (columnIndex == 0) {
                rows[rowIndex].selected = value == true
                fireTableCellUpdated(rowIndex, columnIndex)
            }
        }

        private fun kindName(kind: String): String = when (kind) {
            "added" -> "新增"
            "changed" -> "变更"
            "removed" -> "移除"
            else -> "未变化"
        }
    }
}
