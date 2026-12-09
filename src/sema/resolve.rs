//! Name-resolution pass over a parsed Cypher query.
//!
//! This module implements the [`Visit`] trait to walk the AST and verify that
//! every variable reference can be resolved in the visible scope. Undeclared
//! variables produce [`SemaError::UnresolvedVariable`] diagnostics; duplicate
//! declarations produce [`SemaError::RedeclaredVariable`] diagnostics.
//!
//! The entry point is [`resolve_names`].

use crate::ast::ToCypher;
use crate::ast::clause::*;
use crate::ast::expr::*;
use crate::ast::pattern::*;
use crate::ast::query::*;
use crate::ast::visit::{
    Visit, walk_create, walk_expression, walk_match, walk_merge, walk_query_clauses,
    walk_single_query,
};
use crate::error::CypherError;
use crate::sema::Catalog;
use crate::sema::error::SemaError;
use crate::sema::scope::{ScopeStack, SymbolKind};

/// The result of the name-resolution pass.
pub struct ResolutionResult {
    /// Errors collected during resolution.
    pub errors: Vec<CypherError>,
}

/// Run name resolution over `query`.
///
/// Returns `Ok(())` when every variable reference is bound, or
/// `Err(errors)` with all resolution violations found.
pub fn resolve_names(query: &Query) -> Result<(), Vec<CypherError>> {
    resolve_names_with(query, &Catalog::default())
}

/// Run name resolution over `query`, treating the aggregates of `catalog`
/// as aggregates when deciding what a `WITH`'s `WHERE` and `ORDER BY` see.
///
/// Returns `Ok(())` when every variable reference is bound, or
/// `Err(errors)` with all resolution violations found.
pub fn resolve_names_with(query: &Query, catalog: &Catalog) -> Result<(), Vec<CypherError>> {
    let mut resolver = NameResolver::new(catalog);
    resolver.visit_query(query);
    if resolver.errors.is_empty() {
        Ok(())
    } else {
        Err(resolver.errors)
    }
}

/// Visitor that resolves variable references and tracks scope.
struct NameResolver<'a> {
    /// Errors accumulated during the walk.
    errors: Vec<CypherError>,
    /// The current lexical scope stack.
    scopes: ScopeStack,
    /// The functions, which tell aggregates apart.
    catalog: &'a Catalog,
    /// While visiting the `WHERE` or `ORDER BY` of a projection that
    /// aggregates or is `DISTINCT`: its printed item expressions, which stand
    /// for their columns there (`RETURN n.a, count(*) ORDER BY n.a`).
    projected: Vec<String>,
    /// While visiting the `ORDER BY` of an aggregating projection: the scope
    /// the projection read, which the arguments of its aggregate calls see
    /// (`WITH a.x AS x, count(*) AS c ORDER BY sum(a.y)`).
    grouped: Option<ScopeStack>,
    /// While entering the body of a `CALL { … }` without a scope clause: the
    /// scope each branch of its first query starts with, holding what its
    /// importing `WITH` imports.
    branch_scopes: Option<Vec<ScopeStack>>,
    /// While visiting the body of a `FOREACH`: the depth of its scope.
    foreach_depth: Option<usize>,
    /// The variables the subquery being visited took from its enclosing
    /// query, which a `LOAD CSV` row may not replace.
    outer_names: Vec<String>,
}

/// Whether a pattern creates the entities it names.
#[derive(Clone, Copy)]
enum Creating {
    /// `MATCH`, `EXISTS { … }`: a bound name refers to its entity.
    No,
    /// `CREATE` / `MERGE`: a bound entity may not be re-created.
    Yes,
    /// `CREATE` / `MERGE` in the body of a `FOREACH` whose scope is at this
    /// depth, where Neo4j lets a created entity shadow a bound name (#242).
    InForeach(usize),
}

impl Creating {
    /// Whether the pattern creates its entities.
    fn is_creating(self) -> bool {
        !matches!(self, Self::No)
    }
}

impl<'a> NameResolver<'a> {
    /// Create a fresh resolver with an empty scope stack.
    fn new(catalog: &'a Catalog) -> Self {
        Self {
            errors: Vec::new(),
            scopes: ScopeStack::new(),
            catalog,
            projected: Vec::new(),
            grouped: None,
            branch_scopes: None,
            foreach_depth: None,
            outer_names: Vec::new(),
        }
    }

    /// `RETURN *` without further items needs a variable in scope. (`WITH *`
    /// may pass nothing on, as in `CREATE () WITH * CREATE ()`.)
    fn check_star_scope_of(
        &mut self,
        scopes: &ScopeStack,
        only_star: bool,
        span: crate::error::Span,
    ) {
        if only_star && scopes.visible_bindings().is_empty() {
            self.emit(SemaError::NoVariablesInScope { span });
        }
    }

    fn has_aggregate(&self, items: &[ProjectionItem]) -> bool {
        items.iter().any(|item| {
            item.expression
                .contains_aggregate(&|fc| self.catalog.is_aggregate_call(fc))
        })
    }

