//! Structural rules that do not depend on scope or types.
//!
//! - All branches of a `UNION` return the same columns, and a query does not
//!   mix `UNION` with `UNION ALL`.
//! - `EXISTS`, `COUNT` and `COLLECT` subqueries do not update the graph.
//! - A relationship created by `CREATE` or `MERGE` has exactly one type
//!   (static, or dynamic other than `$any(…)`) and
//!   a single hop; one created by `CREATE` is directed.
//! - `DELETE` targets are nodes, relationships or paths, not label checks.
//! - `WITH` items other than variables are aliased.
//! - `SKIP` and `LIMIT` take a constant, non-negative integer.
//! - `MATCH` and `MERGE` patterns use literal property maps, not parameters
//!   (`MATCH (n $param)`).
//! - Aggregates do not call `rand()`.
//! - `shortestPath(…)` and `allShortestPaths(…)` hold a single relationship,
//!   not quantified, with a minimum length of 0 or 1.
//! - A `MATCH` with a selective path selector (`ANY`, `SHORTEST`, …) has
//!   only one path pattern.
//! - An explicit path mode (`WALK`, `TRAIL`, `ACYCLIC`) is not used with a
//!   variable-length relationship (`-[*]->`).
//! - Under `REPEATABLE ELEMENTS`, every quantifier has an upper bound, and
//!   no path part has the path mode `TRAIL` or `ACYCLIC`.
//! - Pattern expressions are predicates: they appear in `WHERE`, under
//!   `NOT` / `AND` / `OR` / `XOR`, in `exists(…)` and as `CASE WHEN`
//!   conditions, not as values (`RETURN size((n)-->())`).
//! - Values have the types their operators, clauses and functions accept,
//!   and calls match their [`Catalog`] signatures; a variable is used as one
//!   kind of entity only (see [`super::types`]).
//!
//! The entry point is [`structural_errors`], shared by
//! [`crate::sema::analyze`] and HIR lowering.

use crate::ast::clause::*;
use crate::ast::expr::*;
use crate::ast::pattern::*;
use crate::ast::query::*;
use crate::ast::visit::{
    Visit, walk_collect_subquery_expression, walk_count_subquery_expression, walk_create,
    walk_delete, walk_exists_expression, walk_expression, walk_function_invocation_expr,
    walk_merge, walk_pattern_element, walk_pattern_part, walk_remove, walk_return, walk_set,
    walk_union_query, walk_when,
};
use std::borrow::Cow;

use super::Catalog;
use crate::error::{ErrorKind, Span, ValueTypes, VariableKind};

