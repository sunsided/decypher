//! Expression AST nodes for Cypher queries.
//!
//! The central type is [`Expression`], which is a recursive enum covering
//! every expression form defined in the Cypher specification: literals,
//! variables, operators, function calls, list/map constructors, subqueries,
//! and more.

use crate::ast::names::{PropertyKeyName, SymbolicName, Variable};
use crate::ast::pattern::LabelExpression;
use crate::error::Span;

/// A literal value in a Cypher expression.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum Literal {
    /// Integer or float numeric literal.
    Number {
        /// The value.
        value: NumberLiteral,
        /// Byte-offset span of the literal.
        span: Span,
    },
    /// A string literal.
    String(StringLiteral),
    /// `true` or `false`.
    Boolean {
        /// The value.
        value: bool,
        /// Byte-offset span of the keyword.
        span: Span,
    },
    /// The `null` literal.
    Null {
        /// Byte-offset span of the keyword.
        span: Span,
    },
    /// `[e1, e2, …]` list literal.
    List(ListLiteral),
    /// `{key: value, …}` map literal.
    Map(MapLiteral),
}

/// A numeric literal: either an integer or a floating-point value.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum NumberLiteral {
    /// A 64-bit signed integer.
    Integer(
        #[cfg_attr(
            feature = "js-safe-integers",
            serde(serialize_with = "crate::ast::js_int::serialize")
        )]
        i64,
    ),
    /// A 64-bit IEEE 754 float.
    Float(f64),
}

/// A string literal with its source span and optional raw form.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct StringLiteral {
    /// The decoded string value (surrounding quotes and escape sequences
    /// processed).
    pub value: String,
    /// Byte-offset span of the literal token in the original source.
    pub span: Span,
    /// The raw token text as it appeared in the source, if retained.
    pub raw: Option<String>,
}

/// `[e1, e2, …]` — a list literal expression.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ListLiteral {
    /// The element expressions, in order.
    pub elements: Vec<Expression>,
    /// Byte-offset span of the literal.
    pub span: Span,
}

/// `{key: value, …}` — a map literal expression.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MapLiteral {
    /// The key–value pairs, in source order.
    pub entries: Vec<(PropertyKeyName, Expression)>,
    /// Byte-offset span of the literal.
    pub span: Span,
}

/// A query parameter reference, e.g. `$name`, `$0` or `$0name`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Parameter {
    /// The parameter name (without the leading `$`).
    pub name: SymbolicName,
    /// Byte-offset span of the `$name` token.
    pub span: Span,
}