    /// Runs `visit` on the `WHERE` or `ORDER BY` of a projection, with the
    /// columns of the projection in `self.scopes`.
    ///
    /// These also see the variables the projection read (`before`), as the
    /// openCypher TCK requires (`WITH a.name AS name WHERE a.age > 1`),
    /// unless the projection `narrow`s its rows: aggregation for both, and
    /// `DISTINCT` for `ORDER BY`. Then only the columns are visible, plus
    /// expressions repeating an item.
    fn visit_after_projection(
        &mut self,
        before: &ScopeStack,
        items: &[ProjectionItem],
        narrow: bool,
        visit: impl FnOnce(&mut Self),
    ) {
        let columns = self.scopes.clone();
        let outer_projected = std::mem::take(&mut self.projected);
        if narrow {
            self.projected = items
                .iter()
                .map(|item| item.expression.to_cypher())
                .collect();
        } else {
            let mut both = before.clone();
            both.push_scope();
            for (name, entry) in columns.visible_bindings() {
                // Fresh scope, so binding can't conflict.
                let _ = both.bind(&name, entry.kind, entry.span);
            }
            self.scopes = both;
        }
        visit(self);
        self.projected = outer_projected;
        self.scopes = columns;
    }

    /// Visits the `ORDER BY` of a projection; if it is `aggregating`, the
    /// arguments of its aggregate calls see `before`, the scope the
    /// projection read, as Neo4j 2026.x accepts.
    fn visit_grouped_order(&mut self, before: &ScopeStack, aggregating: bool, order: &Order) {
        let outer = std::mem::replace(&mut self.grouped, aggregating.then(|| before.clone()));
        self.visit_order(order);
        self.grouped = outer;
    }

    /// Reports projection items that produce the same column name
    /// (`RETURN 1 AS a, 2 AS a`, `RETURN count(*), count(*)`, `WITH n, n`)
    /// and, for a `LET`, a visible variable (`MATCH (n) LET n = 1`).
    fn report_duplicate_columns(&mut self, let_clause: bool, items: &[ProjectionItem]) {
        let visible = if let_clause {
            self.scopes.visible_bindings()
        } else {
            Vec::new()
        };
        let taken = visible.into_iter().map(|(name, entry)| (name, entry.span));
        for (name, first_span, redecl_span) in crate::ast::clause::duplicate_columns(taken, items) {
            self.emit(SemaError::RedeclaredVariable {
                name,
                first_span,
                redecl_span,
            });
        }
    }

    /// Records `sema` as an error.
    fn emit(&mut self, sema: SemaError) {
        self.errors.push(sema.into_error());
    }
}