/// A violation of a structural rule.
#[derive(Debug, Clone)]
pub(crate) enum StructuralError {
    /// `UNION` or `WHEN` branches return different columns, or only some of
    /// them return.
    UnionColumnMismatch { span: Span },
    /// Clauses that cannot be combined (`UNION` with `UNION ALL`, updates in
    /// an `EXISTS` subquery).
    InvalidClauseComposition { reason: &'static str, span: Span },
    /// A relationship pattern that its clause cannot use.
    InvalidRelationshipPattern { reason: &'static str, span: Span },
    /// A `DELETE` target that is a label check (`DELETE n:Person`).
    InvalidDeleteTarget { span: Span },
    /// A pattern that its clause cannot use, such as an inline `WHERE` in a
    /// `CREATE` or `MERGE` pattern (`CREATE (n WHERE n.x = 1)`).
    InvalidPattern { reason: &'static str, span: Span },
    /// A `WITH` item that is neither a variable nor aliased.
    MissingAlias { span: Span },
    /// A `SKIP` or `LIMIT` value that is not a constant, non-negative
    /// integer.
    InvalidSkipLimit { reason: &'static str, span: Span },
    /// A parameter used as the property map of a `MATCH` or `MERGE` pattern.
    InvalidParameterUse { span: Span },
    /// A non-deterministic function called inside an aggregate
    /// (`count(rand())`).
    NonDeterministicAggregate { span: Span },
    /// A pattern expression used as a value (`RETURN (n)-->()`).
    PatternExpressionOutsidePredicate { span: Span },
    /// A value of a type its operator, clause or function does not accept.
    InvalidArgumentType {
        context: Cow<'static, str>,
        expected: ValueTypes,
        found: ValueTypes,
        span: Span,
    },
    /// A call with too few or too many arguments.
    InvalidNumberOfArguments {
        name: String,
        min: u16,
        max: Option<u16>,
        found: u16,
        span: Span,
    },
    /// A function a strict catalog does not know.
    UnknownFunction { name: String, span: Span },
    /// A procedure a strict catalog does not know.
    ProcedureNotFound { name: String, span: Span },
    /// A variable used as two kinds of entity (`MATCH (r) MATCH ()-[r]-()`).
    VariableTypeConflict {
        name: String,
        bound_as: VariableKind,
        used_as: VariableKind,
        span: Span,
    },
    /// A `YIELD`ed field that a local procedure does not output.
    UnknownProcedureField { field: String, span: Span },
    /// A local definition whose name an earlier one in the query has.
    DuplicateLocalDefinition {
        name: String,
        first_span: Span,
        span: Span,
    },
    /// A local definition parameter without a default after one with a
    /// default.
    RequiredParameterAfterDefault { name: String, span: Span },
}

impl StructuralError {
    /// The public error kind of this violation.
    pub(crate) fn kind(&self) -> ErrorKind {
        match self {
            Self::UnionColumnMismatch { .. } => ErrorKind::UnionColumnMismatch,
            Self::InvalidClauseComposition { reason, .. } => {
                ErrorKind::InvalidClauseComposition { reason }
            }
            Self::InvalidRelationshipPattern { reason, .. } => {
                ErrorKind::InvalidRelationshipPattern { reason }
            }
            Self::InvalidDeleteTarget { .. } => ErrorKind::InvalidDeleteTarget,
            Self::InvalidPattern { reason, .. } => ErrorKind::InvalidPattern { reason },
            Self::MissingAlias { .. } => ErrorKind::MissingAlias,
            Self::InvalidSkipLimit { reason, .. } => ErrorKind::InvalidSkipLimit { reason },
            Self::InvalidParameterUse { .. } => ErrorKind::InvalidParameterUse,
            Self::NonDeterministicAggregate { .. } => ErrorKind::NonDeterministicAggregate,
            Self::PatternExpressionOutsidePredicate { .. } => {
                ErrorKind::PatternExpressionOutsidePredicate
            }
            Self::InvalidArgumentType {
                context,
                expected,
                found,
                ..
            } => ErrorKind::InvalidArgumentType {
                context: context.clone(),
                expected: *expected,
                found: *found,
            },
            Self::InvalidNumberOfArguments {
                name,
                min,
                max,
                found,
                ..
            } => ErrorKind::InvalidNumberOfArguments {
                name: name.clone(),
                min: *min,
                max: *max,
                found: *found,
            },
            Self::UnknownFunction { name, .. } => ErrorKind::UnknownFunction { name: name.clone() },
            Self::ProcedureNotFound { name, .. } => {
                ErrorKind::ProcedureNotFound { name: name.clone() }
            }
            Self::VariableTypeConflict {
                name,
                bound_as,
                used_as,
                ..
            } => ErrorKind::VariableTypeConflict {
                name: name.clone(),
                bound_as: *bound_as,
                used_as: *used_as,
            },
            Self::UnknownProcedureField { field, .. } => ErrorKind::UnknownProcedureField {
                field: field.clone(),
            },
            Self::DuplicateLocalDefinition {
                name, first_span, ..
            } => ErrorKind::DuplicateLocalDefinition {
                name: name.clone(),
                first_span: *first_span,
            },
            Self::RequiredParameterAfterDefault { name, .. } => {
                ErrorKind::RequiredParameterAfterDefault { name: name.clone() }
            }
        }
    }

    /// Where the violation is.
    pub(crate) fn span(&self) -> Span {
        match self {
            Self::UnionColumnMismatch { span }
            | Self::InvalidClauseComposition { span, .. }
            | Self::InvalidRelationshipPattern { span, .. }
            | Self::InvalidDeleteTarget { span }
            | Self::InvalidPattern { span, .. }
            | Self::MissingAlias { span }
            | Self::InvalidSkipLimit { span, .. }
            | Self::InvalidParameterUse { span }
            | Self::NonDeterministicAggregate { span }
            | Self::PatternExpressionOutsidePredicate { span }
            | Self::InvalidArgumentType { span, .. }
            | Self::InvalidNumberOfArguments { span, .. }
            | Self::UnknownFunction { span, .. }
            | Self::ProcedureNotFound { span, .. }
            | Self::VariableTypeConflict { span, .. }
            | Self::UnknownProcedureField { span, .. }
            | Self::DuplicateLocalDefinition { span, .. }
            | Self::RequiredParameterAfterDefault { span, .. } => *span,
        }
    }
}

/// The structural and type violations in `query`, checking calls against
/// `catalog`.
pub(crate) fn structural_errors(query: &Query, catalog: &Catalog) -> Vec<StructuralError> {
    let mut checker = StructureChecker {
        catalog,
        read_only: false,
        creating: false,
        in_aggregate: false,
        predicate: false,
        errors: Vec::new(),
    };
    checker.visit_query(query);
    let mut errors = checker.errors;
    errors.extend(super::types::type_errors(query, catalog));
    errors
}

struct StructureChecker<'a> {
    catalog: &'a Catalog,
    /// Whether the clauses being visited belong to an `EXISTS`, `COUNT` or
    /// `COLLECT` subquery, which may not update the graph.
    read_only: bool,
    /// Whether the patterns being visited belong to a `CREATE`, which may
    /// take a parameter as property map.
    creating: bool,
    /// Whether the expressions being visited are arguments of an aggregate.
    in_aggregate: bool,
    /// Whether the expression being visited is a predicate, where a pattern
    /// expression may appear.
    predicate: bool,
    errors: Vec<StructuralError>,
}

impl StructureChecker<'_> {
    fn report_update(&mut self, span: Span) {
        if self.read_only {
            self.errors.push(StructuralError::InvalidClauseComposition {
                reason: "EXISTS, COUNT and COLLECT subqueries cannot update the graph",
                span,
            });
        }
    }

    fn check_skip_limit(&mut self, skip: Option<&Expression>, limit: Option<&Expression>) {
        for (clause, expr) in [("SKIP", skip), ("LIMIT", limit)] {
            let Some(expr) = expr else { continue };
            let reason = if references_variable(expr) {
                Some(match clause {
                    "SKIP" => "SKIP cannot refer to variables",
                    _ => "LIMIT cannot refer to variables",
                })
            } else {
                match literal_number(expr) {
                    Some(NumberLiteral::Integer(n)) if n < 0 => Some(match clause {
                        "SKIP" => "SKIP cannot be negative",
                        _ => "LIMIT cannot be negative",
                    }),
                    Some(NumberLiteral::Integer(_)) => None,
                    // A string, boolean or `null` literal is no integer either.
                    Some(NumberLiteral::Float(_)) => Some(match clause {
                        "SKIP" => "SKIP must be an integer",
                        _ => "LIMIT must be an integer",
                    }),
                    None if matches!(expr, Expression::Literal(_)) => Some(match clause {
                        "SKIP" => "SKIP must be an integer",
                        _ => "LIMIT must be an integer",
                    }),
                    None => None,
                }
            };
            if let Some(reason) = reason {
                self.errors.push(StructuralError::InvalidSkipLimit {
                    reason,
                    span: expr.span(),
                });
            }
        }
    }

    fn check_properties(&mut self, properties: Option<&Properties>) {
        if let Some(Properties::Parameter(param)) = properties
            && !self.creating
        {
            self.errors
                .push(StructuralError::InvalidParameterUse { span: param.span });
        }
    }

    fn visit_predicate(&mut self, expr: &Expression) {
        let outer = std::mem::replace(&mut self.predicate, true);
        self.visit_expression(expr);
        self.predicate = outer;
    }

    fn visit_read_only(&mut self, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.read_only, true);
        visit(self);
        self.read_only = outer;
    }

    /// Checks the elements of a juxtaposed path: two neighbours cannot both
    /// be plain paths (`(a)-->(b) (c)`), because only a quantified path
    /// pattern can join them.
    /// Reports a selective path selector in a pattern of more than one
    /// part. Neo4j rejects it: the selector would select over the parts
    /// together.
    fn check_selective_parts(&mut self, pattern: &Pattern) {
        if pattern.parts.len() < 2 {
            return;
        }

        let selective = pattern
            .parts
            .iter()
            .filter_map(|p| p.selector.as_ref())
            .filter(|s| selects_some_paths(&s.kind));
        for selector in selective {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "a path pattern with a selective path selector (ANY, SHORTEST, …) must be the only path pattern of its MATCH",
                span: selector.span,
            });
        }
    }

    fn check_juxtaposition(&mut self, elements: &[PatternElement]) {
        for pair in elements.windows(2) {
            let [left, right] = pair else { continue };
            if !is_quantified(left) && !is_quantified(right) {
                self.errors.push(StructuralError::InvalidPattern {
                    reason: "juxtaposed path patterns need a quantified path pattern between them",
                    span: element_start(right),
                });
            }
        }
    }

    /// Checks a `CREATE` (`directed`) or `MERGE` pattern part: it cannot
    /// select paths or filter, and every relationship must be creatable.
    fn check_created(&mut self, part: &PatternPart, directed: bool) {
        if let Some(selector) = &part.selector {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "CREATE and MERGE patterns cannot have a path selector",
                span: selector.span,
            });
        }

        let element = &part.anonymous.element;
        for span in quantified_spans(element) {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "CREATE and MERGE patterns cannot have a quantified path pattern",
                span,
            });
        }

        for predicate in inline_predicates(element) {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "CREATE and MERGE patterns cannot contain WHERE",
                span: predicate.span(),
            });
        }

        for rel in relationships(element) {
            let reason = match &rel.detail {
                _ if directed
                    && matches!(
                        rel.direction,
                        RelationshipDirection::Both | RelationshipDirection::Undirected
                    ) =>
                {
                    Some("CREATE needs a direction for every relationship")
                }
                Some(detail) if detail.range.is_some() || rel.quantifier.is_some() => {
                    Some("CREATE and MERGE cannot create variable-length relationships")
                }
                Some(RelationshipDetail {
                    types: Some(types), ..
                }) if is_single_type(types) => None,
                _ => Some("CREATE and MERGE need exactly one type for every relationship"),
            };
            if let Some(reason) = reason {
                self.errors
                    .push(StructuralError::InvalidRelationshipPattern {
                        reason,
                        span: rel.span,
                    });
            }
        }
    }
}

