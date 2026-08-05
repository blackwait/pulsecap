package com.pulsecap.intellij.settings

import com.intellij.credentialStore.CredentialAttributes
import com.intellij.ide.passwordSafe.PasswordSafe
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.PersistentStateComponent
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage

@Service(Service.Level.APP)
@State(name = "PulseCapSettings", storages = [Storage("pulsecap.xml")])
class PulseCapSettings : PersistentStateComponent<PulseCapSettings.State> {
    data class State(
        var port: Int = 9081,
        var responseWrapperTemplate: String = "",
        var projectMappings: MutableMap<String, String> = linkedMapOf(),
    )

    private var state = State()

    override fun getState(): State = state

    override fun loadState(state: State) {
        this.state = state
    }

    var port: Int
        get() = state.port
        set(value) {
            state.port = value.coerceIn(1, 65535)
        }

    var token: String
        get() = PasswordSafe.instance.getPassword(TOKEN_ATTRIBUTES).orEmpty()
        set(value) {
            PasswordSafe.instance.setPassword(TOKEN_ATTRIBUTES, value.trim())
        }

    var responseWrapperTemplate: String
        get() = state.responseWrapperTemplate
        set(value) {
            state.responseWrapperTemplate = value.trim()
        }

    fun projectMapping(projectRoot: String): String? = state.projectMappings[normalizeRoot(projectRoot)]

    fun rememberProject(projectRoot: String, projectId: String) {
        state.projectMappings[normalizeRoot(projectRoot)] = projectId
    }

    companion object {
        private val TOKEN_ATTRIBUTES = CredentialAttributes("PulseCap PCAS pairing token")

        fun getInstance(): PulseCapSettings =
            ApplicationManager.getApplication().getService(PulseCapSettings::class.java)

        private fun normalizeRoot(root: String): String =
            root.trim().replace('\\', '/').trimEnd('/')
    }
}