impl<'ast> Visit<'ast> for NameResolver<'_> {
    /// Resolves each statement of a script on its own: what one statement
    /// binds (`CALL … YIELD x;`, `SHOW … YIELD x;`) is not visible in the
    /// next.
    fn visit_query(&mut self, node: &'ast Query) {
        for stmt in &node.statements {
            self.scopes = ScopeStack::new();
            match &stmt.body {
                QueryBody::SingleQuery(sq) => self.visit_single_query(sq),
                QueryBody::Composite(ns) => self.visit_next_statement(ns),
                QueryBody::Standalone(sc) => self.visit_standalone_call(sc),
                QueryBody::SchemaCommand(sc) => self.visit_schema_command(sc),
                QueryBody::Show(s) => self.visit_show(s),
                QueryBody::Use(u) => self.visit_use(u),
            }
        }
    }

    fn visit_single_query(&mut self, node: &'ast SingleQuery) {
        // Override to handle WITH scope boundaries in multi-part queries
        match &node.kind {
            SingleQueryKind::MultiPart(mp) => {
                for part in &mp.parts {
                    walk_query_clauses(self, &part.clauses);
                    self.visit_with(&part.with);
                }
                walk_query_clauses(self, &mp.final_part.clauses);
                if let SinglePartBody::Return(r) = &mp.final_part.body {
                    self.visit_return(r);
                }
            }
            // shortcut: the columns of a lone `SHOW` with `YIELD *` or
            // without `YIELD` are not modelled, so its `RETURN` is not
            // resolved (see `visit_show`).
            SingleQueryKind::SinglePart(sp) if node.has_unmodelled_columns() => {
                walk_query_clauses(self, &sp.clauses);
            }
            SingleQueryKind::SinglePart(_) | SingleQueryKind::Block(_) => {
                // Single-part queries don't have WITH boundaries — delegate to default walker
                walk_single_query(self, node);
            }
        }
    }

    fn visit_match(&mut self, node: &'ast Match) {
        // Bind pattern variables
        bind_pattern(
            &mut self.scopes,
            &node.pattern,
            SymbolKind::PatternBound,
            Creating::No,
            &mut self.errors,
        );
        walk_match(self, node);
    }

    fn visit_create(&mut self, node: &'ast Create) {
        bind_pattern(
            &mut self.scopes,
            &node.pattern,
            SymbolKind::PatternBound,
            self.foreach_depth
                .map_or(Creating::Yes, Creating::InForeach),
            &mut self.errors,
        );
        walk_create(self, node);
    }

    fn visit_merge(&mut self, node: &'ast Merge) {
        bind_pattern_part(
            &mut self.scopes,
            &node.pattern,
            SymbolKind::PatternBound,
            self.foreach_depth
                .map_or(Creating::Yes, Creating::InForeach),
            &mut self.errors,
        );
        walk_merge(self, node);
    }

    fn visit_load_csv(&mut self, node: &'ast LoadCsv) {
        // The source is evaluated first, then the row variable is bound.
        self.visit_expression(&node.source);
        let (name, span) = (&node.variable.name.name, node.variable.name.span);
        // Neo4j 2026.x lets the row replace a visible variable of this query,
        // but not one of an enclosing query (#243).
        if let Some((entry, _)) = self.scopes.resolve(name)
            && self.outer_names.contains(name)
        {
            self.emit(SemaError::RedeclaredVariable {
                name: name.clone(),
                first_span: entry.span,
                redecl_span: span,
            });
        }
        self.scopes.rebind(name, SymbolKind::UnwindBound, span);
    }

    fn visit_unwind(&mut self, node: &'ast Unwind) {
        // Unwind expression is evaluated first, then variable is bound
        self.visit_expression(&node.expression);
        if let Err(first_span) = self.scopes.bind(
            &node.variable.name.name,
            SymbolKind::UnwindBound,
            node.variable.name.span,
        ) {
            self.emit(SemaError::RedeclaredVariable {
                name: node.variable.name.name.clone(),
                first_span,
                redecl_span: node.variable.name.span,
            });
        }
    }

    fn visit_with(&mut self, node: &'ast With) {
        // WITH projection items are evaluated in the current scope.
        // Once projection completes, the visible query scope is replaced by
        // only the projected bindings.
        let mut projected = Vec::new();

        if node.star {
            let redefined = crate::ast::clause::column_names(&node.items);
            projected.extend(
                self.scopes
                    .visible_bindings()
                    .into_iter()
                    .filter(|(name, _)| !redefined.contains(name))
                    .map(|(name, entry)| (name, entry.span)),
            );
        }

        self.report_duplicate_columns(node.let_clause, &node.items);
        for item in &node.items {
            self.visit_expression(&item.expression);

            let bind = if let Some(alias) = &item.alias {
                Some((alias.name.name.clone(), alias.name.span))
            } else {
                derive_projection_name(&item.expression)
            };

            if let Some(binding) = bind {
                projected.push(binding);
            }
        }

        let before = std::mem::take(&mut self.scopes);

        for (bind_name, bind_span) in projected {
            // Duplicate columns were reported above.
            let _ = self
                .scopes
                .bind(&bind_name, SymbolKind::WithAlias, bind_span);
        }

        // SKIP and LIMIT are evaluated in the projected scope; WHERE and
        // ORDER BY may also see the variables the WITH read.
        let aggregating = self.has_aggregate(&node.items);
        if let Some(order) = &node.order {
            self.visit_after_projection(
                &before,
                &node.items,
                aggregating || node.distinct,
                |this| this.visit_grouped_order(&before, aggregating, order),
            );
        }
        if let Some(skip) = &node.skip {
            self.visit_expression(skip);
        }
        if let Some(limit) = &node.limit {
            self.visit_expression(limit);
        }
        if let Some(wc) = &node.where_clause {
            self.visit_after_projection(&before, &node.items, aggregating, |this| {
                this.visit_expression(wc)
            });
        }
    }

    fn visit_return(&mut self, node: &'ast Return) {
        self.report_duplicate_columns(false, &node.items);
        // All items are evaluated before any alias becomes visible: in
        // `RETURN a.id AS a, a IS NOT NULL AS b` the second `a` is still the
        // matched node.
        for item in &node.items {
            self.visit_expression(&item.expression);
        }
        // ORDER BY sees the columns; unless the RETURN aggregates or is
        // DISTINCT, also the variables it read, which aliases may shadow
        // (`AS a` above).
        let before = std::mem::take(&mut self.scopes);
        if node.star {
            self.check_star_scope_of(&before, node.items.is_empty(), node.span);
            for (name, entry) in before.visible_bindings() {
                let _ = self.scopes.bind(&name, entry.kind, entry.span);
            }
        }
        self.scopes.push_scope();
        for (name, span) in node.items.iter().filter_map(|item| match &item.alias {
            Some(alias) => Some((alias.name.name.clone(), alias.name.span)),
            None => derive_projection_name(&item.expression),
        }) {
            // Duplicate columns were reported above.
            let _ = self.scopes.bind(&name, SymbolKind::ReturnAlias, span);
        }
        if let Some(order) = &node.order {
            let aggregating = self.has_aggregate(&node.items);
            self.visit_after_projection(
                &before,
                &node.items,
                node.distinct || aggregating,
                |this| this.visit_grouped_order(&before, aggregating, order),
            );
        }
        if let Some(skip) = &node.skip {
            self.visit_expression(skip);
        }
        if let Some(limit) = &node.limit {
            self.visit_expression(limit);
        }
    }

    fn visit_in_query_call(&mut self, node: &'ast crate::ast::procedure::InQueryCall) {
        self.visit_procedure_invocation(&node.call);
        if let Some(yield_items) = &node.yield_items {
            for item in &yield_items.items {
                self.visit_symbolic_name(&item.procedure_field);
                // `YIELD field` binds `field`; `YIELD field AS alias` binds `alias`.
                let (name, span) = match &item.alias {
                    Some(alias) => (&alias.name.name, alias.name.span),
                    None => (&item.procedure_field.name, item.procedure_field.span),
                };
                if let Err(first_span) = self.scopes.bind(name, SymbolKind::YieldAlias, span) {
                    self.emit(SemaError::RedeclaredVariable {
                        name: name.clone(),
                        first_span,
                        redecl_span: span,
                    });
                }
            }
            if let Some(wc) = &yield_items.where_clause {
                self.visit_expression(wc);
            }
        }
    }

    fn visit_standalone_call(&mut self, node: &'ast crate::ast::procedure::StandaloneCall) {
        self.visit_procedure_invocation(&node.call);
        if let Some(yield_spec) = &node.yield_items {
            match yield_spec {
                crate::ast::procedure::YieldSpec::Star { .. } => {}
                crate::ast::procedure::YieldSpec::Items(yi) => {
                    for item in &yi.items {
                        self.visit_symbolic_name(&item.procedure_field);
                        let (name, span) = match &item.alias {
                            Some(alias) => (&alias.name.name, alias.name.span),
                            None => (&item.procedure_field.name, item.procedure_field.span),
                        };
                        if let Err(first_span) =
                            self.scopes.bind(name, SymbolKind::YieldAlias, span)
                        {
                            self.emit(SemaError::RedeclaredVariable {
                                name: name.clone(),
                                first_span,
                                redecl_span: span,
                            });
                        }
                    }
                    if let Some(wc) = &yi.where_clause {
                        self.visit_expression(wc);
                    }
                }
            }
        }
    }

    /// Binds the `YIELD`ed columns of a `SHOW` command, standalone or a
    /// clause of a query, before its `ORDER BY`, `SKIP`, `LIMIT`, `WHERE`
    /// and standalone `RETURN` read them.
    fn visit_show(&mut self, node: &'ast crate::ast::schema::Show) {
        // shortcut: the columns of `YIELD *` and of a `SHOW` without `YIELD`
        // depend on the command and are not modelled, so what reads them is
        // not resolved; model them per `ShowKind` to resolve it.
        let Some(crate::ast::schema::ShowYieldSpec::Items(items)) = &node.yield_items else {
            return;
        };
        for item in items {
            let (name, span) = match &item.alias {
                Some(alias) => (&alias.name.name, alias.name.span),
                None => (&item.procedure_field.name, item.procedure_field.span),
            };
            if let Err(first_span) = self.scopes.bind(name, SymbolKind::YieldAlias, span) {
                self.emit(SemaError::RedeclaredVariable {
                    name: name.clone(),
                    first_span,
                    redecl_span: span,
                });
            }
        }

        let order = node
            .order
            .iter()
            .flat_map(|o| &o.items)
            .map(|i| &i.expression);
        let paging = node.skip.iter().chain(&node.limit).map(AsRef::as_ref);
        for expr in order.chain(paging).chain(&node.where_clause) {
            self.visit_expression(expr);
        }

        // shortcut: a standalone `RETURN`'s `ORDER BY` may name its columns,
        // so only its items are resolved.
        for item in node.return_clause.iter().flat_map(|r| &r.items) {
            self.visit_expression(&item.expression);
        }
    }

    fn visit_call_subquery(&mut self, node: &'ast CallSubquery) {
        // The subquery sees only the outer variables it imports, and nothing
        // it binds leaks out except the columns it returns.
        let outer = self.scopes.clone();
        let outer_names = std::mem::take(&mut self.outer_names);
        match &node.scope {
            // `CALL (a, b) { … }` sees only `a` and `b`; `CALL () { … }` nothing.
            Some(SubqueryScope::Variables(vars)) => {
                self.outer_names = vars.iter().map(|v| v.name.name.clone()).collect();
                for var in vars {
                    if outer.resolve(&var.name.name).is_none() {
                        self.emit(SemaError::UnresolvedVariable {
                            name: var.name.name.clone(),
                            span: var.name.span,
                        });
                    }
                }
                self.scopes = imported_scope(&outer, vars.iter());
            }
            // `CALL (*) { … }` sees every variable in scope.
            Some(SubqueryScope::All) => self.outer_names = self.scopes.bound_names(),
            // `CALL { … }`: each branch sees what its importing `WITH`
            // imports (everything for `WITH *`), or nothing.
            None => {
                for (reason, span) in node.invalid_importing_withs() {
                    self.emit(SemaError::InvalidClauseComposition { reason, span });
                }
                let imports = node.importing_with_variables().unwrap_or_default();
                let scopes = imports
                    .into_iter()
                    .map(|vars| {
                        vars.map_or_else(
                            || outer.clone(),
                            |v| imported_scope(&outer, v.into_iter()),
                        )
                    })
                    .collect();
                self.branch_scopes = Some(scopes);
                self.scopes = ScopeStack::new();
            }
        }
        self.visit_next_statement(&node.query);
        self.scopes = outer;
        self.outer_names = outer_names;
        for (name, span) in node.query.returned_columns() {
            if let Err(first_span) = self.scopes.bind(&name, SymbolKind::ReturnAlias, span) {
                self.emit(SemaError::RedeclaredVariable {
                    name,
                    first_span,
                    redecl_span: span,
                });
            }
        }
        if let Some(it) = &node.in_transactions {
            let exprs = it
                .concurrency
                .iter()
                .flatten()
                .chain(&it.of_rows)
                .chain(it.retry.iter().flatten());
            for e in exprs {
                self.visit_expression(e);
            }
            if let Some(DisjointBy::Expressions(exprs)) = &it.disjoint_by {
                for e in exprs {
                    self.visit_expression(e);
                }
            }
            // `REPORT STATUS AS s` binds `s` beside the returned columns.
            if let Some(status) = &it.report_status
                && let Err(first_span) =
                    self.scopes
                        .bind(&status.name.name, SymbolKind::ReturnAlias, status.name.span)
            {
                self.emit(SemaError::RedeclaredVariable {
                    name: status.name.name.clone(),
                    first_span,
                    redecl_span: status.name.span,
                });
            }
        }
    }

    fn visit_next_statement(&mut self, node: &'ast NextStatement) {
        // A subquery body does not refer to the columns of an enclosing
        // projection by repeating its expressions.
        let outer_projected = std::mem::take(&mut self.projected);
        let outer_grouped = self.grouped.take();
        for definition in &node.definitions {
            self.visit_local_definition(definition);
        }
        for (i, part) in node.parts.iter().enumerate() {
            // After `NEXT`, only the columns of the previous `RETURN` are in
            // scope, which visiting it left; without one, nothing is.
            if i > 0 && node.parts[i - 1].final_return().is_none() {
                self.scopes = ScopeStack::new();
            }
            self.visit_regular_query(part);
        }
        self.projected = outer_projected;
        self.grouped = outer_grouped;
    }

    fn visit_local_definition(&mut self, node: &'ast LocalDefinition) {
        // Defaults are resolved where the definition stands.
        for default in node.parameters().iter().filter_map(|p| p.default.as_ref()) {
            self.visit_expression(default);
        }
        // The body sees its parameters and nothing of the enclosing query.
        let outer = std::mem::take(&mut self.scopes);
        let branch_scopes = self.branch_scopes.take();
        for parameter in node.parameters() {
            let name = &parameter.name.name;
            if let Err(first_span) = self
                .scopes
                .bind(&name.name, SymbolKind::Parameter, name.span)
            {
                self.emit(SemaError::RedeclaredVariable {
                    name: name.name.clone(),
                    first_span,
                    redecl_span: name.span,
                });
            }
        }
        match node {
            LocalDefinition::Function(LocalFunction {
                body: LocalFunctionBody::Expression(e),
                ..
            }) => self.visit_expression(e),
            _ => {
                if let Some(body) = node.query_body() {
                    self.visit_next_statement(body);
                }
            }
        }
        self.scopes = outer;
        self.branch_scopes = branch_scopes;
    }

    fn visit_regular_query(&mut self, node: &'ast RegularQuery) {
        // Every UNION or WHEN branch, and every WHEN condition, starts from
        // the scope the query was entered with.
        // In the body of `CALL { … }`, a branch sees what it imports instead.
        let entry = self.scopes.clone();
        let branch_scopes = self.branch_scopes.take().unwrap_or_default();
        if let RegularQuery::When(when) = node {
            for branch in &when.branches {
                self.visit_expression(&branch.condition);
            }
        }
        for (i, branch) in node.branches().into_iter().enumerate() {
            self.scopes = branch_scopes
                .get(i)
                .cloned()
                .unwrap_or_else(|| entry.clone());
            self.visit_single_query(branch);
        }
    }

    fn visit_exists_inner(&mut self, node: &'ast ExistsInner) {
        let outer = self.scopes.clone();
        let outer_names = std::mem::replace(&mut self.outer_names, self.scopes.bound_names());
        match node {
            ExistsInner::Pattern(pattern, where_clause) => {
                // New pattern variables are local to the predicate.
                self.scopes.push_scope();
                bind_pattern(
                    &mut self.scopes,
                    pattern,
                    SymbolKind::PatternBound,
                    Creating::No,
                    &mut self.errors,
                );
                // Property maps and inline `WHERE`s inside the pattern.
                self.visit_pattern(pattern);
                if let Some(w) = where_clause {
                    self.visit_expression(w);
                }
            }
            ExistsInner::Query(q) => self.visit_next_statement(q),
        }
        self.scopes = outer;
        self.outer_names = outer_names;
    }

    fn visit_count_subquery_expression(&mut self, node: &'ast CountSubqueryExpression) {
        self.visit_exists_inner(&node.inner);
    }

    fn visit_collect_subquery_expression(&mut self, node: &'ast CollectSubqueryExpression) {
        let outer = self.scopes.clone();
        let outer_names = std::mem::replace(&mut self.outer_names, self.scopes.bound_names());
        self.visit_next_statement(&node.query);
        self.scopes = outer;
        self.outer_names = outer_names;
    }

    fn visit_foreach(&mut self, node: &'ast Foreach) {
        // FOREACH inner updates are scoped; the list expr is evaluated in outer
        // scope. The variable shadows a visible name (#242).
        self.visit_expression(&node.list);
        self.scopes.push_scope();
        // Can't fail: the scope was just pushed.
        let _ = self.scopes.bind(
            &node.variable.name.name,
            SymbolKind::ForeachVar,
            node.variable.name.span,
        );
        let outer = self.foreach_depth.replace(self.scopes.depth());
        for update in &node.updates {
            self.visit_foreach_update(update);
        }
        self.foreach_depth = outer;
        self.scopes.pop_scope();
    }

    fn visit_list_comprehension(&mut self, node: &'ast ListComprehension) {
        // The collection is evaluated in the enclosing scope.
        self.visit_expression(&node.collection);
        self.scopes.push_scope();
        if let Err(first_span) = self.scopes.bind(
            &node.variable.name.name,
            SymbolKind::ComprehensionVar,
            node.variable.name.span,
        ) {
            self.emit(SemaError::RedeclaredVariable {
                name: node.variable.name.name.clone(),
                first_span,
                redecl_span: node.variable.name.span,
            });
        }
        if let Some(filter) = &node.filter {
            self.visit_expression(filter);
        }
        if let Some(map) = &node.map {
            self.visit_expression(map);
        }
        self.scopes.pop_scope();
    }

    fn visit_map_comprehension(&mut self, node: &'ast MapComprehension) {
        // The source is evaluated in the enclosing scope.
        self.visit_expression(&node.source);
        self.scopes.push_scope();
        for var in node.key_variable.iter().chain([&node.variable]) {
            if let Err(first_span) =
                self.scopes
                    .bind(&var.name.name, SymbolKind::ComprehensionVar, var.name.span)
            {
                self.emit(SemaError::RedeclaredVariable {
                    name: var.name.name.clone(),
                    first_span,
                    redecl_span: var.name.span,
                });
            }
        }

        if let Some(filter) = &node.filter {
            self.visit_expression(filter);
        }
        self.visit_expression(&node.key);
        self.visit_expression(&node.value);
        self.scopes.pop_scope();
    }

    fn visit_pattern_comprehension(&mut self, node: &'ast PatternComprehension) {
        self.scopes.push_scope();
        if let Some(var) = &node.variable
            && let Err(first_span) =
                self.scopes
                    .bind(&var.name.name, SymbolKind::ComprehensionVar, var.name.span)
        {
            self.emit(SemaError::RedeclaredVariable {
                name: var.name.name.clone(),
                first_span,
                redecl_span: var.name.span,
            });
        }
        bind_relationships_pattern(&mut self.scopes, &node.pattern, SymbolKind::PatternBound);
        // Property maps and inline `WHERE`s inside the pattern.
        self.visit_relationships_pattern(&node.pattern);
        if let Some(wc) = &node.where_clause {
            self.visit_expression(wc);
        }
        self.visit_expression(&node.map);
        self.scopes.pop_scope();
    }

    fn visit_filter_expression(&mut self, node: &'ast FilterExpression) {
        // The collection is evaluated in the enclosing scope.
        self.visit_expression(&node.collection);
        self.scopes.push_scope();
        if let Err(first_span) = self.scopes.bind(
            &node.variable.name.name,
            SymbolKind::ComprehensionVar,
            node.variable.name.span,
        ) {
            self.emit(SemaError::RedeclaredVariable {
                name: node.variable.name.name.clone(),
                first_span,
                redecl_span: node.variable.name.span,
            });
        }
        if let Some(pred) = &node.predicate {
            self.visit_expression(pred);
        }
        self.scopes.pop_scope();
    }

    fn visit_reduce_expression(&mut self, node: &'ast ReduceExpression) {
        // The initial value and the list are evaluated in the enclosing scope;
        // the accumulator and element variable are visible only in the
        // reduction expression.
        self.visit_expression(&node.init);
        self.visit_expression(&node.list);
        self.scopes.push_scope();
        for var in [&node.accumulator, &node.variable] {
            if let Err(first_span) =
                self.scopes
                    .bind(&var.name.name, SymbolKind::ComprehensionVar, var.name.span)
            {
                self.emit(SemaError::RedeclaredVariable {
                    name: var.name.name.clone(),
                    first_span,
                    redecl_span: var.name.span,
                });
            }
        }
        self.visit_expression(&node.expression);
        self.scopes.pop_scope();
    }

    fn visit_expression(&mut self, node: &'ast Expression) {
        if !self.projected.is_empty() && self.projected.contains(&node.to_cypher()) {
            return;
        }
        let aggregate = match node {
            Expression::CountStar { .. } => true,
            Expression::FunctionCall(fc) => self.catalog.is_aggregate_call(fc),
            _ => false,
        };
        if aggregate && let Some(grouped) = self.grouped.take() {
            // The call's arguments see the grouped rows, not the columns.
            let columns = std::mem::replace(&mut self.scopes, grouped);
            let projected = std::mem::take(&mut self.projected);
            walk_expression(self, node);
            self.projected = projected;
            self.grouped = Some(std::mem::replace(&mut self.scopes, columns));
            return;
        }
        walk_expression(self, node);
    }

    fn visit_variable(&mut self, node: &'ast crate::ast::names::Variable) {
        if !self.scopes.is_bound(&node.name.name) {
            self.emit(SemaError::UnresolvedVariable {
                name: node.name.name.clone(),
                span: node.name.span,
            });
        }
    }
}

