//! Top-level query types for the Cypher AST.
//!
//! A parsed Cypher source is represented as a [`Query`] containing one or
//! more [`QueryBody`] statements. Each statement can be a data query
//! ([`SingleQuery`], or a [`NextStatement`] composing queries with `UNION`,
//! `NEXT` and `WHEN`), a standalone procedure call
//! ([`StandaloneCall`]), a schema command ([`SchemaCommand`]), a `SHOW`
//! command, or a `USE` clause.

use crate::ast::clause::{
    Annotation, Create, Delete, Finish, Foreach, LoadCsv, Match, Merge, ProjectionItem, Remove,
    Return, Set, Unwind, With,
};
use crate::ast::expr::Expression;
use crate::ast::names::{SymbolicName, Variable};
use crate::ast::procedure::{InQueryCall, StandaloneCall};
use crate::ast::schema::{SchemaCommand, Show, ShowYieldSpec, Use};
use crate::error::Span;

/// The root of a parsed Cypher source: a list of top-level statements.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Query {
    /// The top-level statements in the source, in order.
    pub statements: Vec<Statement>,
    /// Byte-offset span covering the entire source.
    pub span: Span,
}

/// A top-level statement with the query options written before it.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Statement {
    /// `EXPLAIN`, `PROFILE` and `CYPHER …` before the statement, in source
    /// order. They change how Neo4j runs the statement (`EXPLAIN` only
    /// plans it), not what it means, so semantic analysis ignores them.
    pub options: Vec<QueryOption>,
    /// The statement itself.
    pub body: QueryBody,
}

/// A query option before a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum QueryOption {
    /// `EXPLAIN`: plan the statement without running it.
    Explain,
    /// `PROFILE`: run the statement and report its plan.
    Profile,
    /// `CYPHER …`: the settings after `CYPHER` as written
    /// (`runtime=pipelined`, `5`), empty for a bare `CYPHER`.
    Cypher(String),
}

/// A single top-level statement in a query source.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum QueryBody {
    /// A plain single query (single- or multi-part, or a braced `{ … }`
    /// block), with no `UNION`, `NEXT` or `WHEN` around it.
    SingleQuery(SingleQuery),
    /// Queries composed with `UNION`, `NEXT` or `WHEN`.
    Composite(NextStatement),
    /// A top-level `CALL procedure(…)` invocation.
    Standalone(StandaloneCall),
    /// A DDL command (`CREATE INDEX`, `CREATE CONSTRAINT`, …).
    SchemaCommand(SchemaCommand),
    /// A standalone `SHOW` command: `SHOW …` alone or `SHOW … YIELD …
    /// RETURN …`. Combined with other clauses it is a
    /// [`ReadingClause::Show`].
    Show(Show),
    /// A `USE` graph-selector clause.
    Use(Use),
}

/// A data query that is either a single-part or multi-part query.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SingleQuery {
    /// The leading `USE` clause selecting the graph the query runs on.
    pub use_clause: Option<super::schema::Use>,
    /// Whether this is a single-part or multi-part (WITH-joined) query.
    pub kind: SingleQueryKind,
}

/// Discriminates single-part from multi-part queries.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SingleQueryKind {
    /// A query with no `WITH` clause separating reading from returning.
    SinglePart(SinglePartQuery),
    /// A query with one or more intermediate `WITH` clauses.
    MultiPart(MultiPartQuery),
    /// A braced query, `{ … }` (Cypher 25); the [`SingleQuery::use_clause`]
    /// is the `USE` of `USE g { … }`.
    Block(Box<NextStatement>),
}

impl SingleQuery {
    /// The `SHOW` clause that is this query's only clause before its
    /// `RETURN`, if any (`SHOW FUNCTIONS YIELD name`).
    pub(crate) fn lone_show(&self) -> Option<&Show> {
        match &self.kind {
            SingleQueryKind::SinglePart(SinglePartQuery { clauses, .. }) => {
                match clauses.as_slice() {
                    [QueryClause::Reading(ReadingClause::Show(show))] => Some(show),
                    _ => None,
                }
            }
            SingleQueryKind::MultiPart(_) | SingleQueryKind::Block(_) => None,
        }
    }

