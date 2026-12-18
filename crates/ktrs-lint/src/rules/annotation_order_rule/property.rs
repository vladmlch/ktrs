//! `AnnotationOrderRule.kt`: `KTLINT_ANNOTATION_ORDERING_PROPERTY` and its parser (the end of the upstream file).

use std::sync::LazyLock;

use ktrs_editorconfig::{PropertyType, PropertyValue};

use crate::editorconfig::EditorConfigProperty;
use crate::rules::internal::kotlin_string::{is_blank, trim};

/// `ANNOTATION_ORDERING_PROPERTY_PARSER`.
fn annotation_ordering_property_parser(_name: &str, value: Option<&str>) -> PropertyValue<Vec<String>> {
    match value {
        Some(it) if !is_blank(it) && trim(it) != "unset" => {
            PropertyValue::valid(value, Some(it.split(',').map(trim).filter(|it| !it.is_empty()).map(str::to_owned).collect()))
        }
        _ => PropertyValue::valid(value, Some(vec!["unset".to_owned()])),
    }
}

static KTLINT_ANNOTATION_ORDERING_PROPERTY_TYPE: PropertyType<Vec<String>> = PropertyType {
    name: "ktlint_annotation_ordering",
    description: "Comma-separated list of annotation names that defines a fixed ordering. Listed annotations are placed first \
                  in the specified order; remaining annotations are sorted alphabetically. List the annotation names without the `@` \
                  prefix. Set to `unset` to disable custom ordering.",
    parser: annotation_ordering_property_parser,
    possible_values: &[],
    lower_casing: false,
};

pub static KTLINT_ANNOTATION_ORDERING_PROPERTY: LazyLock<EditorConfigProperty<Vec<String>>> = LazyLock::new(|| EditorConfigProperty {
    property_mapper: Some(|property, _| match property {
        Some(property) if !property.is_unset() => property.get_value_as(&KTLINT_ANNOTATION_ORDERING_PROPERTY_TYPE),
        _ => Some(Vec::new()),
    }),
    property_writer: |it| it.join(","),
    ..EditorConfigProperty::new(&KTLINT_ANNOTATION_ORDERING_PROPERTY_TYPE, vec!["unset".to_owned()])
});
