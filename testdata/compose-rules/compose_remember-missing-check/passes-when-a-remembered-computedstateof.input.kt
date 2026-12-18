@Composable
fun MyComposable(
    something: State<String> = remember { computedStateOf { "X" } }
) {
    val something = remember { computedStateOf { "X" } }
    val something2 by remember { computedStateOf { "Y" } }
}