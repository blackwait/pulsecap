package com.pulsecap.intellij.parser

import com.intellij.psi.*
import com.intellij.psi.util.InheritanceUtil
import com.pulsecap.intellij.model.PcasEnumValue
import com.pulsecap.intellij.model.PcasFieldDoc
import java.math.BigDecimal
import java.math.BigInteger
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.OffsetDateTime
import java.time.OffsetTime
import java.time.ZonedDateTime
import java.util.LinkedHashMap

internal data class SchemaResult(
    val example: Any?,
    val fields: List<PcasFieldDoc>,
)

internal class DtoSchemaBuilder {
    fun build(type: PsiType): SchemaResult {
        val fields = mutableListOf<PcasFieldDoc>()
        val example = sample(type, "", 0, linkedSetOf(), fields)
        return SchemaResult(example, fields)
    }

    fun constraints(owner: PsiModifierListOwner): List<String> = owner.modifierList
        ?.annotations
        ?.mapNotNull(::constraint)
        .orEmpty()

    fun isRequired(owner: PsiModifierListOwner): Boolean = owner.modifierList
        ?.annotations
        ?.any { PsiSupport.simpleName(it) in REQUIRED_ANNOTATIONS }
        ?: false

    private fun sample(
        type: PsiType,
        path: String,
        depth: Int,
        visiting: MutableSet<String>,
        docs: MutableList<PcasFieldDoc>,
    ): Any? {
        val canonical = PsiSupport.erasedCanonicalType(type)
        primitiveDefault(canonical)?.let { return it }

        if (type is PsiArrayType) {
            return listOf(sample(type.componentType, "$path[]", depth + 1, visiting, docs))
        }
        val classType = type as? PsiClassType ?: return null
        val resolved = classType.resolveGenerics()
        val psiClass = resolved.element ?: return null
        val qualifiedName = psiClass.qualifiedName ?: return null

        if (isOptional(qualifiedName)) {
            val inner = classType.parameters.firstOrNull() ?: return null
            return sample(inner, path, depth, visiting, docs)
        }
        if (isCollection(psiClass)) {
            val itemType = classType.parameters.firstOrNull() ?: PsiType.getJavaLangObject(psiClass.manager, psiClass.resolveScope)
            return listOf(sample(itemType, "$path[]", depth + 1, visiting, docs))
        }
        if (isMap(psiClass)) {
            val valueType = classType.parameters.getOrNull(1)
                ?: PsiType.getJavaLangObject(psiClass.manager, psiClass.resolveScope)
            val valuePath = if (path.isBlank()) "*" else "$path.*"
            sample(valueType, valuePath, depth + 1, visiting, docs)
            return linkedMapOf<String, Any?>()
        }
        if (psiClass.isEnum) return enumValues(psiClass).firstOrNull()?.code ?: psiClass.fields
            .filterIsInstance<PsiEnumConstant>()
            .firstOrNull()
            ?.name
        if (qualifiedName.startsWith("java.")) return null
        if (depth >= MAX_DEPTH || !visiting.add(qualifiedName)) return linkedMapOf<String, Any?>()

        val result = LinkedHashMap<String, Any?>()
        allFields(psiClass).forEach { field ->
            if (shouldSkip(field)) return@forEach
            val name = jsonName(field) ?: return@forEach
            val fieldType = resolved.substitutor.substitute(field.type) ?: field.type
            val fieldPath = if (path.isBlank()) name else "$path.$name"
            val constraints = constraints(field)
            docs += PcasFieldDoc(
                path = fieldPath,
                name = name,
                javaType = PsiSupport.erasedCanonicalType(fieldType),
                required = isRequired(field),
                constraints = constraints,
                description = PsiSupport.docText(field),
                enumValues = referencedEnumValues(field).ifEmpty {
                    (fieldType as? PsiClassType)?.resolve()?.takeIf { it.isEnum }?.let(::enumValues).orEmpty()
                },
                deprecated = field.hasAnnotation(JAVA_DEPRECATED, KOTLIN_DEPRECATED),
            )
            result[name] = initializerValue(field)
                ?: sample(fieldType, fieldPath, depth + 1, visiting, docs)
        }
        visiting.remove(qualifiedName)
        return result
    }

    private fun primitiveDefault(canonical: String): Any? = when (canonical) {
        "boolean", "java.lang.Boolean" -> false
        "byte", "short", "int", "long",
        "java.lang.Byte", "java.lang.Short", "java.lang.Integer", "java.lang.Long",
        BigInteger::class.java.name -> 0
        "float", "double", "java.lang.Float", "java.lang.Double", BigDecimal::class.java.name -> 0
        "char", "java.lang.Character", "java.lang.String", "java.lang.CharSequence" -> ""
        LocalDate::class.java.name -> "1970-01-01"
        LocalTime::class.java.name, OffsetTime::class.java.name -> "00:00:00"
        LocalDateTime::class.java.name -> "1970-01-01T00:00:00"
        OffsetDateTime::class.java.name, ZonedDateTime::class.java.name -> "1970-01-01T00:00:00Z"
        "java.util.Date", "java.sql.Date", "java.time.Instant" -> "1970-01-01T00:00:00Z"
        else -> null
    }

