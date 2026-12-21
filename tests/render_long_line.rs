//! Rendering an error on a very long line must not panic.

use assert2::check;
use decypher::{error::render_diagnostic, parse};

/// Unit: `CypherError::to_string()` and `render_diagnostic()`
/// Precondition: a one-line query whose error, with a note, sits past column 65535.
/// Expectation: both return text instead of panicking.
#[test]
fn test_error_past_column_65535_does_not_panic() {
    let query = format!("RETURN {}x )", "1+".repeat(40_000));
    let err = parse(&query).unwrap_err();
    check!(err.to_string().starts_with("error:"));
    check!(render_diagnostic(&err, &query).starts_with("error:"));
}

/// Unit: `render_diagnostic()`
/// Precondition: an error without a note on a 70000-column line.
/// Expectation: the caret line is rendered.
#[test]
fn test_plain_error_on_long_line_renders_caret() {
    let query = format!("RETURN 1 {}", ")".repeat(70_000));
    let err = parse(&query).unwrap_err();
    check!(render_diagnostic(&err, &query).contains('^'));
}
