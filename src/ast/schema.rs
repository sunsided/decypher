//! Schema command AST nodes for Cypher DDL statements.
//!
//! These types represent `CREATE INDEX`, `DROP INDEX`, `CREATE CONSTRAINT`,
//! `DROP CONSTRAINT`, `SHOW …`, and `USE` commands that manage the graph
//! schema rather than querying data.

use crate::ast::expr::{Expression, Parameter};
use crate::ast::names::{SymbolicName, Variable};
use crate::error::Span;

/// A DDL schema command.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SchemaCommand {
    /// `CREATE … INDEX …`
    CreateIndex(CreateIndex),
    /// `DROP INDEX …`
    DropIndex(DropIndex),
    /// `CREATE … CONSTRAINT …`
    CreateConstraint(CreateConstraint),
    /// `DROP CONSTRAINT …`
    DropConstraint(DropConstraint),
    /// An administration command decypher has no AST for (users, roles,
    /// privileges, databases, aliases, servers, transactions, settings,
    /// other `SHOW` kinds), kept as written.
    Administration(Administration),
}

/// An administration command kept as its source text, from its first token
/// up to the `;` or the end: `SHOW TRANSACTIONS`, `CREATE DATABASE db`,
/// `GRANT …`. It prints back as written.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Administration {
    /// The command's text, trimmed.
    pub text: String,
    /// Byte-offset span of the command.
    pub span: Span,
}

/// The name of an index, constraint or database in a command (Neo4j's
/// `commandNameExpression`): a name as written, or a parameter that holds
/// the name.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum CommandName {
    /// A symbolic name (`idx`, `` `my index` ``, or a keyword such as `node`).
    Name(SymbolicName),
    /// A parameter that supplies the name (`$name`).
    Parameter(Parameter),
}

/// `CREATE [kind] INDEX [name] [IF NOT EXISTS] FOR pattern ON properties
/// [WITH [properties]] [OPTIONS …]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CreateIndex {
    /// The index kind, if written (`RANGE`, `TEXT`, `POINT`, `VECTOR`,
    /// `LOOKUP`, `FULLTEXT`, `BTREE`).
    pub kind: Option<IndexKind>,
    /// Optional index name.
    pub name: Option<CommandName>,
    /// `true` when `IF NOT EXISTS` was specified.
    pub if_not_exists: bool,
    /// The node or relationship pattern after `FOR`.
    pub pattern: SchemaPattern,
    /// The indexed properties (`n.a`, …); for a `LOOKUP` index, the single
    /// `labels(n)` or `type(r)` call after `ON EACH`.
    pub properties: Vec<Expression>,
    /// The additional filter properties of a `VECTOR` index after `WITH`
    /// (`WITH [n.a, n.b]`, Cypher 25); empty when not written.
    pub with_properties: Vec<Expression>,
    /// Optional `OPTIONS` map or parameter.
    pub options: Option<Expression>,
    /// Byte-offset span of the command.
    pub span: Span,
}

/// The type of index to create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum IndexKind {
    /// A range index — the default.
    Range,
    /// A text index on string-typed properties (not a full-text index — see [`IndexKind::Fulltext`]).
    Text,
    /// A spatial point index.
    Point,
    /// A vector index.
    Vector,
    /// A token-lookup index (`ON EACH labels(n)` / `ON EACH type(r)`).
    Lookup,
    /// A full-text index (`ON EACH [n.a, n.b]`).
    Fulltext,
    /// The removed B-tree index of Neo4j 4, still parsed by Cypher 5.
    Btree,
}

/// Whether a schema pattern or constraint targets nodes or relationships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum SchemaEntity {
    /// `(n:Label)`
    Node,
    /// `()-[r:TYPE]-()`
    Relationship,
}

/// The pattern after `FOR` in an index or constraint command.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SchemaPattern {
    /// Node or relationship.
    pub entity: SchemaEntity,
    /// The variable the properties refer to.
    pub variable: Variable,
    /// The labels or relationship types: one, none for a `LOOKUP` index,
    /// and any number (`A|B`) for a `FULLTEXT` index.
    pub labels: Vec<SymbolicName>,
    /// Byte-offset span of the pattern.
    pub span: Span,
}

/// `DROP INDEX name [IF EXISTS]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct DropIndex {
    /// `true` when `IF EXISTS` was specified (no error if the index is absent).
    pub if_exists: bool,
    /// The name of the index to drop.
    pub name: CommandName,
    /// Byte-offset span of the command.
    pub span: Span,
}

/// `CREATE CONSTRAINT [name] [IF NOT EXISTS] FOR pattern REQUIRE properties
/// kind [OPTIONS …]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CreateConstraint {
    /// Optional constraint name.
    pub name: Option<CommandName>,
    /// `true` when `IF NOT EXISTS` was specified.
    pub if_not_exists: bool,
    /// The node or relationship pattern after `FOR`.
    pub pattern: SchemaPattern,
    /// The constrained properties (`n.a`, …).
    pub properties: Vec<Expression>,
    /// The kind of constraint.
    pub kind: ConstraintKind,
    /// Optional `OPTIONS` map or parameter.
    pub options: Option<Expression>,
    /// Byte-offset span of the command.
    pub span: Span,
}

/// The kind of a `CREATE CONSTRAINT` command.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ConstraintKind {
    /// `IS [NODE | RELATIONSHIP] UNIQUE` — property uniqueness.
    Unique {
        /// The `NODE` or `RELATIONSHIP` (also `REL`) written before `UNIQUE`.
        entity: Option<SchemaEntity>,
    },
    /// `IS [NODE | RELATIONSHIP] KEY` — existence and uniqueness together.
    Key {
        /// The `NODE` or `RELATIONSHIP` (also `REL`) written before `KEY`.
        entity: Option<SchemaEntity>,
    },
    /// `IS NOT NULL` — property existence.
    NotNull,
    /// `IS :: type` (also `::` and `IS TYPED`) — property type.
    PropertyType {
        /// The type, normalised as in [`Expression::IsTyped`]
        /// (`INTEGER`, `LIST<STRING NOT NULL>`, `INTEGER | FLOAT`, …).
        type_name: String,
    },
}

