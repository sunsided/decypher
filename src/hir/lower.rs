//! AST → HIR lowering pass.
//!
//! This module is internal to the `hir` subsystem. It walks the parsed
//! [`crate::ast::query::Query`] AST top-down, resolves variable references
//! into arena [`BindingId`]s, normalises graph patterns into flat
//! [`GraphPattern`] lists, and emits a sequence of [`Operation`]s grouped
//! into [`QueryPart`]s.
//!
//! The public entry point is [`lower`].

use std::collections::HashMap;
use std::num::NonZeroU64;

use crate::ast::ToCypher;
use crate::ast::clause::{
    Create, Delete, Foreach, ForeachUpdate, GroupBy, Hint, LoadCsv, Match, Merge, Order, Remove,
    RemoveItem, Return, Set, SetItem, SetOperator, Unwind, With,
};
use crate::ast::expr::{
    BinaryOperator, CaseExpression, ComparisonOperator, ExistsInner, Expression, FilterExpression,
    FunctionInvocation, InterpolatedPart, ListComprehension, Literal, MapComprehension,
    MapProjectionItem, NumberLiteral, PatternComprehension, ReduceExpression, TrimSpec,
    UnaryOperator,
};
use crate::ast::names::Variable;
use crate::ast::pattern::{
    LabelExpression, NodePattern, Pattern, PatternElement, Properties, Quantifier,
    RelationshipDirection, RelationshipPattern,
};
use crate::ast::procedure::{InQueryCall, ProcedureInvocation, YieldSpec};
use crate::ast::query::{
    CallSubquery, DisjointBy, LocalDefinition, LocalFunction, LocalFunctionBody, MultiPartQuery,
    NextStatement, OnErrorBehavior, Query, QueryBody, QueryClause, ReadingClause, RegularQuery,
    SinglePartBody, SinglePartQuery, SingleQuery, SingleQueryKind, SubqueryScope, UpdatingClause,
};
use crate::ast::schema::{Show, ShowYieldSpec};
use crate::ast::visit::Visit;
use crate::error::{Diagnostics, Span};

use super::arena::{BindingId, ExprId, FunctionId, Id, LabelId, PropertyKeyId, RelTypeId, ScopeId};
use super::binding::{Binding, BindingKind, Scope};
use super::config::LowerConfig;
use super::expr::{
    BinaryOp, CaseAlternative as HirCaseAlternative, CaseExpr as HirCaseExpr, CollectSubquery,
    CollectionQuantifier, ComparisonOperator as HirComparisonOperator, CountSubquery,
    ExistsSubquery, ExprKind, HirExpr, InterpolatedPart as HirInterpolatedPart,
    ListComprehension as HirListComprehension, Literal as HirLiteral,
    MapProjectionItem as HirMapProjectionItem, PatternComprehension as HirPatternComprehension,
    UnaryOp,
};
use super::ops::{
    AggregateItem, AggregateOp, CallProcedureOp, CallSubqueryOp, CreateOp, DeleteOp,
    DisjointBy as HirDisjointBy, FilterOp, ForeachOp, InTransactions as HirInTransactions, LimitOp,
    LoadCsvOp, MatchMode, MatchOp, MergeOp, OnErrorBehavior as HirOnErrorBehavior, Operation,
    ProcedureYield, ProjectOp, ProjectionItem, RemoveItem as HirRemoveItem, RemoveOp, ReturnOp,
    SetItem as HirSetItem, SetOp, ShowOp, SkipOp, SortDirection, SortItem, SortOp, UnionOp,
    UnwindOp,
};
use super::pattern::{
    GraphPattern, GroupVariable, LabelExpr as HirLabelExpr, NodeIndex,
    NodePattern as HirNodePattern, PathCount as HirPathCount, PathMode as HirPathMode, PathPattern,
    PathSelector as HirPathSelector, QuantifiedIndex, QuantifiedPattern, RelIndex,
    RelationshipDirection as HirRelationshipDirection, RelationshipLength,
    RelationshipPattern as HirRelationshipPattern,
};
use super::{HirArenas, HirDiagnostic, HirQuery, QueryPart};

/// Lower an AST [`Query`] into a scope-resolved, normalised [`HirQuery`].
///
/// Returns `Ok(HirQuery)` when there are no fatal semantic errors; otherwise
/// returns `Err(Diagnostics)` containing all errors collected during lowering.
///
/// # Errors
///
/// Returns [`crate::error::Diagnostics`] on scope resolution or pattern
/// normalisation failures.
pub fn lower(query: &Query, config: &LowerConfig) -> Result<HirQuery, Diagnostics> {
    let mut ctx = LoweringContext::new(config);
    let mut parts = Vec::new();

    let is_aggregate = |fc: &FunctionInvocation| config.catalog.is_aggregate_call(fc);
    for (function, span) in crate::sema::misplaced_aggregates(query, &is_aggregate) {
        ctx.diagnostics
            .push(HirDiagnostic::AggregateNotAllowed { function, span });
    }
    ctx.diagnostics.extend(
        crate::sema::structural_errors(query, &config.catalog)
            .into_iter()
            .map(HirDiagnostic::from),
    );

    // The options before a statement (`EXPLAIN`, `PROFILE`, `CYPHER …`) are
    // ignored: they change how Neo4j runs it, not what it reads or writes,
    // so `EXPLAIN … DELETE` still lowers as a write.
    for stmt in &query.statements {
        let stmt_parts = ctx.lower_query_body(&stmt.body);
        parts.extend(stmt_parts);
    }

    let arenas = ctx.arenas;
    let diagnostics = ctx.diagnostics;

    if diagnostics.is_empty() {
        Ok(HirQuery {
            arenas,
            parts,
            diagnostics: Vec::new(),
        })
    } else {
        Err(Diagnostics {
            errors: diagnostics
                .into_iter()
                .map(|d| d.into_error(None))
                .collect(),
        })
    }
}

/// Whether a `WHEN` operand of a simple `CASE` tests the `CASE` operand
/// (`WHEN > 0`), i.e. contains an [`Expression::CaseOperand`] outside of
/// nested `CASE` expressions, whose operands are their own.
fn tests_case_operand(when: &Expression) -> bool {
    use crate::ast::visit::walk_expression;

    struct Finder(bool);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_expression(&mut self, node: &'ast Expression) {
            match node {
                _ if self.0 => {}
                Expression::CaseOperand { .. } => self.0 = true,
                Expression::Case(_) => {}
                _ => walk_expression(self, node),
            }
        }
    }

    let mut finder = Finder(false);
    finder.visit_expression(when);
    finder.0
}

/// Mutable lowering context threaded through the entire lowering pass.
///
/// Holds the growing [`HirArenas`], the list of emitted diagnostics, the
/// scope stack, and the buffer of operations being built for the current
/// query part.
struct LoweringContext<'cfg> {
    arenas: HirArenas,
    diagnostics: Vec<HirDiagnostic>,
    scope_stack: LoweringScopeStack,
    current_part_ops: Vec<Operation>,
    config: &'cfg LowerConfig,
    /// While lowering the `ORDER BY` of a `DISTINCT` or aggregating
    /// projection: each item's printed expression and its column.
    projected_columns: Vec<(String, BindingId)>,
    /// From an aggregating projection until its `ORDER BY` is lowered: the
    /// printed aggregate calls of the `ORDER BY` that are no item, and the
    /// hidden bindings the `Aggregate` operation computes them into.
    sort_aggregates: Vec<(String, BindingId)>,
    /// The operands of the simple `CASE` expressions being lowered, innermost
    /// last: an extended `WHEN` (`WHEN > 0`) tests the last one.
    case_operands: Vec<Expression>,
    /// The names bound by the comprehensions, quantifiers and reductions
    /// whose bodies are being lowered, innermost last.
    local_names: Vec<String>,
    /// Bindings of `p = …` path variables, which no node or relationship
    /// of a pattern may reuse.
    path_variables: Vec<BindingId>,
    /// Whether the pattern being lowered belongs to `CREATE` or `MERGE`.
    creating: bool,
    /// While lowering the body of a `FOREACH`: its variable, the one bound
    /// name a `CREATE` / `MERGE` there may not re-create (#242).
    foreach_variable: Option<BindingId>,
    /// Whether a `NEXT` follows the query being lowered, so that its final
    /// `RETURN` feeds the next query like a `WITH`.
    feeds_next: bool,
    /// While entering the body of a `CALL { … }` without a scope clause: the
    /// variables each `UNION` branch of its first query imports with its
    /// importing `WITH`, `None` for everything (`WITH *`).
    branch_imports: Option<Vec<Option<Vec<Variable>>>>,
    /// The variables this subquery took from its enclosing query, which a
    /// `LOAD CSV` row may not replace.
    outer_names: Vec<String>,
}

/// Tracks variable bindings in a stack of scope frames during lowering.
struct LoweringScopeStack {
    /// The arena IDs of the currently active scopes, innermost last.
    scopes: Vec<ScopeId>,
    /// Per-scope name→BindingId maps, parallel to `scopes`.
    bindings_by_name: Vec<HashMap<String, BindingId>>,
    /// Index of the outermost visible frame. A `WITH` hides every frame
    /// below the one holding its projected columns.
    barrier: usize,
}

/// The extent of a [`LoweringScopeStack`], restored when leaving a query.
#[derive(Clone, Copy)]
struct ScopeMark {
    depth: usize,
    barrier: usize,
}

impl LoweringScopeStack {
    /// Create an empty scope stack.
    fn new() -> Self {
        Self {
            scopes: Vec::new(),
            bindings_by_name: Vec::new(),
            barrier: 0,
        }
    }

    /// The current extent of the stack, for [`Self::reset`].
    fn mark(&self) -> ScopeMark {
        ScopeMark {
            depth: self.scopes.len(),
            barrier: self.barrier,
        }
    }

    /// Drops every frame pushed since `mark` and restores its visibility.
    fn reset(&mut self, mark: ScopeMark) {
        self.scopes.truncate(mark.depth);
        self.bindings_by_name.truncate(mark.depth);
        self.barrier = mark.barrier;
    }

    /// Pushes the existing `scope` as the innermost frame and hides every
    /// frame below it, as the columns of a `WITH` do.
    fn enter(&mut self, arenas: &HirArenas, scope: ScopeId) {
        let names = arenas
            .scopes
            .get(scope)
            .bindings
            .iter()
            .map(|&id| (arenas.bindings.get(id).name.clone(), id))
            .collect();
        self.scopes.push(scope);
        self.bindings_by_name.push(names);
        self.hide_outer();
    }

    /// Hides every frame below the innermost one.
    fn hide_outer(&mut self) {
        self.barrier = self.scopes.len().saturating_sub(1);
    }

    /// Allocate a new scope in the arena and push it onto the stack.
    ///
    /// Returns the ID of the newly created scope.
    fn push_scope(&mut self, arenas: &mut HirArenas) -> ScopeId {
        let parent = self.scopes.last().copied();
        let scope = Scope {
            parent,
            bindings: Vec::new(),
        };
        let scope_id = arenas.scopes.alloc(scope);
        self.scopes.push(scope_id);
        self.bindings_by_name.push(HashMap::new());
        scope_id
    }

    /// Pop the innermost scope frame without deallocating its arena entry.
    fn pop_scope(&mut self) {
        self.scopes.pop();
        self.bindings_by_name.pop();
        self.barrier = self.barrier.min(self.scopes.len().saturating_sub(1));
    }

    /// Makes the existing binding `id` visible as `name` in the innermost
    /// scope, as `WITH *` does for every column it passes through.
    fn import(&mut self, arenas: &mut HirArenas, name: &str, id: BindingId) {
        let scope_id = *self.scopes.last().unwrap();
        arenas.scopes.get_mut(scope_id).bindings.push(id);
        self.bindings_by_name
            .last_mut()
            .unwrap()
            .insert(name.to_string(), id);
    }

    /// Bind `name` in the current innermost scope.
    ///
    /// Allocates a new [`Binding`] in the arena, registers it in the scope,
    /// and returns its [`BindingId`]. If the same name is already present in
    /// the current scope the existing entry is silently overwritten. Callers
    /// that need to detect duplicate bindings (e.g. the semantic-analysis
    /// pass) must check for conflicts before calling this method.
    fn bind(
        &mut self,
        arenas: &mut HirArenas,
        name: &str,
        kind: BindingKind,
        span: Span,
    ) -> BindingId {
        let id = arenas.bindings.alloc(Binding {
            id: Id(usize::MAX), // temporary, updated below
            name: name.to_string(),
            kind,
            introduced_at: span,
        });
        // Update id inside the binding itself
        arenas.bindings.get_mut(id).id = id;

        let scope_id = *self.scopes.last().unwrap();
        arenas.scopes.get_mut(scope_id).bindings.push(id);

        let map = self.bindings_by_name.last_mut().unwrap();
        if let Some(&existing) = map.get(name) {
            let _first_span = arenas.bindings.get(existing).introduced_at;
            arenas.bindings.get_mut(id).id = id;
        }
        map.insert(name.to_string(), id);
        id
    }

    /// Resolve `name` by searching from the innermost to the outermost scope.
    ///
    /// Returns `None` if the name is not bound in any visible scope.
    fn resolve(&self, name: &str) -> Option<BindingId> {
        self.visible_frames()
            .rev()
            .find_map(|map| map.get(name).copied())
    }

    /// Whether the innermost frame binds `name`.
    fn binds_innermost(&self, name: &str) -> bool {
        self.bindings_by_name
            .last()
            .is_some_and(|frame| frame.contains_key(name))
    }

    /// The frames not hidden by a `WITH`, outermost first.
    fn visible_frames(&self) -> impl DoubleEndedIterator<Item = &HashMap<String, BindingId>> {
        self.bindings_by_name.iter().skip(self.barrier)
    }

    /// Every visible variable, sorted by name; the innermost binding wins for
    /// shadowed names.
    fn visible(&self) -> Vec<(String, BindingId)> {
        let mut visible: HashMap<&str, BindingId> = HashMap::new();
        for frame in self.visible_frames() {
            for (name, &id) in frame {
                visible.insert(name, id);
            }
        }
        let mut visible: Vec<(String, BindingId)> = visible
            .into_iter()
            .map(|(name, id)| (name.to_string(), id))
            .collect();
        visible.sort_by(|a, b| a.0.cmp(&b.0));
        visible
    }
}

impl<'cfg> LoweringContext<'cfg> {
    /// Create a fresh lowering context with empty arenas and scope stack.
    fn new(config: &'cfg LowerConfig) -> Self {
        Self {
            arenas: HirArenas::new(),
            diagnostics: Vec::new(),
            scope_stack: LoweringScopeStack::new(),
            current_part_ops: Vec::new(),
            config,
            projected_columns: Vec::new(),
            sort_aggregates: Vec::new(),
            case_operands: Vec::new(),
            local_names: Vec::new(),
            path_variables: Vec::new(),
            creating: false,
            foreach_variable: None,
            feeds_next: false,
            branch_imports: None,
            outer_names: Vec::new(),
        }
    }

    /// Lower a single [`QueryBody`] statement into zero or more [`QueryPart`]s.
    fn lower_query_body(&mut self, stmt: &QueryBody) -> Vec<QueryPart> {
        let mut parts = Vec::new();
        match stmt {
            QueryBody::SingleQuery(sq) => {
                parts.extend(self.lower_single_query(sq));
            }
            QueryBody::Composite(ns) => {
                parts.extend(self.lower_next_statement(ns));
            }
            QueryBody::Standalone(call) => {
                let scope = self.scope_stack.push_scope(&mut self.arenas);
                self.lower_standalone_call(call);
                let out_scope = self.scope_stack.push_scope(&mut self.arenas);
                parts.push(QueryPart {
                    input_scope: scope,
                    operations: std::mem::take(&mut self.current_part_ops),
                    output_scope: out_scope,
                });
                self.scope_stack.pop_scope();
                self.scope_stack.pop_scope();
            }
            QueryBody::Show(show) => parts.push(self.lower_standalone_show(show)),
            QueryBody::SchemaCommand(_) | QueryBody::Use(_) => {
                // Unsupported for now
            }
        }
        parts
    }

