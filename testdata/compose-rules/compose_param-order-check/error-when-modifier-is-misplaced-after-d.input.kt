@Composable
fun Foo(
  state: String,
  onConfirmClose: () -> Unit = {},
  onDismissConfirmation: () -> Unit = {},
  modifier: Modifier = Modifier,
) { }

@Composable
fun Bar(
  onConfirm: () -> Unit = {},
  modifier: Modifier = Modifier,
) { }

@Composable
fun Baz(
  onValueChange: (Int) -> Unit = {},
  modifier: Modifier = Modifier,
  value: Int,
) { }