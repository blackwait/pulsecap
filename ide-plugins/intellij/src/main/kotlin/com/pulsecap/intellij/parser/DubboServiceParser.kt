package com.pulsecap.intellij.parser

import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VfsUtilCore
import com.intellij.psi.*
import com.pulsecap.intellij.export.JsonWriter
import com.pulsecap.intellij.export.SourceHasher
import com.pulsecap.intellij.model.*

/** 扫描 Dubbo 服务实现与接口，输出带 RPC 元数据的 PCAS API。 */
internal class DubboServiceParser(private val project: Project) {
    private val schemaBuilder = DtoSchemaBuilder()

    fun parse(javaFile: PsiJavaFile): List<PcasController> = javaFile.classes
        .filter(::isService)
        .mapNotNull(::parseService)

    fun parseClass(psiClass: PsiClass): PcasController? = psiClass.takeIf(::isService)?.let(::parseService)

    fun isServiceClass(psiClass: PsiClass): Boolean = isService(psiClass)

    private fun isService(psiClass: PsiClass): Boolean =
        SERVICE_ANNOTATIONS.any { psiClass.hasAnnotation(it) } ||
            (psiClass.isInterface && psiClass.methods.isNotEmpty() && psiClass.name?.contains("Service") == true)

    private fun parseService(psiClass: PsiClass): PcasController? {
        val className = psiClass.qualifiedName ?: return null
        val file = psiClass.containingFile?.virtualFile ?: return null
        val root = project.basePath?.let { LocalFileSystem.getInstance().findFileByPath(it) }
        val sourceFile = root?.let { VfsUtilCore.getRelativePath(file, it) } ?: file.path
        val classAnnotation = psiClass.annotation(*SERVICE_ANNOTATIONS)
        val protocol = protocol(classAnnotation)
        val methods = psiClass.methods.filterNot(PsiMethod::isConstructor).mapNotNull { method ->
            parseMethod(psiClass, method, sourceFile, protocol)
        }
        if (methods.isEmpty()) return null
        return PcasController(
            javaRef = className,
            name = PsiSupport.docFirstLine(psiClass, 256).ifBlank { psiClass.name ?: className.substringAfterLast('.') },
            description = PsiSupport.docText(psiClass),
            sourceFile = sourceFile,
            apis = methods.sortedBy { it.javaRef },
        )
    }

    private fun parseMethod(owner: PsiClass, method: PsiMethod, sourceFile: String, protocol: String): PcasApi? {
        if (method.hasModifierProperty(PsiModifier.PRIVATE) || method.hasModifierProperty(PsiModifier.STATIC)) return null
        val interfaceName = owner.implementsList?.referencedTypes?.firstOrNull()?.canonicalText
            ?: owner.qualifiedName.orEmpty()
        val parameters = method.parameterList.parameters.toList()
        val parameterTypes = parameters.map { parameter ->
            PsiSupport.erasedCanonicalType(parameter.type)
        }
        val parameterSchemas = parameters.map { parameter -> schemaBuilder.build(parameter.type) }
        val requestFields = parameters.zip(parameterSchemas).flatMap { (parameter, schema) ->
            schema.fields.map { field ->
                if (parameters.size > 1) {
                    field.copy(path = listOf(parameter.name, field.path).filter(String::isNotBlank).joinToString("."))
                } else {
                    field
                }
            }.ifEmpty {
                listOf(
                    PcasFieldDoc(
                        path = parameter.name,
                        name = parameter.name,
                        javaType = parameter.type.canonicalText,
                        required = false,
                        constraints = emptyList(),
                        description = "",
                        enumValues = emptyList(),
                        deprecated = false,
                    ),
                )
            }
        }
        val responseType = method.returnType?.takeUnless { it == PsiTypes.voidType() }
        val responseFields = responseType?.let { schemaBuilder.build(it).fields }.orEmpty()
        val serialization = if (protocol == "triple" || requestFields.any { it.javaType.contains("protobuf", true) }) "protobuf" else "hessian2"
        val rpc = PcasRpc(
            protocol = protocol,
            serialization = serialization,
            interfaceName = interfaceName,
            methodName = method.name,
            parameterTypes = parameterTypes,
            requestJson = JsonWriter.pretty(
                when (parameterSchemas.size) {
                    0 -> emptyList<Any?>()
                    1 -> parameterSchemas.single().example
                    else -> parameterSchemas.map(SchemaResult::example)
                },
            ),
        )
        val javaRef = PsiSupport.javaRef(method)
        val name = PsiSupport.docFirstLine(method, 256).ifBlank { method.name }
        val description = PsiSupport.docText(method)
        val hash = SourceHasher.hash(
            javaRef = javaRef,
            name = name,
            description = description,
            deprecated = false,
            method = "DUBBO",
            path = "rpc://$interfaceName/${method.name}",
            alternatePaths = emptyList(),
            consumes = listOf(protocol, serialization),
            query = emptyList(), headers = emptyList(), cookies = emptyList(), form = emptyList(),
            pathVariables = emptyList(), multipart = emptyList(), requestBody = null, response = null,
            requestFields = requestFields, responseFields = responseFields,
        )
        return PcasApi(
            javaRef = javaRef,
            methodJavaRef = PsiSupport.javaRef(method),
            hash = hash,
            name = name,
            description = description,
            deprecated = false,
            method = "DUBBO",
            path = "rpc://$interfaceName/${method.name}",
            alternatePaths = emptyList(), consumes = emptyList(), query = emptyList(), headers = emptyList(),
            cookies = emptyList(), form = emptyList(), pathVariables = emptyList(), multipart = emptyList(),
            requestBody = null, response = null, requestFields = requestFields, responseFields = responseFields,
            source = PcasSource(sourceFile, PsiSupport.sourceLine(method), owner.qualifiedName.orEmpty(), method.name),
            rpc = rpc,
        )
    }

    private fun protocol(annotation: PsiAnnotation?): String {
        val value = annotation?.let { PsiSupport.stringValue(it, "protocol") }
            ?: annotation?.let { PsiSupport.stringValue(it, "protocols") }
            ?: "dubbo"
        return if (value.contains("tri", true) || value.contains("triple", true)) "triple" else "dubbo2"
    }

    private fun PsiModifierListOwner.hasAnnotation(name: String): Boolean = with(PsiSupport) { hasAnnotation(name) }
    private fun PsiModifierListOwner.annotation(vararg names: String): PsiAnnotation? = with(PsiSupport) { annotation(*names) }

    companion object {
        private val SERVICE_ANNOTATIONS = arrayOf(
            "org.apache.dubbo.config.annotation.DubboService",
            "org.apache.dubbo.config.annotation.Service",
            "com.alibaba.dubbo.config.annotation.Service",
        )
    }
}