impl<'ast> Visit<'ast> for StructureChecker<'_> {
    fn visit_union_query(&mut self, node: &'ast UnionQuery) {
        if node.unions.iter().any(|u| u.all) && node.unions.iter().any(|u| !u.all) {
            self.errors.push(StructuralError::InvalidClauseComposition {
                reason: "UNION and UNION ALL cannot be combined",
                span: node.unions[0].span,
            });
        }
        if let Some(first) = union_columns(&node.single_query) {
            for union in &node.unions {
                if union_columns(&union.single_query).is_some_and(|columns| columns != first) {
                    self.errors
                        .push(StructuralError::UnionColumnMismatch { span: union.span });
                }
            }
        }
        walk_union_query(self, node);
    }

    fn visit_when(&mut self, node: &'ast When) {
        // Like UNION, every branch must return the same columns; a branch
        // without a RETURN returns none, so it cannot mix with one that does.
        let mut branches = node.branches.iter().map(|b| (&b.query, b.span));
        let else_span = node.span;
        if let Some((first, _)) = branches.next() {
            let returns = first.final_return().is_some();
            let columns = union_columns(first);
            for (query, span) in branches.chain(node.else_branch.iter().map(|q| (q, else_span))) {
                let mismatch = query.final_return().is_some() != returns
                    || columns.as_ref().is_some_and(|first| {
                        union_columns(query).is_some_and(|columns| &columns != first)
                    });
                if mismatch {
                    self.errors
                        .push(StructuralError::UnionColumnMismatch { span });
                }
            }
        }
        walk_when(self, node);
    }

    // A relationship variable used twice in one `MATCH` pattern is valid:
    // Neo4j accepts it, and relationship uniqueness makes it match nothing.
    fn visit_match(&mut self, node: &'ast Match) {
        self.check_selective_parts(&node.pattern);
        if node.mode == Some(MatchMode::RepeatableElements) {
            for part in &node.pattern.parts {
                if let Some(selector) = &part.selector
                    && matches!(selector.mode, Some(PathMode::Trail | PathMode::Acyclic))
                {
                    self.errors.push(StructuralError::InvalidPattern {
                        reason: "REPEATABLE ELEMENTS cannot be used with the path mode TRAIL or ACYCLIC",
                        span: selector.span,
                    });
                }
                if has_unbounded_quantifier(&part.anonymous.element) {
                    self.errors.push(StructuralError::InvalidPattern {
                        reason: "a quantifier without an upper bound can match without end under REPEATABLE ELEMENTS",
                        span: part.span,
                    });
                }
            }
        }
        self.visit_pattern(&node.pattern);
        if let Some(predicate) = &node.where_clause {
            self.visit_predicate(predicate);
        }
    }

    fn visit_create(&mut self, node: &'ast Create) {
        self.report_update(node.span);
        for part in &node.pattern.parts {
            self.check_created(part, true);
        }
        let outer = std::mem::replace(&mut self.creating, true);
        walk_create(self, node);
        self.creating = outer;
    }

    fn visit_merge(&mut self, node: &'ast Merge) {
        self.report_update(node.span);
        self.check_created(&node.pattern, false);
        walk_merge(self, node);
    }

    fn visit_delete(&mut self, node: &'ast Delete) {
        self.report_update(node.span);
        for target in &node.targets {
            if matches!(target, Expression::NodeLabels { .. }) {
                self.errors.push(StructuralError::InvalidDeleteTarget {
                    span: target.span(),
                });
            }
        }
        walk_delete(self, node);
    }

    fn visit_set(&mut self, node: &'ast Set) {
        self.report_update(node.span);
        walk_set(self, node);
    }

    fn visit_remove(&mut self, node: &'ast Remove) {
        self.report_update(node.span);
        walk_remove(self, node);
    }

    fn visit_pattern_part(&mut self, node: &'ast PatternPart) {
        if let Some(selector) = &node.selector
            && !has_valid_path_count(&selector.kind)
        {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "a path count must be a positive integer",
                span: selector.span,
            });
        }

        if let Some(selector) = &node.selector
            && matches!(
                selector.kind,
                PathSelectorKind::ShortestPathFunction | PathSelectorKind::AllShortestPathsFunction
            )
            && let Some(reason) = shortest_function_error(&node.anonymous.element)
        {
            self.errors.push(StructuralError::InvalidPattern {
                reason,
                span: selector.span,
            });
        }

        if let Some(selector) = &node.selector
            && selector.mode.is_some()
            && relationships(&node.anonymous.element)
                .iter()
                .any(|r| r.detail.as_ref().is_some_and(|d| d.range.is_some()))
        {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "an explicit path mode cannot be used with a variable-length relationship such as -[*]->; use a quantified relationship such as -->+",
                span: selector.span,
            });
        }

        for var in unsupported_subpath_variables(node) {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "a subpath variable is only supported on the whole path of a selector such as SHORTEST 1",
                span: var.name.span,
            });
        }

        walk_pattern_part(self, node);
    }

    fn visit_pattern_element(&mut self, node: &'ast PatternElement) {
        match node {
            PatternElement::Sequence(elements) => self.check_juxtaposition(elements),
            PatternElement::Parenthesized {
                selector: Some(selector),
                ..
            } => {
                self.errors.push(StructuralError::InvalidPattern {
                    reason: "a path selector or path mode cannot be inside a parenthesized path",
                    span: selector.span,
                });
            }
            PatternElement::Quantified { element, span, .. }
                if relationships(element).is_empty() =>
            {
                self.errors.push(StructuralError::InvalidPattern {
                    reason: "a quantified path pattern needs at least one relationship",
                    span: *span,
                });
            }
            _ => {}
        }

        walk_pattern_element(self, node);
    }

    fn visit_quantifier(&mut self, node: &'ast Quantifier) {
        // The parser gives no negative bound, but a hand-built AST can.
        let reason = match (node.start, node.end) {
            (Some(n), _) | (_, Some(n)) if n < 0 => Some("a quantifier bound cannot be negative"),
            (Some(lower), Some(upper)) if lower > upper => {
                Some("a quantifier's lower bound cannot be above its upper bound")
            }
            (_, Some(0)) => Some("a quantifier's upper bound must be at least 1"),
            _ => None,
        };
        if let Some(reason) = reason {
            self.errors.push(StructuralError::InvalidPattern {
                reason,
                span: node.span,
            });
        }
    }

    fn visit_node_pattern(&mut self, node: &'ast NodePattern) {
        self.check_properties(node.properties.as_ref());
        if let Some(var) = &node.variable {
            self.visit_variable(var);
        }
        for label in &node.labels {
            self.visit_label_expression(label);
        }
        if let Some(props) = &node.properties {
            self.visit_properties(props);
        }
        if let Some(predicate) = &node.where_clause {
            self.visit_predicate(predicate);
        }
    }

    fn visit_range_literal(&mut self, node: &'ast RangeLiteral) {
        // The parser gives no negative bound, but a hand-built AST can.
        if node.start.is_some_and(|n| n < 0) || node.end.is_some_and(|n| n < 0) {
            self.errors.push(StructuralError::InvalidPattern {
                reason: "a variable-length bound cannot be negative",
                span: node.span,
            });
        }
    }

    fn visit_relationship_detail(&mut self, node: &'ast RelationshipDetail) {
        self.check_properties(node.properties.as_ref());
        if let Some(var) = &node.variable {
            self.visit_variable(var);
        }
        if let Some(types) = &node.types {
            self.visit_label_expression(types);
        }
        if let Some(range) = &node.range {
            self.visit_range_literal(range);
        }
        if let Some(props) = &node.properties {
            self.visit_properties(props);
        }
        if let Some(predicate) = &node.where_clause {
            self.visit_predicate(predicate);
        }
    }

    fn visit_function_invocation_expr(&mut self, node: &'ast FunctionInvocation) {
        if self.in_aggregate
            && let [name] = node.name.as_slice()
            && name.name.eq_ignore_ascii_case("rand")
        {
            self.errors
                .push(StructuralError::NonDeterministicAggregate { span: node.span });
        }
        let outer = self.in_aggregate;
        self.in_aggregate |= self.catalog.is_aggregate_call(node);
        walk_function_invocation_expr(self, node);
        self.in_aggregate = outer;
    }

    fn visit_return(&mut self, node: &'ast Return) {
        self.check_skip_limit(node.skip.as_ref(), node.limit.as_ref());
        walk_return(self, node);
    }

    fn visit_with(&mut self, node: &'ast With) {
        self.check_skip_limit(node.skip.as_ref(), node.limit.as_ref());
        for item in &node.items {
            if item.alias.is_none() && !matches!(item.expression, Expression::Variable(_)) {
                self.errors.push(StructuralError::MissingAlias {
                    span: item.expression.span(),
                });
            }
        }
        for item in &node.items {
            self.visit_projection_item(item);
        }
        if let Some(order) = &node.order {
            self.visit_order(order);
        }
        for expr in [&node.skip, &node.limit].into_iter().flatten() {
            self.visit_expression(expr);
        }
        if let Some(predicate) = &node.where_clause {
            self.visit_predicate(predicate);
        }
    }

    fn visit_expression(&mut self, node: &'ast Expression) {
        let outer = self.predicate;
        if let Expression::Pattern(pattern) = node
            && !outer
        {
            self.errors
                .push(StructuralError::PatternExpressionOutsidePredicate { span: pattern.span });
        }
        self.predicate = match node {
            Expression::BinaryOp {
                op: BinaryOperator::And | BinaryOperator::Or | BinaryOperator::Xor,
                ..
            }
            | Expression::UnaryOp {
                op: UnaryOperator::Not,
                ..
            }
            | Expression::Parenthesized { .. } => outer,
            Expression::FunctionCall(call) => {
                matches!(call.name.as_slice(), [name] if name.name.eq_ignore_ascii_case("exists"))
            }
            _ => false,
        };
        walk_expression(self, node);
        self.predicate = outer;
    }

    fn visit_exists_inner(&mut self, node: &'ast ExistsInner) {
        match node {
            ExistsInner::Pattern(pattern, predicate) => {
                self.visit_pattern(pattern);
                if let Some(predicate) = predicate {
                    self.visit_predicate(predicate);
                }
            }
            ExistsInner::Query(query) => self.visit_next_statement(query),
        }
    }

    fn visit_case_expression(&mut self, node: &'ast CaseExpression) {
        // `WHEN` is a predicate only in the searched form (`CASE WHEN p`);
        // in `CASE x WHEN v` it is a value compared with `x`.
        let searched = node.scrutinee.is_none();
        if let Some(scrutinee) = &node.scrutinee {
            self.visit_expression(scrutinee);
        }
        for alternative in &node.alternatives {
            if searched {
                self.visit_predicate(&alternative.when);
            } else {
                self.visit_expression(&alternative.when);
            }
            self.visit_expression(&alternative.then);
        }
        if let Some(default) = &node.default {
            self.visit_expression(default);
        }
    }

    fn visit_list_comprehension(&mut self, node: &'ast ListComprehension) {
        self.visit_expression(&node.collection);
        if let Some(predicate) = &node.filter {
            self.visit_predicate(predicate);
        }
        if let Some(map) = &node.map {
            self.visit_expression(map);
        }
    }

    fn visit_map_comprehension(&mut self, node: &'ast MapComprehension) {
        self.visit_expression(&node.source);
        if let Some(predicate) = &node.filter {
            self.visit_predicate(predicate);
        }
        self.visit_expression(&node.key);
        self.visit_expression(&node.value);
    }

    fn visit_pattern_comprehension(&mut self, node: &'ast PatternComprehension) {
        self.visit_relationships_pattern(&node.pattern);
        if let Some(predicate) = &node.where_clause {
            self.visit_predicate(predicate);
        }
        self.visit_expression(&node.map);
    }

    fn visit_filter_expression(&mut self, node: &'ast FilterExpression) {
        self.visit_expression(&node.collection);
        if let Some(predicate) = &node.predicate {
            self.visit_predicate(predicate);
        }
    }

    fn visit_exists_expression(&mut self, node: &'ast ExistsExpression) {
        self.visit_read_only(|this| walk_exists_expression(this, node));
    }

    fn visit_count_subquery_expression(&mut self, node: &'ast CountSubqueryExpression) {
        self.visit_read_only(|this| walk_count_subquery_expression(this, node));
    }

    fn visit_collect_subquery_expression(&mut self, node: &'ast CollectSubqueryExpression) {
        self.visit_read_only(|this| walk_collect_subquery_expression(this, node));
    }
}

