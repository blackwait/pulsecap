package com.pulsecap.intellij.export

import com.google.gson.JsonElement
import com.google.gson.JsonParser
import com.pulsecap.intellij.model.*
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

object JsonWriter {
    fun write(document: PcasDocument): String = encode(document.toJsonValue(), pretty = true)

    fun canonical(value: Any?): String = encode(value, pretty = false)

    fun pretty(value: Any?): String = encode(value, pretty = true)

    private fun encode(value: Any?, pretty: Boolean, depth: Int = 0): String {
        return when (value) {
            null -> "null"
            is String -> quote(value)
            is Boolean, is Byte, is Short, is Int, is Long -> value.toString()
            is Float -> if (value.isFinite()) value.toString() else "null"
            is Double -> if (value.isFinite()) value.toString() else "null"
            is Number -> value.toString()
            is Map<*, *> -> {
                val entries = value.entries
                    .filter { it.key is String }
                    .sortedBy { it.key as String }
                if (entries.isEmpty()) {
                    "{}"
                } else {
                    val separator = if (pretty) ",\n" else ","
                    val padding = if (pretty) "  ".repeat(depth + 1) else ""
                    val closing = if (pretty) "\n${"  ".repeat(depth)}" else ""
                    entries.joinToString(
                        separator,
                        prefix = "{${if (pretty) "\n" else ""}$padding",
                        postfix = "$closing}",
                    ) {
                        val colon = if (pretty) ": " else ":"
                        "${quote(it.key as String)}$colon${encode(it.value, pretty, depth + 1)}"
                    }
                }
            }
            is Iterable<*> -> {
                val items = value.toList()
                if (items.isEmpty()) {
                    "[]"
                } else {
                    val separator = if (pretty) ",\n" else ","
                    val padding = if (pretty) "  ".repeat(depth + 1) else ""
                    val closing = if (pretty) "\n${"  ".repeat(depth)}" else ""
                    items.joinToString(
                        separator,
                        prefix = "[${if (pretty) "\n" else ""}$padding",
                        postfix = "$closing]",
                    ) {
                        encode(it, pretty, depth + 1)
                    }
                }
            }
            else -> quote(value.toString())
        }
    }

    private fun quote(value: String): String = buildString(value.length + 2) {
        append('"')
        value.forEach { char ->
            when (char) {
                '"' -> append("\\\"")
                '\\' -> append("\\\\")
                '\b' -> append("\\b")
                '\u000C' -> append("\\f")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                '\t' -> append("\\t")
                else -> if (char.code < 0x20) append("\\u%04x".format(char.code)) else append(char)
            }
        }
        append('"')
    }
}

private fun PcasDocument.toJsonValue(): Map<String, Any?> = linkedMapOf(
    "pcas_version" to specVersion,
    "project" to mapOf("name" to project.name, "root" to project.root, "vcs_branch" to null),
    "collection" to linkedMapOf<String, Any?>().apply {
        put("java_ref", controllers.singleOrNull()?.javaRef)
        put("name", controllers.singleOrNull()?.name ?: project.name)
        put("description", controllers.singleOrNull()?.description.orEmpty())
        put(
            "variables",
            controllers.flatMap { it.apis }
                .flatMap { it.pathVariables }
                .associate { it.name to (it.defaultValue?.toString() ?: "") },
        )
    },
    "scope" to mapOf(
        "kind" to scope.kind,
        "complete" to scope.complete,
        "java_refs" to scope.javaRefs,
    ),
    "environments" to environments.map { environment ->
        mapOf(
            "name" to environment.name,
            "profile" to environment.profile,
            "source" to environment.source,
            "variables" to environment.variables,
        )
    },
    "folders" to emptyList<Any>(),
    "apis" to controllers.flatMap { controller ->
        controller.apis.map { api -> api.toJsonValue(null, responseWrapperTemplate) }
    },
)