    private fun initializerValue(field: PsiField): Any? {
        val initializer = field.initializer ?: return null
        return JavaPsiFacade.getInstance(field.project)
            .constantEvaluationHelper
            .computeConstantExpression(initializer)
    }

    private fun allFields(psiClass: PsiClass): List<PsiField> {
        val byName = LinkedHashMap<String, PsiField>()
        fun visit(current: PsiClass?) {
            if (current == null || current.qualifiedName == CommonClassNames.JAVA_LANG_OBJECT) return
            visit(current.superClass)
            current.fields.forEach { byName[it.name] = it }
        }
        visit(psiClass)
        return byName.values.toList()
    }

    private fun shouldSkip(field: PsiField): Boolean =
        field.name == "serialVersionUID" ||
            field.hasModifierProperty(PsiModifier.STATIC) ||
            field.hasModifierProperty(PsiModifier.TRANSIENT) ||
            field.annotation(JSON_IGNORE)?.let { PsiSupport.booleanValue(it, "value", true) } == true

    private fun jsonName(field: PsiField): String? {
        val annotation = field.annotation(JSON_PROPERTY) ?: return field.name
        return PsiSupport.stringValue(annotation)?.takeIf { it.isNotBlank() } ?: field.name
    }

    private fun constraint(annotation: PsiAnnotation): String? {
        val name = PsiSupport.simpleName(annotation)
        if (name !in SUPPORTED_CONSTRAINTS) return null
        val message = PsiSupport.stringValue(annotation, "message")
            ?.takeIf { it.isNotBlank() && !(it.startsWith('{') && it.endsWith('}')) }
        if (message != null) return message
        fun attr(key: String): String? = annotation.findAttributeValue(key)
            ?.let(PsiSupport::constant)
            ?.toString()
        return when (name) {
            "NotNull" -> "不能为空"
            "NotBlank" -> "不能为空白"
            "NotEmpty" -> "不能为空"
            "Size", "Length" -> listOfNotNull(attr("min")?.let { "最小长度 $it" }, attr("max")?.let { "最大长度 $it" }).joinToString("，")
            "Range" -> listOfNotNull(attr("min")?.let { "最小值 $it" }, attr("max")?.let { "最大值 $it" }).joinToString("，")
            "Min", "DecimalMin" -> "最小值 ${attr("value").orEmpty()}"
            "Max", "DecimalMax" -> "最大值 ${attr("value").orEmpty()}"
            "Pattern" -> "格式 ${attr("regexp").orEmpty()}"
            else -> name
        }.takeIf { it.isNotBlank() }
    }

    private fun referencedEnumValues(field: PsiField): List<PcasEnumValue> {
        val tags = field.docComment?.findTagsByName("see").orEmpty()
        return tags.asSequence()
            .mapNotNull { tag -> tag.valueElement?.reference?.resolve() as? PsiClass }
            .firstOrNull { it.isEnum }
            ?.let(::enumValues)
            .orEmpty()
    }

    private fun enumValues(psiClass: PsiClass): List<PcasEnumValue> = psiClass.fields
        .filterIsInstance<PsiEnumConstant>()
        .map { constant ->
            val firstArgument = constant.argumentList?.expressions?.firstOrNull()
            val code = firstArgument?.let {
                JavaPsiFacade.getInstance(it.project).constantEvaluationHelper.computeConstantExpression(it)
            }?.toString() ?: constant.name
            PcasEnumValue(code, constant.name, PsiSupport.docText(constant))
        }

    private fun isCollection(psiClass: PsiClass): Boolean =
        InheritanceUtil.isInheritor(psiClass, "java.util.Collection") ||
            InheritanceUtil.isInheritor(psiClass, "java.lang.Iterable")

    private fun isMap(psiClass: PsiClass): Boolean = InheritanceUtil.isInheritor(psiClass, "java.util.Map")

    private fun isOptional(qualifiedName: String): Boolean = qualifiedName in setOf(
        "java.util.Optional",
        "java.util.concurrent.CompletableFuture",
        "java.util.concurrent.CompletionStage",
        "org.springframework.http.ResponseEntity",
        "org.springframework.http.HttpEntity",
        "reactor.core.publisher.Mono",
    )

    private fun PsiModifierListOwner.annotation(vararg names: String): PsiAnnotation? =
        with(PsiSupport) { annotation(*names) }

    private fun PsiModifierListOwner.hasAnnotation(vararg names: String): Boolean =
        with(PsiSupport) { hasAnnotation(*names) }

    companion object {
        private const val MAX_DEPTH = 5
        private const val JSON_PROPERTY = "com.fasterxml.jackson.annotation.JsonProperty"
        private const val JSON_IGNORE = "com.fasterxml.jackson.annotation.JsonIgnore"
        private const val JAVA_DEPRECATED = "java.lang.Deprecated"
        private const val KOTLIN_DEPRECATED = "kotlin.Deprecated"
        private val REQUIRED_ANNOTATIONS = setOf("NotNull", "NotBlank", "NotEmpty")
        private val SUPPORTED_CONSTRAINTS = setOf(
            "NotNull", "NotBlank", "NotEmpty", "Size", "Length", "Range",
            "Min", "Max", "DecimalMin", "DecimalMax", "Pattern",
        )
    }
}
