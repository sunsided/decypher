//! Clause AST nodes for Cypher queries.
//!
//! Each struct in this module corresponds to one Cypher clause keyword.
//! Clauses are assembled into queries by the types in [`crate::ast::query`].

use crate::ast::expr::Expression;
use crate::ast::names::{SymbolicName, Variable};
use crate::ast::pattern::{Pattern, PatternPart};
use crate::error::Span;

/// `MATCH [OPTIONAL] pattern [WHERE predicate]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Match {
    /// `true` when the clause is `OPTIONAL MATCH`.
    pub optional: bool,
    /// The match mode, if written (`MATCH REPEATABLE ELEMENTS …`).
    pub mode: Option<crate::ast::pattern::MatchMode>,
    /// The graph pattern to match.
    pub pattern: Pattern,
    /// Planner hints (`USING INDEX …`), which do not change the result.
    pub hints: Vec<Hint>,
    /// Optional `WHERE` filter predicate.
    pub where_clause: Option<Expression>,
    /// Byte-offset span of the clause.
    /// Cypher 25's `SEARCH` subclause, if written.
    pub search: Option<Box<Search>>,
    pub span: Span,
}

/// The `GROUP BY` of a projection (Cypher 25).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum GroupBy {
    /// `GROUP BY ALL`: by every item that aggregates nothing.
    All,
    /// `GROUP BY ()` (no keys) or `GROUP BY e, …`.
    Keys(Vec<Expression>),
}

/// A planner hint after a `MATCH` pattern. It guides the query planner and
/// does not change the result.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum Hint {
    /// `USING [TEXT | RANGE | POINT | BTREE] INDEX [SEEK] n:A(x, …)`
    Index {
        /// The index kind, if written.
        kind: Option<crate::ast::schema::IndexKind>,
        /// `true` for `INDEX SEEK`.
        seek: bool,
        /// The node or relationship variable.
        variable: Variable,
        /// The label or relationship type.
        label: SymbolicName,
        /// The indexed property keys.
        properties: Vec<SymbolicName>,
    },
    /// `USING JOIN ON a, b, …`
    Join {
        /// The variables to join on.
        variables: Vec<Variable>,
    },
    /// `USING SCAN n:A`
    Scan {
        /// The node or relationship variable.
        variable: Variable,
        /// The label or relationship type.
        label: SymbolicName,
    },
    /// `USING EXPAND step, …`
    Expand {
        /// The expansion steps.
        steps: Vec<ExpandHintStep>,
    },
}

/// One step of `USING EXPAND`: `[ALL | INTO] FROM a TO b [VIA r]` or
/// `[ALL | INTO] VIA r`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ExpandHintStep {
    /// `ALL` or `INTO`, upper-case, if written.
    pub mode: Option<String>,
    /// The variable after `FROM`.
    pub from: Option<Variable>,
    /// The variable after `TO`.
    pub to: Option<Variable>,
    /// The variable after `VIA`.
    pub via: Option<Variable>,
}

/// Cypher 25's `SEARCH x IN ((FULLTEXT | VECTOR) INDEX name FOR query
/// [WITH ANALYZER analyzer] [WHERE predicate] [SKIP n] LIMIT m) [SCORE AS s]`
/// in a `MATCH`, which restricts `x` to the index's best hits.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Search {
    /// The searched variable, bound by the `MATCH` pattern.
    pub variable: Variable,
    /// Whether the index is a vector index (`VECTOR`) or a full-text one.
    pub vector: bool,
    /// The index name, or a `$parameter` holding it.
    pub index: SearchIndex,
    /// The `FOR` query: a vector or a full-text query string.
    pub query: Expression,
    /// The `WITH ANALYZER` expression, if any.
    pub analyzer: Option<Expression>,
    /// The `WHERE` predicate inside the parentheses, if any.
    pub where_clause: Option<Expression>,
    /// The `SKIP` (or `OFFSET`) inside the parentheses, if any.
    pub skip: Option<Expression>,
    /// The mandatory `LIMIT`.
    pub limit: Expression,
    /// The `SCORE AS` variable, if any.
    pub score: Option<Variable>,
    /// Whether the `SEARCH` came before the `MATCH`'s `WHERE` in the source.
    pub before_where: bool,
    /// Byte-offset span of the subclause.
    pub span: Span,
}

/// The index a `SEARCH` uses.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SearchIndex {
    /// An index name.
    Name(SymbolicName),
    /// A `$parameter` holding the index name.
    Parameter(Expression),
}

/// `CREATE pattern`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Create {
    /// `true` when written as GQL's `INSERT`, which creates the same way.
    pub insert: bool,
    /// The graph pattern describing the nodes and relationships to create.
    pub pattern: Pattern,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// `MERGE pattern [ON MATCH SET …] [ON CREATE SET …]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Merge {
    /// The pattern to merge (create if absent, match if present).
    pub pattern: PatternPart,
    /// Zero or more `ON MATCH` / `ON CREATE` set actions.
    pub actions: Vec<MergeAction>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// A single `ON MATCH SET …` or `ON CREATE SET …` action inside a `MERGE`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MergeAction {
    /// `true` for `ON MATCH`; `false` for `ON CREATE`.
    pub on_match: bool,
    /// The set items to apply when the action fires.
    pub set_items: Vec<SetItem>,
    /// Byte-offset span of this action.
    pub span: Span,
}

