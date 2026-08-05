package com.pulsecap.intellij.parser

import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VfsUtilCore
import com.intellij.psi.*
import com.intellij.psi.util.InheritanceUtil
import com.pulsecap.intellij.export.SourceHasher
import com.pulsecap.intellij.model.*

internal class SpringControllerParser(private val project: Project) {
    private val schemaBuilder = DtoSchemaBuilder()

    fun parse(javaFile: PsiJavaFile): List<PcasController> = javaFile.classes
        .filter(::isController)
        .mapNotNull(::parseController)

    fun parseClass(psiClass: PsiClass): PcasController? =
        psiClass.takeIf(::isController)?.let(::parseController)

    fun isControllerClass(psiClass: PsiClass): Boolean = isController(psiClass)

    private fun isController(psiClass: PsiClass): Boolean =
        psiClass.hasAnnotation(CONTROLLER, REST_CONTROLLER) &&
            psiClass.methods.any { mapping(it) != null }

    private fun parseController(psiClass: PsiClass): PcasController? {
        val qualifiedName = psiClass.qualifiedName ?: return null
        val javaFile = psiClass.containingFile?.virtualFile ?: return null
        val projectRoot = project.basePath?.let { LocalFileSystem.getInstance().findFileByPath(it) }
        val sourceFile = projectRoot?.let { VfsUtilCore.getRelativePath(javaFile, it) } ?: javaFile.path
        val classMapping = mapping(psiClass)
        val apis = psiClass.methods.flatMap { method -> parseMethod(method, classMapping, sourceFile) }
        if (apis.isEmpty()) return null
        return PcasController(
            javaRef = qualifiedName,
            name = PsiSupport.docFirstLine(psiClass, COLLECTION_NAME_MAX_BYTES)
                .ifBlank { psiClass.name ?: qualifiedName.substringAfterLast('.') },
            description = PsiSupport.docText(psiClass),
            sourceFile = sourceFile,
            apis = apis.sortedWith(compareBy(PcasApi::path, PcasApi::method, PcasApi::javaRef)),
        )
    }

    private fun parseMethod(method: PsiMethod, classMapping: Mapping?, sourceFile: String): List<PcasApi> {
        val methodMapping = mapping(method) ?: return emptyList()
        val classPaths = classMapping?.paths.orEmpty().ifEmpty { listOf("") }
        val methodPaths = methodMapping.paths.ifEmpty { listOf("") }
        val paths = classPaths.flatMap { classPath ->
            methodPaths.map { methodPath -> normalizePath(classPath, methodPath) }
        }.distinct().sorted()
        val classMethods = classMapping?.methods.orEmpty()
        val methodMethods = methodMapping.methods
        val httpMethods = when {
            classMethods.isEmpty() && methodMethods.isEmpty() -> ALL_HTTP_METHODS
            classMethods.isEmpty() -> methodMethods
            methodMethods.isEmpty() -> classMethods
            else -> classMethods.intersect(methodMethods.toSet()).toList()
        }.distinct().sorted()
        if (httpMethods.isEmpty()) return emptyList()
        val consumes = methodMapping.consumes.ifEmpty { classMapping?.consumes.orEmpty() }.distinct().sorted()
        val query = mutableListOf<PcasParameter>()
        val headers = mutableListOf<PcasParameter>()
        val cookies = mutableListOf<PcasParameter>()
        val form = mutableListOf<PcasParameter>()
        val pathVariables = mutableListOf<PcasParameter>()
        val multipart = mutableListOf<PcasParameter>()
        var requestBody: PcasBody? = null
        var requestFields = emptyList<PcasFieldDoc>()

        val multipartRequest = consumes.any { it.lowercase().startsWith("multipart/") }
        val formRequest = consumes.any { it.lowercase().startsWith("application/x-www-form-urlencoded") }
        method.parameterList.parameters.forEach { parameter ->
            val requestParam = parameter.annotation(REQUEST_PARAM)
            val pathVariable = parameter.annotation(PATH_VARIABLE)
            val requestHeader = parameter.annotation(REQUEST_HEADER)
            val cookieValue = parameter.annotation(COOKIE_VALUE)
            val requestPart = parameter.annotation(REQUEST_PART)
            val body = parameter.annotation(REQUEST_BODY)
            when {
                requestHeader != null -> headers += parameterInfo(parameter, requestHeader, true)
                cookieValue != null -> cookies += parameterInfo(parameter, cookieValue, true)
                pathVariable != null -> pathVariables += parameterInfo(parameter, pathVariable, true)
                requestPart != null || isMultipart(parameter.type) -> multipart += parameterInfo(parameter, requestPart, false)
                requestParam != null && multipartRequest -> multipart += parameterInfo(parameter, requestParam, false)
                requestParam != null && formRequest -> form += parameterInfo(parameter, requestParam, true)
                requestParam != null -> query += parameterInfo(parameter, requestParam, true)
                body != null -> {
                    val schema = schemaBuilder.build(parameter.type)
                    requestFields = schema.fields
                    requestBody = PcasBody(
                        javaType = parameter.type.canonicalText,
                        contentType = consumes.firstOrNull() ?: "application/json",
                        example = schema.example,
                    )
                }
                isSimpleType(parameter.type) -> query += parameterInfo(parameter, null, false)
                else -> form += parameterInfo(parameter, null, false)
            }
        }

        val responseType = method.returnType?.let(::unwrapResponseType)
            ?.takeUnless { it == PsiTypes.voidType() || it.canonicalText == CommonClassNames.JAVA_LANG_VOID }
        val responseSchema = responseType?.let(schemaBuilder::build)
        val response = responseType?.let { type ->
            PcasBody(
                javaType = type.canonicalText,
                contentType = "application/json",
                example = responseSchema?.example,
            )
        }
        val name = PsiSupport.docFirstLine(method, API_NAME_MAX_BYTES).ifBlank { method.name }
        val description = PsiSupport.docText(method)
        val deprecated = method.hasAnnotation(JAVA_DEPRECATED, KOTLIN_DEPRECATED) ||
            method.containingClass?.hasAnnotation(JAVA_DEPRECATED, KOTLIN_DEPRECATED) == true
        val responseFields = responseSchema?.fields.orEmpty()
        val methodJavaRef = PsiSupport.javaRef(method)
        val source = PcasSource(
            file = sourceFile,
            line = PsiSupport.sourceLine(method),
            className = method.containingClass?.qualifiedName.orEmpty(),
            methodName = method.name,
        )
        return httpMethods.flatMap { httpMethod ->
            paths.map { path ->
                val javaRef = PsiSupport.routeJavaRef(method, httpMethod, path)
                val hash = SourceHasher.hash(
                    javaRef = javaRef,
                    name = name,
                    description = description,
                    deprecated = deprecated,
                    method = httpMethod,
                    path = path,
                    alternatePaths = emptyList(),
                    consumes = consumes,
                    query = query,
                    headers = headers,
                    cookies = cookies,
                    form = form,
                    pathVariables = pathVariables,
                    multipart = multipart,
                    requestBody = requestBody,
                    response = response,
                    requestFields = requestFields,
                    responseFields = responseFields,
                )
                PcasApi(
                    javaRef = javaRef,
                    methodJavaRef = methodJavaRef,
                    hash = hash,
                    name = name,
                    description = description,
                    deprecated = deprecated,
                    method = httpMethod,
                    path = path,
                    alternatePaths = emptyList(),
                    consumes = consumes,
                    query = query,
                    headers = headers,
                    cookies = cookies,
                    form = form,
                    pathVariables = pathVariables,
                    multipart = multipart,
                    requestBody = requestBody,
                    response = response,
                    requestFields = requestFields,
                    responseFields = responseFields,
                    source = source,
                )
            }
        }
    }