    /// Lowers queries joined by `NEXT`. Each query after the first starts
    /// from the output scope of the one before, as the next part of a query
    /// starts from a `WITH`: the columns of its final `RETURN`, lowered as a
    /// `WITH`, or nothing if it ends without one.
    fn lower_next_statement(&mut self, ns: &NextStatement) -> Vec<QueryPart> {
        for definition in &ns.definitions {
            self.check_local_definition(definition);
        }
        let mark = self.scope_stack.mark();
        // A braced query followed by `NEXT` feeds it with its last query.
        let feeds_next = std::mem::take(&mut self.feeds_next);
        let mut parts: Vec<QueryPart> = Vec::new();
        for (i, query) in ns.parts.iter().enumerate() {
            if let Some(previous) = parts.last() {
                let columns = previous.output_scope;
                self.scope_stack.reset(mark);
                self.scope_stack.enter(&self.arenas, columns);
            }
            self.feeds_next = feeds_next || i + 1 < ns.parts.len();
            parts.extend(self.lower_regular_query(query));
        }
        self.feeds_next = false;
        self.scope_stack.reset(mark);
        parts
    }

    /// Reports a local definition (`DEFINE FUNCTION`, `DEFINE PROCEDURE`) as
    /// unsupported, after lowering its defaults here and its body in a
    /// context of its own, so that their name errors are reported too.
    fn check_local_definition(&mut self, definition: &LocalDefinition) {
        // shortcut: the HIR has no function or procedure definitions, and
        // calls to them would look like calls to unknown built-ins, so the
        // definition is reported rather than lowered; add a definition table
        // (or inline the calls) to lower it.
        let feature = match definition {
            LocalDefinition::Function(_) => "local function definitions (DEFINE FUNCTION)",
            LocalDefinition::Procedure(_) => "local procedure definitions (DEFINE PROCEDURE)",
        };
        self.diagnostics.push(HirDiagnostic::UnsupportedFeature {
            feature: feature.to_string(),
            span: definition.span(),
        });
        // Defaults are evaluated where the definition stands.
        for default in definition
            .parameters()
            .iter()
            .filter_map(|p| p.default.as_ref())
        {
            self.lower_expr(default);
        }
        // The body sees only its parameters.
        let mut inner = LoweringContext::new(self.config);
        inner.scope_stack.push_scope(&mut inner.arenas);
        for parameter in definition.parameters() {
            let name = &parameter.name.name;
            inner.bind_new(&name.name, BindingKind::Value, name.span);
        }
        match definition {
            LocalDefinition::Function(LocalFunction {
                body: LocalFunctionBody::Expression(e),
                ..
            }) => {
                inner.lower_expr(e);
            }
            _ => {
                if let Some(body) = definition.query_body() {
                    inner.lower_next_statement(body);
                }
            }
        }
        self.diagnostics.extend(inner.diagnostics);
    }

    fn lower_regular_query(&mut self, rq: &RegularQuery) -> Vec<QueryPart> {
        let branch_imports = self.branch_imports.take();
        let union = match rq {
            RegularQuery::Union(union) => union,
            RegularQuery::When(when) => {
                // shortcut: the HIR has no conditional operation, so WHEN is
                // reported rather than lowered; add one to lower it.
                self.diagnostics.push(HirDiagnostic::UnsupportedFeature {
                    feature: "conditional queries (WHEN … THEN … ELSE)".to_string(),
                    span: when.span,
                });
                return vec![self.columns_part(rq, Vec::new())];
            }
        };
        if union.unions.is_empty() {
            return self.lower_single_query(&union.single_query);
        }
        // Each branch is a query of its own over the scope the union starts
        // from, so it gets its own arenas like a subquery. In the body of
        // `CALL { … }`, a branch sees only what it imports.
        let branches = rq
            .branches()
            .into_iter()
            .enumerate()
            .map(|(i, branch)| {
                let only = branch_imports
                    .as_ref()
                    .and_then(|imports| imports.get(i).map_or(Some(&[][..]), Option::as_deref));
                let (mut inner, _) = self.subquery_context(only);
                // A branch is part of this query, not a subquery of it.
                inner.outer_names.clone_from(&self.outer_names);
                let parts = inner.lower_single_query(branch);
                self.finish_subquery(inner, parts)
            })
            .collect();
        let operation = Operation::Union(UnionOp {
            branches,
            // Mixing `UNION` and `UNION ALL` is reported by the structural
            // checks; the first one decides.
            distinct: !union.unions[0].all,
        });
        vec![self.columns_part(rq, vec![operation])]
    }

    /// A part running `operations` whose output scope binds the columns `rq`
    /// returns, for a query whose branches are lowered on their own (or not
    /// at all), so that a following `NEXT` sees them.
    fn columns_part(&mut self, rq: &RegularQuery, operations: Vec<Operation>) -> QueryPart {
        // shortcut: `RETURN *` is not expanded here (sema expands it), so a
        // `NEXT` after a `UNION` or `WHEN` of `RETURN *` sees no columns;
        // expand it from the branches' scopes if that matters.
        let input_scope = self.scope_stack.push_scope(&mut self.arenas);
        let output_scope = self.scope_stack.push_scope(&mut self.arenas);
        for (name, span) in rq.returned_columns() {
            self.scope_stack
                .bind(&mut self.arenas, &name, BindingKind::Value, span);
        }
        self.scope_stack.pop_scope();
        self.scope_stack.pop_scope();
        QueryPart {
            input_scope,
            operations,
            output_scope,
        }
    }

    fn lower_single_query(&mut self, sq: &SingleQuery) -> Vec<QueryPart> {
        match &sq.kind {
            SingleQueryKind::SinglePart(sp) => {
                self.lower_single_part_query(sp, sq.has_unmodelled_columns())
            }
            SingleQueryKind::MultiPart(mp) => self.lower_multi_part_query(mp),
            SingleQueryKind::Block(block) => self.lower_next_statement(block),
        }
    }

    fn lower_single_part_query(
        &mut self,
        sp: &SinglePartQuery,
        unmodelled_columns: bool,
    ) -> Vec<QueryPart> {
        let mark = self.scope_stack.mark();
        let in_scope = self.scope_stack.push_scope(&mut self.arenas);

        self.lower_query_clauses(&sp.clauses);
        // shortcut: the columns of a lone `SHOW` with `YIELD *` or without
        // `YIELD` are not modelled, so its `RETURN` is not lowered (see
        // `lower_show`).
        let out_scope = if unmodelled_columns {
            self.scope_stack.push_scope(&mut self.arenas)
        } else {
            self.lower_single_part_body(&sp.body)
        };

        let part = QueryPart {
            input_scope: in_scope,
            operations: std::mem::take(&mut self.current_part_ops),
            output_scope: out_scope,
        };
        self.scope_stack.reset(mark);
        vec![part]
    }

    fn lower_multi_part_query(&mut self, mp: &MultiPartQuery) -> Vec<QueryPart> {
        let mark = self.scope_stack.mark();
        let mut parts = Vec::new();
        let mut in_scope = self.scope_stack.push_scope(&mut self.arenas);

        for part in &mp.parts {
            self.lower_query_clauses(&part.clauses);
            // The next part sees only the columns of the WITH.
            let out_scope = self.lower_with(&part.with);
            parts.push(QueryPart {
                input_scope: in_scope,
                operations: std::mem::take(&mut self.current_part_ops),
                output_scope: out_scope,
            });
            in_scope = out_scope;
        }

        self.lower_query_clauses(&mp.final_part.clauses);
        let out_scope = self.lower_single_part_body(&mp.final_part.body);
        parts.push(QueryPart {
            input_scope: in_scope,
            operations: std::mem::take(&mut self.current_part_ops),
            output_scope: out_scope,
        });
        self.scope_stack.reset(mark);

        parts
    }

    /// Lowers the reading and updating clauses of a query part, in order.
    fn lower_query_clauses(&mut self, clauses: &[QueryClause]) {
        for clause in clauses {
            match clause {
                QueryClause::Reading(rc) => self.lower_reading_clause(rc),
                QueryClause::Updating(uc) => self.lower_updating_clause(uc),
                // Metadata for tools; it does not change what the query does.
                QueryClause::Annotation(_) => {}
            }
        }
    }

    /// Lowers the `RETURN` ending a query, if any, returning the scope of
    /// its result columns.
    fn lower_single_part_body(&mut self, body: &SinglePartBody) -> ScopeId {
        let feeds_next = std::mem::take(&mut self.feeds_next);
        let ret = match body {
            SinglePartBody::Return(ret) => Some(ret),
            SinglePartBody::Finish(_) | SinglePartBody::None => None,
        };
        match ret {
            // `RETURN … NEXT` passes its columns on like a `WITH`.
            Some(ret) if feeds_next => self.lower_with(&With {
                group_by: ret.group_by.clone(),
                distinct: ret.distinct,
                star: ret.star,
                let_clause: false,
                items: ret.items.clone(),
                order: ret.order.clone(),
                skip: ret.skip.clone(),
                limit: ret.limit.clone(),
                where_clause: None,
                span: ret.span,
            }),
            Some(ret) => self.lower_return(ret),
            None => {
                self.current_part_ops.push(Operation::Finish);
                self.scope_stack.push_scope(&mut self.arenas)
            }
        }
    }

    fn lower_reading_clause(&mut self, rc: &ReadingClause) {
        match rc {
            ReadingClause::Match(m) => self.lower_match(m),
            ReadingClause::Unwind(u) => self.lower_unwind(u),
            ReadingClause::InQueryCall(i) => self.lower_in_query_call(i),
            ReadingClause::CallSubquery(c) => self.lower_call_subquery(c),
            ReadingClause::LoadCsv(l) => self.lower_load_csv(l),
            ReadingClause::Show(sh) => {
                self.lower_show(sh);
            }
        }
    }

    fn lower_updating_clause(&mut self, uc: &UpdatingClause) {
        match uc {
            UpdatingClause::Create(c) => self.lower_create(c),
            UpdatingClause::Merge(m) => self.lower_merge(m),
            UpdatingClause::Delete(d) => self.lower_delete(d),
            UpdatingClause::Set(s) => self.lower_set(s),
            UpdatingClause::Remove(r) => self.lower_remove(r),
            UpdatingClause::Foreach(f) => self.lower_foreach(f),
        }
    }

    /// The selector of a pattern part. A count of 0 is reported by the
    /// structural checks, so the query fails; it lowers to 1 here only to
    /// give the lowering a value.
    fn lower_path_selector(
        &mut self,
        selector: Option<&crate::ast::pattern::PathSelector>,
    ) -> HirPathSelector {
        use crate::ast::pattern::{PathSelectorKind as K, SelectorCount};

        let one = HirPathCount::Fixed(NonZeroU64::MIN);
        let mut count = |k: Option<&SelectorCount>| match k {
            None => one,
            Some(SelectorCount::Literal(k)) => u64::try_from(*k)
                .ok()
                .and_then(NonZeroU64::new)
                .map_or(one, HirPathCount::Fixed),
            Some(SelectorCount::Parameter(p)) => {
                HirPathCount::Parameter(self.arenas.parameters.intern(&p.name.name, Id))
            }
        };
        match selector.map(|s| &s.kind) {
            None | Some(K::All | K::Unspecified) => HirPathSelector::All,
            Some(K::Any { count: k }) => HirPathSelector::Any(count(k.as_ref())),
            Some(K::ShortestPathFunction | K::AnyShortest) => HirPathSelector::Shortest(one),
            Some(K::Shortest { count: k }) => HirPathSelector::Shortest(count(Some(k))),
            Some(K::AllShortestPathsFunction | K::AllShortest) => {
                HirPathSelector::ShortestGroups(one)
            }
            Some(K::ShortestGroups { count: k }) => {
                HirPathSelector::ShortestGroups(count(k.as_ref()))
            }
        }
    }

    fn lower_match(&mut self, m: &Match) {
        let mode = match m.mode {
            Some(crate::ast::pattern::MatchMode::RepeatableElements) => {
                MatchMode::RepeatableElements
            }
            Some(crate::ast::pattern::MatchMode::DifferentRelationships) | None => {
                MatchMode::DifferentRelationships
            }
        };
        // `SEARCH` (Cypher 25) restricts a variable to an index's hits,
        // which the HIR has no operation for.
        if let Some(search) = &m.search {
            self.diagnostics.push(HirDiagnostic::UnsupportedFeature {
                feature: "SEARCH".to_owned(),
                span: search.span,
            });
        }
        let mut pattern = self.lower_pattern(&m.pattern);
        // A planner hint does not change the result, so it is not lowered,
        // but the variables it names must exist.
        for hint in &m.hints {
            let variables: Vec<&Variable> = match hint {
                Hint::Index { variable, .. } | Hint::Scan { variable, .. } => vec![variable],
                Hint::Join { variables } => variables.iter().collect(),
                Hint::Expand { steps } => steps
                    .iter()
                    .flat_map(|s| [&s.from, &s.to, &s.via])
                    .flatten()
                    .collect(),
            };
            for v in variables {
                if self.scope_stack.resolve(&v.name.name).is_none() {
                    self.diagnostics.push(HirDiagnostic::UnknownVariable {
                        name: v.name.name.clone(),
                        span: v.name.span,
                    });
                }
            }
        }
        // The `WHERE`s of parenthesized groups apply to the whole match,
        // except under a selective path selector: there they filter the
        // matches before the selection, so they stay in the pattern.
        let selective = pattern
            .paths
            .iter()
            .any(|p| p.selector != HirPathSelector::All);
        let mut predicates = if selective {
            Vec::new()
        } else {
            std::mem::take(&mut pattern.predicates)
        };
        if let Some(where_expr) = &m.where_clause {
            predicates.push(self.lower_expr(where_expr));
        }
        let op = if m.optional {
            Operation::OptionalMatch(MatchOp {
                mode,
                pattern,
                predicates,
            })
        } else {
            Operation::Match(MatchOp {
                mode,
                pattern,
                predicates,
            })
        };
        self.current_part_ops.push(op);
    }

    fn lower_unwind(&mut self, u: &Unwind) {
        let expr = self.lower_expr(&u.expression);
        let var = self.bind_new(
            &u.variable.name.name,
            BindingKind::UnwindBound,
            u.variable.name.span,
        );
        self.current_part_ops.push(Operation::Unwind(UnwindOp {
            expression: expr,
            variable: var,
        }));
    }

    fn lower_in_query_call(&mut self, i: &InQueryCall) {
        let proc_op = self.lower_procedure_invocation(&i.call, i.optional);
        self.push_procedure_call(proc_op, i.yield_items.as_ref());
    }

    /// Lowers a standalone `[USE …] SHOW …` statement into one query part,
    /// ending in the `RETURN` after its `YIELD`, if any.
    fn lower_standalone_show(&mut self, show: &Show) -> QueryPart {
        let mark = self.scope_stack.mark();
        let input_scope = self.scope_stack.push_scope(&mut self.arenas);
        let output_scope = self.lower_show(show).unwrap_or(input_scope);
        let part = QueryPart {
            input_scope,
            operations: std::mem::take(&mut self.current_part_ops),
            output_scope,
        };
        self.scope_stack.reset(mark);

        part
    }

    /// Lowers a `SHOW … YIELD …` command or clause: binds its yielded
    /// columns, then sorts, pages and filters its rows in the grammar's order
    /// (Neo4j applies a `LIMIT` before the `WHERE` after it), then lowers the
    /// `RETURN` of a standalone command. Returns that `RETURN`'s scope.
    fn lower_show(&mut self, show: &Show) -> Option<ScopeId> {
        // shortcut: the columns of `YIELD *` and of a `SHOW` without `YIELD`
        // depend on the command and are not modelled, so nothing that reads
        // them is lowered; model them per `ShowKind` to lower it.
        let Some(ShowYieldSpec::Items(items)) = &show.yield_items else {
            self.current_part_ops.push(Operation::Show(ShowOp {
                kind: show.kind.clone(),
                yields: Vec::new(),
            }));
            return None;
        };
        let yields = items
            .iter()
            .map(|item| {
                let (name, span) = match &item.alias {
                    Some(alias) => (&alias.name.name, alias.name.span),
                    None => (&item.procedure_field.name, item.procedure_field.span),
                };
                ProcedureYield {
                    field: item.procedure_field.name.clone(),
                    alias: self.bind_new(name, BindingKind::YieldAlias, span),
                }
            })
            .collect();
        self.current_part_ops.push(Operation::Show(ShowOp {
            kind: show.kind.clone(),
            yields,
        }));

        if let Some(order) = &show.order {
            let items = self.lower_sort_items(order);
            self.current_part_ops
                .push(Operation::Sort(SortOp { items }));
        }

        if let Some(skip) = &show.skip {
            let count = self.lower_expr(skip);
            self.current_part_ops
                .push(Operation::Skip(SkipOp { count }));
        }

        if let Some(limit) = &show.limit {
            let count = self.lower_expr(limit);
            self.current_part_ops
                .push(Operation::Limit(LimitOp { count }));
        }

        if let Some(predicate) = &show.where_clause {
            let predicate = self.lower_expr(predicate);
            self.current_part_ops
                .push(Operation::Filter(FilterOp { predicate }));
        }

        let ret = show.return_clause.as_ref()?;
        Some(self.lower_return(&Return {
            group_by: None,
            distinct: ret.distinct,
            star: ret.star,
            items: ret.items.clone(),
            order: ret.order.clone(),
            skip: ret.skip.clone(),
            limit: ret.limit.clone(),
            span: show.span,
        }))
    }