/// Any Cypher expression.
///
/// This enum covers every expression form in the language. Recursive variants
/// (`BinaryOp`, `UnaryOp`, etc.) use `Box<Expression>` to avoid infinite
/// size.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum Expression {
    /// A literal value (`42`, `'hello'`, `true`, `null`, `[1,2]`, `{k:v}`).
    Literal(Literal),
    /// A variable reference (e.g. `n`, `r`).
    Variable(Variable),
    /// A query parameter reference (e.g. `$name`).
    Parameter(Parameter),
    /// Property lookup: `base.property`.
    PropertyLookup {
        /// The expression whose property is accessed.
        base: Box<Expression>,
        /// The property key name.
        property: PropertyKeyName,
        /// Byte-offset span of the whole lookup expression.
        span: Span,
    },
    /// Label check or assignment: `base:Label1&Label2`.
    NodeLabels {
        /// The expression being labelled (typically a variable).
        base: Box<Expression>,
        /// The label expressions.
        labels: Vec<LabelExpression>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// A binary infix operation: `lhs op rhs`.
    BinaryOp {
        /// The operator.
        op: BinaryOperator,
        /// The left-hand side operand.
        lhs: Box<Expression>,
        /// The right-hand side operand.
        rhs: Box<Expression>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// A unary prefix operation: `op operand`.
    UnaryOp {
        /// The operator.
        op: UnaryOperator,
        /// The operand.
        operand: Box<Expression>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// A chained comparison: `lhs op1 rhs1 op2 rhs2 …`
    ///
    /// Cypher allows chaining comparisons which are equivalent to
    /// `lhs op1 rhs1 AND rhs1 op2 rhs2`.
    Comparison {
        /// The leftmost operand.
        lhs: Box<Expression>,
        /// The remaining `(operator, right_operand)` pairs.
        operators: Vec<(ComparisonOperator, Box<Expression>)>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// Index access: `list[index]`.
    ListIndex {
        /// The list expression.
        list: Box<Expression>,
        /// The index expression.
        index: Box<Expression>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// Slice access: `list[start..end]`.
    ///
    /// Either bound may be omitted (`list[..end]`, `list[start..]`).
    ListSlice {
        /// The list expression.
        list: Box<Expression>,
        /// Inclusive start index, or `None` for `0`.
        start: Option<Box<Expression>>,
        /// Exclusive end index, or `None` for the list length.
        end: Option<Box<Expression>>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// The `IN` operator: `lhs IN rhs`.
    In {
        /// The left-hand side expression.
        lhs: Box<Expression>,
        /// The list expression to test membership against.
        rhs: Box<Expression>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// `IS NULL` / `IS NOT NULL` predicate.
    IsNull {
        /// The expression whose nullity is tested.
        operand: Box<Expression>,
        /// `true` for `IS NOT NULL`; `false` for `IS NULL`.
        negated: bool,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// `IS [NOT] [NFC|NFD|NFKC|NFKD] NORMALIZED` (GQL string normalization
    /// predicate).
    IsNormalized {
        /// The string expression being tested.
        operand: Box<Expression>,
        /// `true` for `IS NOT … NORMALIZED`.
        negated: bool,
        /// The normal form, or `None` for the default (NFC).
        form: Option<NormalForm>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// `lhs IS [NOT] BEFORE rhs`, `AFTER`, `SAME INSTANT` or `SAME
    /// REPRESENTATION` (Cypher 25 chronological comparison).
    Chronological {
        /// The left-hand temporal operand.
        lhs: Box<Expression>,
        /// The comparison.
        op: ChronologicalOperator,
        /// `true` for `IS NOT …`.
        negated: bool,
        /// The right-hand temporal operand.
        rhs: Box<Expression>,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// `IS [NOT] :: <type>` / `IS [NOT] TYPED <type>` (GQL type predicate).
    IsTyped {
        /// The expression whose type is tested.
        operand: Box<Expression>,
        /// `true` for `IS NOT :: <type>`.
        negated: bool,
        /// The type, normalised to upper case with single spaces, e.g.
        /// `INTEGER`, `LIST<STRING NOT NULL>`, `INTEGER | FLOAT`.
        type_name: String,
        /// Byte-offset span of the expression.
        span: Span,
    },
    /// A function invocation: `f(args)` or `ns.f(args)`.
    FunctionCall(FunctionInvocation),
    /// `trim([BOTH | LEADING | TRAILING] [character] FROM source)`; the plain
    /// `trim(source)` stays a [`Expression::FunctionCall`].
    Trim {
        /// `BOTH`, `LEADING` or `TRAILING`, if written; trimming defaults to
        /// both ends.
        spec: Option<TrimSpec>,
        /// The character to trim, or `None` for whitespace.
        character: Option<Box<Expression>>,
        /// The string to trim.
        source: Box<Expression>,
        /// Byte-offset span of the call.
        span: Span,
    },
    /// `normalize(source, NFC | NFD | NFKC | NFKD)`, whose normal form is a
    /// keyword; the plain `normalize(source)` stays a
    /// [`Expression::FunctionCall`].
    Normalize {
        /// The string to normalize.
        source: Box<Expression>,
        /// The normal form.
        form: NormalForm,
        /// Byte-offset span of the call.
        span: Span,
    },
    /// The `CASE` operand that an extended `WHEN` tests, written as nothing:
    /// in `CASE x WHEN > 0 THEN …` the `WHEN` is `Comparison { lhs:
    /// CaseOperand, … }`. It only occurs in the `when` of a simple `CASE`.
    CaseOperand {
        /// Byte-offset span (empty, before the operator).
        span: Span,
    },
    /// `count(*)` — the special aggregate form.
    CountStar {
        /// Byte-offset span of the `count(*)` expression.
        span: Span,
    },
    /// A `CASE WHEN … THEN … [ELSE …] END` expression.
    Case(CaseExpression),
    /// `[variable IN collection [WHERE predicate] | map]`
    ListComprehension(Box<ListComprehension>),
    /// `{variable IN list [WHERE predicate] | key: value}` or
    /// `{key_variable: variable IN map [WHERE predicate] | key: value}`
    MapComprehension(Box<MapComprehension>),
    /// `[(variable)-[r]->… [WHERE predicate] | map]`
    PatternComprehension(Box<PatternComprehension>),
    /// `ALL(variable IN collection [WHERE predicate])`
    All(Box<FilterExpression>),
    /// `ANY(variable IN collection [WHERE predicate])`
    Any(Box<FilterExpression>),
    /// `NONE(variable IN collection [WHERE predicate])`
    None(Box<FilterExpression>),
    /// `SINGLE(variable IN collection [WHERE predicate])`
    Single(Box<FilterExpression>),
    /// `reduce(accumulator = init, variable IN list | expression)`
    Reduce(Box<ReduceExpression>),
    /// A parenthesized expression `(expr)`.
    Parenthesized {
        /// The expression inside the parentheses.
        expression: Box<Expression>,
        /// Byte-offset span including the parentheses.
        span: Span,
    },
    /// A relationships pattern used as an expression (e.g. inside `EXISTS`).
    Pattern(super::pattern::RelationshipsPattern),
    /// `EXISTS { … }` subquery expression.
    Exists(Box<ExistsExpression>),
    /// `COUNT { … }` subquery expression.
    CountSubquery(Box<CountSubqueryExpression>),
    /// `COLLECT { … }` subquery expression.
    CollectSubquery(Box<CollectSubqueryExpression>),
    /// `variable { … }` map projection expression.
    MapProjection(Box<MapProjection>),
    /// `s'Hello {name}!'`: a Cypher 25 interpolated string.
    InterpolatedString(InterpolatedString),
}

/// `s'text {expr} text'` or `s"…"`: a string literal with embedded
/// expressions, each converted to a string (Cypher 25).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct InterpolatedString {
    /// The text runs and interpolated expressions, in source order.
    pub parts: Vec<InterpolatedPart>,
    /// `true` for `s"…"`, `false` for `s'…'`.
    pub double_quoted: bool,
    /// Byte-offset span from the `s` to the closing quote.
    pub span: Span,
}

/// One part of an [`InterpolatedString`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum InterpolatedPart {
    /// A run of literal text.
    Text {
        /// The text as written, escapes included.
        raw: String,
        /// The text with its escapes decoded.
        value: String,
    },
    /// The expression of one `{…}`.
    Expression(Expression),
}

/// Which end `trim(… FROM …)` trims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum TrimSpec {
    /// `BOTH`
    Both,
    /// `LEADING`
    Leading,
    /// `TRAILING`
    Trailing,
}

impl TrimSpec {
    /// The keyword spelling (`BOTH`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            TrimSpec::Both => "BOTH",
            TrimSpec::Leading => "LEADING",
            TrimSpec::Trailing => "TRAILING",
        }
    }

    /// The catalog function `trim` with this spec evaluates as: `btrim`,
    /// `ltrim` or `rtrim`.
    pub fn function_name(self) -> &'static str {
        match self {
            TrimSpec::Both => "btrim",
            TrimSpec::Leading => "ltrim",
            TrimSpec::Trailing => "rtrim",
        }
    }
}

/// A Unicode normal form for `IS [NOT] <form> NORMALIZED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum NormalForm {
    /// `NFC` (the default).
    Nfc,
    /// `NFD`
    Nfd,
    /// `NFKC`
    Nfkc,
    /// `NFKD`
    Nfkd,
}

impl NormalForm {
    /// The keyword spelling (`NFC`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            NormalForm::Nfc => "NFC",
            NormalForm::Nfd => "NFD",
            NormalForm::Nfkc => "NFKC",
            NormalForm::Nfkd => "NFKD",
        }
    }
}

