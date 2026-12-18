fun bar() {
    fun foo() = "foo"
    // this comment should not be indented further as it is not clear whether it belongs to the function body expression
    // or the next code element
    println("")
}