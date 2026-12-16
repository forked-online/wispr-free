package online.forked.wispr.spike

internal data class FieldState(
    val editable: Boolean,
    val focused: Boolean,
    val password: Boolean,
    val sensitive: Boolean,
    val ownPackage: Boolean,
)

internal object FieldLogic {
    fun isEligible(field: FieldState): Boolean =
        field.editable && field.focused && !field.password && !field.sensitive && !field.ownPackage

    fun splice(text: String, selectionStart: Int, selectionEnd: Int, insert: String): String {
        require(selectionStart in 0..text.length && selectionEnd in selectionStart..text.length)
        require(!splitsSurrogatePair(text, selectionStart) && !splitsSurrogatePair(text, selectionEnd))
        val resultLength = Math.addExact(text.length - (selectionEnd - selectionStart), insert.length)
        return StringBuilder(resultLength)
            .append(text, 0, selectionStart)
            .append(insert)
            .append(text, selectionEnd, text.length)
            .toString()
    }

    private fun splitsSurrogatePair(text: String, offset: Int): Boolean =
        offset > 0 && offset < text.length && Character.isHighSurrogate(text[offset - 1]) && Character.isLowSurrogate(text[offset])
}
