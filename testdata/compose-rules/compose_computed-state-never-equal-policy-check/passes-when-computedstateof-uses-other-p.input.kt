@Composable
fun MyComposable() {
    val a = remember { computedStateOf { "X" } }
    val b = remember { computedStateOf(referentialEqualityPolicy()) { "X" } }
    val c = remember { computedStateOf(structuralEqualityPolicy()) { "X" } }
    val d = remember { mutableStateOf("X", neverEqualPolicy()) }
    val e = remember { derivedStateOf(neverEqualPolicy()) { "X" } }
}