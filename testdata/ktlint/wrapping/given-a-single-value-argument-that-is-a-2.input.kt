interface Foo {
    fun bar()
}

fun test(f: Foo) {}

fun main() {
    test(object : Foo {
        override fun bar() {}
    })
}