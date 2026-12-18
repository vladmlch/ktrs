private fun <T> example(value: T)
	where T : First,
	      // Line comment before the second constraint
	      /* Block comment before the second constraint */
	      T : Second {
	println(value)
}