/// `[DETACH] DELETE targets`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Delete {
    /// `true` when `DETACH DELETE` (also removes all incident relationships).
    pub detach: bool,
    /// The expressions identifying the nodes or relationships to delete.
    pub targets: Vec<Expression>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// `SET item, …`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Set {
    /// The set items to apply.
    pub items: Vec<SetItem>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// A single item inside a `SET` clause.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SetItem {
    /// `property = value` or `property += value`
    Property {
        /// The property expression (e.g. `n.name`).
        property: Expression,
        /// The value to assign.
        value: Expression,
        /// The assignment operator (`=` or `+=`).
        operator: SetOperator,
    },
    /// `variable = value` or `variable += value`
    Variable {
        /// The variable being assigned.
        variable: Variable,
        /// The value to assign.
        value: Expression,
        /// The assignment operator (`=` or `+=`).
        operator: SetOperator,
    },
    /// `variable[$key] = value` — set a property identified by a runtime key.
    ///
    /// Used for queries like `SET n[$key] = $value` where the property name is
    /// supplied as a query parameter (or any expression) at query time.
    DynamicProperty {
        /// The base expression (typically a variable or property-lookup chain)
        /// whose property is being set.
        property: Expression,
        /// The key expression that evaluates to a property name at runtime.
        key: Expression,
        /// The value to assign.
        value: Expression,
        /// The assignment operator (`=` or `+=`).
        operator: SetOperator,
    },
    /// `variable:Label1:Label2 …` — add labels to a node.
    Labels {
        /// The node variable to relabel.
        variable: Variable,
        /// The labels to add: `Static` names and `Dynamic` `$(expr)` ones.
        labels: Vec<crate::ast::pattern::LabelExpression>,
    },
}

/// The operator used in a [`SetItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SetOperator {
    /// `=` — overwrite the property or variable.
    Assign,
    /// `+=` — merge (add) properties from the RHS map.
    Add,
}

/// `REMOVE item, …`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Remove {
    /// The items to remove (labels or properties).
    pub items: Vec<RemoveItem>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// A single item inside a `REMOVE` clause.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum RemoveItem {
    /// `variable:Label1:Label2` — remove labels from a node.
    Labels {
        /// The node variable.
        variable: Variable,
        /// The labels to remove: `Static` names and `Dynamic` `$(expr)` ones.
        labels: Vec<crate::ast::pattern::LabelExpression>,
    },
    /// `expression` — remove a property (e.g. `n.name`).
    Property(Expression),
    /// `variable[key]` — remove a property identified by a runtime key.
    DynamicProperty {
        /// The base expression whose property is removed.
        property: Expression,
        /// The key expression that evaluates to a property name at runtime.
        key: Expression,
    },
}

/// `WITH [DISTINCT] [*] items [ORDER BY …] [SKIP …] [LIMIT …] [WHERE …]`
///
/// Pipes results from one query part to the next, optionally transforming and
/// filtering the visible scope.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct With {
    /// `GROUP BY …` (Cypher 25), if written. The grouping keys are also
    /// those of the items that aggregate nothing, so the result is the same.
    pub group_by: Option<GroupBy>,
    /// `true` when `WITH DISTINCT`.
    pub distinct: bool,
    /// `true` when `WITH *` (include all current bindings).
    pub star: bool,
    /// `true` when written as Cypher 25's `LET name = expr, …`. That means
    /// `WITH *, expr AS name, …`, except that `name` may not be visible yet
    /// and `expr` may not aggregate.
    pub let_clause: bool,
    /// Explicitly projected items.
    pub items: Vec<ProjectionItem>,
    /// Optional `ORDER BY` ordering.
    pub order: Option<Order>,
    /// Optional `SKIP n` expression.
    pub skip: Option<Expression>,
    /// Optional `LIMIT n` expression.
    pub limit: Option<Expression>,
    /// Optional `WHERE` filter applied after projection.
    pub where_clause: Option<Expression>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// `RETURN [DISTINCT] [*] items [ORDER BY …] [SKIP …] [LIMIT …]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Return {
    /// `GROUP BY …` (Cypher 25), if written. The grouping keys are also
    /// those of the items that aggregate nothing, so the result is the same.
    pub group_by: Option<GroupBy>,
    /// `true` when `RETURN DISTINCT`.
    pub distinct: bool,
    /// `true` when `RETURN *` (return all current bindings).
    pub star: bool,
    /// Explicitly returned items.
    pub items: Vec<ProjectionItem>,
    /// Optional `ORDER BY` ordering.
    pub order: Option<Order>,
    /// Optional `SKIP n` expression.
    pub skip: Option<Expression>,
    /// Optional `LIMIT n` expression.
    pub limit: Option<Expression>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// A single item in a `RETURN` or `WITH` projection.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ProjectionItem {
    /// The expression to project.
    pub expression: Expression,
    /// Optional `AS alias` rename.
    pub alias: Option<Variable>,
    /// The expression exactly as written in the source (`coUnt( * )`),
    /// which names the column when there is no alias.
    pub expression_text: String,
    /// Byte-offset span of [`Self::expression_text`].
    pub expression_span: Span,
}

