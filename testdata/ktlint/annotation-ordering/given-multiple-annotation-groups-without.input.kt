@set:Lambda
@get:[Kappa Gamma]
@Delta
@[Epsilon Beta]
@Alpha
val foo: String

// With ktlint_annotation_ordering=Suppress,Deprecated
@Deprecated("Use bar instead")
@Suppress("FOO")
@Alpha
fun foo() {}

// With `annotation` rule configured to allow multiple annotations on the same line
@Beta @Alpha fun foo()
@set:Lambda @get:[Kappa Gamma] @Delta @[Epsilon Beta] @Alpha val foo: String