private fun PcasApi.toJsonValue(
    folderJavaRef: String?,
    responseWrapperTemplate: String?,
): Map<String, Any?> = linkedMapOf(
    "java_ref" to javaRef,
    "hash" to wrappedHash(hash, responseWrapperTemplate),
    "folder_java_ref" to folderJavaRef,
    "name" to name,
    "description" to description,
    "method" to method,
    "url" to "{{baseUrl}}${path.replace(PATH_VARIABLE) { "{{${it.groupValues[1]}}}" }}",
    "rpc" to rpc?.let { value ->
        linkedMapOf<String, Any?>(
            "protocol" to value.protocol,
            "serialization" to value.serialization,
            "endpoint" to value.endpoint,
            "interface_name" to value.interfaceName,
            "method_name" to value.methodName,
            "parameter_types" to value.parameterTypes,
            "group" to value.group,
            "version" to value.version,
            "application" to value.application,
            "registry" to value.registry,
            "metadata" to value.metadata,
            "descriptor_b64" to value.descriptorB64,
            "streaming" to value.streaming,
            "request_json" to value.requestJson,
        )
    },
    "query" to query.map { parameter ->
        mapOf(
            "name" to parameter.name,
            "value" to (parameter.defaultValue?.toString() ?: ""),
            "enabled" to true,
            "required" to parameter.required,
        )
    },
    "headers" to buildList {
        addAll(headers.map { parameter ->
            mapOf(
                "name" to parameter.name,
                "value" to (parameter.defaultValue?.toString() ?: ""),
                "value_type" to parameter.javaType,
                "description" to parameter.description,
            )
        })
        if (cookies.isNotEmpty()) {
            add(
                mapOf(
                    "name" to "Cookie",
                    "value" to cookies.joinToString("; ") { "${it.name}=${it.defaultValue?.toString().orEmpty()}" },
                    "description" to cookies.joinToString("；") { it.description },
                ),
            )
        }
    },
    "body" to requestBodyValue(),
    "schema" to mapOf(
        "request_fields" to requestFields.map(PcasFieldDoc::toWorkspaceField),
        "response_fields" to responseFields.map { field ->
            field.toWorkspaceField(wrapperDataPath(responseWrapperTemplate))
        },
        "request_example" to (requestBody?.example?.let(JsonWriter::pretty) ?: rpc?.requestJson),
        "response_example" to response?.example?.let { example ->
            wrapResponseExample(example, responseWrapperTemplate)
        },
    ),
    "source" to mapOf(
        "file" to source.file,
        "line" to source.line,
        "class_name" to source.className,
        "method_name" to source.methodName,
    ),
)

private fun PcasApi.requestBodyValue(): Map<String, Any?> = when {
    multipart.isNotEmpty() -> mapOf(
        "mode" to "multipart",
        "fields" to multipart.map { parameter ->
            mapOf(
                "name" to parameter.name,
                "value" to (parameter.defaultValue?.toString() ?: ""),
                "path" to null,
                "content_type" to null,
                "enabled" to true,
            )
        },
    )
    form.isNotEmpty() -> mapOf(
        "mode" to "url_encoded",
        "fields" to form.map { parameter ->
            mapOf(
                "name" to parameter.name,
                "value" to (parameter.defaultValue?.toString() ?: ""),
                "enabled" to true,
            )
        },
    )
    requestBody != null -> mapOf(
        "mode" to "raw",
        "content_type" to requestBody.contentType,
        "text" to JsonWriter.pretty(requestBody.example),
    )
    else -> mapOf("mode" to "none")
}

private fun PcasFieldDoc.toWorkspaceField(prefix: String = ""): Map<String, Any?> = mapOf(
    "path" to listOf(prefix, path).filter(String::isNotBlank).joinToString("."),
    "name" to name,
    "java_type" to javaType,
    "required" to required,
    "constraints" to constraints,
    "doc" to description,
    "enum_values" to enumValues.map { value ->
        mapOf("code" to value.code, "name" to value.name, "doc" to value.description)
    },
    "deprecated" to deprecated,
)

private val PATH_VARIABLE = Regex("\\{([^}/]+)}")

private fun wrapResponseExample(example: Any?, template: String?): String {
    if (template.isNullOrBlank()) return JsonWriter.pretty(example)
    return template.replace("\"{{data}}\"", JsonWriter.pretty(example))
}

private fun wrapperDataPath(template: String?): String {
    if (template.isNullOrBlank()) return ""
    val root = runCatching { JsonParser.parseString(template) }.getOrNull() ?: return ""
    return findPlaceholder(root, "") ?: ""
}

private fun findPlaceholder(element: JsonElement, path: String): String? = when {
    element.isJsonPrimitive && element.asJsonPrimitive.isString && element.asString == "{{data}}" -> path
    element.isJsonObject -> element.asJsonObject.entrySet().firstNotNullOfOrNull { (name, child) ->
        findPlaceholder(child, if (path.isBlank()) name else "$path.$name")
    }
    element.isJsonArray -> element.asJsonArray.firstNotNullOfOrNull { child -> findPlaceholder(child, path) }
    else -> null
}

private fun wrappedHash(hash: String, template: String?): String {
    if (template.isNullOrBlank()) return hash
    val digest = MessageDigest.getInstance("SHA-256")
        .digest("$hash\n$template".toByteArray(StandardCharsets.UTF_8))
        .joinToString("") { byte -> "%02x".format(byte) }
    return "sha256:$digest"
}

internal fun PcasParameter.toJsonValue(): Map<String, Any?> = mapOf(
    "name" to name,
    "java_type" to javaType,
    "required" to required,
    "default_value" to defaultValue,
    "description" to description,
    "constraints" to constraints,
)

internal fun PcasBody.toJsonValue(): Map<String, Any?> = mapOf(
    "java_type" to javaType,
    "content_type" to contentType,
    "example" to example,
)

internal fun PcasFieldDoc.toJsonValue(): Map<String, Any?> = mapOf(
    "path" to path,
    "name" to name,
    "java_type" to javaType,
    "required" to required,
    "constraints" to constraints,
    "description" to description,
    "enum_values" to enumValues.map { value ->
        mapOf("code" to value.code, "name" to value.name, "description" to value.description)
    },
    "deprecated" to deprecated,
)
