@Composable
fun MyComposable() {
    val something = computedStateOf { "X" }
}
@Composable
fun MyComposable(something: State<String> = computedStateOf { "X" }) {
}