    /// Whether this query is a lone `SHOW` with `YIELD *` or without
    /// `YIELD`, whose columns depend on the command and are not modelled.
    pub(crate) fn has_unmodelled_columns(&self) -> bool {
        self.lone_show()
            .is_some_and(|show| !matches!(show.yield_items, Some(ShowYieldSpec::Items(_))))
    }

    /// The final `RETURN` of this query, or `None` if it ends without one
    /// (`FINISH`, updating clauses, a unit subquery).
    pub fn final_return(&self) -> Option<&Return> {
        let body = match &self.kind {
            SingleQueryKind::SinglePart(sp) => &sp.body,
            SingleQueryKind::MultiPart(mp) => &mp.final_part.body,
            SingleQueryKind::Block(block) => return block.final_return(),
        };
        match body {
            SinglePartBody::Return(ret) => Some(ret),
            SinglePartBody::Finish(_) | SinglePartBody::None => None,
        }
    }
}

/// A query part that reads and updates, and then returns or finishes.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SinglePartQuery {
    /// The reading and updating clauses, in source order: Cypher 25 allows
    /// them in any order.
    pub clauses: Vec<QueryClause>,
    /// How the part ends: `RETURN`, `FINISH`, or after its last clause.
    pub body: SinglePartBody,
}

/// How a [`SinglePartQuery`] ends.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[expect(
    clippy::large_enum_variant,
    reason = "one per query part, and most parts end with RETURN"
)]
pub enum SinglePartBody {
    /// Ends with a `RETURN` clause.
    Return(Return),
    /// Ends with a `FINISH` clause (GQL extension).
    Finish(Finish),
    /// Ends after its last clause, without `RETURN` or `FINISH`: an updating
    /// clause, a unit `CALL { … }`, or the body of `EXISTS { … }`.
    None,
}

/// A multi-part query: a sequence of WITH-separated parts plus a final part.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MultiPartQuery {
    /// Intermediate parts, each ending with a `WITH` clause.
    pub parts: Vec<MultiPartQueryPart>,
    /// The final part, ending with a `RETURN` (or update/finish).
    pub final_part: SinglePartQuery,
}

/// One intermediate part of a multi-part query: reading and updating
/// clauses, then the mandatory `WITH` projection that feeds results to the
/// next part.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MultiPartQueryPart {
    /// The reading and updating clauses before the `WITH`, in source order.
    pub clauses: Vec<QueryClause>,
    /// The `WITH` clause that ends this part and begins the next scope.
    pub with: With,
}

/// A reading or updating clause of a query part.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum QueryClause {
    /// `MATCH`, `UNWIND`, `CALL`, `LOAD CSV`, `SHOW`.
    Reading(ReadingClause),
    /// `CREATE`, `MERGE`, `SET`, `REMOVE`, `DELETE`, `FOREACH`.
    Updating(UpdatingClause),
    /// A query annotation, `@Name(…)` (Neo4j 2026.12). It stands before the
    /// next clause of the list, or before the `WITH`, `RETURN` or `FINISH`
    /// that follows the list when it is the last entry.
    Annotation(Annotation),
}

/// A reading clause that introduces or filters graph data without writing.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ReadingClause {
    /// `MATCH` pattern clause.
    Match(Match),
    /// `UNWIND` list-expansion clause.
    Unwind(Unwind),
    /// In-query procedure call (`CALL proc() YIELD …`).
    InQueryCall(InQueryCall),
    /// `CALL { subquery }` clause.
    CallSubquery(Box<CallSubquery>),
    /// `LOAD CSV FROM … AS …` clause.
    LoadCsv(LoadCsv),
    /// A `SHOW` command as a clause of a query (Cypher 25's composable
    /// `SHOW`, `SHOW FUNCTIONS YIELD name WITH …`). It has no
    /// [`Show::use_clause`] and no [`Show::return_clause`]: a `USE` before
    /// it and a `RETURN` after it are clauses of the query. It has `YIELD`
    /// items, never `YIELD *`, except as the only clause before an optional
    /// `RETURN` in the body of an unscoped `CALL { … }` or of `COUNT`,
    /// `EXISTS` or `COLLECT { … }`, where Neo4j runs it as the standalone
    /// command (`CALL { SHOW FUNCTIONS } RETURN 1`).
    Show(Box<Show>),
}