/// The sorted column names of a `UNION` branch, or `None` when they are not
/// known statically (`RETURN *`) or it returns nothing.
fn union_columns(query: &SingleQuery) -> Option<Vec<String>> {
    let ret = query.final_return()?;
    if ret.star {
        return None;
    }
    let mut columns: Vec<String> = ret.items.iter().map(|item| item.column().0).collect();
    columns.sort();
    Some(columns)
}

/// Whether `expr` refers to a variable.
fn references_variable(expr: &Expression) -> bool {
    struct Finder(bool);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_variable(&mut self, _: &'ast crate::ast::names::Variable) {
            self.0 = true;
        }
    }
    let mut finder = Finder(false);
    finder.visit_expression(expr);
    finder.0
}

/// The value of a numeric literal, negated or not.
fn literal_number(expr: &Expression) -> Option<NumberLiteral> {
    match expr {
        Expression::Literal(Literal::Number { value: n, .. }) => Some(n.clone()),
        Expression::Parenthesized {
            expression: inner, ..
        } => literal_number(inner),
        Expression::UnaryOp {
            op: UnaryOperator::Negate,
            operand,
            ..
        } => match literal_number(operand)? {
            NumberLiteral::Integer(n) => Some(NumberLiteral::Integer(n.checked_neg()?)),
            NumberLiteral::Float(f) => Some(NumberLiteral::Float(-f)),
        },
        _ => None,
    }
}

