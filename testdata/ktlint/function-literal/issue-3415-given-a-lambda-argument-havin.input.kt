fun <T> resolver(function: () -> T) {}
fun <T, R> resolver(function: (R) -> T) {}

fun foo() {
    // Lambda with empty parameter list and body has no explicit return type as it is empty
    // (e.g. has no code elements)
    resolver<Unit> { -> } // OK, but either arrow or explicit type should (?) be removed
    resolver<Unit> { } // OK
    resolver { -> } // OK
    // resolver { } // WRONG, without arrow it results in function ambiguity error

    // Lambda with empty parameter list and body has explicit return type "Unit"
    resolver<Unit> { -> Unit } // OK
    resolver<Unit> { Unit } // OK
    resolver { -> Unit } // OK
    // resolver { Unit } // WRONG, without arrow it results in function ambiguity error

    // Lambda with empty parameter list and body has explicit return type other than "Unit"
    resolver<Int> { -> 1 } // OK (arrow is still removed by Ktlint fix of #3415 but does not cause a problem because of explicit type)
    resolver<Int> { 1 } // OK
    resolver { -> 1 } // OK
    // resolver { 1 } // WRONG, arrow may not be removed as it results in function ambiguity error
}