//! The order ktlint's engine delivered lint errors in up to 2.0.0-ALPHA-4: `mutableSetOf` (first occurrences) sorted
//! with `lintErrorLineAndColumnComparator`. 2.0.0's engine calls back as rules emit and leaves the order to the
//! consumer (its CLI reports in that order, unsorted).

use crate::engine::code::LintError;

/// The first occurrence of each of `errors`, stable by (line, col) of its `lint_error`.
pub(crate) fn distinct_by_position<T: Ord>(errors: Vec<T>, lint_error: impl Fn(&T) -> &LintError) -> Vec<T> {
    let mut by_value: Vec<usize> = (0..errors.len()).collect();
    by_value.sort_unstable_by(|&a, &b| errors[a].cmp(&errors[b]).then(a.cmp(&b)));
    let mut keep = vec![true; errors.len()];
    for pair in by_value.windows(2) {
        if errors[pair[0]] == errors[pair[1]] {
            keep[pair[1]] = false;
        }
    }
    let mut distinct: Vec<T> = errors.into_iter().zip(keep).filter_map(|(error, keep)| keep.then_some(error)).collect();
    distinct.sort_by_key(|e| (lint_error(e).line, lint_error(e).col));
    distinct
}