/// Bind all variables found in a pattern to the current scope. With
/// `creating` (`CREATE`, `MERGE`) the pattern must not re-create bound
/// entities.
fn bind_pattern(
    scopes: &mut ScopeStack,
    pattern: &Pattern,
    kind: SymbolKind,
    creating: Creating,
    errors: &mut Vec<CypherError>,
) {
    for part in &pattern.parts {
        bind_pattern_part(scopes, part, kind, creating, errors);
    }
}

/// Binds a pattern part's node and relationship variables, then its path
/// variable (`p = …`), which must be new: neither bound before nor used for a
/// node or relationship of its own pattern (`MATCH p = (p)-->()`).
fn bind_pattern_part(
    scopes: &mut ScopeStack,
    part: &PatternPart,
    kind: SymbolKind,
    creating: Creating,
    errors: &mut Vec<CypherError>,
) {
    bind_node_pattern(scopes, &part.anonymous.element, kind, creating, errors);
    if let Some(var) = &part.variable {
        bind_path_variable(scopes, var, kind, creating, errors);
    }
}

/// Binds a path variable (`p = …`) or a subpath variable (`(p = …)`), which
/// must be new: neither bound before nor used for another variable of its
/// own pattern.
fn bind_path_variable(
    scopes: &mut ScopeStack,
    var: &crate::ast::names::Variable,
    kind: SymbolKind,
    creating: Creating,
    errors: &mut Vec<CypherError>,
) {
    let first_span = match scopes.resolve(&var.name.name) {
        // A path created in a `FOREACH` body shadows names from outside
        // the body (#242).
        Some((_, depth)) if matches!(creating, Creating::InForeach(d) if depth < d) => {
            scopes.bind(&var.name.name, kind, var.name.span).err()
        }
        Some((entry, _)) => Some(entry.span),
        None => scopes.bind(&var.name.name, kind, var.name.span).err(),
    };
    if let Some(first_span) = first_span {
        errors.push(redeclared(var, first_span));
    }
}

