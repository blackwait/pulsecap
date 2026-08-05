package com.pulsecap.intellij.export

import com.pulsecap.intellij.model.PcasBody
import com.pulsecap.intellij.model.PcasFieldDoc
import com.pulsecap.intellij.model.PcasParameter
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

object SourceHasher {
    fun hash(
        javaRef: String,
        name: String,
        description: String,
        deprecated: Boolean,
        method: String,
        path: String,
        alternatePaths: List<String>,
        consumes: List<String>,
        query: List<PcasParameter>,
        headers: List<PcasParameter>,
        cookies: List<PcasParameter>,
        form: List<PcasParameter>,
        pathVariables: List<PcasParameter>,
        multipart: List<PcasParameter>,
        requestBody: PcasBody?,
        response: PcasBody?,
        requestFields: List<PcasFieldDoc>,
        responseFields: List<PcasFieldDoc>,
    ): String {
        val normalized = mapOf(
            "java_ref" to javaRef,
            "name" to name,
            "description" to description,
            "deprecated" to deprecated,
            "method" to method,
            "path" to path,
            "alternate_paths" to alternatePaths.sorted(),
            "consumes" to consumes.sorted(),
            "query" to query.map(PcasParameter::toJsonValue),
            "headers" to headers.map(PcasParameter::toJsonValue),
            "cookies" to cookies.map(PcasParameter::toJsonValue),
            "form" to form.map(PcasParameter::toJsonValue),
            "path_variables" to pathVariables.map(PcasParameter::toJsonValue),
            "multipart" to multipart.map(PcasParameter::toJsonValue),
            "request_body" to requestBody?.toJsonValue(),
            "response" to response?.toJsonValue(),
            "request_fields" to requestFields.map(PcasFieldDoc::toJsonValue),
            "response_fields" to responseFields.map(PcasFieldDoc::toJsonValue),
        )
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(JsonWriter.canonical(normalized).toByteArray(StandardCharsets.UTF_8))
            .joinToString("") { byte -> "%02x".format(byte) }
        return "sha256:$digest"
    }
}
