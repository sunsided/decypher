//! Semantic error type mapping analysis issues to [`crate::error::ErrorKind`].
//!
//! [`SemaError`] is the internal error type for the semantic analysis passes.
//! Each variant corresponds to one category of semantic violation. Errors are
//! converted to [`crate::error::CypherError`] before being returned to the
//! public API.

use crate::error::{CypherError, ErrorKind, Span};

/// A semantic analysis error.
///
/// Wraps the various `ErrorKind` variants that are specific to the
/// semantic pass.
#[derive(Debug, Clone)]
pub enum SemaError {
    /// A variable was referenced but never bound.
    UnresolvedVariable { name: String, span: Span },
    /// A variable was redeclared in the same scope.
    RedeclaredVariable {
        name: String,
        first_span: Span,
        redecl_span: Span,
    },
    /// WITH/RETURN mixes aggregates and non-grouping expressions.
    AggregationMix {
        non_grouping: Vec<String>,
        span: Span,
    },
    /// DISTINCT used outside of a projection body.
    DistinctNotAllowed { span: Span },
    /// An aggregate called where aggregation is not allowed.
    AggregateNotAllowed { function: String, span: Span },
    /// `RETURN *` with no variables in scope.
    NoVariablesInScope { span: Span },
    /// Invalid reference (e.g. in ORDER BY after WITH referencing
    /// a variable not in the projection).
    InvalidReference {
        name: String,
        reason: &'static str,
        span: Span,
    },
    /// Clauses that cannot be combined, such as an importing `WITH` with
    /// `WHERE`.
    InvalidClauseComposition { reason: &'static str, span: Span },
}

impl SemaError {
    /// Convert to the underlying `ErrorKind`.
    pub fn to_error_kind(&self) -> ErrorKind {
        match self {
            SemaError::UnresolvedVariable { name, .. } => {
                ErrorKind::UnresolvedVariable { name: name.clone() }
            }
            SemaError::RedeclaredVariable {
                name, first_span, ..
            } => ErrorKind::RedeclaredVariable {
                name: name.clone(),
                first_span: *first_span,
            },
            SemaError::AggregationMix { non_grouping, .. } => ErrorKind::AggregationMix {
                non_grouping: non_grouping.clone(),
            },
            SemaError::DistinctNotAllowed { .. } => ErrorKind::DistinctNotAllowed,
            SemaError::AggregateNotAllowed { function, .. } => ErrorKind::AggregateNotAllowed {
                function: function.clone(),
            },
            SemaError::NoVariablesInScope { .. } => ErrorKind::NoVariablesInScope,
            SemaError::InvalidReference { name, reason, .. } => ErrorKind::InvalidReference {
                name: name.clone(),
                reason,
            },
            SemaError::InvalidClauseComposition { reason, .. } => {
                ErrorKind::InvalidClauseComposition { reason }
            }
        }
    }

    /// Convert to a full `CypherError`.
    pub fn into_error(self) -> CypherError {
        CypherError {
            kind: self.to_error_kind(),
            span: match &self {
                SemaError::UnresolvedVariable { span, .. } => *span,
                SemaError::RedeclaredVariable { redecl_span, .. } => *redecl_span,
                SemaError::AggregationMix { span, .. } => *span,
                SemaError::DistinctNotAllowed { span } => *span,
                SemaError::AggregateNotAllowed { span, .. } => *span,
                SemaError::NoVariablesInScope { span } => *span,
                SemaError::InvalidReference { span, .. } => *span,
                SemaError::InvalidClauseComposition { span, .. } => *span,
            },
            source_label: None,
            notes: Vec::new(),
            source: None,
        }
    }
}
