//! Port of `core/Emitter.kt`.

use ktrs_ast::{Ast, NodeId};

/// `fun interface Emitter`: `auto_correct` runs (on the tree it is handed) when the engine allows the fix. The
/// extension `report(element, errorMessage)` is `report(ast, element, message, None)`.
pub trait Emitter {
    fn report(&mut self, ast: &mut Ast, element: NodeId, error_message: &str, auto_correct: Option<&mut dyn FnMut(&mut Ast)>);
}