/// `CALL { subquery } [IN TRANSACTIONS]`
///
/// Executes an inner query in a correlated sub-context. The optional
/// [`InTransactions`] modifier enables batch processing.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CallSubquery {
    /// `true` for `OPTIONAL CALL { … }`, which keeps a row with `null`s when
    /// the subquery returns nothing.
    pub optional: bool,
    /// The variables the subquery imports (`CALL (a, b) { … }`), or `None`
    /// for `CALL { … }`, which imports only the variables its leading
    /// importing `WITH` names (`CALL { WITH a … }`), every one for
    /// `CALL { WITH * … }`, or none.
    pub scope: Option<SubqueryScope>,
    /// The inner query body.
    pub query: NextStatement,
    /// Optional `IN TRANSACTIONS` modifier.
    pub in_transactions: Option<InTransactions>,
    /// Byte-offset span of the whole `CALL { … }` construct.
    pub span: Span,
}

/// The `(…)` after `CALL`: which outer variables a subquery imports.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SubqueryScope {
    /// `CALL (*) { … }`: every variable in scope.
    All,
    /// `CALL (a, b) { … }`: only these; `CALL () { … }` imports none.
    Variables(Vec<Variable>),
}

impl CallSubquery {
    /// For a `CALL { … }` without a scope clause, the outer variables each
    /// branch of its first query imports with a leading importing `WITH`, in
    /// branch order, where `None` means every visible variable (`WITH *`);
    /// `None` with a scope clause.
    ///
    /// The Cypher 25 manual says: "Variables from the outer scope must be
    /// explicitly imported into the inner scope of the CALL subquery, either
    /// by using a variable scope clause or an importing WITH clause
    /// (deprecated)". A branch without one imports nothing, and "Using the
    /// scope clause disables the deprecated importing WITH clause".
    ///
    /// Neo4j 5.26 and 2026.x accept `CALL { WITH * … }` and `CALL { WITH *,
    /// n … }` and import every outer variable.
    pub(crate) fn importing_with_variables(&self) -> Option<Vec<Option<Vec<&Variable>>>> {
        if self.scope.is_some() {
            return None;
        }
        let imports = self.importing_withs().into_iter().map(|with| match with {
            Some(w) if w.star => None,
            Some(w) => Some(w.items.iter().filter_map(direct_reference).collect()),
            None => Some(Vec::new()),
        });
        Some(imports.collect())
    }

    /// The importing `WITH`s of this subquery that the manual forbids, with
    /// the reason: an importing `WITH` "can consist only of direct references
    /// to outside variables", and "It is not possible to follow an importing
    /// WITH clause with any of the following clauses: DISTINCT, ORDER BY,
    /// WHERE, SKIP, and LIMIT".
    pub(crate) fn invalid_importing_withs(&self) -> Vec<(&'static str, Span)> {
        if self.scope.is_some() {
            return Vec::new();
        }
        let reason = |w: &With| {
            if w.items.iter().any(|item| direct_reference(item).is_none()) {
                Some("an importing WITH can consist only of direct references to outside variables")
            } else if w.distinct
                || w.order.is_some()
                || w.where_clause.is_some()
                || w.skip.is_some()
                || w.limit.is_some()
            {
                Some(
                    "an importing WITH cannot be followed by DISTINCT, ORDER BY, WHERE, SKIP or LIMIT",
                )
            } else {
                None
            }
        };
        self.importing_withs()
            .into_iter()
            .flatten()
            .filter_map(|w| reason(w).map(|r| (r, w.span)))
            .collect()
    }

    /// The importing `WITH` of each branch of the first query, if it has
    /// one. It "must be the first clause of a subquery (or the second clause,
    /// if directly following a USE clause)", and it imports when it names
    /// a variable directly or is `WITH *`, as Neo4j treats it.
    fn importing_withs(&self) -> Vec<Option<&With>> {
        self.query.parts.first().map_or_else(Vec::new, |q| {
            q.branches().into_iter().map(importing_with).collect()
        })
    }
}

/// The leading `WITH` of a query if it is `WITH *` or names a variable
/// directly, which makes it an importing `WITH` in a `CALL { … }` without
/// a scope clause.
fn importing_with(query: &SingleQuery) -> Option<&With> {
    let SingleQueryKind::MultiPart(mp) = &query.kind else {
        return None;
    };
    mp.parts
        .first()
        // An annotation before the `WITH` does not make it non-importing.
        .filter(|part| {
            part.clauses
                .iter()
                .all(|c| matches!(c, QueryClause::Annotation(_)))
        })
        .map(|part| &part.with)
        .filter(|w| w.star || w.items.iter().any(|item| direct_reference(item).is_some()))
}

