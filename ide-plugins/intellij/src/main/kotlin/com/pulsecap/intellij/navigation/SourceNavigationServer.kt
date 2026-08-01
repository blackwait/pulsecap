package com.pulsecap.intellij.navigation

import com.google.gson.JsonParser
import com.intellij.openapi.Disposable
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.Service
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.project.ProjectManager
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.util.concurrency.AppExecutorUtil
import com.pulsecap.intellij.settings.PulseCapSettings
import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import java.nio.charset.StandardCharsets
import java.nio.file.Path

@Service(Service.Level.APP)
class SourceNavigationServer : Disposable {
    @Volatile
    private var server: HttpServer? = null

    @Synchronized
    fun start() {
        if (server != null) return
        val created = runCatching {
            HttpServer.create(InetSocketAddress("127.0.0.1", PORT), 0).apply {
                createContext("/v1/pcas/open", ::handle)
                executor = AppExecutorUtil.getAppExecutorService()
                start()
            }
        }.getOrNull() ?: return
        server = created
    }

    override fun dispose() {
        server?.stop(0)
        server = null
    }

    private fun handle(exchange: HttpExchange) {
        try {
            if (exchange.requestMethod != "POST") {
                respond(exchange, 405, "{\"error\":\"method not allowed\"}")
                return
            }
            val expected = PulseCapSettings.getInstance().token
            val actual = exchange.requestHeaders.getFirst("Authorization")?.removePrefix("Bearer ")
            if (expected.isBlank() || actual == null || !constantTimeEquals(actual, expected)) {
                respond(exchange, 401, "{\"error\":\"invalid token\"}")
                return
            }
            val input = JsonParser.parseString(
                exchange.requestBody.readBytes().toString(StandardCharsets.UTF_8),
            ).asJsonObject
            val projectRoot = input.get("project_root")?.asString.orEmpty()
            val file = input.get("file")?.asString.orEmpty()
            val line = input.get("line")?.asInt ?: 1
            val project = ProjectManager.getInstance().openProjects.firstOrNull {
                normalize(it.basePath.orEmpty()) == normalize(projectRoot)
            }
            if (project == null || file.isBlank()) {
                respond(exchange, 404, "{\"error\":\"source not found\"}")
                return
            }
            val filePath = Path.of(file).let { path ->
                if (path.isAbsolute) path else Path.of(projectRoot).resolve(path)
            }.normalize()
            val virtualFile = LocalFileSystem.getInstance().refreshAndFindFileByNioFile(filePath)
            if (virtualFile == null) {
                respond(exchange, 404, "{\"error\":\"source not found\"}")
                return
            }
            ApplicationManager.getApplication().invokeLater {
                OpenFileDescriptor(project, virtualFile, (line - 1).coerceAtLeast(0), 0).navigate(true)
            }
            respond(exchange, 202, "{\"opened\":true}")
        } catch (error: Exception) {
            respond(exchange, 400, "{\"error\":\"invalid request\"}")
        } finally {
            exchange.close()
        }
    }

    private fun respond(exchange: HttpExchange, status: Int, body: String) {
        val bytes = body.toByteArray(StandardCharsets.UTF_8)
        exchange.responseHeaders.set("Content-Type", "application/json; charset=utf-8")
        exchange.sendResponseHeaders(status, bytes.size.toLong())
        exchange.responseBody.use { it.write(bytes) }
    }

    private fun constantTimeEquals(actual: String, expected: String): Boolean {
        if (actual.length != expected.length) return false
        var diff = 0
        actual.indices.forEach { index -> diff = diff or (actual[index].code xor expected[index].code) }
        return diff == 0
    }

    private fun normalize(path: String): String = path.replace('\\', '/').trimEnd('/').let {
        if (it.length >= 2 && it[1] == ':') it.lowercase() else it
    }

    companion object {
        private const val PORT = 9082

        fun getInstance(): SourceNavigationServer =
            ApplicationManager.getApplication().getService(SourceNavigationServer::class.java)
    }
}
