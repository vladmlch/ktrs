@Alpha
@Delta
@[Beta Epsilon]
@get:[Gamma Kappa]
@set:Lambda
val foo: String

// With ktlint_annotation_ordering=Suppress,Deprecated
@Suppress("FOO")
@Deprecated("Use bar instead")
@Alpha
fun foo() {}

// With `annotation` rule configured to allow multiple annotations on the same line
@Alpha @Beta fun foo()
@Alpha @Delta @[Beta Epsilon] @get:[Gamma Kappa] @set:Lambda val foo: String