/// The variable of a projection item that is a bare variable, without `AS`
/// or aliased to its own name (`n AS n`, which Neo4j accepts as importing).
fn direct_reference(item: &ProjectionItem) -> Option<&Variable> {
    match (&item.expression, &item.alias) {
        (Expression::Variable(v), None) => Some(v),
        (Expression::Variable(v), Some(alias)) if alias.name.name == v.name.name => Some(v),
        _ => None,
    }
}

/// `IN [[n] CONCURRENT] TRANSACTIONS [OF n ROWS] [ON ERROR …]
/// [REPORT STATUS AS s] [DISJOINT BY …]`
///
/// Controls how `CALL { … }` batches its inner query for large writes.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct InTransactions {
    /// `IN [n] CONCURRENT TRANSACTIONS`: `Some(None)` without a number,
    /// `None` for `IN TRANSACTIONS`.
    pub concurrency: Option<Option<Expression>>,
    /// Optional batch size expression (`OF n ROWS`).
    pub of_rows: Option<Expression>,
    /// Optional error-handling mode (`ON ERROR mode`, or the `THEN mode` of
    /// `ON ERROR RETRY`).
    pub on_error: Option<OnErrorBehavior>,
    /// `ON ERROR RETRY [FOR d SECONDS]`: `Some(None)` without a duration.
    pub retry: Option<Option<Expression>>,
    /// The variable of `REPORT STATUS AS s`.
    pub report_status: Option<Variable>,
    /// `DISJOINT BY …` (Cypher 25).
    pub disjoint_by: Option<DisjointBy>,
    /// Byte-offset span of the `IN TRANSACTIONS` modifier.
    pub span: Span,
}

/// `DISJOINT BY AUTO | NONE | (exprs)` of `IN CONCURRENT TRANSACTIONS`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum DisjointBy {
    /// `DISJOINT BY AUTO`
    Auto,
    /// `DISJOINT BY NONE`
    None,
    /// `DISJOINT BY (e, …)`
    Expressions(Vec<Expression>),
}

/// Error-handling mode for `IN TRANSACTIONS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum OnErrorBehavior {
    /// Continue processing subsequent batches after an error.
    Continue,
    /// Stop processing but do not roll back already-committed batches.
    Break,
    /// Fail and roll back (default behaviour).
    Fail,
}

/// A write clause that modifies graph data.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum UpdatingClause {
    /// `CREATE` pattern clause.
    Create(Create),
    /// `MERGE` pattern clause.
    Merge(Merge),
    /// `DELETE` clause.
    Delete(Delete),
    /// `SET` clause.
    Set(Set),
    /// `REMOVE` clause.
    Remove(Remove),
    /// `FOREACH` iterating update clause.
    Foreach(Foreach),
}

/// `q1 NEXT q2 NEXT …` (Neo4j's `nextStatement`, Cypher 25): queries run
/// one after another, each seeing the columns the previous one returned as
/// its incoming variables.
///
/// Also the body of a braced query and of `CALL`, `EXISTS`, `COUNT` and
/// `COLLECT` subqueries. Without `NEXT` it holds exactly one query.
///
/// With its [`definitions`](Self::definitions), it is Neo4j's
/// `queryWithLocalDefinitions`: `DEFINE FUNCTION …` and `DEFINE PROCEDURE …`
/// before the queries, which see the names they define.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct NextStatement {
    /// The local definitions before the queries (Cypher 25), in order;
    /// usually empty. Each sees the ones before it.
    pub definitions: Vec<LocalDefinition>,
    /// The queries joined by `NEXT`, in order; never empty.
    pub parts: Vec<RegularQuery>,
}

/// `DEFINE FUNCTION …` or `DEFINE PROCEDURE …` (Cypher 25): a function or
/// procedure known by name in the query after it.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum LocalDefinition {
    /// `DEFINE FUNCTION name(params) [:: type] (= expr | { query })`
    Function(LocalFunction),
    /// `DEFINE PROCEDURE name(params) [:: (fields)] { query }`
    Procedure(LocalProcedure),
}

