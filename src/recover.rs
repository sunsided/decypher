//! Multi-error recovery via resync-at-statement-boundary.
//!
//! When a user wants to collect *all* parse errors in a source file rather
//! than stopping at the first failure, they can call [`parse_with_options`]
//! with [`ParseOptions::recover`] set to `true`. The function attempts to
//! re-synchronise after each error by scanning for the next statement
//! boundary (`;` or a clause keyword) and restarting the parser there.

use crate::error::{CypherError, Diagnostics, Span};
use crate::parser::lexer::Lexer;
use crate::{Query, parse_with_label};
use std::sync::Arc;

/// Options that control the behaviour of [`parse_with_options`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ParseOptions {
    /// Enable multi-error recovery mode.
    ///
    /// When `true` the parser re-synchronises after each error and continues
    /// parsing subsequent statements. All errors are returned in the
    /// [`Diagnostics`] wrapper.
    pub recover: bool,
    /// Maximum number of errors to collect before giving up.
    ///
    /// Defaults to `16` when `recover` is `true`. Has no effect when
    /// `recover` is `false`.
    pub max_errors: Option<usize>,
    /// A source-file label attached to every diagnostic emitted.
    ///
    /// Defaults to `"query"` if not set.
    pub source_label: Option<Arc<str>>,
}

/// Parse a Cypher query string with explicit [`ParseOptions`].
///
/// Returns a pair of:
/// - `Option<Query>` — `Some(query)` if at least one statement was
///   successfully parsed; `None` otherwise.
/// - [`Diagnostics`] — all errors collected during parsing (possibly empty).
///
/// # Recovery mode
///
/// When [`ParseOptions::recover`] is `true`, the function skips to the next
/// statement boundary after each error and retries, accumulating up to
/// `max_errors` diagnostics. Only a *successfully parsed suffix* after the
/// last resynchronisation point is returned; a valid statement that appeared
/// before a later syntax error does not contribute to the result, so
/// `Some(query)` is not guaranteed even when some input was parseable.
///
/// # Example
///
/// ```
/// use decypher::{ParseOptions, parse_with_options};
///
/// let mut opts = ParseOptions::default();
/// opts.recover = true;
///
/// let (query, diags) = parse_with_options("RETURN;", opts);
/// assert!(query.is_none());
/// assert!(!diags.is_empty());
/// ```
pub fn parse_with_options(input: &str, opts: ParseOptions) -> (Option<Query>, Diagnostics) {
    let label = opts
        .source_label
        .clone()
        .unwrap_or_else(|| Arc::from("query"));

    if !opts.recover {
        return match parse_with_label(input, label) {
            Ok(query) => (Some(query), Diagnostics { errors: Vec::new() }),
            Err(err) => (None, Diagnostics { errors: vec![err] }),
        };
    }

    let max_errors = opts.max_errors.unwrap_or(16);
    let mut all_errors: Vec<CypherError> = Vec::new();
    let mut merged_query: Option<Query> = None;
    let mut remaining = input;
    let mut offset: usize = 0;

    while !remaining.trim().is_empty() && all_errors.len() < max_errors {
        match parse_with_label(remaining, label.clone()) {
            Ok(query) => {
                if merged_query.is_none() {
                    merged_query = Some(query);
                }
                break;
            }
            Err(err) => {
                let err_start = err.span.start;
                let err_end = err.span.end;
                let mut adjusted_err = err;
                adjusted_err.span = Span::new(err_start + offset, err_end + offset);
                // A `0..0` note span means "no location", so it stays put.
                for note in &mut adjusted_err.notes {
                    if note.span != Span::new(0, 0) {
                        note.span = Span::new(note.span.start + offset, note.span.end + offset);
                    }
                }
                all_errors.push(adjusted_err);

                if all_errors.len() >= max_errors {
                    break;
                }

                let next_start = find_next_statement_boundary_relative(remaining, err_start);
                if next_start >= remaining.len() {
                    break;
                }
                offset += next_start;
                remaining = &remaining[next_start..];
            }
        }
    }

    if all_errors.is_empty() {
        (merged_query, Diagnostics { errors: Vec::new() })
    } else {
        // Spans now index the whole input, not the re-parsed suffix.
        let source: Arc<str> = Arc::from(input);
        for err in &mut all_errors {
            err.source = Some(source.clone());
        }
        (merged_query, Diagnostics { errors: all_errors })
    }
}

/// Find the next statement boundary after the given position.
/// Returns the position as an offset from the START of `input` (not from_pos).
///
/// The scan runs the real lexer, so a `;` or clause keyword inside a string,
/// interpolated string, quoted name or comment does not count. A `;` also
/// does not count inside brackets. Without a `;`, the boundary is the first
/// clause keyword (in any case) after `from_pos`.
fn find_next_statement_boundary_relative(input: &str, from_pos: usize) -> usize {
    use crate::syntax::SyntaxKind as K;

    // Lex from the start, so an error inside an interpolated string resumes
    // in the right lexer mode, but count brackets only from `from_pos`.
    let mut lexer = Lexer::new(input);
    let mut depth: u32 = 0;
    let mut first_keyword = None;
    while let Some(tok) = lexer.advance() {
        let start = lexer.position() - tok.text_len;
        if start < from_pos {
            continue;
        }
        match tok.kind {
            K::L_PAREN
            | K::L_BRACKET
            | K::L_BRACE
            | K::INTERPOLATED_START
            | K::INTERPOLATED_EXPR_START => depth += 1,
            K::R_PAREN | K::R_BRACKET | K::R_BRACE | K::INTERPOLATED_END => {
                depth = depth.saturating_sub(1);
            }
            K::SEMICOLON if depth == 0 => {
                let after_semi = &input[start + 1..];
                return input.len() - after_semi.trim_start().len();
            }
            K::KW_MATCH
            | K::KW_OPTIONAL
            | K::KW_CREATE
            | K::KW_MERGE
            | K::KW_DELETE
            | K::KW_DETACH
            | K::KW_REMOVE
            | K::KW_SET
            | K::KW_RETURN
            | K::KW_WITH
            | K::KW_UNWIND
            | K::KW_CALL
            | K::KW_FOREACH
            | K::KW_SHOW
            | K::KW_USE
                if start > from_pos && first_keyword.is_none() =>
            {
                first_keyword = Some(start);
            }
            _ => {}
        }
    }

    first_keyword.unwrap_or(input.len())
}