    /// A context for lowering a subquery into its own [`HirQuery`], with
    /// every variable visible here re-bound in its arenas. Returns the outer
    /// IDs of those imported variables alongside.
    fn subquery_context(
        &self,
        only: Option<&[Variable]>,
    ) -> (LoweringContext<'cfg>, Vec<BindingId>) {
        let mut visible = self.scope_stack.visible();
        if let Some(only) = only {
            visible.retain(|(name, _)| only.iter().any(|v| v.name.name == *name));
        }
        let mut inner = LoweringContext::new(self.config);
        inner.scope_stack.push_scope(&mut inner.arenas);
        for (name, id) in &visible {
            let outer = self.arenas.bindings.get(*id);
            let (kind, span) = (outer.kind, outer.introduced_at);
            inner.scope_stack.bind(&mut inner.arenas, name, kind, span);
        }
        inner.outer_names = visible.iter().map(|(name, _)| name.clone()).collect();
        (inner, visible.into_iter().map(|(_, id)| id).collect())
    }

    /// Package a subquery lowered by [`Self::subquery_context`]'s context.
    fn finish_subquery(&mut self, inner: LoweringContext<'cfg>, parts: Vec<QueryPart>) -> HirQuery {
        self.diagnostics.extend(inner.diagnostics);
        HirQuery {
            arenas: inner.arenas,
            parts,
            diagnostics: Vec::new(),
        }
    }

    /// Lowers the body of an `EXISTS`, `COUNT` or `COLLECT` subquery.
    ///
    /// The subquery gets its own arenas, but the outer variables visible at
    /// the call site are seeded into its root scope, so correlated references
    /// resolve. Diagnostics from the subquery are reported on the enclosing
    /// query instead of being dropped. Returns the lowered subquery and the
    /// outer bindings visible to it.
    fn lower_subquery(
        &mut self,
        query: &NextStatement,
        only: Option<&[Variable]>,
    ) -> (HirQuery, Vec<BindingId>) {
        let (mut inner, imported) = self.subquery_context(only);
        let parts = inner.lower_next_statement(query);
        (self.finish_subquery(inner, parts), imported)
    }

    fn lower_call_subquery(&mut self, c: &CallSubquery) {
        // `CALL (a, b) { … }` imports only `a` and `b`, `CALL (*) { … }`
        // everything, and `CALL { … }` what the importing `WITH` of each
        // branch imports.
        let branch_imports: Option<Vec<Option<Vec<Variable>>>> =
            c.importing_with_variables().map(|imports| {
                imports
                    .into_iter()
                    .map(|vars| vars.map(|v| v.into_iter().cloned().collect()))
                    .collect()
            });
        // `None` once any branch imports everything with `WITH *`.
        let all_imports: Option<Vec<Variable>> =
            branch_imports
                .iter()
                .flatten()
                .try_fold(Vec::new(), |mut all, vars| {
                    all.extend(vars.iter().flatten().cloned());
                    vars.as_ref().map(|_| all)
                });
        let only = match &c.scope {
            Some(SubqueryScope::Variables(vars)) => Some(vars.as_slice()),
            Some(SubqueryScope::All) => None,
            None => all_imports.as_deref(),
        };
        if let Some(SubqueryScope::Variables(vars)) = &c.scope {
            for var in vars {
                if self.scope_stack.resolve(&var.name.name).is_none() {
                    self.diagnostics.push(HirDiagnostic::UnknownVariable {
                        name: var.name.name.clone(),
                        span: var.name.span,
                    });
                }
            }
        }
        for (reason, span) in c.invalid_importing_withs() {
            self.diagnostics
                .push(HirDiagnostic::InvalidClauseComposition { reason, span });
        }
        let (mut inner, imported) = self.subquery_context(only);
        inner.branch_imports = branch_imports;
        if c.scope.is_none() {
            // Neo4j 2026.x lets `LOAD CSV` replace what an importing `WITH`
            // imports, but not what a scope clause does.
            inner.outer_names.clear();
        }
        let parts = inner.lower_next_statement(&c.query);
        let query = self.finish_subquery(inner, parts);
        // The subquery's returned columns become variables of the outer query.
        let exported = c
            .query
            .returned_columns()
            .into_iter()
            .map(|(name, span)| self.bind_new(&name, BindingKind::Value, span))
            .collect();
        let in_transactions = c.in_transactions.as_ref().map(|it| HirInTransactions {
            concurrency: it
                .concurrency
                .as_ref()
                .map(|n| n.as_ref().map(|e| self.lower_expr(e))),
            of_rows: it.of_rows.as_ref().map(|e| self.lower_expr(e)),
            on_error: match it.on_error {
                Some(OnErrorBehavior::Continue) => HirOnErrorBehavior::Continue,
                Some(OnErrorBehavior::Break) => HirOnErrorBehavior::Break,
                Some(OnErrorBehavior::Fail) => HirOnErrorBehavior::Fail,
                None => HirOnErrorBehavior::Fail,
            },
            retry: it
                .retry
                .as_ref()
                .map(|d| d.as_ref().map(|e| self.lower_expr(e))),
            disjoint_by: it.disjoint_by.as_ref().map(|d| match d {
                DisjointBy::Auto => HirDisjointBy::Auto,
                DisjointBy::None => HirDisjointBy::None,
                DisjointBy::Expressions(exprs) => {
                    HirDisjointBy::Expressions(exprs.iter().map(|e| self.lower_expr(e)).collect())
                }
            }),
            // `REPORT STATUS AS s` binds `s` in the outer query, beside the
            // returned columns.
            report_status: it
                .report_status
                .as_ref()
                .map(|s| self.bind_new(&s.name.name, BindingKind::Value, s.name.span)),
        });
        self.current_part_ops
            .push(Operation::CallSubquery(CallSubqueryOp {
                optional: c.optional,
                imported_bindings: imported,
                exported_bindings: exported,
                query: Box::new(query),
                in_transactions,
            }));
    }

    fn lower_load_csv(&mut self, l: &LoadCsv) {
        let source = self.lower_expr(&l.source);
        let (name, span) = (&l.variable.name.name, l.variable.name.span);
        // Neo4j 2026.x lets the row replace a visible variable of this query,
        // but not one of an enclosing query (#243).
        if let Some(existing) = self.scope_stack.resolve(name)
            && self.outer_names.contains(name)
        {
            self.report_redeclared(name, existing, span);
        }
        let var = self
            .scope_stack
            .bind(&mut self.arenas, name, BindingKind::PatternBound, span);
        self.current_part_ops.push(Operation::LoadCsv(LoadCsvOp {
            source,
            variable: var,
            with_headers: l.with_headers,
            field_terminator: l.field_terminator.as_ref().map(|t| t.value.clone()),
        }));
    }

    fn lower_create(&mut self, c: &Create) {
        let pattern = self.lower_created_pattern(|this| this.lower_pattern(&c.pattern));
        self.current_part_ops
            .push(Operation::Create(CreateOp { pattern }));
    }

    fn lower_merge(&mut self, m: &Merge) {
        let pattern =
            self.lower_created_pattern(|this| this.lower_pattern_part_as_graph(&m.pattern));
        let mut on_create = Vec::new();
        let mut on_match = Vec::new();
        for action in &m.actions {
            let items: Vec<HirSetItem> = action
                .set_items
                .iter()
                .map(|si| self.lower_set_item(si))
                .collect();
            if action.on_match {
                on_match.extend(items);
            } else {
                on_create.extend(items);
            }
        }
        self.current_part_ops.push(Operation::Merge(MergeOp {
            pattern,
            on_create,
            on_match,
        }));
    }

    fn lower_delete(&mut self, d: &Delete) {
        let targets = d.targets.iter().map(|t| self.lower_expr(t)).collect();
        self.current_part_ops.push(Operation::Delete(DeleteOp {
            detach: d.detach,
            targets,
        }));
    }

    fn lower_set(&mut self, s: &Set) {
        let items: Vec<HirSetItem> = s.items.iter().map(|si| self.lower_set_item(si)).collect();
        self.current_part_ops.push(Operation::Set(SetOp { items }));
    }

    fn lower_set_item(&mut self, si: &SetItem) -> HirSetItem {
        match si {
            SetItem::DynamicProperty {
                property,
                key,
                value,
                operator,
            } => {
                self.report_property_merge(*operator, property);
                let entity = self.lower_expr(property);
                let key_id = self.lower_expr(key);
                let val = self.lower_expr(value);
                HirSetItem::SetDynamicProperty {
                    entity,
                    key: key_id,
                    value: val,
                }
            }
            SetItem::Property {
                property,
                value,
                operator,
            } => {
                self.report_property_merge(*operator, property);
                let target = self.lower_expr(property);
                let val = self.lower_expr(value);
                HirSetItem::SetProperty { target, value: val }
            }
            SetItem::Variable {
                variable,
                value,
                operator,
            } => {
                let target = self.resolve_or_bind_variable(variable);
                let val = self.lower_expr(value);
                match operator {
                    SetOperator::Assign => HirSetItem::SetVariable { target, value: val },
                    SetOperator::Add => HirSetItem::MergeProperties {
                        entity: target,
                        value: val,
                    },
                }
            }
            SetItem::Labels { variable, labels } => {
                let node = self.resolve_or_bind_variable(variable);
                let labels = labels
                    .iter()
                    .map(|l| self.lower_label_expr(l, false))
                    .collect();
                HirSetItem::SetLabels { node, labels }
            }
        }
    }

    /// Reports `+=` on a property (`n.p += {…}`): it merges a map into the
    /// entity of a variable only. The parser rejects it, so only a built AST
    /// gets here.
    fn report_property_merge(&mut self, operator: SetOperator, property: &Expression) {
        if operator == SetOperator::Add {
            self.diagnostics
                .push(HirDiagnostic::InvalidClauseComposition {
                    reason: "`+=` takes a variable, not a property",
                    span: property.span(),
                });
        }
    }

    fn lower_remove(&mut self, r: &Remove) {
        let items = r
            .items
            .iter()
            .map(|ri| self.lower_remove_item(ri))
            .collect();
        self.current_part_ops
            .push(Operation::Remove(RemoveOp { items }));
    }

    fn lower_remove_item(&mut self, ri: &RemoveItem) -> HirRemoveItem {
        match ri {
            RemoveItem::Labels { variable, labels } => {
                let node = self.resolve_or_bind_variable(variable);
                let labels = labels
                    .iter()
                    .map(|l| self.lower_label_expr(l, false))
                    .collect();
                HirRemoveItem::Labels { node, labels }
            }
            RemoveItem::Property(expr) => HirRemoveItem::Property {
                target: self.lower_expr(expr),
            },
            RemoveItem::DynamicProperty { property, key } => HirRemoveItem::DynamicProperty {
                entity: self.lower_expr(property),
                key: self.lower_expr(key),
            },
        }
    }

    /// Lowers a `FOREACH`. Its variable and whatever its updates bind live
    /// in a scope of their own, invisible after the clause; the updates are
    /// lowered like top-level clauses into the `FOREACH`'s own operations.
    /// The variable shadows a visible name of the same name (#242).
    fn lower_foreach(&mut self, f: &Foreach) {
        let list = self.lower_expr(&f.list);
        self.scope_stack.push_scope(&mut self.arenas);
        let var = self.scope_stack.bind(
            &mut self.arenas,
            &f.variable.name.name,
            BindingKind::ForeachVar,
            f.variable.name.span,
        );
        let outer_variable = self.foreach_variable.replace(var);
        let outer_ops = std::mem::take(&mut self.current_part_ops);
        for update in &f.updates {
            match update {
                ForeachUpdate::Create(c) => self.lower_create(c),
                ForeachUpdate::Merge(m) => self.lower_merge(m),
                ForeachUpdate::Delete(d) => self.lower_delete(d),
                ForeachUpdate::Set(s) => self.lower_set(s),
                ForeachUpdate::Remove(r) => self.lower_remove(r),
                ForeachUpdate::Foreach(inner) => self.lower_foreach(inner),
            }
        }
        let operations = std::mem::replace(&mut self.current_part_ops, outer_ops);
        self.foreach_variable = outer_variable;
        self.scope_stack.pop_scope();
        self.current_part_ops.push(Operation::Foreach(ForeachOp {
            variable: var,
            list,
            operations,
        }));
    }

    /// Lowers a `WITH`, returning the scope of its columns.
    ///
    /// The items are evaluated in the incoming scope. Afterwards only the
    /// columns are visible, so the following clauses cannot see variables the
    /// `WITH` did not project. Its own `WHERE` and `ORDER BY` still can (see
    /// [`Self::lower_after_projection`]).
    fn lower_with(&mut self, w: &With) -> ScopeId {
        self.check_group_by(&w.items, w.star, w.group_by.as_ref(), w.span);
        // `GROUP BY` without an aggregate keeps one row per key: `DISTINCT`.
        let distinct = w.distinct || (w.group_by.is_some() && !self.has_any_aggregate(&w.items));
        let visible = self.scope_stack.visible();
        let taken = if w.let_clause { &visible[..] } else { &[] };
        self.report_duplicate_columns(taken, &w.items);
        let passed_through = if w.star {
            drop_redefined(visible, &w.items)
        } else {
            Vec::new()
        };
        let outer = self.scope_stack.mark();
        let scope = self.scope_stack.push_scope(&mut self.arenas);
        let columns = self.lower_projection(
            passed_through,
            &w.items,
            w.order.as_ref(),
            distinct,
            BindingKind::WithAlias,
        );
        self.scope_stack.hide_outer();

        self.lower_order_skip_limit(
            &w.items,
            &columns,
            w.star,
            distinct,
            w.order.as_ref(),
            w.skip.as_ref(),
            w.limit.as_ref(),
            outer,
        );

        // The `WHERE` filters the rows that `ORDER BY`, `SKIP` and `LIMIT`
        // leave, so its operation follows theirs.
        if let Some(where_expr) = &w.where_clause {
            let aggregating = self.has_any_aggregate(&w.items);
            let pred =
                self.lower_after_projection(&w.items, &columns, aggregating, outer, |this| {
                    this.lower_expr(where_expr)
                });
            self.current_part_ops
                .push(Operation::Filter(FilterOp { predicate: pred }));
        }
        scope
    }

    /// The variables `RETURN *` passes through; with no further items
    /// (`only_star`) there must be at least one. (`WITH *` may pass nothing
    /// on, as in `CREATE () WITH * CREATE ()`.)
    fn visible_for_star(&mut self, only_star: bool, span: Span) -> Vec<(String, BindingId)> {
        let visible = self.scope_stack.visible();
        if visible.is_empty() && only_star {
            self.diagnostics
                .push(HirDiagnostic::NoVariablesInScope { span });
        }
        visible
    }

    /// Lowers a `RETURN`, returning the scope of its columns.
    fn lower_return(&mut self, r: &Return) -> ScopeId {
        self.check_group_by(&r.items, r.star, r.group_by.as_ref(), r.span);
        // `GROUP BY` without an aggregate keeps one row per key: `DISTINCT`.
        let distinct = r.distinct || (r.group_by.is_some() && !self.has_any_aggregate(&r.items));
        self.report_duplicate_columns(&[], &r.items);
        let visible = if r.star {
            drop_redefined(self.visible_for_star(r.items.is_empty(), r.span), &r.items)
        } else {
            Vec::new()
        };
        // `RETURN *` columns come first, in the (name) order `visible` gives.
        let mut result_columns: Vec<BindingId> = visible.iter().map(|&(_, id)| id).collect();
        let outer = self.scope_stack.mark();
        let scope = self.scope_stack.push_scope(&mut self.arenas);
        let columns = self.lower_projection(
            visible,
            &r.items,
            r.order.as_ref(),
            distinct,
            BindingKind::ReturnAlias,
        );
        self.scope_stack.hide_outer();

        self.lower_order_skip_limit(
            &r.items,
            &columns,
            r.star,
            distinct,
            r.order.as_ref(),
            r.skip.as_ref(),
            r.limit.as_ref(),
            outer,
        );

        result_columns.extend(columns);
        self.current_part_ops.push(Operation::Return(ReturnOp {
            columns: result_columns,
            distinct,
        }));
        scope
    }