fn redeclared(var: &crate::ast::names::Variable, first_span: crate::error::Span) -> CypherError {
    SemaError::RedeclaredVariable {
        name: var.name.name.clone(),
        first_span,
        redecl_span: var.name.span,
    }
    .into_error()
}

fn bind_node_pattern(
    scopes: &mut ScopeStack,
    element: &PatternElement,
    kind: SymbolKind,
    creating: Creating,
    errors: &mut Vec<CypherError>,
) {
    match element {
        PatternElement::Path { start, chains } => {
            bind_node(scopes, start, chains.is_empty(), kind, creating, errors);
            for chain in chains {
                if let Some(var) = chain
                    .relationship
                    .detail
                    .as_ref()
                    .and_then(|d| d.variable.as_ref())
                {
                    // A created relationship is always new, and so is the
                    // group variable of a quantified relationship.
                    match scopes.resolve(&var.name.name) {
                        Some((entry, _)) if chain.relationship.quantifier.is_some() => {
                            errors.push(redeclared(var, entry.span));
                        }
                        Some(_) if creating.is_creating() => {
                            recreate(scopes, var, kind, creating, errors);
                        }
                        _ => bind_or_reuse(scopes, var, kind),
                    }
                }
                bind_node(scopes, &chain.node, false, kind, creating, errors);
            }
        }
        PatternElement::Parenthesized {
            variable,
            element: inner,
            ..
        } => {
            bind_node_pattern(scopes, inner, kind, creating, errors);
            if let Some(var) = variable {
                bind_path_variable(scopes, var, kind, creating, errors);
            }
        }
        PatternElement::Quantified { element, .. } => {
            // Group variables are new: they are lists outside the group, so
            // they cannot refer to a variable bound before.
            for var in element_variables(element) {
                if let Some((entry, _)) = scopes.resolve(&var.name.name) {
                    errors.push(redeclared(var, entry.span));
                }
            }
            bind_node_pattern(scopes, element, kind, creating, errors);
        }
        PatternElement::Sequence(elements) => {
            for element in elements {
                bind_node_pattern(scopes, element, kind, creating, errors);
            }
        }
    }
}

