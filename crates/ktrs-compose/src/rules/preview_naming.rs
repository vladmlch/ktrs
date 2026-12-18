//! Port of `rules/PreviewNaming.kt`.

use ktrs_ast::Ast;
use ktrs_ast::psi::{EmbeddedKotlin, KtFunction, quote_if_needed};

use crate::core::compose_kt_config::ComposeKtConfig;
use crate::core::compose_kt_visitor::ComposeKtVisitor;
use crate::core::emitter::Emitter;
use crate::core::util::previews::{has_preview_wrapper, is_preview};

pub struct PreviewNaming;

enum PreviewNamingType {
    Suffix,
    Prefix,
    Anywhere,
}

impl ComposeKtVisitor for PreviewNaming {
    fn is_opt_in(&self) -> bool {
        true
    }

    fn visit_composable(&self, ast: &mut Ast, function: KtFunction, emitter: &mut dyn Emitter, config: &dyn ComposeKtConfig) {
        if !is_preview(ast, function.node()) || has_preview_wrapper(ast, function.node()) {
            return;
        }
        let strategy = match config.get_string("previewNamingStrategy", Some("suffix")).as_deref() {
            Some("prefix") => PreviewNamingType::Prefix,
            Some("anywhere") => PreviewNamingType::Anywhere,
            _ => PreviewNamingType::Suffix,
        };
        let name = function.name_as_safe_name(ast);
        let kotlin = config.embedded_kotlin();
        match strategy {
            PreviewNamingType::Suffix => {
                if !name.ends_with("Preview") {
                    let auto_correct = &mut |ast: &mut Ast| rename_preview(ast, function, &format!("{name}Preview"), kotlin);
                    emitter.report(ast, function.node(), PREVIEW_DOES_NOT_END_WITH_PREVIEW, Some(auto_correct));
                }
            }
            PreviewNamingType::Prefix => {
                if !name.starts_with("Preview") {
                    let auto_correct = &mut |ast: &mut Ast| rename_preview(ast, function, &format!("Preview{name}"), kotlin);
                    emitter.report(ast, function.node(), PREVIEW_DOES_NOT_START_WITH_PREVIEW, Some(auto_correct));
                }
            }
            PreviewNamingType::Anywhere => {
                if !name.contains("Preview") {
                    let auto_correct = &mut |ast: &mut Ast| rename_preview(ast, function, &format!("{name}Preview"), kotlin);
                    emitter.report(ast, function.node(), PREVIEW_DOES_NOT_CONTAIN_PREVIEW, Some(auto_correct));
                }
            }
        }
    }
}

/// `KtFunction.renamePreview(name)`: patches the name identifier leaf in place.
fn rename_preview(ast: &mut Ast, function: KtFunction, name: &str, kotlin: EmbeddedKotlin) {
    if let Some(name_identifier) = function.name_identifier(ast).filter(|&it| ast.is_leaf_element(it)) {
        ast.raw_replace_with_text(name_identifier, &quote_if_needed(name, kotlin));
    }
}

pub const PREVIEW_DOES_NOT_START_WITH_PREVIEW: &str = "\
Preview functions should have `Preview` as prefix, per your project's configuration.
See https://mrmans0n.github.io/compose-rules/rules/#naming-previews-properly for more information.";

pub const PREVIEW_DOES_NOT_END_WITH_PREVIEW: &str = "\
Preview functions should have `Preview` as suffix, per your project's configuration.
See https://mrmans0n.github.io/compose-rules/rules/#naming-previews-properly for more information.";

pub const PREVIEW_DOES_NOT_CONTAIN_PREVIEW: &str = "\
Preview functions should contain `Preview` in their names, per your project's configuration.
See https://mrmans0n.github.io/compose-rules/rules/#naming-previews-properly for more information.";