    /// Lowers the `ORDER BY`, `SKIP` and `LIMIT` of a projection, once only
    /// its `columns` (one per item of `items`) are visible.
    #[allow(clippy::too_many_arguments)]
    fn lower_order_skip_limit(
        &mut self,
        items: &[crate::ast::clause::ProjectionItem],
        columns: &[BindingId],
        star: bool,
        distinct: bool,
        order: Option<&Order>,
        skip: Option<&Expression>,
        limit: Option<&Expression>,
        outer: ScopeMark,
    ) {
        if let Some(order) = order {
            let is_aggregate = |fc: &FunctionInvocation| self.is_aggregate_call(fc);
            for (span, non_grouping) in
                crate::sema::implicit_grouping_keys_in_order(items, star, order, &is_aggregate)
            {
                self.diagnostics
                    .push(HirDiagnostic::InvalidAggregation { non_grouping, span });
            }
            let narrow = distinct || self.has_any_aggregate(items);
            let sort_items = self.lower_after_projection(items, columns, narrow, outer, |this| {
                let sort_aggregates = std::mem::take(&mut this.sort_aggregates);
                this.projected_columns.extend(sort_aggregates);
                this.lower_sort_items(order)
            });
            self.current_part_ops
                .push(Operation::Sort(SortOp { items: sort_items }));
        }

        if let Some(skip_expr) = skip {
            let count = self.lower_expr(skip_expr);
            self.current_part_ops
                .push(Operation::Skip(SkipOp { count }));
        }

        if let Some(limit_expr) = limit {
            let count = self.lower_expr(limit_expr);
            self.current_part_ops
                .push(Operation::Limit(LimitOp { count }));
        }
    }

    /// Lowers the items of an `ORDER BY`, ascending unless `DESC`.
    fn lower_sort_items(&mut self, order: &Order) -> Vec<SortItem> {
        order
            .items
            .iter()
            .map(|si| SortItem {
                expression: self.lower_expr(&si.expression),
                direction: match si.direction {
                    Some(crate::ast::clause::SortDirection::Descending) => {
                        SortDirection::Descending
                    }
                    Some(crate::ast::clause::SortDirection::Ascending) | None => {
                        SortDirection::Ascending
                    }
                },
            })
            .collect()
    }

    fn lower_standalone_call(&mut self, call: &crate::ast::procedure::StandaloneCall) {
        let proc_op = self.lower_procedure_invocation(&call.call, call.optional);
        let yield_items = match &call.yield_items {
            Some(YieldSpec::Items(items)) => Some(items),
            // `YIELD *` yields fields the HIR does not know.
            Some(YieldSpec::Star { .. }) | None => None,
        };
        self.push_procedure_call(proc_op, yield_items);
    }

    /// Binds the `YIELD`ed fields of a procedure call, then pushes the call
    /// and, for `YIELD … WHERE`, the filter on its rows.
    fn push_procedure_call(
        &mut self,
        mut proc_op: CallProcedureOp,
        yield_items: Option<&crate::ast::procedure::YieldItems>,
    ) {
        let mut predicate = None;
        if let Some(yield_items) = yield_items {
            for item in &yield_items.items {
                // `YIELD field` binds `field`; `YIELD field AS alias` binds `alias`.
                let (name, span) = match &item.alias {
                    Some(alias) => (&alias.name.name, alias.name.span),
                    None => (&item.procedure_field.name, item.procedure_field.span),
                };
                let alias = self.bind_new(name, BindingKind::YieldAlias, span);
                proc_op.yields.push(ProcedureYield {
                    field: item.procedure_field.name.clone(),
                    alias,
                });
            }
            predicate = yield_items
                .where_clause
                .as_ref()
                .map(|w| self.lower_expr(w));
        }
        self.current_part_ops
            .push(Operation::CallProcedure(proc_op));
        if let Some(predicate) = predicate {
            self.current_part_ops
                .push(Operation::Filter(FilterOp { predicate }));
        }
    }

    fn lower_procedure_invocation(
        &mut self,
        proc: &ProcedureInvocation,
        optional: bool,
    ) -> CallProcedureOp {
        let key = proc
            .name
            .name
            .iter()
            .map(|s| s.name.replace('\x00', "\x00\x00"))
            .collect::<Vec<_>>()
            .join("\x00");
        let display = proc
            .name
            .name
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join(".");
        let procedure = self
            .arenas
            .functions
            .intern_with_display(&key, &display, Id);
        let args = proc
            .name
            .arguments
            .iter()
            .map(|a| self.lower_expr(a))
            .collect();
        CallProcedureOp {
            optional,
            procedure,
            args,
            yields: Vec::new(),
        }
    }

    // ── Expression lowering ──────────────────────────────────────────────

