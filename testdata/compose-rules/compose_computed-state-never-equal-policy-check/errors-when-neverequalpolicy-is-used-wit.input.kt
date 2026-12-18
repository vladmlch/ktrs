@Composable
fun MyComposable() {
    val a = remember { computedStateOf(neverEqualPolicy()) { "X" } }
    val b = remember { computedStateOf(policy = neverEqualPolicy()) { "X" } }
    val c = remember { computedStateOf(calculation = { "X" }, policy = (neverEqualPolicy())) }
}
class StateHolder {
    val d by computedStateOf(androidx.compose.runtime.neverEqualPolicy()) { "X" }
}