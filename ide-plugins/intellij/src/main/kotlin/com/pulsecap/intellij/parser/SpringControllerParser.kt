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

    private fun isController(psiClass: PsiClass): Boolean =
        psiClass.hasAnnotation(CONTROLLER, REST_CONTROLLER) &&
            psiClass.methods.any { mapping(it) != null }

    private fun parseController(psiClass: PsiClass): PcasController? {
        val qualifiedName = psiClass.qualifiedName ?: return null
        val javaFile = psiClass.containingFile?.virtualFile ?: return null
        val projectRoot = project.basePath?.let { LocalFileSystem.getInstance().findFileByPath(it) }
        val sourceFile = projectRoot?.let { VfsUtilCore.getRelativePath(javaFile, it) } ?: javaFile.path
        val classPaths = mapping(psiClass)?.paths.orEmpty().ifEmpty { listOf("") }
        val apis = psiClass.methods.mapNotNull { method -> parseMethod(method, classPaths, sourceFile) }
        if (apis.isEmpty()) return null
        return PcasController(
            javaRef = qualifiedName,
            name = PsiSupport.docFirstLine(psiClass).ifBlank { psiClass.name ?: qualifiedName.substringAfterLast('.') },
            description = PsiSupport.docText(psiClass),
            sourceFile = sourceFile,
            apis = apis.sortedWith(compareBy(PcasApi::path, PcasApi::method, PcasApi::javaRef)),
        )
    }

    private fun parseMethod(method: PsiMethod, classPaths: List<String>, sourceFile: String): PcasApi? {
        val methodMapping = mapping(method) ?: return null
        val methodPaths = methodMapping.paths.ifEmpty { listOf("") }
        val paths = classPaths.flatMap { classPath ->
            methodPaths.map { methodPath -> normalizePath(classPath, methodPath) }
        }.distinct().sorted()
        val path = paths.firstOrNull() ?: "/"
        val httpMethod = methodMapping.methods.firstOrNull() ?: "GET"
        val javaRef = PsiSupport.javaRef(method)
        val query = mutableListOf<PcasParameter>()
        val pathVariables = mutableListOf<PcasParameter>()
        val multipart = mutableListOf<PcasParameter>()
        var requestBody: PcasBody? = null
        var requestFields = emptyList<PcasFieldDoc>()

        method.parameterList.parameters.forEach { parameter ->
            val requestParam = parameter.annotation(REQUEST_PARAM)
            val pathVariable = parameter.annotation(PATH_VARIABLE)
            val requestPart = parameter.annotation(REQUEST_PART)
            val body = parameter.annotation(REQUEST_BODY)
            when {
                requestParam != null -> query += parameterInfo(parameter, requestParam, true)
                pathVariable != null -> pathVariables += parameterInfo(parameter, pathVariable, true)
                requestPart != null || isMultipart(parameter.type) -> multipart += parameterInfo(parameter, requestPart, false)
                body != null -> {
                    val schema = schemaBuilder.build(parameter.type)
                    requestFields = schema.fields
                    requestBody = PcasBody(
                        javaType = parameter.type.canonicalText,
                        contentType = methodMapping.consumes.firstOrNull() ?: "application/json",
                        example = schema.example,
                    )
                }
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
        val name = PsiSupport.docFirstLine(method).ifBlank { method.name }
        val description = PsiSupport.docText(method)
        val deprecated = method.hasAnnotation(JAVA_DEPRECATED, KOTLIN_DEPRECATED) ||
            method.containingClass?.hasAnnotation(JAVA_DEPRECATED, KOTLIN_DEPRECATED) == true
        val consumes = methodMapping.consumes.sorted()
        val responseFields = responseSchema?.fields.orEmpty()
        val hash = SourceHasher.hash(
            javaRef = javaRef,
            name = name,
            description = description,
            deprecated = deprecated,
            method = httpMethod,
            path = path,
            alternatePaths = paths.drop(1),
            consumes = consumes,
            query = query,
            pathVariables = pathVariables,
            multipart = multipart,
            requestBody = requestBody,
            response = response,
            requestFields = requestFields,
            responseFields = responseFields,
        )
        return PcasApi(
            javaRef = javaRef,
            hash = hash,
            name = name,
            description = description,
            deprecated = deprecated,
            method = httpMethod,
            path = path,
            alternatePaths = paths.drop(1),
            consumes = consumes,
            query = query,
            pathVariables = pathVariables,
            multipart = multipart,
            requestBody = requestBody,
            response = response,
            requestFields = requestFields,
            responseFields = responseFields,
            source = PcasSource(
                file = sourceFile,
                line = PsiSupport.sourceLine(method),
                className = method.containingClass?.qualifiedName.orEmpty(),
                methodName = method.name,
            ),
        )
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
                .ifEmpty { listOf("GET") }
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
        private const val REQUEST_PART = "org.springframework.web.bind.annotation.RequestPart"
        private const val REQUEST_BODY = "org.springframework.web.bind.annotation.RequestBody"
        private const val MULTIPART_FILE = "org.springframework.web.multipart.MultipartFile"
        private const val JAVA_DEPRECATED = "java.lang.Deprecated"
        private const val KOTLIN_DEPRECATED = "kotlin.Deprecated"
        private val MAPPING_ANNOTATIONS = setOf(
            REQUEST_MAPPING, GET_MAPPING, POST_MAPPING, PUT_MAPPING, DELETE_MAPPING, PATCH_MAPPING,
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