impl LocalDefinition {
    /// The qualified name parts, e.g. `["my", "ns", "f"]`.
    pub fn name(&self) -> &[SymbolicName] {
        match self {
            LocalDefinition::Function(f) => &f.name,
            LocalDefinition::Procedure(p) => &p.name,
        }
    }

    /// The parameters, in order.
    pub fn parameters(&self) -> &[LocalField] {
        match self {
            LocalDefinition::Function(f) => &f.parameters,
            LocalDefinition::Procedure(p) => &p.parameters,
        }
    }

    /// The query body: a procedure's, or a function's `{ … }`; `None` for a
    /// function's `= expr`.
    pub fn query_body(&self) -> Option<&NextStatement> {
        match self {
            LocalDefinition::Function(LocalFunction {
                body: LocalFunctionBody::Query(q),
                ..
            })
            | LocalDefinition::Procedure(LocalProcedure { body: q, .. }) => Some(q),
            LocalDefinition::Function(_) => None,
        }
    }

    /// Byte-offset span of the whole definition, from `DEFINE` on.
    pub fn span(&self) -> Span {
        match self {
            LocalDefinition::Function(f) => f.span,
            LocalDefinition::Procedure(p) => p.span,
        }
    }
}

/// `DEFINE FUNCTION name(params) [:: type] (= expr | { query })`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct LocalFunction {
    /// The qualified name parts, e.g. `["my", "ns", "f"]`.
    pub name: Vec<SymbolicName>,
    /// The parameters, in order; each may have a type and a default.
    pub parameters: Vec<LocalField>,
    /// The declared result type, normalised like
    /// [`Expression::IsTyped`]'s `type_name` (`INTEGER`, `LIST<STRING>`).
    pub return_type: Option<String>,
    /// The body that computes the result.
    pub body: LocalFunctionBody,
    /// Byte-offset span of the whole definition, from `DEFINE` on.
    pub span: Span,
}

/// The body of a [`LocalFunction`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum LocalFunctionBody {
    /// `= expr`
    Expression(Expression),
    /// `{ query }`, which may have local definitions of its own.
    Query(Box<NextStatement>),
}

/// `DEFINE PROCEDURE name(params) [:: (fields)] { query }`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct LocalProcedure {
    /// The qualified name parts, e.g. `["my", "ns", "p"]`.
    pub name: Vec<SymbolicName>,
    /// The parameters, in order; each may have a type and a default.
    pub parameters: Vec<LocalField>,
    /// The declared output fields of `:: (field, …)`, which have no
    /// defaults; `None` without a declaration.
    pub outputs: Option<Vec<LocalField>>,
    /// The query the procedure runs, which may have local definitions of
    /// its own.
    pub body: Box<NextStatement>,
    /// Byte-offset span of the whole definition, from `DEFINE` on.
    pub span: Span,
}

/// A parameter or output field of a local definition:
/// `name [:: type] [= default]`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct LocalField {
    /// The name, a variable inside the definition's body.
    pub name: Variable,
    /// The declared type, normalised like [`Expression::IsTyped`]'s
    /// `type_name`; `TYPED` and the bare form print as `::`.
    pub type_name: Option<String>,
    /// The default of an optional parameter, evaluated in the enclosing
    /// scope; always `None` for an output field.
    pub default: Option<Expression>,
    /// Byte-offset span of the field.
    pub span: Span,
}

impl NextStatement {
    /// The final `RETURN` of the last query, which decides the columns.
    pub fn final_return(&self) -> Option<&Return> {
        self.parts.last().and_then(RegularQuery::final_return)
    }

    /// The columns this query returns, as `(name, span)`: the `AS` alias or the
    /// variable name of each final `RETURN` item, without duplicates.
    ///
    /// Used for the variables a `CALL { … }` subquery exports. Unaliased
    /// non-variable items (`RETURN n.name`) define no column here, as Cypher
    /// requires them to be aliased in a subquery; a unit subquery (no
    /// `RETURN`) returns none, and `RETURN *` is not expanded.
    pub(crate) fn returned_columns(&self) -> Vec<(String, Span)> {
        self.parts
            .last()
            .map(RegularQuery::returned_columns)
            .unwrap_or_default()
    }
}