    /// Whether `expr` uses a variable that a comprehension, quantifier or
    /// reduction around it binds. Its text then means that variable, also
    /// where it reads like a projected item. A name that `expr` binds again
    /// is its own where that binding holds.
    fn names_local(&self, expr: &Expression) -> bool {
        struct Finder<'n> {
            names: &'n [String],
            /// The names bound again by the constructs being walked.
            rebound: Vec<String>,
            found: bool,
        }
        impl Finder<'_> {
            fn rebinding(&mut self, variables: &[&Variable], walk: impl FnOnce(&mut Self)) {
                let outer = self.rebound.len();
                self.rebound
                    .extend(variables.iter().map(|v| v.name.name.clone()));
                walk(self);
                self.rebound.truncate(outer);
            }
        }
        impl<'ast> Visit<'ast> for Finder<'_> {
            fn visit_variable(&mut self, node: &'ast Variable) {
                let name = &node.name.name;
                self.found |= self.names.contains(name) && !self.rebound.contains(name);
            }
            fn visit_list_comprehension(&mut self, node: &'ast ListComprehension) {
                self.visit_expression(&node.collection);
                self.rebinding(&[&node.variable], |v| {
                    if let Some(filter) = &node.filter {
                        v.visit_expression(filter);
                    }
                    if let Some(map) = &node.map {
                        v.visit_expression(map);
                    }
                });
            }
            fn visit_map_comprehension(&mut self, node: &'ast MapComprehension) {
                self.visit_expression(&node.source);
                let bound: Vec<&Variable> =
                    node.key_variable.iter().chain([&node.variable]).collect();
                self.rebinding(&bound, |v| {
                    if let Some(filter) = &node.filter {
                        v.visit_expression(filter);
                    }
                    v.visit_expression(&node.key);
                    v.visit_expression(&node.value);
                });
            }
            fn visit_filter_expression(&mut self, node: &'ast FilterExpression) {
                self.visit_expression(&node.collection);
                self.rebinding(&[&node.variable], |v| {
                    if let Some(predicate) = &node.predicate {
                        v.visit_expression(predicate);
                    }
                });
            }
            fn visit_reduce_expression(&mut self, node: &'ast ReduceExpression) {
                self.visit_expression(&node.init);
                self.visit_expression(&node.list);
                self.rebinding(&[&node.accumulator, &node.variable], |v| {
                    v.visit_expression(&node.expression);
                });
            }
            fn visit_pattern_comprehension(&mut self, node: &'ast PatternComprehension) {
                // Only the path variable is always new: a pattern variable
                // that is bound outside is a use of it.
                let path: Vec<&Variable> = node.variable.iter().collect();
                self.rebinding(&path, |v| {
                    v.visit_relationships_pattern(&node.pattern);
                    if let Some(filter) = &node.where_clause {
                        v.visit_expression(filter);
                    }
                    v.visit_expression(&node.map);
                });
            }
        }
        if self.local_names.is_empty() {
            return false;
        }
        let mut finder = Finder {
            names: &self.local_names,
            rebound: Vec::new(),
            found: false,
        };
        finder.visit_expression(expr);
        finder.found
    }

    /// Runs `lower` with `names` bound locally (see [`Self::names_local`]).
    fn with_local_names<T>(
        &mut self,
        names: impl IntoIterator<Item = String>,
        lower: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let outer = self.local_names.len();
        self.local_names.extend(names);
        let lowered = lower(self);
        self.local_names.truncate(outer);
        lowered
    }

    /// Lowers a `CASE`. A simple `CASE` with an extended `WHEN` (`WHEN > 0`,
    /// `WHEN IS NULL`) lowers as a searched one: such a `WHEN` tests the
    /// operand in place of its `CaseOperand`, and a plain `WHEN v` becomes
    /// `operand = v`, which matches exactly when the simple form does.
    fn lower_case(&mut self, case: &CaseExpression) -> ExprKind {
        let operand = case.scrutinee.as_deref().filter(|_| {
            case.alternatives
                .iter()
                .any(|alt| tests_case_operand(&alt.when))
        });
        let Some(operand) = operand.cloned() else {
            let scrutinee = case.scrutinee.as_ref().map(|s| self.lower_expr(s));
            let alternatives = case
                .alternatives
                .iter()
                .map(|alt| HirCaseAlternative {
                    when: self.lower_expr(&alt.when),
                    then: self.lower_expr(&alt.then),
                })
                .collect();
            let default = case.default.as_ref().map(|d| self.lower_expr(d));
            return ExprKind::Case(HirCaseExpr {
                scrutinee,
                alternatives,
                default,
            });
        };
        self.case_operands.push(operand.clone());
        let alternatives = case
            .alternatives
            .iter()
            .map(|alt| {
                let when = if tests_case_operand(&alt.when) {
                    self.lower_expr(&alt.when)
                } else {
                    self.lower_expr(&Expression::Comparison {
                        lhs: Box::new(operand.clone()),
                        operators: vec![(ComparisonOperator::Eq, Box::new(alt.when.clone()))],
                        span: alt.when.span(),
                    })
                };
                HirCaseAlternative {
                    when,
                    then: self.lower_expr(&alt.then),
                }
            })
            .collect();
        self.case_operands.pop();
        let default = case.default.as_ref().map(|d| self.lower_expr(d));
        ExprKind::Case(HirCaseExpr {
            scrutinee: None,
            alternatives,
            default,
        })
    }

    fn lower_expr(&mut self, expr: &Expression) -> ExprId {
        if !self.projected_columns.is_empty()
            && !matches!(expr, Expression::Literal(_) | Expression::Parameter(_))
        {
            let text = expr.to_cypher();
            if let Some(&(_, column)) = self.projected_columns.iter().find(|(t, _)| *t == text)
                && !self.names_local(expr)
            {
                return self.arenas.expressions.alloc(HirExpr {
                    kind: ExprKind::Binding(column),
                    span: expr_span(expr),
                });
            }
        }
        let kind = match expr {
            Expression::Literal(lit) => match lit {
                Literal::List(l) => {
                    let elements = l.elements.iter().map(|e| self.lower_expr(e)).collect();
                    ExprKind::List(elements)
                }
                Literal::Map(m) => {
                    let entries = m
                        .entries
                        .iter()
                        .map(|(key, val)| {
                            let property_key = self.arenas.property_keys.intern(&key.name.name, Id);
                            let expr_id = self.lower_expr(val);
                            (property_key, expr_id)
                        })
                        .collect();
                    ExprKind::Map(entries)
                }
                _ => ExprKind::Literal(self.lower_literal(lit)),
            },
            Expression::Variable(v) => match self.scope_stack.resolve(&v.name.name) {
                Some(binding_id) => ExprKind::Binding(binding_id),
                None => {
                    self.diagnostics.push(HirDiagnostic::UnknownVariable {
                        name: v.name.name.clone(),
                        span: v.name.span,
                    });
                    ExprKind::Binding(Id(usize::MAX))
                }
            },
            Expression::Parameter(p) => {
                let param_id = self.arenas.parameters.intern(&p.name.name, Id);
                ExprKind::Parameter(param_id)
            }
            Expression::PropertyLookup { base, property, .. } => {
                let base_id = self.lower_expr(base);
                let key_id = self.arenas.property_keys.intern(&property.name.name, Id);
                ExprKind::Property {
                    base: base_id,
                    key: key_id,
                }
            }
            Expression::NodeLabels { base, labels, .. } => {
                let base = self.lower_expr(base);
                match self.lower_node_labels(labels) {
                    (labels, None) => ExprKind::NodeLabels { base, labels },
                    (_, Some(expression)) => ExprKind::LabelCheck { base, expression },
                }
            }
            Expression::BinaryOp { op, lhs, rhs, .. } => {
                let left = self.lower_expr(lhs);
                let right = self.lower_expr(rhs);
                let hir_op = self.lower_binary_op(op);
                ExprKind::Binary {
                    op: hir_op,
                    left,
                    right,
                }
            }
            Expression::UnaryOp { op, operand, .. } => {
                let expr = self.lower_expr(operand);
                let hir_op = match op {
                    UnaryOperator::Negate => UnaryOp::Negate,
                    UnaryOperator::Plus => UnaryOp::Plus,
                    UnaryOperator::Not => UnaryOp::Not,
                };
                ExprKind::Unary { op: hir_op, expr }
            }
            Expression::Comparison { lhs, operators, .. } => {
                let left = self.lower_expr(lhs);
                let ops: Vec<(HirComparisonOperator, ExprId)> = operators
                    .iter()
                    .map(|(op, rhs)| {
                        let r = self.lower_expr(rhs);
                        let hir_op = self.lower_comparison_op(op);
                        (hir_op, r)
                    })
                    .collect();
                ExprKind::Comparison {
                    left,
                    operators: ops,
                }
            }
            Expression::ListIndex { list, index, .. } => {
                let list_id = self.lower_expr(list);
                let index_id = self.lower_expr(index);
                ExprKind::ListIndex {
                    list: list_id,
                    index: index_id,
                }
            }
            Expression::ListSlice {
                list, start, end, ..
            } => {
                let list_id = self.lower_expr(list);
                let start_id = start.as_ref().map(|s| self.lower_expr(s));
                let end_id = end.as_ref().map(|e| self.lower_expr(e));
                ExprKind::ListSlice {
                    list: list_id,
                    start: start_id,
                    end: end_id,
                }
            }
            Expression::In { lhs, rhs, .. } => {
                let left = self.lower_expr(lhs);
                let right = self.lower_expr(rhs);
                ExprKind::In {
                    lhs: left,
                    rhs: right,
                }
            }
            Expression::IsNull {
                operand, negated, ..
            } => {
                let expr = self.lower_expr(operand);
                ExprKind::IsNull {
                    operand: expr,
                    negated: *negated,
                }
            }
            Expression::IsNormalized {
                operand,
                negated,
                form,
                ..
            } => ExprKind::IsNormalized {
                operand: self.lower_expr(operand),
                negated: *negated,
                form: *form,
            },
            Expression::Chronological {
                lhs,
                op,
                negated,
                rhs,
                ..
            } => ExprKind::Chronological {
                lhs: self.lower_expr(lhs),
                op: *op,
                negated: *negated,
                rhs: self.lower_expr(rhs),
            },
            Expression::IsTyped {
                operand,
                negated,
                type_name,
                ..
            } => ExprKind::IsTyped {
                operand: self.lower_expr(operand),
                negated: *negated,
                type_name: type_name.clone(),
            },
            Expression::FunctionCall(fc) => {
                let key = Self::qualified_function_key(fc);
                let display = Self::qualified_function_name(fc);
                let func_id = self
                    .arenas
                    .functions
                    .intern_with_display(&key, &display, Id);
                let args = fc.arguments.iter().map(|a| self.lower_expr(a)).collect();
                ExprKind::FunctionCall {
                    function: func_id,
                    args,
                    distinct: fc.distinct,
                }
            }
            Expression::Trim {
                spec,
                character,
                source,
                ..
            } => {
                // `trim(LEADING c FROM s)` evaluates as `ltrim(s, c)`, and so on.
                let name = spec.unwrap_or(TrimSpec::Both).function_name();
                let function = self.arenas.functions.intern_with_display(name, name, Id);
                let mut args = vec![self.lower_expr(source)];
                args.extend(character.as_deref().map(|c| self.lower_expr(c)));
                ExprKind::FunctionCall {
                    function,
                    args,
                    distinct: false,
                }
            }
            Expression::Normalize {
                source, form, span, ..
            } => {
                // `normalize(s, NFKD)` evaluates as `normalize(s, 'NFKD')`.
                let function =
                    self.arenas
                        .functions
                        .intern_with_display("normalize", "normalize", Id);
                let form = self.arenas.expressions.alloc(HirExpr {
                    kind: ExprKind::Literal(HirLiteral::String(form.as_str().to_owned())),
                    span: *span,
                });
                ExprKind::FunctionCall {
                    function,
                    args: vec![self.lower_expr(source), form],
                    distinct: false,
                }
            }
            Expression::CountStar { .. } => ExprKind::CountStar,
            Expression::CaseOperand { .. } => {
                // The operand of the enclosing simple `CASE`, evaluated again
                // for this test (an expression has no side effects). The
                // parser only makes one inside a simple `CASE`; an AST built
                // by hand may not, which is reported, not a panic.
                let Some(operand) = self.case_operands.last().cloned() else {
                    self.diagnostics
                        .push(HirDiagnostic::InvalidClauseComposition {
                            reason: "a CASE operand outside the WHEN of a simple CASE",
                            span: expr_span(expr),
                        });
                    return self.arenas.expressions.alloc(HirExpr {
                        kind: ExprKind::Literal(HirLiteral::Null),
                        span: expr_span(expr),
                    });
                };
                return self.lower_expr(&operand);
            }
            Expression::Case(case) => self.lower_case(case),
            Expression::ListComprehension(lc) => {
                // The collection is evaluated in the enclosing scope.
                let collection = self.lower_expr(&lc.collection);
                let _scope = self.scope_stack.push_scope(&mut self.arenas);
                let var = self.scope_stack.bind(
                    &mut self.arenas,
                    &lc.variable.name.name,
                    BindingKind::ComprehensionVar,
                    lc.variable.name.span,
                );
                let (filter, map) =
                    self.with_local_names([lc.variable.name.name.clone()], |this| {
                        (
                            lc.filter.as_ref().map(|f| this.lower_expr(f)),
                            lc.map.as_ref().map(|m| this.lower_expr(m)),
                        )
                    });
                self.scope_stack.pop_scope();
                ExprKind::ListComprehension(HirListComprehension {
                    variable: var,
                    collection,
                    filter,
                    map,
                })
            }
            Expression::MapComprehension(mc) => self.lower_map_comprehension(mc),
            Expression::PatternComprehension(pc) => {
                // The path variable and the pattern's variables are local to
                // the comprehension.
                let rp = &pc.pattern;
                let own: Vec<String> = std::iter::once(&rp.start)
                    .chain(rp.chains.iter().map(|chain| &chain.node))
                    .filter_map(|node| node.variable.as_ref())
                    .chain(rp.chains.iter().filter_map(|chain| {
                        chain
                            .relationship
                            .detail
                            .as_ref()
                            .and_then(|detail| detail.variable.as_ref())
                    }))
                    .filter(|v| self.scope_stack.resolve(&v.name.name).is_none())
                    .chain(pc.variable.as_ref())
                    .map(|v| v.name.name.clone())
                    .collect();
                let _scope = self.scope_stack.push_scope(&mut self.arenas);
                let var = pc.variable.as_ref().map(|v| {
                    self.scope_stack.bind(
                        &mut self.arenas,
                        &v.name.name,
                        BindingKind::ComprehensionVar,
                        v.name.span,
                    )
                });
                let (pattern, filter, map) = self.with_local_names(own, |this| {
                    (
                        this.lower_relationships_pattern(&pc.pattern),
                        pc.where_clause.as_ref().map(|w| this.lower_expr(w)),
                        this.lower_expr(&pc.map),
                    )
                });
                self.scope_stack.pop_scope();
                ExprKind::PatternComprehension(HirPatternComprehension {
                    variable: var,
                    pattern,
                    filter,
                    map,
                })
            }
            Expression::All(fe)
            | Expression::Any(fe)
            | Expression::None(fe)
            | Expression::Single(fe) => {
                let quantifier = match expr {
                    Expression::All(_) => CollectionQuantifier::All,
                    Expression::Any(_) => CollectionQuantifier::Any,
                    Expression::None(_) => CollectionQuantifier::None,
                    Expression::Single(_) => CollectionQuantifier::Single,
                    _ => unreachable!(),
                };
                // The collection is evaluated in the enclosing scope.
                let collection = self.lower_expr(&fe.collection);
                let _scope = self.scope_stack.push_scope(&mut self.arenas);
                let var = self.scope_stack.bind(
                    &mut self.arenas,
                    &fe.variable.name.name,
                    BindingKind::ComprehensionVar,
                    fe.variable.name.span,
                );
                let predicate = self.with_local_names([fe.variable.name.name.clone()], |this| {
                    fe.predicate.as_ref().map(|p| this.lower_expr(p))
                });
                self.scope_stack.pop_scope();
                ExprKind::CollectionFilter {
                    quantifier,
                    variable: var,
                    collection,
                    predicate,
                }
            }
            Expression::Reduce(r) => {
                // The initial value and the list are evaluated in the
                // enclosing scope.
                let init = self.lower_expr(&r.init);
                let list = self.lower_expr(&r.list);
                let _scope = self.scope_stack.push_scope(&mut self.arenas);
                let accumulator = self.scope_stack.bind(
                    &mut self.arenas,
                    &r.accumulator.name.name,
                    BindingKind::ComprehensionVar,
                    r.accumulator.name.span,
                );
                let variable = self.scope_stack.bind(
                    &mut self.arenas,
                    &r.variable.name.name,
                    BindingKind::ComprehensionVar,
                    r.variable.name.span,
                );
                let (expression, predicate) = self.with_local_names(
                    [
                        r.accumulator.name.name.clone(),
                        r.variable.name.name.clone(),
                    ],
                    |this| {
                        (
                            this.lower_expr(&r.expression),
                            r.predicate.as_deref().map(|p| this.lower_expr(p)),
                        )
                    },
                );
                self.scope_stack.pop_scope();
                ExprKind::Reduce {
                    accumulator,
                    init,
                    variable,
                    list,
                    expression,
                    predicate,
                }
            }
            Expression::Parenthesized {
                expression: inner, ..
            } => {
                // Lower directly; parenthesization is syntactic
                return self.lower_expr(inner);
            }
            Expression::Pattern(rp) => {
                // A pattern predicate can only match variables that are
                // already bound (`WHERE (n)-->(m)` needs `m`).
                let variables = std::iter::once(&rp.start)
                    .chain(rp.chains.iter().map(|chain| &chain.node))
                    .filter_map(|node| node.variable.as_ref())
                    .chain(rp.chains.iter().filter_map(|chain| {
                        chain
                            .relationship
                            .detail
                            .as_ref()
                            .and_then(|detail| detail.variable.as_ref())
                    }));
                for v in variables {
                    if self.scope_stack.resolve(&v.name.name).is_none() {
                        self.diagnostics.push(HirDiagnostic::UnknownVariable {
                            name: v.name.name.clone(),
                            span: v.name.span,
                        });
                    }
                }
                // Unknown names are bound locally so that lowering continues.
                self.scope_stack.push_scope(&mut self.arenas);
                let pattern = self.lower_relationships_pattern(rp);
                self.scope_stack.pop_scope();
                ExprKind::PatternExpr(pattern)
            }
            Expression::Exists(exists) => {
                let inner = self.lower_exists_inner(&exists.inner);
                ExprKind::ExistsSubquery(inner)
            }
            Expression::CountSubquery(count) => {
                let inner = self.lower_count_subquery(&count.inner);
                ExprKind::CountSubquery(inner)
            }
            Expression::CollectSubquery(collect) => {
                let inner = self.lower_collect_subquery(&collect.query);
                ExprKind::CollectSubquery(inner)
            }
            Expression::MapProjection(mp) => {
                let base = self.resolve_or_create_binding(&mp.base);
                let items = mp
                    .items
                    .iter()
                    .map(|item| match item {
                        MapProjectionItem::AllProperties { .. } => {
                            HirMapProjectionItem::AllProperties
                        }
                        MapProjectionItem::PropertyLookup { property } => {
                            let key = self.arenas.property_keys.intern(&property.name.name, Id);
                            HirMapProjectionItem::PropertyLookup { key }
                        }
                        MapProjectionItem::Literal { key, value } => {
                            let k = self.arenas.property_keys.intern(&key.name.name, Id);
                            let v = self.lower_expr(value);
                            HirMapProjectionItem::Literal { key: k, value: v }
                        }
                        // `{c}` is `{c: c}`.
                        MapProjectionItem::Variable { variable } => {
                            let k = self.arenas.property_keys.intern(&variable.name.name, Id);
                            let v = self.lower_expr(&Expression::Variable(variable.clone()));
                            HirMapProjectionItem::Literal { key: k, value: v }
                        }
                    })
                    .collect();
                ExprKind::MapProjection { base, items }
            }
            Expression::InterpolatedString(s) => {
                let parts = s
                    .parts
                    .iter()
                    .map(|part| match part {
                        InterpolatedPart::Text { value, .. } => {
                            HirInterpolatedPart::Text(value.clone())
                        }
                        InterpolatedPart::Expression(e) => {
                            HirInterpolatedPart::Expr(self.lower_expr(e))
                        }
                    })
                    .collect();
                ExprKind::InterpolatedString { parts }
            }
        };

        let span = expr_span(expr);
        self.arenas.expressions.alloc(HirExpr { kind, span })
    }

    fn lower_literal(&mut self, lit: &Literal) -> HirLiteral {
        match lit {
            Literal::Number { value: n, .. } => match n {
                NumberLiteral::Integer(i) => HirLiteral::Integer(*i),
                NumberLiteral::Float(f) => HirLiteral::Float(*f),
            },
            Literal::String(s) => HirLiteral::String(s.value.clone()),
            Literal::Boolean { value: b, .. } => HirLiteral::Boolean(*b),
            Literal::Null { .. } => HirLiteral::Null,
            Literal::List(_) | Literal::Map(_) => {
                unreachable!(
                    "list/map literals are intercepted in lower_expr before lower_literal is called"
                )
            }
        }
    }

    fn lower_binary_op(&mut self, op: &BinaryOperator) -> BinaryOp {
        match op {
            BinaryOperator::Add => BinaryOp::Add,
            BinaryOperator::Concat => BinaryOp::Concat,
            BinaryOperator::Subtract => BinaryOp::Subtract,
            BinaryOperator::Multiply => BinaryOp::Multiply,
            BinaryOperator::Divide => BinaryOp::Divide,
            BinaryOperator::Modulo => BinaryOp::Modulo,
            BinaryOperator::Power => BinaryOp::Power,
            BinaryOperator::And => BinaryOp::And,
            BinaryOperator::Or => BinaryOp::Or,
            BinaryOperator::Xor => BinaryOp::Xor,
        }
    }

    fn lower_comparison_op(&mut self, op: &ComparisonOperator) -> HirComparisonOperator {
        match op {
            ComparisonOperator::Eq => HirComparisonOperator::Eq,
            ComparisonOperator::Ne => HirComparisonOperator::Ne,
            ComparisonOperator::Lt => HirComparisonOperator::Lt,
            ComparisonOperator::Gt => HirComparisonOperator::Gt,
            ComparisonOperator::Le => HirComparisonOperator::Le,
            ComparisonOperator::Ge => HirComparisonOperator::Ge,
            ComparisonOperator::RegexMatch => HirComparisonOperator::RegexMatch,
            ComparisonOperator::StartsWith => HirComparisonOperator::StartsWith,
            ComparisonOperator::EndsWith => HirComparisonOperator::EndsWith,
            ComparisonOperator::Contains => HirComparisonOperator::Contains,
        }
    }

    fn lower_exists_inner(&mut self, inner: &ExistsInner) -> ExistsSubquery {
        match inner {
            ExistsInner::Pattern(pat, where_clause) => {
                // Convert pattern+where to a minimal query with its own
                // arenas, like the full form. Variables the pattern
                // introduces are local to the predicate.
                let (mut inner, imported) = self.subquery_context(None);
                let scope = inner.scope_stack.push_scope(&mut inner.arenas);
                let pattern = inner.lower_pattern(pat);
                let mut ops = vec![Operation::Match(MatchOp {
                    mode: MatchMode::default(),
                    pattern,
                    predicates: Vec::new(),
                })];
                if let Some(w) = where_clause {
                    let pred = inner.lower_expr(w);
                    ops.push(Operation::Filter(FilterOp { predicate: pred }));
                }
                ops.push(Operation::Return(ReturnOp {
                    columns: Vec::new(),
                    distinct: false,
                }));
                let out_scope = inner.scope_stack.push_scope(&mut inner.arenas);
                let parts = vec![QueryPart {
                    input_scope: scope,
                    operations: ops,
                    output_scope: out_scope,
                }];
                ExistsSubquery {
                    query: Box::new(self.finish_subquery(inner, parts)),
                    imported_bindings: imported,
                }
            }
            ExistsInner::Query(rq) => {
                let (query, imported) = self.lower_subquery(rq, None);
                ExistsSubquery {
                    query: Box::new(query),
                    imported_bindings: imported,
                }
            }
        }
    }

    fn lower_count_subquery(&mut self, inner: &ExistsInner) -> CountSubquery {
        // The pattern form lowers to the same query as `EXISTS { pattern }`.
        let ExistsSubquery {
            query,
            imported_bindings,
        } = self.lower_exists_inner(inner);
        CountSubquery {
            query,
            imported_bindings,
        }
    }

    fn lower_collect_subquery(&mut self, query: &NextStatement) -> CollectSubquery {
        let (q, imported) = self.lower_subquery(query, None);
        CollectSubquery {
            query: Box::new(q),
            imported_bindings: imported,
        }
    }

    // ── Pattern lowering ─────────────────────────────────────────────────

    fn lower_pattern(&mut self, pattern: &Pattern) -> GraphPattern {
        self.lower_pattern_parts(&pattern.parts)
    }

    /// Binds the variable of a whole path (`p = …` or `(p = …)`) and records
    /// it as a path variable.
    fn bind_path_variable(&mut self, v: &crate::ast::names::Variable) -> BindingId {
        let name = &v.name.name;
        // A path created in a `FOREACH` body shadows names from outside the
        // body (#242).
        let id = if self.creating
            && self.foreach_variable.is_some()
            && !self.scope_stack.binds_innermost(name)
        {
            self.scope_stack.bind(
                &mut self.arenas,
                name,
                BindingKind::PatternBound,
                v.name.span,
            )
        } else {
            self.bind_new(name, BindingKind::PatternBound, v.name.span)
        };
        self.path_variables.push(id);

        id
    }

    /// Lowers pattern parts, binding each `p = …` path variable and the
    /// subpath variable of parentheses around a whole path
    /// (`SHORTEST 1 (p = …)`).
    fn lower_pattern_parts(&mut self, parts: &[crate::ast::pattern::PatternPart]) -> GraphPattern {
        let mut builder = PatternBuilder::default();
        for part in parts {
            let binding = part.variable.as_ref().map(|v| self.bind_path_variable(v));
            // Structural checks reject a subpath variable anywhere else.
            let subpath_binding = match &part.anonymous.element {
                PatternElement::Parenthesized {
                    variable: Some(v), ..
                } => Some(self.bind_path_variable(v)),
                _ => None,
            };
            let mark = builder.mark();
            self.lower_element_into(&part.anonymous.element, &mut builder);
            let selector = self.lower_path_selector(part.selector.as_ref());
            let mut path = builder.path_since(mark, binding, selector);
            path.subpath_binding = subpath_binding;
            path.shortest_function = part.selector.as_ref().is_some_and(|s| {
                matches!(
                    s.kind,
                    crate::ast::pattern::PathSelectorKind::ShortestPathFunction
                        | crate::ast::pattern::PathSelectorKind::AllShortestPathsFunction
                )
            });
            path.mode = part
                .selector
                .as_ref()
                .and_then(|s| s.mode)
                .map(|m| match m {
                    crate::ast::pattern::PathMode::Walk => HirPathMode::Walk,
                    crate::ast::pattern::PathMode::Trail => HirPathMode::Trail,
                    crate::ast::pattern::PathMode::Acyclic => HirPathMode::Acyclic,
                });
            builder.pattern.paths.push(path);
        }

        self.finish_pattern(builder)
    }

    /// Lowers a pattern element into `builder` and returns the indices of
    /// its first and last node.
    fn lower_element_into<'ast>(
        &mut self,
        element: &'ast PatternElement,
        builder: &mut PatternBuilder<'ast>,
    ) -> (NodeIndex, NodeIndex) {
        match element {
            PatternElement::Path { start, chains } => self.lower_path_into(start, chains, builder),
            PatternElement::Parenthesized {
                element,
                where_clause,
                ..
            } => {
                let ends = self.lower_element_into(element, builder);
                // Lowered with the inline predicates, once every variable of
                // the pattern is bound.
                builder.group_predicates.extend(where_clause.as_deref());
                ends
            }
            PatternElement::Quantified { .. } => {
                self.lower_sequence_into(std::slice::from_ref(element), builder)
            }
            PatternElement::Sequence(elements) => self.lower_sequence_into(elements, builder),
        }
    }

    /// Lowers a node-anchored path (`(a)-[r]->(b)…`) into `builder` and
    /// returns the indices of its first and last node.
    fn lower_path_into<'ast>(
        &mut self,
        start: &'ast NodePattern,
        chains: &'ast [crate::ast::pattern::PatternElementChain],
        builder: &mut PatternBuilder<'ast>,
    ) -> (NodeIndex, NodeIndex) {
        self.check_created_node(start, chains.is_empty());
        let first = builder.push_node(self.lower_node_pattern(start), start);
        let mut current = first;
        for chain in chains {
            self.check_created_node(&chain.node, false);
            let end = builder.push_node(self.lower_node_pattern(&chain.node), &chain.node);
            self.check_created_relationship(&chain.relationship);
            if chain.relationship.quantifier.is_some() {
                self.lower_quantified_relationship_into(&chain.relationship, current, end, builder);
            } else {
                let rel = self.lower_relationship_pattern(&chain.relationship, current, end);
                builder.push_relationship(rel, &chain.relationship);
            }
            current = end;
        }

        (first, current)
    }

    /// Lowers juxtaposed elements (`(a) ((x)-->(y)){2} (b)`) into `builder`
    /// and returns the indices of the first and last node of the whole
    /// sequence.
    ///
    /// A quantified group joins the last node before it and the first node
    /// after it. Where the group starts or ends the sequence, or two groups
    /// meet, an anonymous node takes that place. Two plain paths next to
    /// each other are an error of the structural checks; here they stay
    /// unconnected.
    fn lower_sequence_into<'ast>(
        &mut self,
        elements: &'ast [PatternElement],
        builder: &mut PatternBuilder<'ast>,
    ) -> (NodeIndex, NodeIndex) {
        let mut first = None;
        let mut last = None;
        let mut open_group: Option<QuantifiedIndex> = None;
        for element in elements {
            if let Some((inner, quantifier)) = as_quantified(element) {
                let left = last.take().unwrap_or_else(|| builder.push_anonymous_node());
                if let Some(group) = open_group.take() {
                    builder.pattern.quantified[group].right = left;
                }
                first.get_or_insert(left);
                let group = self.lower_quantified_group(inner, quantifier, left);
                open_group = Some(builder.push_quantified(group));
            } else {
                let (start, end) = self.lower_element_into(element, builder);
                if let Some(group) = open_group.take() {
                    builder.pattern.quantified[group].right = start;
                }
                first.get_or_insert(start);
                last = Some(end);
            }
        }

        if let Some(group) = open_group {
            let right = builder.push_anonymous_node();
            builder.pattern.quantified[group].right = right;
            last = Some(right);
        }
        let first = first.unwrap_or_else(|| builder.push_anonymous_node());

        (first, last.unwrap_or(first))
    }

    /// Lowers one iteration of a quantified path pattern into its own
    /// [`GraphPattern`], in a scope of its own.
    ///
    /// The variables of the group are singletons inside it. Outside, each
    /// one becomes a new group variable that holds the list of its values.
    /// `right` is set to `left` here; the caller sets the real node.
    fn lower_quantified_group(
        &mut self,
        element: &PatternElement,
        quantifier: &Quantifier,
        left: NodeIndex,
    ) -> QuantifiedPattern {
        self.report_bound_group_variables(crate::sema::element_variables(element));
        let (inner, group_variables) = self.lower_group_scope(|this, builder| {
            this.lower_element_into(element, builder);
        });

        QuantifiedPattern {
            inner,
            min: hop_bound(quantifier.start).unwrap_or(0),
            max: hop_bound(quantifier.end),
            left,
            right: left,
            group_variables,
        }
    }

    /// Lowers a quantified relationship (`(a)-[r:R]->{1,3}(b)`) between the
    /// nodes `left` and `right`, as the group `(()-[r:R]->()){1,3}`.
    fn lower_quantified_relationship_into<'ast>(
        &mut self,
        rel: &'ast RelationshipPattern,
        left: NodeIndex,
        right: NodeIndex,
        builder: &mut PatternBuilder<'ast>,
    ) {
        let variable = rel.detail.as_ref().and_then(|d| d.variable.as_ref());
        self.report_bound_group_variables(variable.into_iter().collect());
        let (inner, group_variables) = self.lower_group_scope(|this, builder| {
            let start = builder.push_anonymous_node();
            let end = builder.push_anonymous_node();
            let lowered = this.lower_relationship_pattern(rel, start, end);
            builder.push_relationship(lowered, rel);
        });
        let quantifier = rel
            .quantifier
            .as_ref()
            .expect("caller checked that the relationship has a quantifier");

        builder.push_quantified(QuantifiedPattern {
            inner,
            min: hop_bound(quantifier.start).unwrap_or(0),
            max: hop_bound(quantifier.end),
            left,
            right,
            group_variables,
        });
    }

    /// Runs `lower` on a new pattern in a new scope, then binds a group
    /// variable in the enclosing scope for each variable of that scope.
    ///
    /// Returns the inner pattern, with one path that covers all of it, and
    /// the group variables.
    fn lower_group_scope<'ast>(
        &mut self,
        lower: impl FnOnce(&mut Self, &mut PatternBuilder<'ast>),
    ) -> (GraphPattern, Vec<GroupVariable>) {
        let scope = self.scope_stack.push_scope(&mut self.arenas);
        let mut builder = PatternBuilder::default();
        let mark = builder.mark();
        lower(self, &mut builder);
        let path = builder.path_since(mark, None, HirPathSelector::All);
        builder.pattern.paths.push(path);
        let inner = self.finish_pattern(builder);
        self.scope_stack.pop_scope();

        let singletons = self.arenas.scopes.get(scope).bindings.clone();
        let group_variables = singletons
            .into_iter()
            .map(|singleton| {
                let binding = self.arenas.bindings.get(singleton);
                let (name, span) = (binding.name.clone(), binding.introduced_at);
                let list = self.bind_new(&name, BindingKind::PatternBound, span);
                GroupVariable { singleton, list }
            })
            .collect();

        (inner, group_variables)
    }

    /// Reports each variable of a quantified group that is visible already:
    /// a group variable is a new list, so it cannot refer to it.
    fn report_bound_group_variables(&mut self, variables: Vec<&Variable>) {
        for v in variables {
            if let Some(existing) = self.scope_stack.resolve(&v.name.name) {
                self.report_redeclared(&v.name.name, existing, v.name.span);
            }
        }
    }

    /// Lowers the inline predicates that `builder` collected and returns
    /// the finished pattern.
    ///
    /// This runs after the whole pattern is lowered, so a predicate can use
    /// every variable of the pattern, as a `WHERE` on the clause can.
    fn finish_pattern(&mut self, builder: PatternBuilder<'_>) -> GraphPattern {
        let PatternBuilder {
            mut pattern,
            pending,
            group_predicates,
        } = builder;
        for predicate in group_predicates {
            let lowered = self.lower_expr(predicate);
            pattern.predicates.push(lowered);
        }
        for predicate in pending {
            let lowered = Some(self.lower_expr(predicate.expression));
            match predicate.target {
                PredicateTarget::Node(i) => pattern.nodes[i].predicate = lowered,
                PredicateTarget::Relationship(i) => pattern.relationships[i].predicate = lowered,
            }
        }

        pattern
    }

    /// Binding for a node or relationship variable in a pattern: a variable
    /// that is already visible refers to the same entity (`MATCH (n) MATCH
    /// (n)-->(m)`), so its binding is reused; otherwise a new one is created.
    fn bind_pattern_variable(&mut self, v: &Variable) -> BindingId {
        match self.scope_stack.resolve(&v.name.name) {
            Some(id) => {
                // A path variable names the whole path, never one of its
                // nodes or relationships (`MATCH p = (p)-->()`).
                if self.path_variables.contains(&id) {
                    self.report_redeclared(&v.name.name, id, v.name.span);
                }
                id
            }
            None => self.scope_stack.bind(
                &mut self.arenas,
                &v.name.name,
                BindingKind::PatternBound,
                v.name.span,
            ),
        }
    }

    fn lower_node_pattern(&mut self, node: &NodePattern) -> HirNodePattern {
        let binding = node
            .variable
            .as_ref()
            .map(|v| self.bind_pattern_variable(v));
        let (labels, label_expression) = self.lower_node_labels(&node.labels);
        let properties = node.properties.as_ref().map(|p| self.lower_properties(p));
        HirNodePattern {
            binding,
            labels,
            label_expression,
            properties,
            predicate: None,
        }
    }

    fn lower_relationship_pattern(
        &mut self,
        rel: &RelationshipPattern,
        left: NodeIndex,
        right: NodeIndex,
    ) -> HirRelationshipPattern {
        let (binding, types, type_expression, length, properties) =
            if let Some(detail) = &rel.detail {
                let binding = detail
                    .variable
                    .as_ref()
                    .map(|v| self.bind_pattern_variable(v));
                let (types, type_expression) = self.lower_rel_types(detail.types.as_ref());
                let length = detail
                    .range
                    .as_ref()
                    .map(|r| RelationshipLength::Variable {
                        min: hop_bound(r.start),
                        max: hop_bound(r.end),
                    })
                    .unwrap_or(RelationshipLength::Single);
                let properties = detail.properties.as_ref().map(|p| self.lower_properties(p));
                (binding, types, type_expression, length, properties)
            } else {
                (None, Vec::new(), None, RelationshipLength::Single, None)
            };

        let direction = match rel.direction {
            RelationshipDirection::Left => HirRelationshipDirection::RightToLeft,
            RelationshipDirection::Right => HirRelationshipDirection::LeftToRight,
            RelationshipDirection::Both => HirRelationshipDirection::Both,
            RelationshipDirection::Undirected => HirRelationshipDirection::Undirected,
        };

        HirRelationshipPattern {
            binding,
            type_expression,
            direction,
            left,
            right,
            types,
            length,
            properties,
            predicate: None,
        }
    }

    fn lower_relationships_pattern(
        &mut self,
        rp: &crate::ast::pattern::RelationshipsPattern,
    ) -> GraphPattern {
        let mut builder = PatternBuilder::default();
        self.lower_path_into(&rp.start, &rp.chains, &mut builder);
        self.finish_pattern(builder)
    }

    fn lower_pattern_part_as_graph(
        &mut self,
        part: &crate::ast::pattern::PatternPart,
    ) -> GraphPattern {
        // `MERGE p = (a)-[:R]->(b)` binds `p` just like `MATCH p = …`.
        self.lower_pattern_parts(std::slice::from_ref(part))
    }

    /// Lowers a node-label (`for_types == false`) or relationship-type
    /// (`for_types == true`) expression.
    fn lower_label_expr(&mut self, expr: &LabelExpression, for_types: bool) -> HirLabelExpr {
        match expr {
            LabelExpression::Static(sym) => HirLabelExpr::Name(if for_types {
                self.arenas.relationship_types.intern(&sym.name, Id)
            } else {
                self.arenas.labels.intern(&sym.name, Id)
            }),
            LabelExpression::Wildcard { .. } => HirLabelExpr::Wildcard,
            LabelExpression::Dynamic {
                quantifier: Some(crate::ast::pattern::DynamicQuantifier::Any),
                expression,
                ..
            } => HirLabelExpr::DynamicAny(self.lower_expr(expression)),
            LabelExpression::Dynamic { expression, .. } => {
                HirLabelExpr::Dynamic(self.lower_expr(expression))
            }
            LabelExpression::Or { lhs, rhs, .. } => HirLabelExpr::Or(
                Box::new(self.lower_label_expr(lhs, for_types)),
                Box::new(self.lower_label_expr(rhs, for_types)),
            ),
            LabelExpression::And { lhs, rhs, .. } => HirLabelExpr::And(
                Box::new(self.lower_label_expr(lhs, for_types)),
                Box::new(self.lower_label_expr(rhs, for_types)),
            ),
            LabelExpression::Not { inner, .. } => {
                HirLabelExpr::Not(Box::new(self.lower_label_expr(inner, for_types)))
            }
            LabelExpression::Group { inner, .. } => self.lower_label_expr(inner, for_types),
        }
    }

    /// Lowers the label groups of a node pattern or label predicate (`:A:B`
    /// is two groups, all required). A conjunction of static labels becomes a
    /// label list; anything else a label expression.
    fn lower_node_labels(
        &mut self,
        groups: &[LabelExpression],
    ) -> (Vec<LabelId>, Option<HirLabelExpr>) {
        fn static_conjunction(expr: &LabelExpression, out: &mut Vec<String>) -> bool {
            match expr {
                LabelExpression::Static(sym) => {
                    out.push(sym.name.clone());
                    true
                }
                LabelExpression::And { lhs, rhs, .. } => {
                    static_conjunction(lhs, out) && static_conjunction(rhs, out)
                }
                LabelExpression::Group { inner, .. } => static_conjunction(inner, out),
                _ => false,
            }
        }
        let mut names = Vec::new();
        if groups.iter().all(|g| static_conjunction(g, &mut names)) {
            let ids = names
                .iter()
                .map(|n| self.arenas.labels.intern(n, Id))
                .collect();
            return (ids, None);
        }
        let expression = groups
            .iter()
            .map(|g| self.lower_label_expr(g, false))
            .reduce(|acc, next| HirLabelExpr::And(Box::new(acc), Box::new(next)));
        (Vec::new(), expression)
    }

    /// Lowers a relationship type expression. An alternation of static types
    /// (`:A|B`) becomes a type list; anything else a type expression.
    fn lower_rel_types(
        &mut self,
        expr: Option<&LabelExpression>,
    ) -> (Vec<RelTypeId>, Option<HirLabelExpr>) {
        fn static_alternation(expr: &LabelExpression, out: &mut Vec<String>) -> bool {
            match expr {
                LabelExpression::Static(sym) => {
                    out.push(sym.name.clone());
                    true
                }
                LabelExpression::Or { lhs, rhs, .. } => {
                    static_alternation(lhs, out) && static_alternation(rhs, out)
                }
                LabelExpression::Group { inner, .. } => static_alternation(inner, out),
                _ => false,
            }
        }
        let Some(expr) = expr else {
            return (Vec::new(), None);
        };
        let mut names = Vec::new();
        if static_alternation(expr, &mut names) {
            let ids = names
                .iter()
                .map(|n| self.arenas.relationship_types.intern(n, Id))
                .collect();
            return (ids, None);
        }
        (Vec::new(), Some(self.lower_label_expr(expr, true)))
    }

    fn lower_properties(&mut self, props: &Properties) -> ExprId {
        match props {
            Properties::Map(m) => {
                let entries: Vec<(PropertyKeyId, ExprId)> = m
                    .entries
                    .iter()
                    .map(|(key, val)| {
                        let k = self.arenas.property_keys.intern(&key.name.name, Id);
                        let v = self.lower_expr(val);
                        (k, v)
                    })
                    .collect();
                let kind = ExprKind::Map(entries);
                self.arenas
                    .expressions
                    .alloc(HirExpr { kind, span: m.span })
            }
            Properties::Parameter(p) => {
                let param_id = self.arenas.parameters.intern(&p.name.name, Id);
                let kind = ExprKind::Parameter(param_id);
                self.arenas
                    .expressions
                    .alloc(HirExpr { kind, span: p.span })
            }
        }
    }

    // ── Helpers ──────────────────────────────────────────────────────────

    /// Resolves the target of an update or projection (`SET n:L`,
    /// `SET n = …`, `n {.a}`), which must already be bound. An unknown name is
    /// reported, then bound so that lowering can continue.
    fn resolve_or_bind_variable(&mut self, var: &Variable) -> BindingId {
        match self.scope_stack.resolve(&var.name.name) {
            Some(id) => id,
            None => {
                self.diagnostics.push(HirDiagnostic::UnknownVariable {
                    name: var.name.name.clone(),
                    span: var.name.span,
                });
                self.scope_stack.bind(
                    &mut self.arenas,
                    &var.name.name,
                    BindingKind::Value,
                    var.name.span,
                )
            }
        }
    }

    /// Binds a variable that a clause introduces (`UNWIND … AS x`,
    /// `YIELD x`, `LOAD CSV … AS row`, a column returned
    /// by `CALL { … }`), reporting it when the name is already visible.
    fn bind_new(&mut self, name: &str, kind: BindingKind, span: Span) -> BindingId {
        if let Some(existing) = self.scope_stack.resolve(name) {
            self.report_redeclared(name, existing, span);
        }
        self.scope_stack.bind(&mut self.arenas, name, kind, span)
    }

    fn report_redeclared(&mut self, name: &str, existing: BindingId, span: Span) {
        let first = self.arenas.bindings.get(existing).introduced_at;
        self.diagnostics.push(HirDiagnostic::DuplicateVariable {
            name: name.to_string(),
            first,
            second: span,
        });
    }

    /// Runs `lower` on the pattern of a `CREATE` or `MERGE`.
    fn lower_created_pattern<T>(&mut self, lower: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.creating, true);
        let lowered = lower(self);
        self.creating = outer;
        lowered
    }

    /// Reports re-creating the bound `existing` as `name`. In a `FOREACH`
    /// body the created entity instead shadows any name but the loop
    /// variable, as in Neo4j (#242).
    fn report_recreated(&mut self, name: &str, existing: BindingId, span: Span) {
        if self.foreach_variable.is_some_and(|var| var != existing) {
            self.scope_stack
                .bind(&mut self.arenas, name, BindingKind::PatternBound, span);
        } else {
            self.report_redeclared(name, existing, span);
        }
    }

    /// In `CREATE` / `MERGE`, a bound node can only be connected to, so it
    /// may not stand alone (`MATCH (a) CREATE (a)`) or get labels or
    /// properties (`CREATE (a:Foo) MERGE (a)-[:R]->(a:Bar)`).
    fn check_created_node(&mut self, node: &NodePattern, standalone: bool) {
        if !self.creating {
            return;
        }
        let Some(v) = &node.variable else { return };
        let Some(existing) = self.scope_stack.resolve(&v.name.name) else {
            return;
        };
        if standalone || !node.labels.is_empty() || node.properties.is_some() {
            self.report_recreated(&v.name.name, existing, v.name.span);
        }
    }

    /// In `CREATE` / `MERGE`, every relationship is new, so its variable
    /// may not be bound already (`MATCH ()-[r]->() CREATE ()-[r]->()`).
    fn check_created_relationship(&mut self, rel: &RelationshipPattern) {
        if !self.creating {
            return;
        }
        let Some(v) = rel.detail.as_ref().and_then(|d| d.variable.as_ref()) else {
            return;
        };
        if let Some(existing) = self.scope_stack.resolve(&v.name.name) {
            self.report_recreated(&v.name.name, existing, v.name.span);
        }
    }

    fn resolve_or_create_binding(&mut self, var: &Variable) -> BindingId {
        self.resolve_or_bind_variable(var)
    }

    fn qualified_function_name(fc: &FunctionInvocation) -> String {
        let mut name = String::new();
        for (idx, segment) in fc.name.iter().enumerate() {
            if idx > 0 {
                name.push('.');
            }
            name.push_str(&segment.name);
        }
        name
    }

    fn qualified_function_key(fc: &FunctionInvocation) -> String {
        fc.name
            .iter()
            .map(|s| s.name.replace('\x00', "\x00\x00"))
            .collect::<Vec<_>>()
            .join("\x00")
    }

    /// Lowers a map comprehension. The source is lowered in the enclosing
    /// scope. The key and element variables are bound in a scope of their
    /// own for the filter, the key and the value.
    fn lower_map_comprehension(&mut self, mc: &MapComprehension) -> ExprKind {
        let source = self.lower_expr(&mc.source);
        let _scope = self.scope_stack.push_scope(&mut self.arenas);
        let key_variable = mc.key_variable.as_ref().map(|v| {
            self.scope_stack.bind(
                &mut self.arenas,
                &v.name.name,
                BindingKind::ComprehensionVar,
                v.name.span,
            )
        });
        let variable = self.scope_stack.bind(
            &mut self.arenas,
            &mc.variable.name.name,
            BindingKind::ComprehensionVar,
            mc.variable.name.span,
        );
        let names = mc
            .key_variable
            .iter()
            .chain([&mc.variable])
            .map(|v| v.name.name.clone());
        let (filter, key, value) = self.with_local_names(names, |this| {
            (
                mc.filter.as_ref().map(|f| this.lower_expr(f)),
                this.lower_expr(&mc.key),
                this.lower_expr(&mc.value),
            )
        });
        self.scope_stack.pop_scope();

        ExprKind::MapComprehension {
            key_variable,
            variable,
            source,
            filter,
            key,
            value,
        }
    }

    fn is_aggregate_call(&self, fc: &crate::ast::expr::FunctionInvocation) -> bool {
        self.config.catalog.is_aggregate_call(fc)
    }

    fn has_aggregate(&self, expr: &Expression) -> bool {
        expr.contains_aggregate(&|fc| self.is_aggregate_call(fc))
    }

    /// Lowers the items of a `WITH` or `RETURN` projection, binding each
    /// item's alias with `kind`.
    ///
    /// Without aggregates this is a single `Project`. With aggregates, an
    /// `Aggregate` operation computes the grouping keys and every aggregate
    /// call, including calls nested in larger expressions (`abs(sum(x))`,
    /// `count(n) + 1`), each into its own binding. A following `Project`
    /// then computes those larger expressions from the aggregate bindings
    /// and applies `DISTINCT`.
    ///
    /// The aggregate calls of `order` that are no item (`ORDER BY sum(a.x)`)
    /// are computed by the `Aggregate` operation too, over the incoming
    /// variables, into hidden bindings that the sort reads (see
    /// [`Self::sort_aggregates`]).
    fn lower_projection(
        &mut self,
        passed_through: Vec<(String, BindingId)>,
        items: &[crate::ast::clause::ProjectionItem],
        order: Option<&Order>,
        distinct: bool,
        kind: BindingKind,
    ) -> Vec<BindingId> {
        let star = !passed_through.is_empty();
        let is_aggregate = |fc: &FunctionInvocation| self.is_aggregate_call(fc);
        for (span, non_grouping) in crate::sema::implicit_grouping_keys(items, star, &is_aggregate)
        {
            self.diagnostics
                .push(HirDiagnostic::InvalidAggregation { non_grouping, span });
        }

        // `WITH *` / `RETURN *` pass every visible variable through, ahead
        // of any further items (`RETURN *, n.x AS x`); they group an
        // aggregating projection like any other non-aggregate item.
        let passed_through: Vec<BindingId> = passed_through
            .into_iter()
            .map(|(name, id)| {
                self.scope_stack.import(&mut self.arenas, &name, id);
                id
            })
            .collect();
        let pass_through = |this: &mut Self| -> Vec<ProjectionItem> {
            passed_through
                .iter()
                .map(|&alias| ProjectionItem {
                    expression: this.arenas.expressions.alloc(HirExpr {
                        kind: ExprKind::Binding(alias),
                        span: Span::new(0, 0),
                    }),
                    alias,
                })
                .collect()
        };

        if !items.iter().any(|pi| self.has_aggregate(&pi.expression)) {
            // Evaluate every expression before any alias becomes visible.
            let exprs: Vec<ExprId> = items
                .iter()
                .map(|pi| self.lower_expr(&pi.expression))
                .collect();
            let mut projected = pass_through(self);
            let items: Vec<ProjectionItem> = items
                .iter()
                .zip(exprs)
                .map(|(pi, expression)| {
                    // Unaliased items are named by their text (`n.name`, `count(*)`), so
                    // later clauses can only refer to them through an alias.
                    let (name, span) = pi.column();
                    let alias = self.scope_stack.bind(&mut self.arenas, &name, kind, span);
                    ProjectionItem { expression, alias }
                })
                .collect();
            let aliases = items.iter().map(|item| item.alias).collect();
            projected.extend(items);
            self.current_part_ops.push(Operation::Project(ProjectOp {
                items: projected,
                distinct,
            }));
            return aliases;
        }

        enum Column {
            Key(ExprId),
            Aggregate(FunctionId, Vec<ExprId>, bool),
            /// An expression around aggregates, rewritten to reference the
            /// synthetic bindings of the extracted aggregate calls.
            Computed(Expression),
        }
        let mut columns = Vec::new();
        // Extracted nested aggregate calls, bound under unspellable names.
        let mut nested: Vec<(String, FunctionId, Vec<ExprId>, bool, Span)> = Vec::new();
        for pi in items {
            let column = if !self.has_aggregate(&pi.expression) {
                Column::Key(self.lower_expr(&pi.expression))
            } else if let Some((function, args, d)) = self.lower_aggregate_call(&pi.expression) {
                Column::Aggregate(function, args, d)
            } else {
                let mut rewritten = pi.expression.clone();
                let offset = nested.len();
                let calls = rewritten.extract_aggregates(&|fc| self.is_aggregate_call(fc), &|i| {
                    format!(" aggregate {}", offset + i)
                });
                for call in calls {
                    let span = expr_span(&call);
                    let name = format!(" aggregate {}", nested.len());
                    let (function, args, d) = self
                        .lower_aggregate_call(&call)
                        .expect("extracted expression is an aggregate call");
                    nested.push((name, function, args, d, span));
                }
                Column::Computed(rewritten)
            };
            columns.push((column, pi.column()));
        }

        // Neo4j 2026.x groups the rows for these as for the items, so their
        // arguments see the incoming variables, not the columns.
        let item_texts: Vec<String> = items.iter().map(|pi| pi.expression.to_cypher()).collect();
        let mut sort_aggregates: Vec<(String, FunctionId, Vec<ExprId>, bool, Span)> = Vec::new();
        for sort in order.iter().flat_map(|order| &order.items) {
            let calls = sort
                .expression
                .clone()
                .extract_aggregates(&|fc| self.is_aggregate_call(fc), &|_| String::new());
            for call in calls {
                let text = call.to_cypher();
                if item_texts.contains(&text) || sort_aggregates.iter().any(|(t, ..)| *t == text) {
                    continue;
                }
                let (function, args, d) = self
                    .lower_aggregate_call(&call)
                    .expect("extracted expression is an aggregate call");
                sort_aggregates.push((text, function, args, d, expr_span(&call)));
            }
        }

        let mut grouping_keys = pass_through(self);
        let mut aggregates = Vec::new();
        let mut computed = Vec::new();
        let mut outputs = Vec::new();
        // Each key's printed expression and its column, which the computed
        // items read instead of the variables gone after aggregation.
        let mut key_columns = Vec::new();
        for ((column, (name, span)), pi) in columns.into_iter().zip(items) {
            match column {
                Column::Key(expression) => {
                    let alias = self.scope_stack.bind(&mut self.arenas, &name, kind, span);
                    key_columns.push((pi.expression.to_cypher(), alias));
                    grouping_keys.push(ProjectionItem { expression, alias });
                    outputs.push(Some(alias));
                }
                Column::Aggregate(function, args, distinct) => {
                    let alias = self.scope_stack.bind(&mut self.arenas, &name, kind, span);
                    aggregates.push(AggregateItem {
                        function,
                        args,
                        distinct,
                        alias,
                    });
                    outputs.push(Some(alias));
                }
                Column::Computed(expr) => {
                    computed.push((expr, name, span));
                    outputs.push(None);
                }
            }
        }

        // The synthetic bindings are only visible while lowering the
        // computed expressions.
        self.scope_stack.push_scope(&mut self.arenas);
        for (name, function, args, distinct, span) in nested {
            let alias = self
                .scope_stack
                .bind(&mut self.arenas, &name, BindingKind::Value, span);
            aggregates.push(AggregateItem {
                function,
                args,
                distinct,
                alias,
            });
        }
        let mut hidden = Vec::new();
        for (i, (text, function, args, distinct, span)) in sort_aggregates.into_iter().enumerate() {
            let alias = self.scope_stack.bind(
                &mut self.arenas,
                &format!(" sort aggregate {i}"),
                BindingKind::Value,
                span,
            );
            aggregates.push(AggregateItem {
                function,
                args,
                distinct,
                alias,
            });
            hidden.push(alias);
            self.sort_aggregates.push((text, alias));
        }
        self.projected_columns = key_columns;
        let computed: Vec<_> = computed
            .into_iter()
            .map(|(expr, name, span)| (self.lower_expr(&expr), name, span))
            .collect();
        self.projected_columns.clear();
        self.scope_stack.pop_scope();

        let needs_projection = distinct || !computed.is_empty();
        self.current_part_ops
            .push(Operation::Aggregate(AggregateOp {
                grouping_keys,
                aggregates,
            }));
        if !needs_projection {
            return outputs.into_iter().flatten().collect();
        }

        let mut computed = computed.into_iter();
        let mut projected = pass_through(self);
        let items: Vec<ProjectionItem> = outputs
            .into_iter()
            .map(|output| match output {
                Some(alias) => ProjectionItem {
                    expression: self.arenas.expressions.alloc(HirExpr {
                        kind: ExprKind::Binding(alias),
                        span: Span::new(0, 0),
                    }),
                    alias,
                },
                None => {
                    let (expression, name, span) =
                        computed.next().expect("one computed expression per column");
                    let alias = self.scope_stack.bind(&mut self.arenas, &name, kind, span);
                    ProjectionItem { expression, alias }
                }
            })
            .collect();
        let aliases = items.iter().map(|item| item.alias).collect();
        projected.extend(items);
        // Keep the hidden sort aggregates for the `Sort` after this. Each
        // group is one row, so they do not change what `DISTINCT` keeps.
        projected.extend(hidden.into_iter().map(|alias| ProjectionItem {
            expression: self.arenas.expressions.alloc(HirExpr {
                kind: ExprKind::Binding(alias),
                span: Span::new(0, 0),
            }),
            alias,
        }));
        self.current_part_ops.push(Operation::Project(ProjectOp {
            items: projected,
            distinct,
        }));
        aliases
    }

    /// Checks a projection's `GROUP BY` (Cypher 25) against its items. The
    /// HIR groups by the non-aggregating items, as Cypher does without
    /// `GROUP BY`, so keys that name exactly those items (by alias or as the
    /// same expression) mean the same. A non-aggregating item that is no key
    /// is an error, as in Neo4j; a key that is not projected cannot be
    /// lowered and is reported as unsupported.
    fn check_group_by(
        &mut self,
        items: &[crate::ast::clause::ProjectionItem],
        star: bool,
        group_by: Option<&GroupBy>,
        span: Span,
    ) {
        let Some(GroupBy::Keys(keys)) = group_by else {
            return;
        };
        let keys: Vec<String> = keys.iter().map(ToCypher::to_cypher).collect();
        let is_key = |item: &crate::ast::clause::ProjectionItem| {
            let text = item.expression.to_cypher();
            let alias = item.alias.as_ref().map(ToCypher::to_cypher);
            keys.iter()
                .any(|key| *key == text || alias.as_ref() == Some(key))
        };
        let grouping: Vec<_> = items
            .iter()
            .filter(|item| !self.has_aggregate(&item.expression))
            .collect();
        // An item built from keys (`n.a + 1` with `GROUP BY n.a`) is valid in
        // Neo4j, but the HIR would group by the whole item, which can group
        // differently, so it is unsupported rather than invalid.
        let built_from_key = |item: &&&crate::ast::clause::ProjectionItem| {
            /// Finds a sub-expression that prints as one of `keys`.
            struct Finder<'k> {
                keys: &'k [String],
                found: bool,
            }
            impl<'ast> Visit<'ast> for Finder<'_> {
                fn visit_expression(&mut self, node: &'ast Expression) {
                    if self.keys.contains(&node.to_cypher()) {
                        self.found = true;
                    } else {
                        crate::ast::visit::walk_expression(self, node);
                    }
                }
            }
            let mut finder = Finder {
                keys: &keys,
                found: false,
            };
            finder.visit_expression(&item.expression);
            finder.found
        };
        let (derived, non_grouping): (
            Vec<&&crate::ast::clause::ProjectionItem>,
            Vec<&&crate::ast::clause::ProjectionItem>,
        ) = grouping
            .iter()
            .filter(|item| !is_key(item))
            .partition(built_from_key);
        if !non_grouping.is_empty() {
            self.diagnostics.push(HirDiagnostic::InvalidAggregation {
                non_grouping: non_grouping
                    .iter()
                    .map(|item| item.expression.to_cypher())
                    .collect(),
                span,
            });
        }
        if !derived.is_empty() {
            self.diagnostics.push(HirDiagnostic::UnsupportedFeature {
                feature: "GROUP BY with items computed from the keys".to_owned(),
                span,
            });
        }
        let unprojected = star
            || keys.iter().any(|key| {
                !grouping.iter().any(|item| {
                    *key == item.expression.to_cypher()
                        || item.alias.as_ref().map(ToCypher::to_cypher).as_ref() == Some(key)
                })
            });
        if unprojected {
            self.diagnostics.push(HirDiagnostic::UnsupportedFeature {
                feature: "GROUP BY with keys other than the non-aggregating items".to_owned(),
                span,
            });
        }
    }

    fn has_any_aggregate(&self, items: &[crate::ast::clause::ProjectionItem]) -> bool {
        items.iter().any(|pi| self.has_aggregate(&pi.expression))
    }

    /// Runs `lower` on the `WHERE` or `ORDER BY` of a projection, once only
    /// its `columns` (one per item of `items`) are visible.
    ///
    /// These may also refer to the variables the projection read, visible at
    /// `outer` (`WITH a.name AS name WHERE a.age > 1`), unless the projection
    /// `narrow`s its rows: aggregation for both, and `DISTINCT` for `ORDER BY`.
    /// Then only the columns are visible, and an expression shared with an
    /// item (`RETURN n.a, count(*) ORDER BY n.a`) stands for that item's
    /// column.
    fn lower_after_projection<T>(
        &mut self,
        items: &[crate::ast::clause::ProjectionItem],
        columns: &[BindingId],
        narrow: bool,
        outer: ScopeMark,
        lower: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let projected = self.scope_stack.mark();
        if narrow {
            self.projected_columns = items
                .iter()
                .zip(columns)
                .map(|(pi, &id)| (pi.expression.to_cypher(), id))
                .collect();
        } else {
            self.scope_stack.barrier = outer.barrier;
        }
        let lowered = lower(self);
        self.projected_columns.clear();
        self.scope_stack.barrier = projected.barrier;
        lowered
    }

    /// Lowers `expr` if it is itself an aggregate call (`count(*)` or a
    /// registered aggregate function), returning the function, its arguments
    /// and whether it is `DISTINCT`.
    fn lower_aggregate_call(
        &mut self,
        expr: &Expression,
    ) -> Option<(FunctionId, Vec<ExprId>, bool)> {
        match expr {
            Expression::CountStar { .. } => {
                Some((self.arenas.functions.intern("COUNT", Id), Vec::new(), false))
            }
            Expression::FunctionCall(fc) if self.is_aggregate_call(fc) => {
                let key = Self::qualified_function_key(fc);
                let display = Self::qualified_function_name(fc);
                let function = self
                    .arenas
                    .functions
                    .intern_with_display(&key, &display, Id);
                let args = fc.arguments.iter().map(|a| self.lower_expr(a)).collect();
                Some((function, args, fc.distinct))
            }
            Expression::Parenthesized {
                expression: inner, ..
            } => self.lower_aggregate_call(inner),
            _ => None,
        }
    }

    /// Reports projection items that produce the same column name
    /// (`RETURN 1 AS a, 2 AS a`, `RETURN count(*), count(*)`), also as one
    /// of the variables in `taken` (the visible ones, for a `LET`).
    fn report_duplicate_columns(
        &mut self,
        taken: &[(String, BindingId)],
        items: &[crate::ast::clause::ProjectionItem],
    ) {
        let taken = taken
            .iter()
            .map(|(name, id)| (name.clone(), self.arenas.bindings.get(*id).introduced_at));
        for (name, first, second) in crate::ast::clause::duplicate_columns(taken, items) {
            self.diagnostics.push(HirDiagnostic::DuplicateVariable {
                name,
                first,
                second,
            });
        }
    }
}