/// The comparison of a chronological comparison, `IS [NOT] <op>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ChronologicalOperator {
    /// `BEFORE`: the left instant is earlier.
    Before,
    /// `AFTER`: the left instant is later.
    After,
    /// `SAME INSTANT`: both denote the same instant.
    SameInstant,
    /// `SAME REPRESENTATION`: both have the same components and zone.
    SameRepresentation,
}

impl ChronologicalOperator {
    /// The keyword spelling (`BEFORE`, `SAME INSTANT`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            ChronologicalOperator::Before => "BEFORE",
            ChronologicalOperator::After => "AFTER",
            ChronologicalOperator::SameInstant => "SAME INSTANT",
            ChronologicalOperator::SameRepresentation => "SAME REPRESENTATION",
        }
    }
}

/// Binary infix operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum BinaryOperator {
    /// `+`
    Add,
    /// `||`: string and list concatenation.
    Concat,
    /// `-`
    Subtract,
    /// `*`
    Multiply,
    /// `/`
    Divide,
    /// `%`
    Modulo,
    /// `^`
    Power,
    /// `AND`
    And,
    /// `OR`
    Or,
    /// `XOR`
    Xor,
}

/// Unary prefix operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum UnaryOperator {
    /// Arithmetic negation (`-expr`).
    Negate,
    /// Unary plus (`+expr`, no-op).
    Plus,
    /// Logical negation (`NOT expr`).
    Not,
}

