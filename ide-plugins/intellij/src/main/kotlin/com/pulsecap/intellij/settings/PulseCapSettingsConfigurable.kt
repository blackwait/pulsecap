package com.pulsecap.intellij.settings

import com.google.gson.JsonParser
import com.intellij.openapi.options.Configurable
import com.intellij.ui.components.JBPasswordField
import com.intellij.ui.components.JBScrollPane
import com.intellij.ui.components.JBTextArea
import com.intellij.ui.components.JBTextField
import com.intellij.util.ui.FormBuilder
import java.awt.BorderLayout
import javax.swing.JComponent
import javax.swing.JPanel

class PulseCapSettingsConfigurable : Configurable {
    private val tokenField = JBPasswordField()
    private val portField = JBTextField()
    private val responseWrapperField = JBTextArea(6, 48).apply {
        lineWrap = true
        wrapStyleWord = true
    }
    private val panel = JPanel(BorderLayout()).apply {
        add(
            FormBuilder.createFormBuilder()
                .addLabeledComponent("配对 token：", tokenField)
                .addLabeledComponent("导入端口：", portField)
                .addLabeledComponent("响应包装模板：", JBScrollPane(responseWrapperField))
                .addComponentFillVertically(JPanel(), 0)
                .panel,
            BorderLayout.NORTH,
        )
    }

    override fun getDisplayName(): String = "PulseCap"

    override fun createComponent(): JComponent = panel

    override fun isModified(): Boolean {
        val settings = PulseCapSettings.getInstance()
        return String(tokenField.password) != settings.token ||
            portField.text != settings.port.toString() ||
            responseWrapperField.text.trim() != settings.responseWrapperTemplate
    }

    override fun apply() {
        val port = portField.text.toIntOrNull()
            ?.takeIf { it in 1..65535 }
            ?: throw com.intellij.openapi.options.ConfigurationException("端口必须在 1 到 65535 之间")
        val wrapper = responseWrapperField.text.trim()
        if (wrapper.isNotEmpty()) {
            runCatching { JsonParser.parseString(wrapper) }
                .getOrElse {
                    throw com.intellij.openapi.options.ConfigurationException("响应包装模板必须是合法 JSON")
                }
            if (!wrapper.contains("\"{{data}}\"")) {
                throw com.intellij.openapi.options.ConfigurationException(
                    "响应包装模板必须包含字符串占位符 \"{{data}}\"",
                )
            }
        }
        PulseCapSettings.getInstance().apply {
            token = String(tokenField.password)
            this.port = port
            responseWrapperTemplate = wrapper
        }
    }

    override fun reset() {
        val settings = PulseCapSettings.getInstance()
        tokenField.text = settings.token
        portField.text = settings.port.toString()
        responseWrapperField.text = settings.responseWrapperTemplate
    }

    override fun disposeUIResources() {
        tokenField.text = ""
    }
}
