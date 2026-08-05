package com.pulsecap.intellij.transport

import com.google.gson.JsonArray
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse
import java.time.Duration

internal data class ImportPreview(
    val added: Int,
    val changed: Int,
    val removed: Int,
    val unchanged: Int,
    val items: List<ImportDiffItem>,
)

internal data class ImportDiffItem(
    val javaRef: String,
    val name: String,
    val kind: String,
)

internal data class PulseCapProject(
    val id: String,
    val name: String,
)

internal class PulseCapClient(
    private val token: String,
    private val port: Int,
) {
    private val client = HttpClient.newBuilder()
        .connectTimeout(Duration.ofSeconds(2))
        .build()

    fun preview(document: String): ImportPreview {
        val response = post("/v1/pcas/preview", document)
        val root = JsonParser.parseString(response).asJsonObject
        return ImportPreview(
            added = root.get("added").asInt,
            changed = root.get("changed").asInt,
            removed = root.get("removed").asInt,
            unchanged = root.get("unchanged").asInt,
            items = root.getAsJsonArray("items").map { element ->
                val item = element.asJsonObject
                ImportDiffItem(
                    javaRef = item.get("java_ref").asString,
                    name = item.get("name").asString,
                    kind = item.get("kind").asString,
                )
            },
        )
    }

    fun listProjects(): List<PulseCapProject> {
        val root = JsonParser.parseString(get("/v1/pcas/projects")).asJsonArray
        return root.map { element ->
            val project = element.asJsonObject
            PulseCapProject(project.get("id").asString, project.get("name").asString)
        }
    }

    fun withProjectId(document: String, projectId: String): String {
        val root = JsonParser.parseString(document).asJsonObject
        root.addProperty("project_id", projectId)
        return root.toString()
    }

    fun apply(document: String, selectedJavaRefs: List<String>): Int {
        val payload = JsonObject().apply {
            add("document", JsonParser.parseString(document))
            add("selected_java_refs", JsonArray().apply {
                selectedJavaRefs.forEach(::add)
            })
        }
        return JsonParser.parseString(post("/v1/pcas/apply", payload.toString()))
            .asJsonObject
            .get("applied")
            .asInt
    }

    private fun post(path: String, body: String): String {
        require(token.isNotBlank()) { "未配置配对 token" }
        val request = HttpRequest.newBuilder(URI("http://127.0.0.1:$port$path"))
            .timeout(Duration.ofSeconds(10))
            .header("Authorization", "Bearer $token")
            .header("Content-Type", "application/json; charset=utf-8")
            .POST(HttpRequest.BodyPublishers.ofString(body))
            .build()
        val response = client.send(request, HttpResponse.BodyHandlers.ofString())
        if (response.statusCode() !in 200..299) {
            throw IllegalStateException("PulseCap 返回 HTTP ${response.statusCode()}：${response.body()}")
        }
        return response.body()
    }

    private fun get(path: String): String {
        require(token.isNotBlank()) { "未配置配对 token" }
        val request = HttpRequest.newBuilder(URI("http://127.0.0.1:$port$path"))
            .timeout(Duration.ofSeconds(10))
            .header("Authorization", "Bearer $token")
            .GET()
            .build()
        val response = client.send(request, HttpResponse.BodyHandlers.ofString())
        if (response.statusCode() !in 200..299) {
            throw IllegalStateException("PulseCap 返回 HTTP ${response.statusCode()}：${response.body()}")
        }
        return response.body()
    }
}