/// Comparison / string / list operators used in chained comparisons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ComparisonOperator {
    /// `=`
    Eq,
    /// `<>`
    Ne,
    /// `<`
    Lt,
    /// `>`
    Gt,
    /// `<=`
    Le,
    /// `>=`
    Ge,
    /// `=~` (regular-expression match)
    RegexMatch,
    /// `STARTS WITH`
    StartsWith,
    /// `ENDS WITH`
    EndsWith,
    /// `CONTAINS`
    Contains,
}

/// A function or procedure invocation: `[namespace.]name(args)`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct FunctionInvocation {
    /// The qualified function name parts, e.g. `["apoc", "text", "join"]`.
    pub name: Vec<SymbolicName>,
    /// `true` when called as `f(DISTINCT …)`.
    pub distinct: bool,
    /// Positional argument expressions.
    pub arguments: Vec<Expression>,
    /// Byte-offset span of the invocation.
    pub span: Span,
}

/// A `CASE` expression.
///
/// In *generic* form (`CASE expr WHEN … THEN …`) the `scrutinee` holds the
/// tested expression; in *searched* form (`CASE WHEN predicate THEN …`) the
/// `scrutinee` is `None`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CaseExpression {
    /// The expression tested in a generic `CASE expr WHEN …` form, or `None`
    /// for a searched `CASE WHEN predicate …` form.
    pub scrutinee: Option<Box<Expression>>,
    /// The `WHEN … THEN …` branches, in order.
    pub alternatives: Vec<CaseAlternative>,
    /// The `ELSE …` fallback, or `None` if omitted.
    pub default: Option<Box<Expression>>,
    /// Byte-offset span of the `CASE … END` expression.
    pub span: Span,
}

/// One `WHEN condition THEN result` branch of a [`CaseExpression`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CaseAlternative {
    /// The `WHEN` condition (or equality test in generic `CASE`).
    pub when: Expression,
    /// The `THEN` result expression.
    pub then: Expression,
}

/// `[variable IN collection [WHERE predicate] | map]`
///
/// Creates a new list by mapping (and optionally filtering) an existing one.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ListComprehension {
    /// The element variable bound to each item in the source list.
    pub variable: Variable,
    /// The source list expression.
    pub collection: Box<Expression>,
    /// Optional `WHERE` filter on elements.
    pub filter: Option<Box<Expression>>,
    /// The `| map` expression, or `None` for identity (`[x IN list]`).
    pub map: Option<Expression>,
    /// Byte-offset span of the comprehension.
    pub span: Span,
}

/// Cypher 25's map comprehension: `{variable IN list [WHERE predicate] |
/// key: value}` or `{key_variable: variable IN map [WHERE predicate] | key:
/// value}`.
///
/// Builds a map with one `key: value` entry for each element of a list, or
/// for each entry of a map.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MapComprehension {
    /// The variable bound to the key of each entry in the map form
    /// (`k` in `{k: v IN map | …}`), or `None` for the list form.
    pub key_variable: Option<Variable>,
    /// The variable bound to each element of the list, or to the value of
    /// each entry of the map.
    pub variable: Variable,
    /// The source list or map.
    pub source: Box<Expression>,
    /// Optional `WHERE` filter on elements or entries.
    pub filter: Option<Box<Expression>>,
    /// The key of each result entry, an additive-level expression.
    pub key: Box<Expression>,
    /// The value of each result entry.
    pub value: Box<Expression>,
    /// Byte-offset span of the comprehension.
    pub span: Span,
}

/// `[(variable)-[r]->… [WHERE predicate] | map]`
///
/// Builds a list of values by matching a path pattern and mapping each match.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct PatternComprehension {
    /// Optional path variable that captures the matched path.
    pub variable: Option<Variable>,
    /// The path pattern to match.
    pub pattern: super::pattern::RelationshipsPattern,
    /// Optional `WHERE` filter applied to each matched path.
    pub where_clause: Option<Expression>,
    /// The map expression applied to each matched path.
    pub map: Expression,
    /// Byte-offset span of the comprehension.
    pub span: Span,
}

