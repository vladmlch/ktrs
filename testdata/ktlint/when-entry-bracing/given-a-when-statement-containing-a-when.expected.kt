val foo =
    when (bar) {
        BAR1 -> {
            listOf(
                "bar1"
            )
        }
        BAR2 -> {
            "bar2"
        }
        else -> {
            null
        }
    }