impl RegularQuery {
    /// The columns this query returns; see [`NextStatement::returned_columns`].
    pub(crate) fn returned_columns(&self) -> Vec<(String, Span)> {
        let Some(ret) = self.final_return() else {
            return self.yielded_columns();
        };
        let mut columns: Vec<(String, Span)> = Vec::new();
        for item in &ret.items {
            let column = match (&item.alias, &item.expression) {
                (Some(alias), _) => (alias.name.name.clone(), alias.name.span),
                (None, Expression::Variable(v)) => (v.name.name.clone(), v.name.span),
                _ => continue,
            };
            // A duplicate alias is reported inside the subquery already.
            if !columns.iter().any(|(name, _)| *name == column.0) {
                columns.push(column);
            }
        }
        columns
    }

    /// The columns of a lone `SHOW … YIELD …` without `RETURN`, which Neo4j
    /// returns like the standalone command: the alias or field name of each
    /// `YIELD` item.
    fn yielded_columns(&self) -> Vec<(String, Span)> {
        let first = match self {
            RegularQuery::Union(u) => &u.single_query,
            RegularQuery::When(_) => return Vec::new(),
        };
        let Some(ShowYieldSpec::Items(items)) =
            first.lone_show().and_then(|s| s.yield_items.as_ref())
        else {
            return Vec::new();
        };
        items
            .iter()
            .map(|item| match &item.alias {
                Some(alias) => (alias.name.name.clone(), alias.name.span),
                None => (item.procedure_field.name.clone(), item.procedure_field.span),
            })
            .collect()
    }

    /// Whether this query returns rows without a final `RETURN`: it is a
    /// lone `SHOW` command.
    pub(crate) fn returns_show_rows(&self) -> bool {
        self.final_return().is_none()
            && matches!(self, RegularQuery::Union(u) if u.single_query.lone_show().is_some())
    }
}

/// One query of a [`NextStatement`] (Neo4j's `regularQuery`): queries joined
/// by `UNION`, or a conditional `WHEN` query.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum RegularQuery {
    /// A single query with zero or more `UNION` branches.
    Union(UnionQuery),
    /// `WHEN cond THEN q … [ELSE q]` (Cypher 25).
    When(When),
}

impl RegularQuery {
    /// The final `RETURN` of the first branch; the other branches must
    /// return the same columns.
    pub fn final_return(&self) -> Option<&Return> {
        match self {
            RegularQuery::Union(u) => u.single_query.final_return(),
            RegularQuery::When(w) => w.branches.first()?.query.final_return(),
        }
    }

    /// Every `UNION` or `WHEN` branch, in source order.
    pub fn branches(&self) -> Vec<&SingleQuery> {
        match self {
            RegularQuery::Union(u) => std::iter::once(&u.single_query)
                .chain(u.unions.iter().map(|u| &u.single_query))
                .collect(),
            RegularQuery::When(w) => w
                .branches
                .iter()
                .map(|b| &b.query)
                .chain(&w.else_branch)
                .collect(),
        }
    }
}

/// A query with one initial query and zero or more `UNION` branches.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct UnionQuery {
    /// The initial single query.
    pub single_query: SingleQuery,
    /// Subsequent `UNION` / `UNION ALL` branches.
    pub unions: Vec<Union>,
}

/// `WHEN cond THEN q [WHEN …] [ELSE q]` (Cypher 25): runs the query of the
/// first branch whose condition holds, else the `ELSE` query, if any.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct When {
    /// The `WHEN … THEN …` branches, in order; never empty.
    pub branches: Vec<WhenBranch>,
    /// The query after `ELSE`.
    pub else_branch: Option<SingleQuery>,
    /// Byte-offset span of the whole `WHEN … [ELSE …]` construct.
    pub span: Span,
}

/// One `WHEN cond THEN q` branch of a [`When`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct WhenBranch {
    /// The condition after `WHEN`.
    pub condition: Expression,
    /// The query after `THEN`.
    pub query: SingleQuery,
    /// Byte-offset span of the branch.
    pub span: Span,
}

/// A single `UNION` or `UNION ALL` branch in a [`UnionQuery`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Union {
    /// `true` if `UNION ALL` (duplicates allowed); `false` if `UNION` (deduplicates).
    pub all: bool,
    /// The query body of this union branch.
    pub single_query: SingleQuery,
    /// Byte-offset span of the `UNION [ALL] …` construct.
    pub span: Span,
}