/// A filter predicate used by `ALL`, `ANY`, `NONE`, and `SINGLE`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct FilterExpression {
    /// The element variable bound to each item in the collection.
    pub variable: Variable,
    /// The collection expression.
    pub collection: Box<Expression>,
    /// Optional `WHERE` predicate tested for each element.
    pub predicate: Option<Box<Expression>>,
    /// Byte-offset span of the filter expression.
    pub span: Span,
}

/// `reduce(accumulator = init, variable IN list | expression)`.
///
/// Folds `list` into a single value: `accumulator` starts at `init` and is
/// replaced by `expression` for every element bound to `variable`.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ReduceExpression {
    /// The accumulator variable.
    pub accumulator: Variable,
    /// The initial accumulator value.
    pub init: Box<Expression>,
    /// The element variable bound to each item in the list.
    pub variable: Variable,
    /// The list being folded.
    pub list: Box<Expression>,
    /// The expression computing the next accumulator value.
    pub expression: Box<Expression>,
    /// The predicate of Cypher 25's `allReduce(…, predicate)`, which holds
    /// for every accumulator value; `None` for `reduce(…)`.
    pub predicate: Option<Box<Expression>>,
    /// Byte-offset span of the `reduce(…)` call.
    pub span: Span,
}

/// `EXISTS { pattern | subquery }` expression.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ExistsExpression {
    /// The inner pattern or subquery.
    pub inner: Box<ExistsInner>,
    /// Byte-offset span of the `EXISTS { … }` expression.
    pub span: Span,
}

/// `COUNT { … }` expression — returns the number of matching rows of a
/// pattern (`COUNT { (n)-->() WHERE … }`) or a subquery.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CountSubqueryExpression {
    /// The inner pattern or subquery.
    pub inner: Box<ExistsInner>,
    /// Byte-offset span of the `COUNT { … }` expression.
    pub span: Span,
}

/// `COLLECT { subquery }` expression — collects matching rows into a list.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CollectSubqueryExpression {
    /// The inner subquery.
    pub query: Box<super::query::NextStatement>,
    /// Byte-offset span of the `COLLECT { … }` expression.
    pub span: Span,
}

/// The inner content of an `EXISTS { … }` or `COUNT { … }` expression.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum ExistsInner {
    /// A graph pattern with an optional `WHERE` predicate.
    Pattern(super::pattern::Pattern, Option<Box<Expression>>),
    /// A full subquery.
    Query(Box<super::query::NextStatement>),
}

/// `variable { item, … }` map projection expression.
///
/// Creates a map from selected properties or literal entries of an existing
/// entity.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MapProjection {
    /// The base variable (an existing node or map).
    pub base: Variable,
    /// The items to project into the new map.
    pub items: Vec<MapProjectionItem>,
    /// Byte-offset span of the projection.
    pub span: Span,
}

/// A single item in a [`MapProjection`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub enum MapProjectionItem {
    /// `.*` — include all properties of the base entity.
    AllProperties {
        /// Byte-offset span of the `.*` token.
        span: Span,
    },
    /// `.property` — project one property by name.
    PropertyLookup {
        /// The property key to include.
        property: PropertyKeyName,
    },
    /// `key: value` — a literal key–value entry.
    Literal {
        /// The literal key name.
        key: PropertyKeyName,
        /// The value expression.
        value: Expression,
    },
    /// `variable` — a variable selector, short for `variable: variable`.
    Variable {
        /// The selected variable.
        variable: Variable,
    },
}

