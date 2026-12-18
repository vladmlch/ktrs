fun foo(f: (Int) -> Unit) = f(1)

fun main() {
    foo({ i ->
        println(i)
    })
}