/// Whether a relationship type expression names exactly one type: a static
/// name or a dynamic `$(…)` / `$all(…)` one.
fn is_single_type(types: &LabelExpression) -> bool {
    match types {
        // `$(…)` and `$all(…)` name one type at runtime; Neo4j rejects `$any(…)`.
        LabelExpression::Static(_)
        | LabelExpression::Dynamic {
            quantifier: None | Some(DynamicQuantifier::All),
            ..
        } => true,
        LabelExpression::Group { inner, .. } => is_single_type(inner),
        _ => false,
    }
}

/// Whether the path count of a selector, if it has one, is positive.
/// The parser already rejects a count above `i64::MAX`.
fn has_valid_path_count(kind: &PathSelectorKind) -> bool {
    let count = match kind {
        PathSelectorKind::Any { count } | PathSelectorKind::ShortestGroups { count } => {
            count.as_ref()
        }
        PathSelectorKind::Shortest { count } => Some(count),
        _ => None,
    };
    // A parameter is checked when the query runs.
    match count {
        Some(SelectorCount::Literal(k)) => *k >= 1,
        Some(SelectorCount::Parameter(_)) | None => true,
    }
}

/// The subpath variables of `part` (`p` in `(p = (a)--+(b))`) that Neo4j
/// does not support: all of them, except one on parentheses that hold the
/// whole path under a selector other than `ALL` (`SHORTEST 1 (p = …)`).
fn unsupported_subpath_variables(part: &PatternPart) -> Vec<&crate::ast::names::Variable> {
    let mut variables = subpath_variables(&part.anonymous.element);
    let root_allowed = matches!(
        part.anonymous.element,
        PatternElement::Parenthesized {
            variable: Some(_),
            ..
        }
    ) && part
        .selector
        .as_ref()
        .is_some_and(|s| selects_some_paths(&s.kind));
    if root_allowed {
        variables.remove(0);
    }

    variables
}

