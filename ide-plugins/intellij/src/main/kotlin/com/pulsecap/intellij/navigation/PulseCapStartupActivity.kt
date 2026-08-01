package com.pulsecap.intellij.navigation

import com.intellij.openapi.project.Project
import com.intellij.openapi.startup.StartupActivity

class PulseCapStartupActivity : StartupActivity.DumbAware {
    override fun runActivity(project: Project) {
        SourceNavigationServer.getInstance().start()
    }
}
