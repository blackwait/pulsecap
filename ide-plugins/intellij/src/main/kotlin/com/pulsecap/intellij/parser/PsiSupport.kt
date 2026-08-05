package com.pulsecap.intellij.parser

import com.intellij.psi.*
import com.intellij.psi.util.TypeConversionUtil
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

internal object PsiSupport {
    fun PsiModifierListOwner.annotation(vararg qualifiedNames: String): PsiAnnotation? =
        modifierList?.annotations?.firstOrNull { it.qualifiedName in qualifiedNames }

    fun PsiModifierListOwner.hasAnnotation(vararg qualifiedNames: String): Boolean =
        annotation(*qualifiedNames) != null

    fun stringValue(annotation: PsiAnnotation, name: String = "value"): String? {
        val value = annotation.findAttributeValue(name) ?: return null
        return constant(value)?.toString()
            ?.takeUnless { it.contains(SPRING_DEFAULT_MARKER) }
    }

    fun stringValues(annotation: PsiAnnotation, vararg names: String): List<String> {
        val value = names.firstNotNullOfOrNull(annotation::findDeclaredAttributeValue)
            ?: names.firstNotNullOfOrNull(annotation::findAttributeValue)
            ?: return emptyList()
        return memberValues(value).mapNotNull { constant(it)?.toString() }
    }

    fun booleanValue(annotation: PsiAnnotation, name: String, fallback: Boolean): Boolean =
        (annotation.findAttributeValue(name)?.let(::constant) as? Boolean) ?: fallback

    fun constant(value: PsiAnnotationMemberValue): Any? = when (value) {
        is PsiClassObjectAccessExpression -> value.operand.type.canonicalText
        else -> JavaPsiFacade.getInstance(value.project)
            .constantEvaluationHelper
            .computeConstantExpression(value)
    }

    private fun memberValues(value: PsiAnnotationMemberValue): List<PsiAnnotationMemberValue> =
        if (value is PsiArrayInitializerMemberValue) value.initializers.toList() else listOf(value)

    fun erasedCanonicalType(type: PsiType): String {
        if (type is PsiEllipsisType) {
            return erasedCanonicalType(type.componentType) + "[]"
        }
        return TypeConversionUtil.erasure(type).canonicalText
    }

    fun javaRef(method: PsiMethod): String {
        val owner = method.containingClass?.qualifiedName ?: method.containingClass?.name.orEmpty()
        val parameters = method.parameterList.parameters.joinToString(",") {
            erasedCanonicalType(it.type)
        }
        return "$owner#${method.name}($parameters)"
    }

    fun routeJavaRef(method: PsiMethod, httpMethod: String, path: String): String {
        val base = javaRef(method)
        val marker = MessageDigest.getInstance("SHA-256")
            .digest("$httpMethod $path".toByteArray(StandardCharsets.UTF_8))
            .joinToString("") { byte -> "%02x".format(byte) }
            .take(12)
        return base.replace("#${method.name}(", "#${method.name}\$$marker(")
    }

    fun docText(owner: PsiDocCommentOwner): String {
        val elements = owner.docComment?.descriptionElements ?: return ""
        return elements.joinToString(" ") { it.text }
            .replace(Regex("<[^>]+>"), " ")
            .replace(Regex("\\s+"), " ")
            .trim()
    }

    fun docFirstLine(owner: PsiDocCommentOwner, maxUtf8Bytes: Int): String {
        val rawDescription = owner.docComment?.descriptionElements
            ?.joinToString("") { it.text }
            .orEmpty()
        val firstLine = rawDescription
            .replace(BLOCK_TAG, "\n")
            .replace(HTML_TAG, " ")
            .lineSequence()
            .map { line -> line.replace(WHITESPACE, " ").trim() }
            .firstOrNull(String::isNotEmpty)
            .orEmpty()
            .split(SENTENCE_END, limit = 2)
            .firstOrNull()
            ?.trim()
            .orEmpty()
        return firstLine.truncateUtf8(maxUtf8Bytes)
    }

    private fun String.truncateUtf8(maxBytes: Int): String {
        if (toByteArray(StandardCharsets.UTF_8).size <= maxBytes) return this
        val result = StringBuilder()
        var offset = 0
        var bytes = 0
        while (offset < length) {
            val codePoint = codePointAt(offset)
            val text = String(Character.toChars(codePoint))
            val nextBytes = text.toByteArray(StandardCharsets.UTF_8).size
            if (bytes + nextBytes > maxBytes) break
            result.append(text)
            bytes += nextBytes
            offset += Character.charCount(codePoint)
        }
        return result.toString().trimEnd()
    }

    fun sourceLine(element: PsiElement): Int {
        val document = PsiDocumentManager.getInstance(element.project)
            .getDocument(element.containingFile) ?: return 1
        return document.getLineNumber(element.textOffset) + 1
    }

    fun simpleName(annotation: PsiAnnotation): String =
        annotation.qualifiedName?.substringAfterLast('.') ?: annotation.nameReferenceElement?.referenceName.orEmpty()

    private const val SPRING_DEFAULT_MARKER = '\uE000'
    private val BLOCK_TAG = Regex("(?i)</?(?:p|pre|div|ul|ol|li|table|tr|h[1-6]|br)\\b[^>]*>")
    private val HTML_TAG = Regex("<[^>]+>")
    private val WHITESPACE = Regex("\\s+")
    private val SENTENCE_END = Regex("[。.!！？?]")
}