/// Why `element` cannot be the pattern of `shortestPath(…)` or
/// `allShortestPaths(…)`, or `None` when it can: it must hold a single
/// relationship, not quantified, with a minimum length of 0 or 1.
fn shortest_function_error(element: &PatternElement) -> Option<&'static str> {
    if has_quantifier(element) {
        return Some(
            "shortestPath(…) and allShortestPaths(…) cannot contain a quantified path pattern",
        );
    }

    let [relationship] = relationships(element)[..] else {
        return Some(
            "shortestPath(…) and allShortestPaths(…) need a pattern with a single relationship",
        );
    };
    let min = relationship
        .detail
        .as_ref()
        .and_then(|d| d.range.as_ref())
        .and_then(|r| r.start);
    if min.is_some_and(|m| m > 1) {
        return Some("shortestPath(…) and allShortestPaths(…) need a minimum length of 0 or 1");
    }

    None
}

/// Whether `element` holds a quantifier or a variable-length relationship
/// without an upper bound (`+`, `{1,}`, `*`, `*2..`).
fn has_unbounded_quantifier(element: &PatternElement) -> bool {
    match element {
        PatternElement::Path { chains, .. } => chains.iter().any(|c| {
            let rel = &c.relationship;
            let open_range = rel
                .detail
                .as_ref()
                .and_then(|d| d.range.as_ref())
                .is_some_and(|r| r.end.is_none());
            open_range || rel.quantifier.as_ref().is_some_and(|q| q.end.is_none())
        }),
        PatternElement::Parenthesized { element, .. } => has_unbounded_quantifier(element),
        PatternElement::Quantified {
            element,
            quantifier,
            ..
        } => quantifier.end.is_none() || has_unbounded_quantifier(element),
        PatternElement::Sequence(elements) => elements.iter().any(has_unbounded_quantifier),
    }
}