/// `DROP CONSTRAINT name [IF EXISTS]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct DropConstraint {
    /// `true` when `IF EXISTS` was specified.
    pub if_exists: bool,
    /// The name of the constraint to drop.
    pub name: CommandName,
    /// Byte-offset span of the command.
    pub span: Span,
}

/// `[USE g] SHOW kind [YIELD … [ORDER BY …] [SKIP n] [LIMIT n]] [WHERE …] [RETURN …]`
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Show {
    /// The `USE` before a standalone `USE g SHOW …`; always `None` in a
    /// [`ReadingClause::Show`](crate::ast::query::ReadingClause::Show), whose
    /// query holds its `USE`. Boxed to keep `QueryBody` small.
    pub use_clause: Option<Box<Use>>,
    /// What to show (indexes, constraints, functions, …).
    pub kind: ShowKind,
    /// Optional `YIELD` specification.
    pub yield_items: Option<ShowYieldSpec>,
    /// Optional `ORDER BY` after the `YIELD` items.
    pub order: Option<crate::ast::clause::Order>,
    /// Optional `SKIP n` or `OFFSET n` after the `YIELD` items, boxed to
    /// keep `QueryBody` small.
    pub skip: Option<Box<Expression>>,
    /// Optional `LIMIT n` after the `YIELD` items, boxed to keep
    /// `QueryBody` small.
    pub limit: Option<Box<Expression>>,
    /// Optional `WHERE` filter.
    pub where_clause: Option<Expression>,
    /// The `RETURN` of a standalone `SHOW … YIELD … RETURN …`; always
    /// `None` in a [`ReadingClause::Show`](crate::ast::query::ReadingClause::Show).
    pub return_clause: Option<ReturnBody>,
    /// Byte-offset span of the command.
    pub span: Span,
}

/// The category shown by a `SHOW` command.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ShowKind {
    /// `SHOW INDEXES`
    Indexes,
    /// `SHOW CONSTRAINTS`
    Constraints,
    /// `SHOW FUNCTIONS [EXECUTABLE …]`
    Functions(Option<ShowExecutable>),
    /// `SHOW PROCEDURES [EXECUTABLE …]`
    Procedures(Option<ShowExecutable>),
    /// `SHOW DATABASES`
    Databases,
    /// `SHOW DATABASE [name]`
    Database(Option<CommandName>),
    /// Another kind of Cypher 25's `composableShowCommandClauses`, kept as
    /// written after `SHOW`, up to its `YIELD` or `WHERE`: `RANGE INDEXES`,
    /// `NODE KEY CONSTRAINTS`, `BUILT IN FUNCTIONS`, `CURRENT USER`,
    /// `TRANSACTIONS $ids`, `SETTINGS 'a', 'b'`, `HOME DATABASE`, ….
    Other(String),
    /// `TERMINATE TRANSACTIONS ids` (Cypher 25's `terminateCommand`), kept as
    /// written after `TERMINATE`: `TRANSACTIONS 'neo4j-transaction-1'`.
    Terminate(String),
}

/// The `EXECUTABLE` filter of `SHOW FUNCTIONS` and `SHOW PROCEDURES`: only
/// what the user can execute is shown.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ShowExecutable {
    /// `EXECUTABLE`: executable by the current user.
    Executable,
    /// `EXECUTABLE BY CURRENT USER`
    ByCurrentUser,
    /// `EXECUTABLE BY name`: executable by the named user.
    ByUser(SymbolicName),
}

/// An inline `RETURN` body inside a `SHOW` command.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ReturnBody {
    /// `true` when `RETURN DISTINCT`.
    pub distinct: bool,
    /// `true` when the items start with `*` (`RETURN *`, `RETURN *, x AS y`):
    /// every `YIELD` column is returned.
    pub star: bool,
    /// The projection items after the `*`, if any.
    pub items: Vec<crate::ast::clause::ProjectionItem>,
    /// Optional `ORDER BY`.
    pub order: Option<crate::ast::clause::Order>,
    /// Optional `SKIP n`.
    pub skip: Option<Expression>,
    /// Optional `LIMIT n`.
    pub limit: Option<Expression>,
}

/// `USE graph`
///
/// Selects the target graph for subsequent clauses.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Use {
    /// The graph targeted by this clause.
    pub graph: GraphReference,
    /// Byte-offset span of the clause.
    pub span: Span,
}

/// The target of a `USE` clause.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum GraphReference {
    /// A graph name, dot-separated for a composite database's constituent
    /// (`db`, `composite.part`).
    Name(Vec<SymbolicName>),
    /// A graph function call (`graph.byName('g')`, `graph.byElementId(id)`).
    Function(crate::ast::expr::FunctionInvocation),
}

/// The `YIELD` specification of a `SHOW` command.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ShowYieldSpec {
    /// `YIELD *` — yield all available columns.
    Star {
        /// Byte-offset span of `YIELD *`.
        span: Span,
    },
    /// `YIELD col [AS alias], …`
    Items(Vec<ShowYieldItem>),
}

/// A single yielded column from a `SHOW` command.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ShowYieldItem {
    /// The procedure/show result field name.
    pub procedure_field: SymbolicName,
    /// Optional `AS alias` rename.
    pub alias: Option<Variable>,
}