/// The variables `*` passes through, without those an item redefines.
fn drop_redefined(
    visible: Vec<(String, BindingId)>,
    items: &[crate::ast::clause::ProjectionItem],
) -> Vec<(String, BindingId)> {
    let redefined = crate::ast::clause::column_names(items);
    visible
        .into_iter()
        .filter(|(name, _)| !redefined.contains(name))
        .collect()
}

fn expr_span(expr: &Expression) -> Span {
    expr.span()
}

/// A [`GraphPattern`] under construction, with the inline predicates that
/// wait until all of its variables are bound.
#[derive(Default)]
struct PatternBuilder<'ast> {
    /// The pattern so far. Its `paths` are added by the caller.
    pattern: GraphPattern,
    /// The inline `WHERE` predicates still to lower, in source order.
    pending: Vec<PendingPredicate<'ast>>,
    /// The `WHERE` predicates of parenthesized groups, still to lower into
    /// [`GraphPattern::predicates`].
    group_predicates: Vec<&'ast Expression>,
}

/// The sizes of the lists of a [`PatternBuilder`] at one point, so that a
/// path can take the entries added after it.
#[derive(Clone, Copy)]
struct BuilderMark {
    /// The number of nodes at the mark.
    nodes: usize,
    /// The number of relationships at the mark.
    relationships: usize,
    /// The number of quantified groups at the mark.
    quantified: usize,
}