    private fun parameterInfo(
        parameter: PsiParameter,
        annotation: PsiAnnotation?,
        defaultRequired: Boolean,
    ): PcasParameter {
        val defaultValue = annotation?.let { PsiSupport.stringValue(it, "defaultValue") }
        val required = annotation?.let { PsiSupport.booleanValue(it, "required", defaultRequired) } ?: defaultRequired
        val name = annotation?.let {
            PsiSupport.stringValue(it, "name") ?: PsiSupport.stringValue(it, "value")
        }?.takeIf(String::isNotBlank) ?: parameter.name
        return PcasParameter(
            name = name,
            javaType = PsiSupport.erasedCanonicalType(parameter.type),
            required = required && defaultValue == null,
            defaultValue = defaultValue,
            description = parameterDescription(parameter),
            constraints = schemaBuilder.constraints(parameter),
        )
    }

    private fun parameterDescription(parameter: PsiParameter): String {
        val method = parameter.declarationScope as? PsiMethod ?: return ""
        return method.docComment?.findTagsByName("param")
            ?.firstOrNull { tag -> tag.dataElements.firstOrNull()?.text == parameter.name }
            ?.dataElements
            ?.drop(1)
            ?.joinToString(" ") { it.text }
            ?.replace(Regex("\\s+"), " ")
            ?.trim()
            .orEmpty()
    }

    private fun unwrapResponseType(type: PsiType): PsiType {
        val classType = type as? PsiClassType ?: return type
        val resolved = classType.resolve() ?: return type
        val qualifiedName = resolved.qualifiedName.orEmpty()
        if (qualifiedName in RESPONSE_WRAPPERS || resolved.name in RESPONSE_WRAPPER_NAMES) {
            return classType.parameters.lastOrNull()?.let(::unwrapResponseType) ?: type
        }
        return type
    }

    private fun isMultipart(type: PsiType): Boolean {
        if (type is PsiArrayType) return isMultipart(type.componentType)
        val canonical = PsiSupport.erasedCanonicalType(type)
        if (canonical == MULTIPART_FILE) return true
        val classType = type as? PsiClassType ?: return false
        val resolved = classType.resolve() ?: return false
        return InheritanceUtil.isInheritor(resolved, "java.util.Collection") &&
            classType.parameters.any(::isMultipart)
    }