/// Whether `element` holds a quantified path pattern or a quantified
/// relationship (`-->+`).
fn has_quantifier(element: &PatternElement) -> bool {
    match element {
        PatternElement::Path { chains, .. } => {
            chains.iter().any(|c| c.relationship.quantifier.is_some())
        }
        PatternElement::Parenthesized { element, .. } => has_quantifier(element),
        PatternElement::Quantified { .. } => true,
        PatternElement::Sequence(elements) => elements.iter().any(has_quantifier),
    }
}

/// Whether a selector keeps only some of the matching paths, so a subpath
/// variable may name the path: `ANY`, `SHORTEST` and their forms, but not
/// `ALL`, a bare path mode, or the `shortestPath(…)` functions.
fn selects_some_paths(kind: &PathSelectorKind) -> bool {
    matches!(
        kind,
        PathSelectorKind::Any { .. }
            | PathSelectorKind::AnyShortest
            | PathSelectorKind::AllShortest
            | PathSelectorKind::Shortest { .. }
            | PathSelectorKind::ShortestGroups { .. }
    )
}

/// The subpath variables of `element` and its nested elements, outermost
/// first.
fn subpath_variables(element: &PatternElement) -> Vec<&crate::ast::names::Variable> {
    match element {
        PatternElement::Path { .. } => Vec::new(),
        PatternElement::Parenthesized {
            variable,
            element: inner,
            ..
        } => variable.iter().chain(subpath_variables(inner)).collect(),
        PatternElement::Quantified { element: inner, .. } => subpath_variables(inner),
        PatternElement::Sequence(elements) => elements.iter().flat_map(subpath_variables).collect(),
    }
}