impl ProjectionItem {
    /// The name and span of the column this item produces: its `AS` alias,
    /// its variable for a bare variable, or otherwise the expression's text
    /// as written (`count(*)`, `a.name`), as openCypher names result
    /// columns. Two items with the same column name conflict.
    pub fn column(&self) -> (String, Span) {
        match (&self.alias, &self.expression) {
            (Some(alias), _) => (alias.name.name.clone(), alias.name.span),
            (None, Expression::Variable(v)) => (v.name.name.clone(), v.name.span),
            (None, _) => (self.expression_text.clone(), self.expression_span),
        }
    }
}

/// The result columns that a `WITH` or `RETURN` produces twice, as
/// `(name, first span, repeated span)`, also counting a column named like one
/// of `taken`: the visible variables for a `LET`, which may not rebind them
/// (`MATCH (n) LET n = 1`).
pub(crate) fn duplicate_columns(
    taken: impl IntoIterator<Item = (String, Span)>,
    items: &[ProjectionItem],
) -> Vec<(String, Span, Span)> {
    let mut seen: std::collections::HashMap<String, Span> = taken.into_iter().collect();
    items
        .iter()
        .filter_map(|item| {
            let (name, span) = item.column();
            match seen.get(&name) {
                Some(&first) => Some((name, first, span)),
                None => {
                    seen.insert(name, span);
                    None
                }
            }
        })
        .collect()
}

/// The column names that `items` produce. `*` does not pass a variable with
/// one of these names on: in `WITH *, 1 AS n` the item replaces it, as in
/// Neo4j.
pub(crate) fn column_names(items: &[ProjectionItem]) -> std::collections::HashSet<String> {
    items.iter().map(|item| item.column().0).collect()
}

/// `ORDER BY item, …`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Order {
    /// The ordered list of sort criteria.
    pub items: Vec<SortItem>,
}

/// A single sort criterion inside `ORDER BY`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SortItem {
    /// The expression to sort by.
    pub expression: Expression,
    /// Explicit direction, or `None` for the default (ascending).
    pub direction: Option<SortDirection>,
}

/// Sort direction for an `ORDER BY` item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SortDirection {
    /// `ASC` / `ASCENDING`
    Ascending,
    /// `DESC` / `DESCENDING`
    Descending,
}

/// `UNWIND expression AS variable`
///
/// Expands a list expression into individual rows, binding each element to
/// `variable`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Unwind {
    /// The list expression to expand.
    pub expression: Expression,
    /// The variable bound to each element.
    pub variable: Variable,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// `FOREACH (variable IN list | update, …)`
///
/// Iterates over a list expression and applies updating clauses for each
/// element.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Foreach {
    /// The loop variable bound to each list element.
    pub variable: Variable,
    /// The list expression to iterate.
    pub list: Expression,
    /// The updating clauses applied for each element.
    pub updates: Vec<ForeachUpdate>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// An updating clause that may appear inside a [`Foreach`] body.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ForeachUpdate {
    /// `CREATE` inside a foreach.
    Create(Create),
    /// `MERGE` inside a foreach.
    Merge(Merge),
    /// `DELETE` inside a foreach.
    Delete(Delete),
    /// `SET` inside a foreach.
    Set(Set),
    /// `REMOVE` inside a foreach.
    Remove(Remove),
    /// Nested `FOREACH` inside a foreach.
    Foreach(Foreach),
}

/// `LOAD CSV [WITH HEADERS] FROM source AS variable`
///
/// Reads a CSV file and binds each row (as a map or list) to `variable`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct LoadCsv {
    /// `true` when `WITH HEADERS` (rows are bound as string→string maps).
    pub with_headers: bool,
    /// The source URL expression.
    pub source: Expression,
    /// The variable bound to each CSV row.
    pub variable: Variable,
    /// The `FIELDTERMINATOR` string, if given.
    pub field_terminator: Option<super::expr::StringLiteral>,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// `FINISH`
///
/// GQL extension: terminates a query without returning any results.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Finish {
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// A query annotation, `@Name([argument, …])` (Neo4j 2026.12), before the
/// clause it describes.
///
/// Annotations carry metadata for tools (`@Description("…")`,
/// `@Author(name: "…", year: 2026)`) and do not change what the query does.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Annotation {
    /// The name after `@`.
    pub name: SymbolicName,
    /// The arguments in parentheses, in order; possibly none. With more than
    /// one, each is named and the names are unique.
    pub arguments: Vec<AnnotationArgument>,
    /// Byte-offset span of the annotation.
    pub span: Span,
}

/// One argument of an [`Annotation`]: a literal value, named or not.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct AnnotationArgument {
    /// The name before `:`, or `None` for the only argument written bare.
    pub name: Option<SymbolicName>,
    /// The value: a string, number or boolean literal, a list of them, or a
    /// map of them and such lists.
    pub value: Expression,
}