impl<'ast> PatternBuilder<'ast> {
    /// Adds a node, and its inline predicate if it has one. Returns its index.
    fn push_node(&mut self, node: HirNodePattern, ast: &'ast NodePattern) -> NodeIndex {
        let index = self.pattern.nodes.len();
        self.pattern.nodes.push(node);
        if let Some(expression) = ast.where_clause.as_deref() {
            self.pending.push(PendingPredicate {
                target: PredicateTarget::Node(index),
                expression,
            });
        }

        index
    }

    /// Adds an anonymous node without constraints: the boundary of a
    /// quantified group that has no node pattern of its own.
    fn push_anonymous_node(&mut self) -> NodeIndex {
        let index = self.pattern.nodes.len();
        self.pattern.nodes.push(HirNodePattern {
            binding: None,
            labels: Vec::new(),
            label_expression: None,
            properties: None,
            predicate: None,
        });

        index
    }

    /// Adds a relationship, and its inline predicate if it has one.
    fn push_relationship(&mut self, rel: HirRelationshipPattern, ast: &'ast RelationshipPattern) {
        let index = self.pattern.relationships.len();
        self.pattern.relationships.push(rel);
        let predicate = ast.detail.as_ref().and_then(|d| d.where_clause.as_deref());
        if let Some(expression) = predicate {
            self.pending.push(PendingPredicate {
                target: PredicateTarget::Relationship(index),
                expression,
            });
        }
    }