/// The node and relationship variables of `element`, in source order. A
/// variable used twice is listed twice.
pub(crate) fn element_variables(element: &PatternElement) -> Vec<&crate::ast::names::Variable> {
    match element {
        PatternElement::Path { start, chains } => {
            let rest = chains.iter().flat_map(|chain| {
                let rel = chain
                    .relationship
                    .detail
                    .as_ref()
                    .and_then(|d| d.variable.as_ref());
                [rel, chain.node.variable.as_ref()]
            });
            std::iter::once(start.variable.as_ref())
                .chain(rest)
                .flatten()
                .collect()
        }
        PatternElement::Parenthesized { element: inner, .. }
        | PatternElement::Quantified { element: inner, .. } => element_variables(inner),
        PatternElement::Sequence(elements) => elements.iter().flat_map(element_variables).collect(),
    }
}

/// Binds a node variable of a pattern. In `CREATE` / `MERGE` a bound node
/// can only be connected to: it may not stand alone (`MATCH (a) CREATE (a)`)
/// or get labels or properties (`MATCH (a) CREATE (a:Foo)-[:R]->()`).
fn bind_node(
    scopes: &mut ScopeStack,
    node: &NodePattern,
    standalone: bool,
    kind: SymbolKind,
    creating: Creating,
    errors: &mut Vec<CypherError>,
) {
    let Some(var) = &node.variable else { return };
    if creating.is_creating()
        && (standalone || !node.labels.is_empty() || node.properties.is_some())
        && scopes.is_bound(&var.name.name)
    {
        recreate(scopes, var, kind, creating, errors);
        return;
    }
    bind_or_reuse(scopes, var, kind);
}

