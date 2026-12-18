fun <T> copy(list: List<T>): List<String>
    where T : CharSequence,
          T : Comparable<T> {
    return list.map { it.toString() }
}

fun <T> copy(list: List<T>): List<String>
    where T : CharSequence,
          T : Comparable<T> {
    return list.map { it.toString() }
}

fun <T> copy(list: List<T>): List<String>
    where T : CharSequence /* Some comment */,
          T : Comparable<T> {
    return list.map { it.toString() }
}

fun <T> copy(list: List<T>): List<String>
    where T : CharSequence, // Some comment
          T : Comparable<T> {
    return list.map { it.toString() }
}