    /// Adds a quantified group and returns its index.
    fn push_quantified(&mut self, group: QuantifiedPattern) -> QuantifiedIndex {
        self.pattern.quantified.push(group);
        self.pattern.quantified.len() - 1
    }

    /// The current sizes of the lists.
    fn mark(&self) -> BuilderMark {
        BuilderMark {
            nodes: self.pattern.nodes.len(),
            relationships: self.pattern.relationships.len(),
            quantified: self.pattern.quantified.len(),
        }
    }

    /// A path of the nodes, relationships and groups added since `mark`.
    fn path_since(
        &self,
        mark: BuilderMark,
        binding: Option<BindingId>,
        selector: HirPathSelector,
    ) -> PathPattern {
        PathPattern {
            binding,
            subpath_binding: None,
            selector,
            mode: None,
            shortest_function: false,
            nodes: (mark.nodes..self.pattern.nodes.len()).collect(),
            relationships: (mark.relationships..self.pattern.relationships.len()).collect(),
            quantified: (mark.quantified..self.pattern.quantified.len()).collect(),
        }
    }
}

/// An inline `WHERE` predicate that waits until its pattern is lowered.
struct PendingPredicate<'ast> {
    /// The node or relationship that the predicate filters.
    target: PredicateTarget,
    /// The predicate.
    expression: &'ast Expression,
}

/// The element of a pattern that an inline predicate filters.
enum PredicateTarget {
    /// The node with this index in [`GraphPattern::nodes`].
    Node(NodeIndex),
    /// The relationship with this index in [`GraphPattern::relationships`].
    Relationship(RelIndex),
}

/// The inner element and the quantifier of a quantified path pattern, also
/// in parentheses; `None` for every other element.
fn as_quantified(element: &PatternElement) -> Option<(&PatternElement, &Quantifier)> {
    match element {
        PatternElement::Quantified {
            element,
            quantifier,
            ..
        } => Some((element, quantifier)),
        // A `WHERE` around a quantified group tests the group's lists, so
        // that group is lowered as an element of its own.
        PatternElement::Parenthesized {
            element,
            where_clause: None,
            ..
        } => as_quantified(element),
        PatternElement::Parenthesized { .. } => None,
        PatternElement::Path { .. } | PatternElement::Sequence(_) => None,
    }
}

/// A quantifier or variable-length bound as a `u64`.
///
/// The parser gives no negative bound. One in a hand-built AST is reported
/// by the structural checks, so the query fails; it lowers to 0 here only to
/// give the lowering a value, without panicking.
fn hop_bound(bound: Option<i64>) -> Option<u64> {
    bound.map(|b| u64::try_from(b).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::LowerConfig;
    use crate::parse;

    #[test]
    fn test_simple_match_return() {
        let query = parse("MATCH (p:Person) RETURN p.name").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        assert_eq!(hir.parts.len(), 1);
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Match(_)));
        assert!(matches!(&ops[1], Operation::Project(_)));
        assert!(matches!(&ops[2], Operation::Return(_)));
    }

    #[test]
    fn test_with_aggregation() {
        let query = parse("MATCH (p:Person) WITH count(*) AS n RETURN n").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        // WITH creates a new query part, so we get 2 parts
        assert_eq!(hir.parts.len(), 2);
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Match(_)));
        assert!(matches!(&ops[1], Operation::Aggregate(_)));
    }

    #[test]
    fn test_multi_part_query() {
        let query = parse("MATCH (p:Person) WITH p MATCH (p)-[:KNOWS]->(f) RETURN f.name").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        assert_eq!(hir.parts.len(), 2);
    }

    #[test]
    fn test_unknown_variable_error() {
        let query = parse("MATCH (p:Person) RETURN x.name").unwrap();
        let result = lower(&query, &LowerConfig::default());
        assert!(result.is_err());
    }

    #[test]
    fn test_where_after_match() {
        let query = parse("MATCH (p:Person) WHERE p.age > 18 RETURN p.name").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        match &ops[0] {
            Operation::Match(m) => {
                assert!(!m.predicates.is_empty());
            }
            _ => panic!("Expected MatchOp"),
        }
    }

    #[test]
    fn test_where_after_with() {
        let query = parse("MATCH (p:Person) WITH p WHERE p.age > 18 RETURN p.name").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Match(_)));
        assert!(matches!(&ops[1], Operation::Project(_)));
        assert!(matches!(&ops[2], Operation::Filter(_)));
    }

    #[test]
    fn test_optional_match() {
        let query = parse("OPTIONAL MATCH (p:Person) RETURN p.name").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::OptionalMatch(_)));
    }

    #[test]
    fn test_create_clause() {
        let query = parse("CREATE (p:Person {name: 'Alice'})").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Create(_)));
    }

    #[test]
    fn test_delete_clause() {
        let query = parse("MATCH (p:Person) DELETE p").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Match(_)));
        assert!(matches!(&ops[1], Operation::Delete(_)));
    }

    #[test]
    fn test_unwind_clause() {
        let query = parse("UNWIND [1, 2, 3] AS x RETURN x").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Unwind(_)));
    }

    #[test]
    fn test_return_star() {
        let query = parse("MATCH (p:Person) RETURN *").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Match(_)));
        assert!(matches!(&ops[1], Operation::Project(_)));
    }

    #[test]
    fn test_order_by_and_limit() {
        let query = parse("MATCH (p:Person) RETURN p.name ORDER BY p.name ASC LIMIT 10").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;
        assert!(matches!(&ops[0], Operation::Match(_)));
        assert!(matches!(&ops[1], Operation::Project(_)));
        assert!(matches!(&ops[2], Operation::Sort(_)));
        assert!(matches!(&ops[3], Operation::Limit(_)));
        assert!(matches!(&ops[4], Operation::Return(_)));
    }

    #[test]
    fn test_function_call_preserves_qualified_name() {
        let query = parse("RETURN apoc.text.distance('hello', 'world') AS d").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;

        let function = match &ops[0] {
            Operation::Project(ProjectOp { items, .. }) => {
                match &hir.arenas.expressions.get(items[0].expression).kind {
                    ExprKind::FunctionCall { function, .. } => *function,
                    _ => panic!("Expected function call expression"),
                }
            }
            _ => panic!("Expected ProjectOp"),
        };

        assert_eq!(
            hir.arenas.functions.name_of(function),
            Some("apoc.text.distance")
        );
    }

    #[test]
    fn test_unaliased_column_is_named_by_its_text() {
        let query = parse("RETURN apoc.text.distance('hello', 'world')").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;

        let alias_id = match &ops[0] {
            Operation::Project(ProjectOp { items, .. }) => items[0].alias,
            _ => panic!("Expected ProjectOp"),
        };

        assert_eq!(
            hir.arenas.bindings.get(alias_id).name,
            "apoc.text.distance('hello', 'world')"
        );
    }

    #[test]
    fn test_qualified_function_name_does_not_collide_with_builtin() {
        let query = parse(
            "RETURN replace('hello', 'l', 'x') AS a, apoc.text.replace('hello', 'l', 'x') AS b",
        )
        .unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;

        let (builtin, qualified) = match &ops[0] {
            Operation::Project(ProjectOp { items, .. }) => {
                let builtin = match &hir.arenas.expressions.get(items[0].expression).kind {
                    ExprKind::FunctionCall { function, .. } => *function,
                    _ => panic!("Expected first expression to be a function call"),
                };
                let qualified = match &hir.arenas.expressions.get(items[1].expression).kind {
                    ExprKind::FunctionCall { function, .. } => *function,
                    _ => panic!("Expected second expression to be a function call"),
                };
                (builtin, qualified)
            }
            _ => panic!("Expected ProjectOp"),
        };

        assert_ne!(builtin, qualified);
        assert_eq!(hir.arenas.functions.name_of(builtin), Some("replace"));
        assert_eq!(
            hir.arenas.functions.name_of(qualified),
            Some("apoc.text.replace")
        );
    }

    #[test]
    fn test_namespaced_count_is_not_aggregate() {
        // apoc.coll.count has "count" as its last segment but is NOT in the default
        // aggregate registry. It must lower to ProjectOp, not AggregateOp.
        let query = parse("MATCH (n) WITH apoc.coll.count(n.name) AS c RETURN c").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        assert_eq!(hir.parts.len(), 2);
        let ops = &hir.parts[0].operations;
        assert!(
            matches!(&ops[1], Operation::Project(_)),
            "expected ProjectOp but got: {:?}",
            ops[1]
        );
    }

    #[test]
    fn test_custom_registered_aggregate() {
        // A custom qualified aggregate registered in LowerConfig must be routed
        // to AggregateOp, not ProjectOp.
        let mut config = LowerConfig::default();
        config.catalog.register_aggregate("apoc.agg.percentiles");

        let query = parse("MATCH (n) WITH apoc.agg.percentiles(n.value) AS p RETURN p").unwrap();
        let hir = lower(&query, &config).unwrap();
        assert_eq!(hir.parts.len(), 2);
        let ops = &hir.parts[0].operations;
        assert!(
            matches!(&ops[1], Operation::Aggregate(_)),
            "expected AggregateOp but got: {:?}",
            ops[1]
        );
    }

    #[test]
    fn test_escaped_segment_does_not_collide_with_dotted_namespace() {
        // `apoc.text`.distance has 2 segments: ["apoc.text", "distance"]
        // apoc.text.distance has 3 segments: ["apoc", "text", "distance"]
        // They must produce distinct FunctionIds.
        let query =
            parse("RETURN `apoc.text`.distance('a', 'b'), apoc.text.distance('a', 'b')").unwrap();
        let hir = lower(&query, &LowerConfig::default()).unwrap();
        let ops = &hir.parts[0].operations;

        let (escaped_id, plain_id) = match &ops[0] {
            Operation::Project(ProjectOp { items, .. }) => {
                let escaped = match &hir.arenas.expressions.get(items[0].expression).kind {
                    ExprKind::FunctionCall { function, .. } => *function,
                    _ => panic!("Expected FunctionCall for item 0"),
                };
                let plain = match &hir.arenas.expressions.get(items[1].expression).kind {
                    ExprKind::FunctionCall { function, .. } => *function,
                    _ => panic!("Expected FunctionCall for item 1"),
                };
                (escaped, plain)
            }
            _ => panic!("Expected ProjectOp"),
        };

        assert_ne!(
            escaped_id, plain_id,
            "`apoc.text`.distance and apoc.text.distance must have distinct FunctionIds"
        );
    }
}
