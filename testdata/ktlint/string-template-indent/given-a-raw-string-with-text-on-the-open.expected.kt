fun foo(value: String) {
    val bar =
        """
        line1
        $value
        """.trimIndent()
}