impl Expression {
    /// The byte-offset span of the whole expression, from its first to its
    /// last token (`a.b + 1` covers all of it, `(x)` includes the
    /// parentheses).
    pub fn span(&self) -> Span {
        match self {
            Expression::Literal(lit) => match lit {
                Literal::Number { span, .. }
                | Literal::Boolean { span, .. }
                | Literal::Null { span } => *span,
                Literal::String(s) => s.span,
                Literal::List(l) => l.span,
                Literal::Map(m) => m.span,
            },
            Expression::Variable(v) => v.name.span,
            Expression::Parameter(p) => p.span,
            Expression::PropertyLookup { span, .. } => *span,
            Expression::NodeLabels { span, .. } => *span,
            Expression::BinaryOp { span, .. } => *span,
            Expression::UnaryOp { span, .. } => *span,
            Expression::Comparison { span, .. } => *span,
            Expression::ListIndex { span, .. } => *span,
            Expression::ListSlice { span, .. } => *span,
            Expression::In { span, .. } => *span,
            Expression::IsNull { span, .. }
            | Expression::IsNormalized { span, .. }
            | Expression::IsTyped { span, .. }
            | Expression::Chronological { span, .. } => *span,
            Expression::FunctionCall(fc) => fc.span,
            Expression::Trim { span, .. } => *span,
            Expression::Normalize { span, .. } => *span,
            Expression::CountStar { span } => *span,
            Expression::CaseOperand { span } => *span,
            Expression::Case(case) => case.span,
            Expression::ListComprehension(lc) => lc.span,
            Expression::MapComprehension(mc) => mc.span,
            Expression::PatternComprehension(pc) => pc.span,
            Expression::All(fe)
            | Expression::Any(fe)
            | Expression::None(fe)
            | Expression::Single(fe) => fe.span,
            Expression::Reduce(r) => r.span,
            Expression::Parenthesized { span, .. } => *span,
            Expression::Pattern(rp) => rp.span,
            Expression::Exists(ex) => ex.span,
            Expression::CountSubquery(c) => c.span,
            Expression::CollectSubquery(c) => c.span,
            Expression::MapProjection(mp) => mp.span,
            Expression::InterpolatedString(s) => s.span,
        }
    }

    /// Whether this expression contains an aggregate call — `count(*)` or a
    /// function call for which `is_aggregate` holds — outside of subqueries,
    /// whose aggregates belong to the subquery.
    pub(crate) fn contains_aggregate(
        &self,
        is_aggregate: &dyn Fn(&FunctionInvocation) -> bool,
    ) -> bool {
        use crate::ast::visit::{Visit, walk_expression};

        struct Finder<'f> {
            is_aggregate: &'f dyn Fn(&FunctionInvocation) -> bool,
            found: bool,
        }
        impl<'ast> Visit<'ast> for Finder<'_> {
            fn visit_expression(&mut self, node: &'ast Expression) {
                match node {
                    _ if self.found => {}
                    Expression::CountStar { .. } => self.found = true,
                    Expression::FunctionCall(f) if (self.is_aggregate)(f) => self.found = true,
                    _ => walk_expression(self, node),
                }
            }
            fn visit_exists_expression(&mut self, _: &'ast ExistsExpression) {}
            fn visit_count_subquery_expression(&mut self, _: &'ast CountSubqueryExpression) {}
            fn visit_collect_subquery_expression(&mut self, _: &'ast CollectSubqueryExpression) {}
        }

        let mut finder = Finder {
            is_aggregate,
            found: false,
        };
        finder.visit_expression(self);
        finder.found
    }

    /// Replaces every aggregate call outside of subqueries (see
    /// [`Expression::contains_aggregate`]) by a variable named `name_for(i)`
    /// for the `i`-th extracted call, and returns the extracted calls in order.
    ///
    /// `abs(sum(x)) + count(*)` becomes `abs(v0) + v1`, returning `sum(x)` and
    /// `count(*)`.
    #[cfg(feature = "hir")]
    pub(crate) fn extract_aggregates(
        &mut self,
        is_aggregate: &dyn Fn(&FunctionInvocation) -> bool,
        name_for: &dyn Fn(usize) -> String,
    ) -> Vec<Expression> {
        use crate::ast::visit::{VisitMut, walk_expression_mut};

        struct Extractor<'f> {
            is_aggregate: &'f dyn Fn(&FunctionInvocation) -> bool,
            name_for: &'f dyn Fn(usize) -> String,
            extracted: Vec<Expression>,
        }
        impl VisitMut for Extractor<'_> {
            fn visit_expression(&mut self, node: &mut Expression) {
                let span = match node {
                    Expression::CountStar { span } => *span,
                    Expression::FunctionCall(f) if (self.is_aggregate)(f) => f.span,
                    _ => return walk_expression_mut(self, node),
                };
                let name = (self.name_for)(self.extracted.len());
                let variable = Expression::Variable(Variable {
                    name: SymbolicName { name, span },
                });
                self.extracted.push(std::mem::replace(node, variable));
            }
            fn visit_exists_expression(&mut self, _: &mut ExistsExpression) {}
            fn visit_count_subquery_expression(&mut self, _: &mut CountSubqueryExpression) {}
            fn visit_collect_subquery_expression(&mut self, _: &mut CollectSubqueryExpression) {}
        }

        let mut extractor = Extractor {
            is_aggregate,
            name_for,
            extracted: Vec::new(),
        };
        extractor.visit_expression(self);
        extractor.extracted
    }
}
