package com.pulsecap.intellij.parser

import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VfsUtilCore
import com.intellij.psi.*
import com.intellij.psi.search.GlobalSearchScope
import com.intellij.psi.search.searches.ClassInheritorsSearch
import com.pulsecap.intellij.export.JsonWriter
import com.pulsecap.intellij.export.SourceHasher
import com.pulsecap.intellij.model.*

/** 扫描 Dubbo 服务接口，输出带 RPC 元数据的 PCAS API。 */
internal class DubboServiceParser(private val project: Project) {
    private val schemaBuilder = DtoSchemaBuilder()

    fun parse(javaFile: PsiJavaFile): List<PcasController> = javaFile.classes
        .flatMap(::parseProvider)

    fun parseClass(psiClass: PsiClass): List<PcasController> {
        val providerAnnotation = psiClass.annotation(*SERVICE_ANNOTATIONS)
        if (providerAnnotation != null) return parseProvider(psiClass, providerAnnotation)
        if (!psiClass.isInterface) return emptyList()
        val annotation = findProviderAnnotation(psiClass) ?: return emptyList()
        return listOfNotNull(parseServiceInterface(psiClass, annotation))
    }

    fun isServiceClass(psiClass: PsiClass): Boolean {
        if (psiClass.annotation(*SERVICE_ANNOTATIONS) != null) return true
        return psiClass.isInterface && findProviderAnnotation(psiClass) != null
    }

    private fun parseProvider(psiClass: PsiClass): List<PcasController> {
        val annotation = psiClass.annotation(*SERVICE_ANNOTATIONS) ?: return emptyList()
        return parseProvider(psiClass, annotation)
    }

    private fun parseProvider(psiClass: PsiClass, annotation: PsiAnnotation): List<PcasController> {
        if (psiClass.isInterface) {
            return listOfNotNull(parseServiceInterface(psiClass, annotation))
        }
        return psiClass.interfaces
            .filter { serviceInterface -> serviceInterface.isInterface }
            .mapNotNull { serviceInterface -> parseServiceInterface(serviceInterface, annotation) }
    }

    private fun parseServiceInterface(psiClass: PsiClass, providerAnnotation: PsiAnnotation): PcasController? {
        val className = psiClass.qualifiedName ?: return null
        val file = psiClass.containingFile?.virtualFile ?: return null
        val root = project.basePath?.let { LocalFileSystem.getInstance().findFileByPath(it) }
        val sourceFile = root?.let { VfsUtilCore.getRelativePath(file, it) } ?: file.path
        val protocol = protocol(providerAnnotation)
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
        val interfaceName = owner.qualifiedName.orEmpty()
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

    private fun findProviderAnnotation(serviceInterface: PsiClass): PsiAnnotation? =
        ClassInheritorsSearch.search(serviceInterface, GlobalSearchScope.projectScope(project), true)
            .findAll()
            .asSequence()
            .mapNotNull { candidate -> candidate.annotation(*SERVICE_ANNOTATIONS) }
            .firstOrNull()

    private fun protocol(annotation: PsiAnnotation?): String {
        val value = annotation?.let { PsiSupport.stringValue(it, "protocol") }
            ?: annotation?.let { PsiSupport.stringValue(it, "protocols") }
            ?: "dubbo"
        return if (value.contains("tri", true) || value.contains("triple", true)) "triple" else "dubbo2"
    }

    private fun PsiModifierListOwner.annotation(vararg names: String): PsiAnnotation? = with(PsiSupport) { annotation(*names) }

    companion object {
        private val SERVICE_ANNOTATIONS = arrayOf(
            "org.apache.dubbo.config.annotation.DubboService",
            "org.apache.dubbo.config.annotation.Service",
            "com.alibaba.dubbo.config.annotation.Service",
        )
    }
}