/// Whether `element` is a quantified path pattern. A parenthesized path
/// around one is not: Neo4j does not juxtapose `(((a)-->(b))+ WHERE …)`.
fn is_quantified(element: &PatternElement) -> bool {
    matches!(element, PatternElement::Quantified { .. })
}

/// The span of the start of `element`: its first node, or the whole
/// quantified pattern.
fn element_start(element: &PatternElement) -> Span {
    match element {
        PatternElement::Path { start, .. } => start.span,
        PatternElement::Quantified { span, .. } => *span,
        PatternElement::Parenthesized { element: inner, .. } => element_start(inner),
        PatternElement::Sequence(elements) => {
            elements.first().map_or(Span::new(0, 0), element_start)
        }
    }
}

/// The spans of the quantified path patterns of `element`. Quantified
/// relationships are not included: `check_created` reports them as
/// variable-length relationships.
fn quantified_spans(element: &PatternElement) -> Vec<Span> {
    match element {
        PatternElement::Path { .. } => Vec::new(),
        PatternElement::Quantified { span, .. } => vec![*span],
        PatternElement::Parenthesized { element: inner, .. } => quantified_spans(inner),
        PatternElement::Sequence(elements) => elements.iter().flat_map(quantified_spans).collect(),
    }
}

/// The inline `WHERE` predicates of the node and relationship patterns of
/// `element`, in source order.
fn inline_predicates(element: &PatternElement) -> Vec<&Expression> {
    match element {
        PatternElement::Path { start, chains } => {
            let rels = chains.iter().map(|c| {
                c.relationship
                    .detail
                    .as_ref()
                    .and_then(|d| d.where_clause.as_deref())
            });
            let nodes = chains.iter().map(|c| c.node.where_clause.as_deref());
            std::iter::once(start.where_clause.as_deref())
                .chain(rels.zip(nodes).flat_map(|(r, n)| [r, n]))
                .flatten()
                .collect()
        }
        // The `WHERE` of a parenthesized path counts too: `CREATE` and
        // `MERGE` cannot use one.
        PatternElement::Parenthesized {
            element: inner,
            where_clause,
            ..
        } => where_clause
            .as_deref()
            .into_iter()
            .chain(inline_predicates(inner))
            .collect(),
        PatternElement::Quantified { element, .. } => inline_predicates(element),
        PatternElement::Sequence(elements) => elements.iter().flat_map(inline_predicates).collect(),
    }
}

/// The relationship patterns of `element`, in source order.
fn relationships(element: &PatternElement) -> Vec<&RelationshipPattern> {
    match element {
        PatternElement::Path { chains, .. } => chains.iter().map(|c| &c.relationship).collect(),
        PatternElement::Parenthesized { element: inner, .. } => relationships(inner),
        PatternElement::Quantified { element, .. } => relationships(element),
        PatternElement::Sequence(elements) => elements.iter().flat_map(relationships).collect(),
    }
}