    private fun mapping(owner: PsiModifierListOwner): Mapping? {
        val annotation = owner.modifierList?.annotations?.firstOrNull {
            it.qualifiedName in MAPPING_ANNOTATIONS
        } ?: return null
        val qualifiedName = annotation.qualifiedName
        val methods = when (qualifiedName) {
            GET_MAPPING -> listOf("GET")
            POST_MAPPING -> listOf("POST")
            PUT_MAPPING -> listOf("PUT")
            DELETE_MAPPING -> listOf("DELETE")
            PATCH_MAPPING -> listOf("PATCH")
            else -> annotationValues(annotation, "method")
                .map { it.substringAfterLast('.').uppercase() }
        }
        return Mapping(
            paths = PsiSupport.stringValues(annotation, "path", "value"),
            methods = methods,
            consumes = PsiSupport.stringValues(annotation, "consumes"),
        )
    }

    private fun annotationValues(annotation: PsiAnnotation, name: String): List<String> {
        val value = annotation.findAttributeValue(name) ?: return emptyList()
        val values = if (value is PsiArrayInitializerMemberValue) value.initializers.toList() else listOf(value)
        return values.map { member ->
            PsiSupport.constant(member)?.toString() ?: member.text
        }
    }

    private fun normalizePath(classPath: String, methodPath: String): String {
        val parts = listOf(classPath, methodPath)
            .flatMap { it.trim().split('/') }
            .map(String::trim)
            .filter(String::isNotEmpty)
        return if (parts.isEmpty()) "/" else "/${parts.joinToString("/")}"
    }

    private fun isSimpleType(type: PsiType): Boolean {
        val canonical = PsiSupport.erasedCanonicalType(type)
        return type is PsiPrimitiveType || canonical in SIMPLE_TYPES
    }

    private fun PsiModifierListOwner.annotation(vararg names: String): PsiAnnotation? =
        with(PsiSupport) { annotation(*names) }

    private fun PsiModifierListOwner.hasAnnotation(vararg names: String): Boolean =
        with(PsiSupport) { hasAnnotation(*names) }

    private data class Mapping(
        val paths: List<String>,
        val methods: List<String>,
        val consumes: List<String>,
    )

    companion object {
        private const val COLLECTION_NAME_MAX_BYTES = 256
        private const val API_NAME_MAX_BYTES = 512
        private const val CONTROLLER = "org.springframework.stereotype.Controller"
        private const val REST_CONTROLLER = "org.springframework.web.bind.annotation.RestController"
        private const val REQUEST_MAPPING = "org.springframework.web.bind.annotation.RequestMapping"
        private const val GET_MAPPING = "org.springframework.web.bind.annotation.GetMapping"
        private const val POST_MAPPING = "org.springframework.web.bind.annotation.PostMapping"
        private const val PUT_MAPPING = "org.springframework.web.bind.annotation.PutMapping"
        private const val DELETE_MAPPING = "org.springframework.web.bind.annotation.DeleteMapping"
        private const val PATCH_MAPPING = "org.springframework.web.bind.annotation.PatchMapping"
        private const val REQUEST_PARAM = "org.springframework.web.bind.annotation.RequestParam"
        private const val PATH_VARIABLE = "org.springframework.web.bind.annotation.PathVariable"
        private const val REQUEST_HEADER = "org.springframework.web.bind.annotation.RequestHeader"
        private const val COOKIE_VALUE = "org.springframework.web.bind.annotation.CookieValue"
        private const val REQUEST_PART = "org.springframework.web.bind.annotation.RequestPart"
        private const val REQUEST_BODY = "org.springframework.web.bind.annotation.RequestBody"
        private const val MULTIPART_FILE = "org.springframework.web.multipart.MultipartFile"
        private const val JAVA_DEPRECATED = "java.lang.Deprecated"
        private const val KOTLIN_DEPRECATED = "kotlin.Deprecated"
        private val MAPPING_ANNOTATIONS = setOf(
            REQUEST_MAPPING, GET_MAPPING, POST_MAPPING, PUT_MAPPING, DELETE_MAPPING, PATCH_MAPPING,
        )
        private val ALL_HTTP_METHODS = listOf("GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS")
        private val SIMPLE_TYPES = setOf(
            "java.lang.String", "java.lang.Boolean", "java.lang.Byte", "java.lang.Short",
            "java.lang.Integer", "java.lang.Long", "java.lang.Float", "java.lang.Double",
            "java.math.BigDecimal", "java.math.BigInteger", "java.util.UUID",
        )
        private val RESPONSE_WRAPPERS = setOf(
            "org.springframework.http.ResponseEntity",
            "org.springframework.http.HttpEntity",
            "java.util.Optional",
            "java.util.concurrent.CompletableFuture",
            "java.util.concurrent.CompletionStage",
            "reactor.core.publisher.Mono",
        )
        private val RESPONSE_WRAPPER_NAMES = setOf(
            "Result", "ApiResult", "CommonResult", "Response", "PageResult", "PageResponse",
        )
    }
}