/// Re-creates the bound `var` in a `CREATE` / `MERGE`: a redeclaration,
/// except in a `FOREACH` body, where the created entity shadows any name but
/// the loop variable, as in Neo4j (#242).
fn recreate(
    scopes: &mut ScopeStack,
    var: &crate::ast::names::Variable,
    kind: SymbolKind,
    creating: Creating,
    errors: &mut Vec<CypherError>,
) {
    let Some((entry, depth)) = scopes.resolve(&var.name.name) else {
        return;
    };
    let loop_variable = matches!(creating, Creating::InForeach(d) if d == depth)
        && entry.kind == SymbolKind::ForeachVar;
    if matches!(creating, Creating::InForeach(_)) && !loop_variable {
        scopes.rebind(&var.name.name, kind, var.name.span);
    } else {
        errors.push(redeclared(var, entry.span));
    }
}

/// Binds a node or relationship variable of a pattern. A name that is
/// already visible refers to the same entity (`MATCH (n) MATCH (n)-->(m)`),
/// which is a reference rather than a redeclaration.
fn bind_or_reuse(scopes: &mut ScopeStack, var: &crate::ast::names::Variable, kind: SymbolKind) {
    if scopes.resolve(&var.name.name).is_none() {
        // Can't fail: the name isn't visible, so it isn't in the current scope.
        let _ = scopes.bind(&var.name.name, kind, var.name.span);
    }
}

