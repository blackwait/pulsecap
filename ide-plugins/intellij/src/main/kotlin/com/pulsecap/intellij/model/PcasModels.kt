package com.pulsecap.intellij.model

data class PcasDocument(
    val specVersion: String = "1.0",
    val project: PcasProject,
    val scope: PcasScope,
    val responseWrapperTemplate: String?,
    val environments: List<PcasEnvironment>,
    val controllers: List<PcasController>,
)

data class PcasScope(
    val kind: String,
    val complete: Boolean,
    val javaRefs: List<String>,
)

data class PcasProject(
    val name: String,
    val root: String,
)

data class PcasEnvironment(
    val name: String,
    val profile: String?,
    val source: String,
    val variables: Map<String, String>,
)

data class PcasController(
    val javaRef: String,
    val name: String,
    val description: String,
    val sourceFile: String,
    val apis: List<PcasApi>,
)

data class PcasApi(
    val javaRef: String,
    /** 不含路由后缀的方法签名，用于单方法导出筛选。 */
    val methodJavaRef: String,
    val hash: String,
    val name: String,
    val description: String,
    val deprecated: Boolean,
    val method: String,
    val path: String,
    val alternatePaths: List<String>,
    val consumes: List<String>,
    val query: List<PcasParameter>,
    val headers: List<PcasParameter>,
    val cookies: List<PcasParameter>,
    val form: List<PcasParameter>,
    val pathVariables: List<PcasParameter>,
    val multipart: List<PcasParameter>,
    val requestBody: PcasBody?,
    val response: PcasBody?,
    val requestFields: List<PcasFieldDoc>,
    val responseFields: List<PcasFieldDoc>,
    val source: PcasSource,
    val rpc: PcasRpc? = null,
)

data class PcasRpc(
    val protocol: String,
    val serialization: String,
    val endpoint: String = "",
    val interfaceName: String,
    val methodName: String,
    val parameterTypes: List<String>,
    val group: String? = null,
    val version: String? = null,
    val application: String? = null,
    val registry: String? = null,
    val metadata: Map<String, String> = emptyMap(),
    val descriptorB64: String? = null,
    val streaming: Boolean = false,
    val requestJson: String = "{}",
)

data class PcasParameter(
    val name: String,
    val javaType: String,
    val required: Boolean,
    val defaultValue: Any?,
    val description: String,
    val constraints: List<String>,
)

data class PcasBody(
    val javaType: String,
    val contentType: String,
    val example: Any?,
)

data class PcasFieldDoc(
    val path: String,
    val name: String,
    val javaType: String,
    val required: Boolean,
    val constraints: List<String>,
    val description: String,
    val enumValues: List<PcasEnumValue>,
    val deprecated: Boolean,
)

data class PcasEnumValue(
    val code: String,
    val name: String,
    val description: String,
)

data class PcasSource(
    val file: String,
    val line: Int,
    val className: String,
    val methodName: String,
)
