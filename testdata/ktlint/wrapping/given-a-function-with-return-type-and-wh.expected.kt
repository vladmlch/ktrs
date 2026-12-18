fun <T> copyWhenGreater(list: List<T>, threshold: T): List<String>
    where T : CharSequence,
          T : Comparable<T> {
    return list.filter { it > threshold }.map { it.toString() }
}

fun <T> copyWhenGreater(list: List<T>, threshold: T): List<String>
    where T : CharSequence /* Some comment */,
          T : Comparable<T> {
    return list.filter { it > threshold }.map { it.toString() }
}

fun <T> copyWhenGreater(list: List<T>, threshold: T): List<String>
    where T : CharSequence, // Some comment
          T : Comparable<T> {
    return list.filter { it > threshold }.map { it.toString() }
}