fn bind_relationships_pattern(
    scopes: &mut ScopeStack,
    pattern: &RelationshipsPattern,
    kind: SymbolKind,
) {
    if let Some(var) = &pattern.start.variable {
        bind_or_reuse(scopes, var, kind);
    }
    for chain in &pattern.chains {
        if let Some(var) = chain
            .relationship
            .detail
            .as_ref()
            .and_then(|d| d.variable.as_ref())
        {
            bind_or_reuse(scopes, var, kind);
        }
        if let Some(var) = &chain.node.variable {
            bind_or_reuse(scopes, var, kind);
        }
    }
}

/// Derive the projected name from an unaliased expression.
/// Returns (name, span) only for plain variable projections.
///
/// Cypher requires `AS` to introduce a new variable for property lookups
/// and other expressions.
fn derive_projection_name(expr: &Expression) -> Option<(String, crate::error::Span)> {
    match expr {
        Expression::Variable(v) => Some((v.name.name.clone(), v.name.span)),
        _ => None, // Property lookups, literals, function calls, etc. need `AS`
    }
}

/// A scope holding those of `vars` that resolve in `outer`, as they are
/// bound there.
fn imported_scope<'v>(
    outer: &ScopeStack,
    vars: impl Iterator<Item = &'v crate::ast::names::Variable>,
) -> ScopeStack {
    let mut scope = ScopeStack::new();
    for var in vars {
        if let Some((entry, _)) = outer.resolve(&var.name.name) {
            let _ = scope.bind(&var.name.name, entry.kind, var.name.span);
        }
    }
    scope
}
