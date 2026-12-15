/// AST-to-text emission for Cypher queries.
///
/// The [`ToCypher`] trait converts any AST node back into valid Cypher text.
/// This enables round-trips: `parse(src) → ast → to_cypher() → parse`.
///
/// # Formatting guarantees
///
/// - **Single-line output** — no line breaks or indentation are inserted.
/// - **Keyword casing** — all keywords are emitted in uppercase, matching Cypher convention.
/// - **Strings** — emitted in single quotes. Escape sequences are preserved as stored
///   by the parser (the parser strips surrounding quotes but does not unescape).
/// - **Numbers** — integers use `Display`; floats use `Debug`, the shortest
///   round-trip-safe representation. NaN and Inf are emitted as `NaN` / `Infinity` / `-Infinity`
///   (note: Cypher has no literals for these values).
/// - **Parentheses** — emitted only for `Expression::Parenthesized` nodes.
///   Precedence-based parentheses are NOT added; the output relies on the parser
///   having already inserted `Parenthesized` nodes where needed.
/// - **Identifiers** — reserved words or identifiers containing non-alphanumeric/underscore
///   characters are backtick-quoted.
///
/// # Non-guarantees
///
/// - Whitespace between tokens may differ from the original input.
/// - Comments are not preserved (they are not represented in the AST).
/// - `Parenthesized` nodes that were added by the parser for precedence disambiguation
///   will be re-emitted, possibly producing more parens than the original input.
use core::fmt;

use crate::ast::clause::*;
use crate::ast::expr::*;
use crate::ast::names::*;
use crate::ast::pattern::*;
use crate::ast::procedure::*;
use crate::ast::query::*;
use crate::ast::schema::*;
use crate::parser::grammar::expr::{
    Prec, continues_expression, keyword_can_be_name, keyword_starts_call,
    text_starts_chronological_operand,
};
use crate::parser::lexer::keyword_kind;
use crate::parser::starts_clause;
use crate::syntax::SyntaxKind;

pub trait ToCypher {
    /// Serialise this AST node to a Cypher string.
    ///
    /// Keywords are uppercased. Identifiers that require backtick-quoting
    /// (reserved words or non-alphanumeric characters) are quoted
    /// automatically. Comments are not preserved.
    ///
    /// # Example
    ///
    /// ```
    /// use decypher::ast::ToCypher;
    /// use decypher::parse;
    ///
    /// let query = parse("MATCH (n) RETURN n;").unwrap();
    /// assert!(query.to_cypher().starts_with("MATCH"));
    /// ```
    fn to_cypher(&self) -> String {
        let mut s = String::new();
        let _ = self.write_cypher(&mut s);
        s
    }

    /// Write the Cypher representation of this node into `w`.
    ///
    /// Implementors should write exactly the tokens that form this node's
    /// Cypher text. The caller is responsible for any surrounding whitespace
    /// or separators.
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result;

    /// Returns a wrapper that implements [`fmt::Display`], allowing the AST node
    /// to be used with `{}` format specifiers.
    ///
    /// # Example
    ///
    /// ```
    /// use decypher::ast::ToCypher;
    /// use decypher::parse;
    ///
    /// let query = parse("MATCH (n) RETURN n;").unwrap();
    /// println!("{}", query.display());
    /// ```
    fn display(&self) -> DisplayCypher<'_, Self>
    where
        Self: Sized,
    {
        DisplayCypher(self)
    }
}

/// A wrapper around a [`ToCypher`] implementor that provides a [`fmt::Display`] impl.
///
/// Created via [`ToCypher::display`].
pub struct DisplayCypher<'a, T: ?Sized>(&'a T);

impl<T: ToCypher + ?Sized> fmt::Display for DisplayCypher<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.write_cypher(f)
    }
}

impl<T: ToCypher> ToCypher for &T {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        (*self).write_cypher(w)
    }
}

impl<T: ToCypher> ToCypher for Box<T> {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.as_ref().write_cypher(w)
    }
}

impl<T: ToCypher> ToCypher for Option<T> {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if let Some(v) = self {
            v.write_cypher(w)
        } else {
            Ok(())
        }
    }
}

impl ToCypher for Query {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for (i, stmt) in self.statements.iter().enumerate() {
            if i > 0 {
                write!(w, "; ")?;
            }
            stmt.write_cypher(w)?;
        }
        write!(w, ";")
    }
}

impl ToCypher for Statement {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for option in &self.options {
            option.write_cypher(w)?;
            w.write_char(' ')?;
        }
        self.body.write_cypher(w)
    }
}

impl ToCypher for QueryOption {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            QueryOption::Explain => w.write_str("EXPLAIN"),
            QueryOption::Profile => w.write_str("PROFILE"),
            QueryOption::Cypher(settings) if settings.is_empty() => w.write_str("CYPHER"),
            QueryOption::Cypher(settings) => write!(w, "CYPHER {settings}"),
        }
    }
}

impl ToCypher for QueryBody {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            QueryBody::SingleQuery(sq) => sq.write_cypher(w),
            QueryBody::Composite(ns) => ns.write_cypher(w),
            QueryBody::Standalone(sc) => sc.write_cypher(w),
            QueryBody::SchemaCommand(sc) => sc.write_cypher(w),
            QueryBody::Show(s) => s.write_cypher(w),
            QueryBody::Use(u) => u.write_cypher(w),
        }
    }
}

impl ToCypher for SingleQuery {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if let Some(use_clause) = &self.use_clause {
            use_clause.write_cypher(w)?;
            write!(w, " ")?;
        }
        self.kind.write_cypher(w)
    }
}

impl ToCypher for SingleQueryKind {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            SingleQueryKind::SinglePart(sp) => sp.write_cypher(w),
            SingleQueryKind::MultiPart(mp) => mp.write_cypher(w),
            SingleQueryKind::Block(block) => {
                write!(w, "{{ ")?;
                block.write_cypher(w)?;
                write!(w, " }}")
            }
        }
    }
}

impl ToCypher for SinglePartQuery {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for (i, clause) in self.clauses.iter().enumerate() {
            if i > 0 {
                write!(w, " ")?;
            }
            clause.write_cypher(w)?;
        }
        // A part may end after its last clause (`CREATE (n)`,
        // `EXISTS { MATCH (n)-->(m) }`), leaving nothing to separate.
        if !self.clauses.is_empty() && !matches!(self.body, SinglePartBody::None) {
            write!(w, " ")?;
        }
        self.body.write_cypher(w)
    }
}

impl ToCypher for SinglePartBody {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            SinglePartBody::Return(r) => r.write_cypher(w),
            SinglePartBody::Finish(f) => f.write_cypher(w),
            SinglePartBody::None => Ok(()),
        }
    }
}

impl ToCypher for QueryClause {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            QueryClause::Reading(c) => c.write_cypher(w),
            QueryClause::Updating(c) => c.write_cypher(w),
            QueryClause::Annotation(a) => a.write_cypher(w),
        }
    }
}

impl ToCypher for Annotation {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "@")?;
        write_name(&self.name.name, NamePosition::Command, w)?;
        write!(w, "(")?;
        for (i, argument) in self.arguments.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            if let Some(name) = &argument.name {
                write_name(&name.name, NamePosition::Command, w)?;
                write!(w, ": ")?;
            }
            argument.value.write_cypher(w)?;
        }
        write!(w, ")")
    }
}

impl ToCypher for MultiPartQuery {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for (i, part) in self.parts.iter().enumerate() {
            if i > 0 {
                write!(w, " ")?;
            }
            part.write_cypher(w)?;
        }
        write!(w, " ")?;
        self.final_part.write_cypher(w)
    }
}

impl ToCypher for MultiPartQueryPart {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for clause in &self.clauses {
            clause.write_cypher(w)?;
            write!(w, " ")?;
        }
        self.with.write_cypher(w)
    }
}

impl ToCypher for ReadingClause {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            ReadingClause::Match(m) => m.write_cypher(w),
            ReadingClause::Unwind(u) => u.write_cypher(w),
            ReadingClause::InQueryCall(i) => i.write_cypher(w),
            ReadingClause::CallSubquery(c) => c.write_cypher(w),
            ReadingClause::LoadCsv(l) => l.write_cypher(w),
            ReadingClause::Show(s) => s.write_cypher(w),
        }
    }
}

impl ToCypher for LoadCsv {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "LOAD CSV")?;
        if self.with_headers {
            write!(w, " WITH HEADERS")?;
        }
        write!(w, " FROM ")?;
        self.source.write_cypher(w)?;
        write!(w, " AS ")?;
        self.variable.write_cypher(w)?;
        if let Some(terminator) = &self.field_terminator {
            write!(w, " FIELDTERMINATOR ")?;
            terminator.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Finish {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "FINISH")
    }
}

impl ToCypher for UpdatingClause {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            UpdatingClause::Create(c) => c.write_cypher(w),
            UpdatingClause::Merge(m) => m.write_cypher(w),
            UpdatingClause::Delete(d) => d.write_cypher(w),
            UpdatingClause::Set(s) => s.write_cypher(w),
            UpdatingClause::Remove(r) => r.write_cypher(w),
            UpdatingClause::Foreach(f) => f.write_cypher(w),
        }
    }
}

impl ToCypher for LocalDefinition {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            LocalDefinition::Function(f) => {
                write!(w, "DEFINE FUNCTION ")?;
                write_invocation_name(&f.name, w)?;
                write_local_fields(&f.parameters, w)?;
                if let Some(ty) = &f.return_type {
                    write!(w, " :: {ty}")?;
                }
                match &f.body {
                    LocalFunctionBody::Expression(e) => {
                        write!(w, " = ")?;
                        e.write_cypher(w)
                    }
                    LocalFunctionBody::Query(q) => write_braced_query(q, w),
                }
            }
            LocalDefinition::Procedure(p) => {
                write!(w, "DEFINE PROCEDURE ")?;
                write_invocation_name(&p.name, w)?;
                write_local_fields(&p.parameters, w)?;
                if let Some(outputs) = &p.outputs {
                    write!(w, " :: ")?;
                    write_local_fields(outputs, w)?;
                }
                write_braced_query(&p.body, w)
            }
        }
    }
}

/// Writes ` { query }`, the body of a local definition.
fn write_braced_query(query: &NextStatement, w: &mut dyn fmt::Write) -> fmt::Result {
    write!(w, " {{ ")?;
    query.write_cypher(w)?;
    write!(w, " }}")
}

/// Writes `(name :: TYPE = default, …)`, the fields of a local definition.
fn write_local_fields(fields: &[LocalField], w: &mut dyn fmt::Write) -> fmt::Result {
    write!(w, "(")?;
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            write!(w, ", ")?;
        }
        field.name.write_cypher(w)?;
        if let Some(ty) = &field.type_name {
            write!(w, " :: {ty}")?;
        }
        if let Some(default) = &field.default {
            write!(w, " = ")?;
            default.write_cypher(w)?;
        }
    }
    write!(w, ")")
}

impl ToCypher for NextStatement {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for definition in &self.definitions {
            definition.write_cypher(w)?;
            write!(w, " ")?;
        }
        for (i, part) in self.parts.iter().enumerate() {
            if i > 0 {
                write!(w, " NEXT ")?;
            }
            part.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for RegularQuery {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            RegularQuery::Union(u) => u.write_cypher(w),
            RegularQuery::When(when) => when.write_cypher(w),
        }
    }
}

impl ToCypher for When {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for (i, branch) in self.branches.iter().enumerate() {
            if i > 0 {
                write!(w, " ")?;
            }
            write!(w, "WHEN ")?;
            branch.condition.write_cypher(w)?;
            write!(w, " THEN ")?;
            branch.query.write_cypher(w)?;
        }
        if let Some(else_branch) = &self.else_branch {
            write!(w, " ELSE ")?;
            else_branch.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for UnionQuery {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.single_query.write_cypher(w)?;
        for u in &self.unions {
            write!(w, " ")?;
            u.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Union {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.all {
            write!(w, "UNION ALL ")?;
        } else {
            write!(w, "UNION ")?;
        }
        self.single_query.write_cypher(w)
    }
}

impl ToCypher for Match {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.optional {
            write!(w, "OPTIONAL MATCH ")?;
        } else {
            write!(w, "MATCH ")?;
        }
        match self.mode {
            None => {}
            Some(MatchMode::RepeatableElements) => write!(w, "REPEATABLE ELEMENTS ")?,
            Some(MatchMode::DifferentRelationships) => write!(w, "DIFFERENT RELATIONSHIPS ")?,
        }
        self.pattern.write_cypher(w)?;
        for hint in &self.hints {
            write!(w, " ")?;
            hint.write_cypher(w)?;
        }
        let search_first = self.search.as_ref().is_some_and(|s| s.before_where);
        if search_first && let Some(search) = &self.search {
            write!(w, " ")?;
            search.write_cypher(w)?;
        }
        if let Some(wc) = &self.where_clause {
            write!(w, " WHERE ")?;
            wc.write_cypher(w)?;
        }
        if !search_first && let Some(search) = &self.search {
            write!(w, " ")?;
            search.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Search {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "SEARCH ")?;
        self.variable.write_cypher(w)?;
        let kind = if self.vector { "VECTOR" } else { "FULLTEXT" };
        write!(w, " IN ({kind} INDEX ")?;
        match &self.index {
            SearchIndex::Name(name) => name.write_cypher(w)?,
            SearchIndex::Parameter(parameter) => parameter.write_cypher(w)?,
        }
        write!(w, " FOR ")?;
        self.query.write_cypher(w)?;
        if let Some(analyzer) = &self.analyzer {
            write!(w, " WITH ANALYZER ")?;
            analyzer.write_cypher(w)?;
        }
        if let Some(predicate) = &self.where_clause {
            write!(w, " WHERE ")?;
            predicate.write_cypher(w)?;
        }
        if let Some(skip) = &self.skip {
            write!(w, " SKIP ")?;
            skip.write_cypher(w)?;
        }
        write!(w, " LIMIT ")?;
        self.limit.write_cypher(w)?;
        write!(w, ")")?;
        if let Some(score) = &self.score {
            write!(w, " SCORE AS ")?;
            score.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Hint {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "USING ")?;
        match self {
            Hint::Index {
                kind,
                seek,
                variable,
                label,
                properties,
            } => {
                if let Some(kind) = kind {
                    kind.write_cypher(w)?;
                    write!(w, " ")?;
                }
                write!(w, "INDEX ")?;
                if *seek {
                    write!(w, "SEEK ")?;
                }
                variable.write_cypher(w)?;
                write!(w, ":")?;
                label.write_cypher(w)?;
                write!(w, "(")?;
                for (i, p) in properties.iter().enumerate() {
                    if i > 0 {
                        write!(w, ", ")?;
                    }
                    p.write_cypher(w)?;
                }
                write!(w, ")")
            }
            Hint::Join { variables } => {
                write!(w, "JOIN ON ")?;
                for (i, v) in variables.iter().enumerate() {
                    if i > 0 {
                        write!(w, ", ")?;
                    }
                    v.write_cypher(w)?;
                }
                Ok(())
            }
            Hint::Scan { variable, label } => {
                write!(w, "SCAN ")?;
                variable.write_cypher(w)?;
                write!(w, ":")?;
                label.write_cypher(w)
            }
            Hint::Expand { steps } => {
                write!(w, "EXPAND ")?;
                for (i, step) in steps.iter().enumerate() {
                    if i > 0 {
                        write!(w, ", ")?;
                    }
                    let mut parts = Vec::new();
                    parts.extend(step.mode.clone());
                    if let Some(from) = &step.from {
                        parts.push(format!("FROM {}", from.to_cypher()));
                    }
                    if let Some(to) = &step.to {
                        parts.push(format!("TO {}", to.to_cypher()));
                    }
                    if let Some(via) = &step.via {
                        parts.push(format!("VIA {}", via.to_cypher()));
                    }
                    write!(w, "{}", parts.join(" "))?;
                }
                Ok(())
            }
        }
    }
}

impl ToCypher for Create {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "{} ", if self.insert { "INSERT" } else { "CREATE" })?;
        self.pattern.write_cypher(w)
    }
}

impl ToCypher for Merge {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "MERGE ")?;
        self.pattern.write_cypher(w)?;
        for action in &self.actions {
            write!(w, " ")?;
            action.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for MergeAction {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.on_match {
            write!(w, "ON MATCH SET")?;
        } else {
            write!(w, "ON CREATE SET")?;
        }
        for (i, item) in self.set_items.iter().enumerate() {
            if i > 0 {
                write!(w, ",")?;
            }
            write!(w, " ")?;
            item.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Delete {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.detach {
            write!(w, "DETACH DELETE ")?;
        } else {
            write!(w, "DELETE ")?;
        }
        for (i, target) in self.targets.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            target.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Set {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "SET ")?;
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for SetItem {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            SetItem::Property {
                property,
                value,
                operator,
            } => {
                property.write_cypher(w)?;
                write!(w, " ")?;
                operator.write_cypher(w)?;
                write!(w, " ")?;
                value.write_cypher(w)
            }
            SetItem::DynamicProperty {
                property,
                key,
                value,
                operator,
            } => {
                property.write_cypher(w)?;
                write!(w, "[")?;
                key.write_cypher(w)?;
                write!(w, "] ")?;
                operator.write_cypher(w)?;
                write!(w, " ")?;
                value.write_cypher(w)
            }
            SetItem::Variable {
                variable,
                value,
                operator,
            } => {
                variable.write_cypher(w)?;
                write!(w, " ")?;
                operator.write_cypher(w)?;
                write!(w, " ")?;
                value.write_cypher(w)
            }
            SetItem::Labels { variable, labels } => {
                variable.write_cypher(w)?;
                for label in labels {
                    write!(w, ":")?;
                    label.write_cypher(w)?;
                }
                Ok(())
            }
        }
    }
}

impl ToCypher for SetOperator {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            SetOperator::Assign => write!(w, "="),
            SetOperator::Add => write!(w, "+="),
        }
    }
}

impl ToCypher for Remove {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "REMOVE ")?;
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for RemoveItem {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            RemoveItem::Labels { variable, labels } => {
                variable.write_cypher(w)?;
                for label in labels {
                    write!(w, ":")?;
                    label.write_cypher(w)?;
                }
                Ok(())
            }
            RemoveItem::Property(expr) => expr.write_cypher(w),
            RemoveItem::DynamicProperty { property, key } => {
                property.write_cypher(w)?;
                write!(w, "[")?;
                key.write_cypher(w)?;
                write!(w, "]")
            }
        }
    }
}

/// Writes ` GROUP BY …` (Cypher 25).
fn write_group_by(w: &mut dyn fmt::Write, group_by: &GroupBy) -> fmt::Result {
    match group_by {
        GroupBy::All => write!(w, " GROUP BY ALL"),
        GroupBy::Keys(keys) if keys.is_empty() => write!(w, " GROUP BY ()"),
        GroupBy::Keys(keys) => {
            write!(w, " GROUP BY ")?;
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    write!(w, ", ")?;
                }
                key.write_cypher(w)?;
            }
            Ok(())
        }
    }
}

impl ToCypher for With {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "WITH ")?;
        if self.distinct {
            write!(w, "DISTINCT ")?;
        }
        let mut needs_comma = false;
        if self.star {
            write!(w, "*")?;
            needs_comma = true;
        }
        for item in &self.items {
            if needs_comma {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
            needs_comma = true;
        }
        if let Some(group_by) = &self.group_by {
            write_group_by(w, group_by)?;
        }
        if let Some(order) = &self.order {
            write!(w, " ")?;
            order.write_cypher(w)?;
        }
        if let Some(skip) = &self.skip {
            write!(w, " SKIP ")?;
            skip.write_cypher(w)?;
        }
        if let Some(limit) = &self.limit {
            write!(w, " LIMIT ")?;
            limit.write_cypher(w)?;
        }
        if let Some(wc) = &self.where_clause {
            write!(w, " WHERE ")?;
            wc.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Return {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "RETURN ")?;
        if self.distinct {
            write!(w, "DISTINCT ")?;
        }
        let mut needs_comma = false;
        if self.star {
            write!(w, "*")?;
            needs_comma = true;
        }
        for item in &self.items {
            if needs_comma {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
            needs_comma = true;
        }
        if let Some(group_by) = &self.group_by {
            write_group_by(w, group_by)?;
        }
        if let Some(order) = &self.order {
            write!(w, " ")?;
            order.write_cypher(w)?;
        }
        if let Some(skip) = &self.skip {
            write!(w, " SKIP ")?;
            skip.write_cypher(w)?;
        }
        if let Some(limit) = &self.limit {
            write!(w, " LIMIT ")?;
            limit.write_cypher(w)?;
        }
        Ok(())
    }
}

std::thread_local! {
    /// Set while [`written_text`] checks an item, so that the items of a
    /// subquery inside it print from the AST and the check stays linear in
    /// the nesting depth.
    static CHECKING_WRITTEN_TEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The expression of `item` as written in the source, if it still means
/// what the AST says: it parses alone to an expression that prints like
/// `item`'s. An item without an alias names its result column after that
/// text (`count(*)`, `aVg(    n.aGe     )`), so printing it keeps the column
/// name, where the printed form (`COUNT(*)`) would change it. A rewrite
/// that changed the expression but not the text gets the printed form.
fn written_text(item: &ProjectionItem) -> Option<&str> {
    if item.alias.is_some()
        || matches!(item.expression, Expression::Variable(_))
        || item.expression_text.is_empty()
        || CHECKING_WRITTEN_TEXT.get()
    {
        return None;
    }
    CHECKING_WRITTEN_TEXT.set(true);
    let same = crate::parse(format!("RETURN {}", item.expression_text).as_str())
        .ok()
        .and_then(|query| match query.statements.as_slice() {
            [
                Statement {
                    body: QueryBody::SingleQuery(single),
                    ..
                },
            ] => single
                .final_return()
                .and_then(|ret| match ret.items.as_slice() {
                    // The whole text is the item: not `n.x LIMIT 1`, nor
                    // one that ends in a `//` comment.
                    [parsed]
                        if parsed.alias.is_none()
                            && parsed.expression_text == item.expression_text =>
                    {
                        Some(parsed.expression.to_cypher() == item.expression.to_cypher())
                    }
                    _ => None,
                }),
            _ => None,
        })
        .unwrap_or(false);
    CHECKING_WRITTEN_TEXT.set(false);
    same.then_some(item.expression_text.as_str())
}

impl ToCypher for ProjectionItem {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match written_text(self) {
            Some(text) => w.write_str(text)?,
            None => self.expression.write_cypher(w)?,
        }
        if let Some(alias) = &self.alias {
            write!(w, " AS ")?;
            alias.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Order {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "ORDER BY ")?;
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for SortItem {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.expression.write_cypher(w)?;
        if let Some(dir) = &self.direction {
            write!(w, " ")?;
            dir.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for SortDirection {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            SortDirection::Ascending => write!(w, "ASC"),
            SortDirection::Descending => write!(w, "DESC"),
        }
    }
}

impl ToCypher for Unwind {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "UNWIND ")?;
        self.expression.write_cypher(w)?;
        write!(w, " AS ")?;
        self.variable.write_cypher(w)
    }
}

impl ToCypher for Pattern {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for (i, part) in self.parts.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            part.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for PatternPart {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if let Some(var) = &self.variable {
            var.write_cypher(w)?;
            write!(w, " = ")?;
        }
        let Some(selector) = &self.selector else {
            return self.anonymous.write_cypher(w);
        };
        let function = match selector.kind {
            PathSelectorKind::ShortestPathFunction => "shortestPath",
            PathSelectorKind::AllShortestPathsFunction => "allShortestPaths",
            _ => {
                write_selector_prefix(w, selector)?;
                return self.anonymous.write_cypher(w);
            }
        };
        write!(w, "{function}(")?;
        self.anonymous.write_cypher(w)?;
        write!(w, ")")
    }
}

/// Writes a GQL path selector and a space before the path (`ANY SHORTEST `).
///
/// The function forms (`shortestPath(…)`) are written by the caller, which
/// wraps the path in them.
fn write_selector_prefix(w: &mut dyn fmt::Write, selector: &PathSelector) -> fmt::Result {
    // The path mode follows the selector and comes before `GROUPS`.
    let mode = match selector.mode {
        None => "",
        Some(PathMode::Walk) => "WALK ",
        Some(PathMode::Trail) => "TRAIL ",
        Some(PathMode::Acyclic) => "ACYCLIC ",
    };
    match &selector.kind {
        PathSelectorKind::ShortestPathFunction | PathSelectorKind::AllShortestPathsFunction => {
            Ok(())
        }
        PathSelectorKind::Unspecified => write!(w, "{mode}"),
        PathSelectorKind::All => write!(w, "ALL {mode}"),
        PathSelectorKind::Any { count: None } => write!(w, "ANY {mode}"),
        PathSelectorKind::Any { count: Some(k) } => write!(w, "ANY {k} {mode}"),
        PathSelectorKind::AnyShortest => write!(w, "ANY SHORTEST {mode}"),
        PathSelectorKind::AllShortest => write!(w, "ALL SHORTEST {mode}"),
        PathSelectorKind::Shortest { count } => write!(w, "SHORTEST {count} {mode}"),
        PathSelectorKind::ShortestGroups { count: None } => write!(w, "SHORTEST {mode}GROUPS "),
        PathSelectorKind::ShortestGroups { count: Some(k) } => {
            write!(w, "SHORTEST {k} {mode}GROUPS ")
        }
    }
}

impl fmt::Display for SelectorCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelectorCount::Literal(k) => write!(f, "{k}"),
            SelectorCount::Parameter(p) => write!(f, "{}", p.to_cypher()),
        }
    }
}

impl ToCypher for AnonymousPatternPart {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.element.write_cypher(w)
    }
}

impl ToCypher for PatternElement {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            PatternElement::Path { start, chains } => {
                start.write_cypher(w)?;
                for chain in chains {
                    chain.write_cypher(w)?;
                }
                Ok(())
            }
            PatternElement::Parenthesized {
                variable,
                selector,
                element,
                where_clause,
            } => {
                write!(w, "(")?;
                if let Some(var) = variable {
                    var.write_cypher(w)?;
                    write!(w, " = ")?;
                }
                if let Some(selector) = selector {
                    write_selector_prefix(w, selector)?;
                }
                element.write_cypher(w)?;
                if let Some(predicate) = where_clause {
                    write!(w, " WHERE ")?;
                    predicate.write_cypher(w)?;
                }
                write!(w, ")")
            }
            PatternElement::Quantified {
                element,
                quantifier,
                ..
            } => {
                if matches!(element.as_ref(), PatternElement::Parenthesized { .. }) {
                    element.write_cypher(w)?;
                } else {
                    write!(w, "(")?;
                    element.write_cypher(w)?;
                    write!(w, ")")?;
                }
                quantifier.write_cypher(w)
            }
            PatternElement::Sequence(elements) => {
                for (i, element) in elements.iter().enumerate() {
                    if i > 0 {
                        write!(w, " ")?;
                    }
                    element.write_cypher(w)?;
                }
                Ok(())
            }
        }
    }
}

impl ToCypher for NodePattern {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "(")?;
        if let Some(var) = &self.variable {
            var.write_cypher(w)?;
        }
        for label in &self.labels {
            write!(w, ":")?;
            label.write_cypher(w)?;
        }
        if let Some(props) = &self.properties {
            write!(w, " ")?;
            props.write_cypher(w)?;
        }
        let bare = self.variable.is_none() && self.labels.is_empty() && self.properties.is_none();
        write_inline_where(w, self.where_clause.as_deref(), bare)?;
        write!(w, ")")
    }
}

impl ToCypher for PatternElementChain {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.relationship.write_cypher(w)?;
        self.node.write_cypher(w)
    }
}

impl ToCypher for RelationshipPattern {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let (left, right) = match self.direction {
            RelationshipDirection::Left => ("<-", "-"),
            RelationshipDirection::Right => ("-", "->"),
            RelationshipDirection::Both => ("<-", "->"),
            RelationshipDirection::Undirected => ("-", "-"),
        };
        write!(w, "{left}")?;
        // Without a detail the relationship is bare (`-->`); an empty one
        // keeps its brackets (`-[]->`), so both spellings survive reparsing.
        if let Some(detail) = &self.detail {
            write!(w, "[")?;
            detail.write_cypher(w)?;
            write!(w, "]")?;
        }
        write!(w, "{right}")?;
        if let Some(quantifier) = &self.quantifier {
            quantifier.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for RelationshipDetail {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if let Some(var) = &self.variable {
            var.write_cypher(w)?;
        }
        if let Some(types) = &self.types {
            write!(w, ":")?;
            types.write_cypher(w)?;
        }
        if let Some(range) = &self.range {
            range.write_cypher(w)?;
        }
        if let Some(props) = &self.properties {
            write!(w, " ")?;
            props.write_cypher(w)?;
        }
        let bare = self.variable.is_none()
            && self.types.is_none()
            && self.range.is_none()
            && self.properties.is_none();
        write_inline_where(w, self.where_clause.as_deref(), bare)
    }
}

/// Writes the inline ` WHERE predicate` of a node or relationship pattern,
/// or nothing when there is no predicate. In a `bare` pattern, the `WHERE`
/// directly follows the bracket: `(WHERE …)`.
fn write_inline_where(
    w: &mut dyn fmt::Write,
    predicate: Option<&Expression>,
    bare: bool,
) -> fmt::Result {
    let Some(predicate) = predicate else {
        return Ok(());
    };
    write!(w, "{}WHERE ", if bare { "" } else { " " })?;
    predicate.write_cypher(w)
}

impl ToCypher for RangeLiteral {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "*")?;
        match (self.start, self.end) {
            (Some(s), Some(e)) => write!(w, "{}..{}", s, e)?,
            (Some(s), None) => write!(w, "{}..", s)?,
            (None, Some(e)) => write!(w, "..{}", e)?,
            (None, None) => write!(w, "")?,
        }
        Ok(())
    }
}

impl ToCypher for Quantifier {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "{{")?;
        match (self.start, self.end) {
            (Some(s), Some(e)) if s == e => write!(w, "{}", s)?,
            (Some(s), Some(e)) => write!(w, "{},{}", s, e)?,
            (Some(s), None) => write!(w, "{},", s)?,
            (None, Some(e)) => write!(w, ",{}", e)?,
            (None, None) => {}
        }
        write!(w, "}}")
    }
}

impl ToCypher for RelationshipsPattern {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.start.write_cypher(w)?;
        for chain in &self.chains {
            chain.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Properties {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            Properties::Map(m) => m.write_cypher(w),
            Properties::Parameter(p) => p.write_cypher(w),
        }
    }
}

impl ToCypher for Expression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            Expression::Literal(l) => l.write_cypher(w),
            Expression::Variable(v) => v.write_cypher(w),
            Expression::Parameter(p) => p.write_cypher(w),
            Expression::PropertyLookup { base, property, .. } => {
                write_left(base, Prec::POSTFIX, w)?;
                write!(w, ".")?;
                property.write_cypher(w)
            }
            Expression::NodeLabels { base, labels, .. } => write_node_labels(w, base, labels),
            Expression::BinaryOp { op, lhs, rhs, .. } => {
                let level = binary_level(*op);
                write_left(lhs, level, w)?;
                write!(w, " ")?;
                op.write_cypher(w)?;
                write!(w, " ")?;
                write_right(rhs, level.next(), w)
            }
            Expression::UnaryOp { op, operand, .. } => {
                op.write_cypher(w)?;
                write_right(operand, unary_level(*op), w)
            }
            Expression::Comparison { lhs, operators, .. } => {
                let (level, slot) = comparison_levels(operators);
                // `a = b` on the left of another `=` would join its chain
                // (`a = b = c`), so it keeps its parentheses.
                let joins_chain = level == Prec::COMPARISON && is_relational_chain(lhs);
                write_wrapped(lhs, joins_chain || !left_fits(lhs, level), w)?;
                for (i, (cop, rhs)) in operators.iter().enumerate() {
                    write!(w, " ")?;
                    cop.write_cypher(w)?;
                    write!(w, " ")?;
                    if i + 1 < operators.len() {
                        write_wrapped(rhs, !fits_slot(rhs, slot) || !left_fits(rhs, level), w)?;
                    } else {
                        write_right(rhs, slot, w)?;
                    }
                }
                Ok(())
            }
            Expression::ListIndex { list, index, .. } => {
                write_left(list, Prec::POSTFIX, w)?;
                write!(w, "[")?;
                index.write_cypher(w)?;
                write!(w, "]")
            }
            Expression::ListSlice {
                list, start, end, ..
            } => {
                write_left(list, Prec::POSTFIX, w)?;
                write!(w, "[")?;
                if let Some(s) = start {
                    s.write_cypher(w)?;
                }
                write!(w, "..")?;
                if let Some(e) = end {
                    e.write_cypher(w)?;
                }
                write!(w, "]")
            }
            Expression::In { lhs, rhs, .. } => {
                write_left(lhs, Prec::PREDICATE, w)?;
                write!(w, " IN ")?;
                write_right(rhs, Prec::ADD_SUB, w)
            }
            Expression::Trim {
                spec,
                character,
                source,
                ..
            } => {
                write!(w, "trim(")?;
                if let Some(spec) = spec {
                    write!(w, "{} ", spec.as_str())?;
                }
                if let Some(c) = character {
                    c.write_cypher(w)?;
                    write!(w, " ")?;
                }
                write!(w, "FROM ")?;
                source.write_cypher(w)?;
                write!(w, ")")
            }
            Expression::Normalize { source, form, .. } => {
                write!(w, "normalize(")?;
                source.write_cypher(w)?;
                write!(w, ", {})", form.as_str())
            }
            Expression::IsNormalized {
                operand,
                negated,
                form,
                ..
            } => {
                write_left(operand, Prec::PREDICATE, w)?;
                write!(w, " IS ")?;
                if *negated {
                    write!(w, "NOT ")?;
                }
                if let Some(form) = form {
                    write!(w, "{} ", form.as_str())?;
                }
                write!(w, "NORMALIZED")
            }
            Expression::Chronological {
                lhs,
                op,
                negated,
                rhs,
                ..
            } => {
                write_left(lhs, Prec::PREDICATE, w)?;
                write!(w, " IS ")?;
                if *negated {
                    write!(w, "NOT ")?;
                }
                write!(w, "{} ", op.as_str())?;
                write_chronological_operand(rhs, w)
            }
            Expression::IsTyped {
                operand,
                negated,
                type_name,
                ..
            } => match (&**operand, negated) {
                // An extended `WHEN` of `CASE x`: Cypher 5 reads `WHEN IS ::`
                // and `WHEN IS NOT ::` as other things, so use the forms both
                // Cypher 5 and Cypher 25 accept.
                (Expression::CaseOperand { .. }, false) => write!(w, ":: {type_name}"),
                (Expression::CaseOperand { .. }, true) => write!(w, "IS NOT TYPED {type_name}"),
                _ => {
                    write_left(operand, Prec::PREDICATE, w)?;
                    write!(w, " IS ")?;
                    if *negated {
                        write!(w, "NOT ")?;
                    }
                    write!(w, ":: {type_name}")
                }
            },
            Expression::IsNull {
                operand, negated, ..
            } => {
                write_left(operand, Prec::PREDICATE, w)?;
                if *negated {
                    write!(w, " IS NOT NULL")
                } else {
                    write!(w, " IS NULL")
                }
            }
            Expression::FunctionCall(fi) => fi.write_cypher(w),
            Expression::CountStar { .. } => write!(w, "COUNT(*)"),
            // Written as nothing: `WHEN > 0` (see `CaseExpression`).
            Expression::CaseOperand { .. } => Ok(()),
            Expression::Case(c) => c.write_cypher(w),
            Expression::ListComprehension(lc) => lc.write_cypher(w),
            Expression::MapComprehension(mc) => mc.write_cypher(w),
            Expression::PatternComprehension(pc) => pc.write_cypher(w),
            Expression::All(fe) => {
                write!(w, "ALL(")?;
                fe.write_cypher(w)?;
                write!(w, ")")
            }
            Expression::Any(fe) => {
                write!(w, "ANY(")?;
                fe.write_cypher(w)?;
                write!(w, ")")
            }
            Expression::None(fe) => {
                write!(w, "NONE(")?;
                fe.write_cypher(w)?;
                write!(w, ")")
            }
            Expression::Single(fe) => {
                write!(w, "SINGLE(")?;
                fe.write_cypher(w)?;
                write!(w, ")")
            }
            Expression::Reduce(r) => r.write_cypher(w),
            Expression::Parenthesized {
                expression: inner, ..
            } => {
                write!(w, "(")?;
                inner.write_cypher(w)?;
                write!(w, ")")
            }
            Expression::Pattern(p) => p.write_cypher(w),
            Expression::Exists(ex) => ex.write_cypher(w),
            Expression::CountSubquery(ex) => ex.write_cypher(w),
            Expression::CollectSubquery(ex) => ex.write_cypher(w),
            Expression::MapProjection(mp) => mp.write_cypher(w),
            Expression::InterpolatedString(s) => s.write_cypher(w),
        }
    }
}

impl ToCypher for Literal {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            Literal::Number { value: n, .. } => n.write_cypher(w),
            Literal::String(s) => s.write_cypher(w),
            Literal::Boolean { value: b, .. } => write!(w, "{}", if *b { "true" } else { "false" }),
            Literal::Null { .. } => write!(w, "NULL"),
            Literal::List(l) => l.write_cypher(w),
            Literal::Map(m) => m.write_cypher(w),
        }
    }
}

impl ToCypher for NumberLiteral {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            NumberLiteral::Integer(i) => write!(w, "{}", i),
            NumberLiteral::Float(f) => {
                if f.is_nan() {
                    write!(w, "NaN")
                } else if f.is_infinite() {
                    if *f > 0.0 {
                        write!(w, "Infinity")
                    } else {
                        write!(w, "-Infinity")
                    }
                } else {
                    // Debug, unlike Display, prints the shortest form that
                    // round-trips, with a `.0` or exponent that marks a float.
                    write!(w, "{f:?}")
                }
            }
        }
    }
}

impl ToCypher for StringLiteral {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        // The source form, unless a rewrite changed `value` but not `raw`.
        if let Some(raw) = &self.raw
            && let Some(quote @ ('\'' | '"')) = raw.chars().next()
            && raw.len() >= 2
            && raw.ends_with(quote)
            && raw_text_matches(&raw[1..raw.len() - 1], &[quote], &self.value)
        {
            return w.write_str(raw);
        }
        w.write_char('\'')?;
        write_escaped(&self.value, &['\''], w)?;
        w.write_char('\'')
    }
}

impl ToCypher for InterpolatedString {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let quote = if self.double_quoted { '"' } else { '\'' };
        write!(w, "s{quote}")?;
        for part in &self.parts {
            match part {
                // As in the source, unless a rewrite changed `value` only.
                InterpolatedPart::Text { raw, value }
                    if raw_text_matches(
                        &raw.replace("\\{", "{").replace("\\}", "}"),
                        &[quote],
                        value,
                    ) && !has_bare(raw, &['{', '}']) =>
                {
                    w.write_str(raw)?;
                }
                InterpolatedPart::Text { value, .. } => {
                    write_escaped(value, &[quote, '{', '}'], w)?;
                }
                InterpolatedPart::Expression(e) => {
                    w.write_char('{')?;
                    e.write_cypher(w)?;
                    w.write_char('}')?;
                }
            }
        }
        w.write_char(quote)
    }
}

/// Whether `content`, the text between the quotes of a string, stays inside
/// them (no bare `quotes` or line break, no backslash at the end) and
/// decodes to `value`.
fn raw_text_matches(content: &str, quotes: &[char], value: &str) -> bool {
    !has_bare(content, quotes)
        && !has_bare(content, &['\n', '\r'])
        && matches!(
            crate::ast::build_cst::shared::decode_string_content(content, crate::error::Span::new(0, 0)),
            (decoded, None) if decoded == value
        )
}

/// Whether `text` has one of `chars` without a backslash before it, or ends
/// in an unpaired backslash.
fn has_bare(text: &str, chars: &[char]) -> bool {
    let mut it = text.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            if it.next().is_none() {
                return true;
            }
        } else if chars.contains(&c) {
            return true;
        }
    }
    false
}

/// Writes `value` as string text: a backslash before `\\` and each of
/// `special`, and an escape for each control character: `\n` and the other
/// short forms, else `\uXXXX`.
fn write_escaped(value: &str, special: &[char], w: &mut dyn fmt::Write) -> fmt::Result {
    for c in value.chars() {
        match c {
            '\\' => w.write_str("\\\\")?,
            '\n' => w.write_str("\\n")?,
            '\r' => w.write_str("\\r")?,
            '\t' => w.write_str("\\t")?,
            '\u{8}' => w.write_str("\\b")?,
            '\u{c}' => w.write_str("\\f")?,
            c if c.is_control() => write!(w, "\\u{:04X}", u32::from(c))?,
            c if special.contains(&c) => {
                w.write_char('\\')?;
                w.write_char(c)?;
            }
            c => w.write_char(c)?,
        }
    }
    Ok(())
}

impl ToCypher for ListLiteral {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "[")?;
        for (i, elem) in self.elements.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            elem.write_cypher(w)?;
        }
        write!(w, "]")
    }
}

impl ToCypher for MapLiteral {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "{{")?;
        for (i, (key, value)) in self.entries.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            key.write_cypher(w)?;
            write!(w, ": ")?;
            value.write_cypher(w)?;
        }
        write!(w, "}}")
    }
}

impl ToCypher for Parameter {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "$")?;
        let name = self.name.name.as_str();
        // `$1`: a decimal integer is a name too, but Neo4j 5 rejects `$017`.
        let is_index = name == "0"
            || (name.starts_with(|c: char| matches!(c, '1'..='9'))
                && name.bytes().all(|b| b.is_ascii_digit()));
        if is_index {
            w.write_str(name)
        } else {
            write_name(&self.name.name, NamePosition::AfterSigil, w)
        }
    }
}

impl ToCypher for BinaryOperator {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            BinaryOperator::Add => write!(w, "+"),
            BinaryOperator::Concat => write!(w, "||"),
            BinaryOperator::Subtract => write!(w, "-"),
            BinaryOperator::Multiply => write!(w, "*"),
            BinaryOperator::Divide => write!(w, "/"),
            BinaryOperator::Modulo => write!(w, "%"),
            BinaryOperator::Power => write!(w, "^"),
            BinaryOperator::And => write!(w, "AND"),
            BinaryOperator::Or => write!(w, "OR"),
            BinaryOperator::Xor => write!(w, "XOR"),
        }
    }
}

impl ToCypher for UnaryOperator {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            UnaryOperator::Negate => write!(w, "-"),
            UnaryOperator::Plus => write!(w, "+"),
            UnaryOperator::Not => write!(w, "NOT "),
        }
    }
}

impl ToCypher for ComparisonOperator {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            ComparisonOperator::Eq => write!(w, "="),
            ComparisonOperator::Ne => write!(w, "<>"),
            ComparisonOperator::Lt => write!(w, "<"),
            ComparisonOperator::Gt => write!(w, ">"),
            ComparisonOperator::Le => write!(w, "<="),
            ComparisonOperator::Ge => write!(w, ">="),
            ComparisonOperator::StartsWith => write!(w, "STARTS WITH"),
            ComparisonOperator::EndsWith => write!(w, "ENDS WITH"),
            ComparisonOperator::Contains => write!(w, "CONTAINS"),
            ComparisonOperator::RegexMatch => write!(w, "=~"),
        }
    }
}

impl ToCypher for FunctionInvocation {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_invocation_name(&self.name, w)?;
        write!(w, "(")?;
        if self.distinct {
            write!(w, "DISTINCT ")?;
        }
        for (i, arg) in self.arguments.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            arg.write_cypher(w)?;
        }
        write!(w, ")")
    }
}

impl ToCypher for CaseExpression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "CASE")?;
        if let Some(scrutinee) = &self.scrutinee {
            write!(w, " ")?;
            scrutinee.write_cypher(w)?;
        }
        for alt in &self.alternatives {
            // An extended `WHEN` starts with its empty `CaseOperand`, so its
            // text starts with the space before the operator.
            write!(w, " WHEN {}", alt.when.to_cypher().trim_start())?;
            write!(w, " THEN ")?;
            alt.then.write_cypher(w)?;
        }
        if let Some(default) = &self.default {
            write!(w, " ELSE ")?;
            default.write_cypher(w)?;
        }
        write!(w, " END")
    }
}

impl ToCypher for ListComprehension {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "[")?;
        self.variable.write_cypher(w)?;
        write!(w, " IN ")?;
        self.collection.write_cypher(w)?;
        if let Some(filter) = &self.filter {
            write!(w, " WHERE ")?;
            filter.write_cypher(w)?;
        }
        if let Some(map) = &self.map {
            write!(w, " | ")?;
            map.write_cypher(w)?;
        }
        write!(w, "]")
    }
}

impl ToCypher for MapComprehension {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "{{")?;
        if let Some(key_variable) = &self.key_variable {
            key_variable.write_cypher(w)?;
            write!(w, ": ")?;
        }
        self.variable.write_cypher(w)?;
        write!(w, " IN ")?;
        self.source.write_cypher(w)?;
        if let Some(filter) = &self.filter {
            write!(w, " WHERE ")?;
            filter.write_cypher(w)?;
        }
        write!(w, " | ")?;
        self.key.write_cypher(w)?;
        write!(w, ": ")?;
        self.value.write_cypher(w)?;
        write!(w, "}}")
    }
}

impl ToCypher for PatternComprehension {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "[")?;
        if let Some(var) = &self.variable {
            var.write_cypher(w)?;
            write!(w, " = ")?;
        }
        self.pattern.write_cypher(w)?;
        if let Some(wc) = &self.where_clause {
            write!(w, " WHERE ")?;
            wc.write_cypher(w)?;
        }
        write!(w, " | ")?;
        self.map.write_cypher(w)?;
        write!(w, "]")
    }
}

impl ToCypher for ReduceExpression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let name = if self.predicate.is_some() {
            "allReduce"
        } else {
            "reduce"
        };
        write!(w, "{name}(")?;
        self.accumulator.write_cypher(w)?;
        write!(w, " = ")?;
        self.init.write_cypher(w)?;
        write!(w, ", ")?;
        self.variable.write_cypher(w)?;
        write!(w, " IN ")?;
        self.list.write_cypher(w)?;
        write!(w, " | ")?;
        self.expression.write_cypher(w)?;
        if let Some(predicate) = &self.predicate {
            write!(w, ", ")?;
            predicate.write_cypher(w)?;
        }
        write!(w, ")")
    }
}

impl ToCypher for FilterExpression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        self.variable.write_cypher(w)?;
        write!(w, " IN ")?;
        self.collection.write_cypher(w)?;
        if let Some(pred) = &self.predicate {
            write!(w, " WHERE ")?;
            pred.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for ExistsExpression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "EXISTS ")?;
        self.inner.write_cypher(w)
    }
}

impl ToCypher for CountSubqueryExpression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "COUNT ")?;
        self.inner.write_cypher(w)
    }
}

impl ToCypher for CollectSubqueryExpression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "COLLECT {{ ")?;
        self.query.write_cypher(w)?;
        write!(w, " }}")
    }
}

impl ToCypher for LabelExpression {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            LabelExpression::Static(sym) => write_name(&sym.name, NamePosition::Key, w),
            LabelExpression::Wildcard { .. } => write!(w, "%"),
            LabelExpression::Dynamic {
                quantifier,
                expression,
                ..
            } => {
                match quantifier {
                    None => write!(w, "$(")?,
                    Some(DynamicQuantifier::All) => write!(w, "$all(")?,
                    Some(DynamicQuantifier::Any) => write!(w, "$any(")?,
                }
                expression.write_cypher(w)?;
                write!(w, ")")
            }
            LabelExpression::Or { lhs, rhs, .. } => {
                lhs.write_cypher(w)?;
                write!(w, "|")?;
                rhs.write_cypher(w)
            }
            LabelExpression::And { lhs, rhs, .. } => {
                lhs.write_cypher(w)?;
                write!(w, "&")?;
                rhs.write_cypher(w)
            }
            LabelExpression::Not { inner, .. } => {
                write!(w, "!")?;
                inner.write_cypher(w)
            }
            LabelExpression::Group { inner, .. } => {
                write!(w, "(")?;
                inner.write_cypher(w)?;
                write!(w, ")")
            }
        }
    }
}

impl ToCypher for ExistsInner {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            ExistsInner::Pattern(pat, where_clause) => {
                write!(w, "{{ ")?;
                pat.write_cypher(w)?;
                if let Some(wc) = where_clause {
                    write!(w, " WHERE ")?;
                    wc.write_cypher(w)?;
                }
                write!(w, " }}")
            }
            ExistsInner::Query(rq) => {
                write!(w, "{{ ")?;
                rq.write_cypher(w)?;
                write!(w, " }}")
            }
        }
    }
}

impl ToCypher for StandaloneCall {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.optional {
            write!(w, "OPTIONAL ")?;
        }
        write!(w, "CALL ")?;
        self.call.write_cypher(w)?;
        if let Some(yield_spec) = &self.yield_items {
            write!(w, " ")?;
            yield_spec.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for InQueryCall {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.optional {
            write!(w, "OPTIONAL ")?;
        }
        write!(w, "CALL ")?;
        self.call.write_cypher(w)?;
        if let Some(yield_items) = &self.yield_items {
            write!(w, " YIELD ")?;
            yield_items.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for ProcedureInvocation {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.implicit_arguments {
            write_invocation_name(&self.name.name, w)
        } else {
            self.name.write_cypher(w)
        }
    }
}

impl ToCypher for YieldSpec {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            YieldSpec::Star { .. } => write!(w, "YIELD *"),
            YieldSpec::Items(yi) => {
                write!(w, "YIELD ")?;
                yi.write_cypher(w)
            }
        }
    }
}

impl ToCypher for YieldItems {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
        }
        if let Some(wc) = &self.where_clause {
            write!(w, " WHERE ")?;
            wc.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for YieldItem {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_name(&self.procedure_field.name, NamePosition::Variable, w)?;
        if let Some(alias) = &self.alias {
            write!(w, " AS ")?;
            alias.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Variable {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_name(&self.name.name, NamePosition::Variable, w)
    }
}

impl ToCypher for SymbolicName {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_name(&self.name, NamePosition::Name, w)
    }
}

impl ToCypher for LabelName {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_name(&self.name.name, NamePosition::Key, w)
    }
}

impl ToCypher for RelTypeName {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_name(&self.name.name, NamePosition::Key, w)
    }
}

impl ToCypher for PropertyKeyName {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_name(&self.name.name, NamePosition::Key, w)
    }
}

/// Where a name is printed, for [`needs_backticks`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum NamePosition {
    /// The variable before a map projection (`count{…}` would be a
    /// subquery), and any name printed without a position of its own.
    Name,
    /// The name of an index, constraint or database in a command.
    Command,
    /// A variable or alias, path variables included, a graph name or a
    /// `YIELD` field.
    Variable,
    /// A label, relationship type, property key or map key: after `:`,
    /// `IS`, `.`, `{` or `,`, where the parser takes any word as a name.
    Key,
    /// The first part of a function or procedure name; `alone` when there
    /// is no namespace (`count(n)`, not `count.f(n)`).
    CallStart {
        /// No namespace parts follow.
        alone: bool,
    },
    /// After a `.` of a function or procedure name, or after the `$` of a
    /// parameter: the parser takes any keyword it allows as a name there.
    AfterSigil,
}

/// Whether `name` must be written with backticks at `position`, so that it
/// reads back as the same name there. A name that is not a plain identifier
/// always needs them. For a keyword (in any case, per the lexer's
/// `keyword_kind`) it depends on what the parser takes in that position:
///
/// - [`NamePosition::Key`]: any keyword it allows as a name
///   (`keyword_can_be_name`), so `n.type`, `(n:Node)` and `{key: 1}` stay
///   bare; `TRUE`, `FALSE`, `NULL` and `WHERE` do not.
/// - [`NamePosition::Variable`]: the same, except the keywords that start a
///   clause (`starts_clause`: `ORDER`, `SKIP`, …), continue an expression
///   (`continues_expression`: `IS`, `CONTAINS`, …), or shape one (`CASE` …
///   `END`, `NOT`, `DISTINCT`, `UNION`, and `ALL`, which `f(all)` reads as
///   the modifier); `Inf`, `Infinity` and `NaN`,
///   which are floats; and the normal forms `NFC`, `NFD`, `NFKC` and `NFKD`,
///   which `normalize(s, NFC)` reads as such.
/// - [`NamePosition::Name`]: no keyword, nor `Inf`, `Infinity`, `NaN`,
///   `START`, or `NORMALIZED`, `NFC`, `NFD`, `NFKC`, `NFKD` and `TYPED`, which
///   continue `IS`: the strict rule, for the variable of a map projection
///   and names printed without a position.
/// - [`NamePosition::Command`]: any keyword it allows as a name, except
///   `FOR`, `ON`, `IF`, `CONCURRENTLY`, `YIELD`, `WHERE` and `RETURN`, which
///   may follow the name
///   (`CREATE INDEX node FOR …`, `DROP INDEX node IF EXISTS`).
/// - [`NamePosition::CallStart`]: no keyword, except that a call may start
///   with `count(n)`, `type(r)` and the other [`keyword_starts_call`] words,
///   and `exists(…)` alone. `nan(1)` is a call, not a float.
/// - [`NamePosition::AfterSigil`]: after the `.` of a call or the `$` of a
///   parameter, any keyword it allows as a name (`$type`).
///
/// `tests/roundtrip.rs` checks every keyword in every position.
fn needs_backticks(name: &str, position: NamePosition) -> bool {
    if !is_valid_identifier(name) {
        return true;
    }
    let kind = keyword_kind(name);
    let is_keyword = kind != SyntaxKind::IDENT;
    match position {
        // `TRUE`, `FALSE` and `NULL` are literals, and a `WHERE` after a
        // label in a pattern starts its predicate.
        NamePosition::Key => {
            is_keyword && (!keyword_can_be_name(kind) || kind == SyntaxKind::KW_WHERE)
        }
        NamePosition::Variable => {
            (is_keyword
                && (!keyword_can_be_name(kind)
                    || starts_clause(kind)
                    || continues_expression(kind)
                    || matches!(
                        kind,
                        SyntaxKind::KW_CASE
                            | SyntaxKind::KW_WHEN
                            | SyntaxKind::KW_THEN
                            | SyntaxKind::KW_ELSE
                            | SyntaxKind::KW_END
                            | SyntaxKind::KW_NOT
                            | SyntaxKind::KW_DISTINCT
                            | SyntaxKind::KW_ALL
                            | SyntaxKind::KW_UNION
                    )))
                || matches!(
                    name.to_ascii_uppercase().as_str(),
                    "INF" | "INFINITY" | "NAN" | "NFC" | "NFD" | "NFKC" | "NFKD"
                )
        }
        NamePosition::AfterSigil => is_keyword && !keyword_can_be_name(kind),
        // The parser stops the name before the keywords that follow it.
        NamePosition::Command => {
            is_keyword
                && (!keyword_can_be_name(kind)
                    || matches!(
                        kind,
                        SyntaxKind::KW_FOR
                            | SyntaxKind::KW_ON
                            | SyntaxKind::KW_IF
                            | SyntaxKind::KW_CONCURRENTLY
                            | SyntaxKind::KW_YIELD
                            | SyntaxKind::KW_WHERE
                            | SyntaxKind::KW_RETURN
                    ))
        }
        NamePosition::CallStart { alone } => {
            is_keyword && !keyword_starts_call(kind) && !(alone && kind == SyntaxKind::KW_EXISTS)
        }
        NamePosition::Name => {
            is_keyword
                || matches!(
                    name.to_ascii_uppercase().as_str(),
                    "INF"
                        | "INFINITY"
                        | "NAN"
                        | "START"
                        | "NORMALIZED"
                        | "NFC"
                        | "NFD"
                        | "NFKC"
                        | "NFKD"
                        | "TYPED"
                )
        }
    }
}

/// Writes `name`, with backticks if [`needs_backticks`] at `position`.
fn write_name(name: &str, position: NamePosition, w: &mut dyn fmt::Write) -> fmt::Result {
    if needs_backticks(name, position) {
        write!(w, "`{}`", name.replace('`', "``"))
    } else {
        w.write_str(name)
    }
}

/// Write the dotted name of a function or procedure invocation.
fn write_invocation_name(parts: &[SymbolicName], w: &mut dyn fmt::Write) -> fmt::Result {
    for (i, part) in parts.iter().enumerate() {
        let position = if i == 0 {
            NamePosition::CallStart {
                alone: parts.len() == 1,
            }
        } else {
            w.write_char('.')?;
            NamePosition::AfterSigil
        };
        write_name(&part.name, position, w)?;
    }
    Ok(())
}

fn is_valid_identifier(name: &str) -> bool {
    let Some(first) = name.chars().next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

// ── ToCypher implementations for new AST types (Parsing 1.0) ──

impl ToCypher for Foreach {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "FOREACH (")?;
        self.variable.write_cypher(w)?;
        write!(w, " IN ")?;
        self.list.write_cypher(w)?;
        write!(w, " | ")?;
        for (i, update) in self.updates.iter().enumerate() {
            if i > 0 {
                write!(w, " ")?;
            }
            update.write_cypher(w)?;
        }
        write!(w, ")")
    }
}

impl ToCypher for ForeachUpdate {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            ForeachUpdate::Create(c) => c.write_cypher(w),
            ForeachUpdate::Merge(m) => m.write_cypher(w),
            ForeachUpdate::Delete(d) => d.write_cypher(w),
            ForeachUpdate::Set(s) => s.write_cypher(w),
            ForeachUpdate::Remove(r) => r.write_cypher(w),
            ForeachUpdate::Foreach(f) => f.write_cypher(w),
        }
    }
}

impl ToCypher for CallSubquery {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if self.optional {
            write!(w, "OPTIONAL ")?;
        }
        write!(w, "CALL ")?;
        match &self.scope {
            None => {}
            Some(SubqueryScope::All) => write!(w, "(*) ")?,
            Some(SubqueryScope::Variables(vars)) => {
                write!(w, "(")?;
                for (i, v) in vars.iter().enumerate() {
                    if i > 0 {
                        write!(w, ", ")?;
                    }
                    v.write_cypher(w)?;
                }
                write!(w, ") ")?;
            }
        }
        write!(w, "{{ ")?;
        self.query.write_cypher(w)?;
        write!(w, " }}")?;
        if let Some(it) = &self.in_transactions {
            write!(w, " IN")?;
            if let Some(concurrency) = &it.concurrency {
                if let Some(n) = concurrency {
                    write!(w, " ")?;
                    n.write_cypher(w)?;
                }
                write!(w, " CONCURRENT")?;
            }
            write!(w, " TRANSACTIONS")?;
            if let Some(rows) = &it.of_rows {
                write!(w, " OF ")?;
                rows.write_cypher(w)?;
                write!(w, " ROWS")?;
            }
            match &it.disjoint_by {
                None => {}
                Some(DisjointBy::Auto) => write!(w, " DISJOINT BY AUTO")?,
                Some(DisjointBy::None) => write!(w, " DISJOINT BY NONE")?,
                Some(DisjointBy::Expressions(exprs)) => {
                    write!(w, " DISJOINT BY (")?;
                    for (i, e) in exprs.iter().enumerate() {
                        if i > 0 {
                            write!(w, ", ")?;
                        }
                        e.write_cypher(w)?;
                    }
                    write!(w, ")")?;
                }
            }
            match (&it.retry, &it.on_error) {
                (Some(retry), mode) => {
                    write!(w, " ON ERROR RETRY")?;
                    if let Some(duration) = retry {
                        write!(w, " FOR ")?;
                        duration.write_cypher(w)?;
                        write!(w, " SECONDS")?;
                    }
                    if let Some(mode) = mode {
                        write!(w, " THEN ")?;
                        mode.write_cypher(w)?;
                    }
                }
                (None, Some(mode)) => {
                    write!(w, " ON ERROR ")?;
                    mode.write_cypher(w)?;
                }
                (None, None) => {}
            }
            if let Some(status) = &it.report_status {
                write!(w, " REPORT STATUS AS ")?;
                status.write_cypher(w)?;
            }
        }
        Ok(())
    }
}

impl ToCypher for OnErrorBehavior {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            OnErrorBehavior::Continue => write!(w, "CONTINUE"),
            OnErrorBehavior::Break => write!(w, "BREAK"),
            OnErrorBehavior::Fail => write!(w, "FAIL"),
        }
    }
}

impl ToCypher for SchemaCommand {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            SchemaCommand::CreateIndex(ci) => ci.write_cypher(w),
            SchemaCommand::DropIndex(di) => di.write_cypher(w),
            SchemaCommand::CreateConstraint(cc) => cc.write_cypher(w),
            SchemaCommand::DropConstraint(dc) => dc.write_cypher(w),
            SchemaCommand::Administration(a) => write!(w, "{}", a.text),
        }
    }
}

impl ToCypher for CreateIndex {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "CREATE ")?;
        if let Some(kind) = &self.kind {
            kind.write_cypher(w)?;
            write!(w, " ")?;
        }
        write!(w, "INDEX ")?;
        write_schema_name(w, self.name.as_ref(), self.if_not_exists)?;
        write!(w, "FOR ")?;
        self.pattern.write_cypher(w)?;
        match self.kind {
            Some(IndexKind::Fulltext) => {
                write!(w, " ON EACH [")?;
                write_comma_separated(w, &self.properties)?;
                write!(w, "]")?;
            }
            Some(IndexKind::Lookup) => {
                write!(w, " ON EACH ")?;
                write_comma_separated(w, &self.properties)?;
            }
            _ => {
                write!(w, " ON (")?;
                write_comma_separated(w, &self.properties)?;
                write!(w, ")")?;
            }
        }
        if !self.with_properties.is_empty() {
            write!(w, " WITH [")?;
            write_comma_separated(w, &self.with_properties)?;
            write!(w, "]")?;
        }
        write_schema_options(w, self.options.as_ref())
    }
}

impl ToCypher for CommandName {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            CommandName::Name(name) => write_name(&name.name, NamePosition::Command, w),
            CommandName::Parameter(param) => param.write_cypher(w),
        }
    }
}

/// `name IF NOT EXISTS ` before `FOR`, each part only if present.
fn write_schema_name(
    w: &mut dyn fmt::Write,
    name: Option<&CommandName>,
    if_not_exists: bool,
) -> fmt::Result {
    if let Some(name) = name {
        name.write_cypher(w)?;
        write!(w, " ")?;
    }
    if if_not_exists {
        write!(w, "IF NOT EXISTS ")?;
    }
    Ok(())
}

/// ` OPTIONS …`, if present.
fn write_schema_options(w: &mut dyn fmt::Write, options: Option<&Expression>) -> fmt::Result {
    if let Some(options) = options {
        write!(w, " OPTIONS ")?;
        options.write_cypher(w)?;
    }
    Ok(())
}

fn write_comma_separated(w: &mut dyn fmt::Write, items: &[Expression]) -> fmt::Result {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            write!(w, ", ")?;
        }
        item.write_cypher(w)?;
    }
    Ok(())
}

impl ToCypher for SchemaPattern {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let write_labels = |w: &mut dyn fmt::Write| -> fmt::Result {
            for (i, label) in self.labels.iter().enumerate() {
                write!(w, "{}", if i == 0 { ":" } else { "|" })?;
                write_name(&label.name, NamePosition::Key, w)?;
            }
            Ok(())
        };
        match self.entity {
            SchemaEntity::Node => {
                write!(w, "(")?;
                self.variable.write_cypher(w)?;
                write_labels(w)?;
                write!(w, ")")
            }
            SchemaEntity::Relationship => {
                write!(w, "()-[")?;
                self.variable.write_cypher(w)?;
                write_labels(w)?;
                write!(w, "]-()")
            }
        }
    }
}

impl ToCypher for IndexKind {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            IndexKind::Range => write!(w, "RANGE"),
            IndexKind::Text => write!(w, "TEXT"),
            IndexKind::Point => write!(w, "POINT"),
            IndexKind::Vector => write!(w, "VECTOR"),
            IndexKind::Lookup => write!(w, "LOOKUP"),
            IndexKind::Fulltext => write!(w, "FULLTEXT"),
            IndexKind::Btree => write!(w, "BTREE"),
        }
    }
}

impl ToCypher for DropIndex {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        // `DROP INDEX name IF EXISTS`: the clause follows the name.
        write!(w, "DROP INDEX ")?;
        self.name.write_cypher(w)?;
        if self.if_exists {
            write!(w, " IF EXISTS")?;
        }
        Ok(())
    }
}

impl ToCypher for CreateConstraint {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "CREATE CONSTRAINT ")?;
        write_schema_name(w, self.name.as_ref(), self.if_not_exists)?;
        write!(w, "FOR ")?;
        self.pattern.write_cypher(w)?;
        write!(w, " REQUIRE ")?;
        if let [property] = self.properties.as_slice() {
            property.write_cypher(w)?;
        } else {
            write!(w, "(")?;
            write_comma_separated(w, &self.properties)?;
            write!(w, ")")?;
        }
        write!(w, " ")?;
        self.kind.write_cypher(w)?;
        write_schema_options(w, self.options.as_ref())
    }
}

impl ToCypher for ConstraintKind {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        let entity = |entity: &Option<SchemaEntity>| match entity {
            Some(SchemaEntity::Node) => "NODE ",
            Some(SchemaEntity::Relationship) => "RELATIONSHIP ",
            None => "",
        };
        match self {
            ConstraintKind::Unique { entity: e } => write!(w, "IS {}UNIQUE", entity(e)),
            ConstraintKind::Key { entity: e } => write!(w, "IS {}KEY", entity(e)),
            ConstraintKind::NotNull => write!(w, "IS NOT NULL"),
            ConstraintKind::PropertyType { type_name } => write!(w, "IS :: {type_name}"),
        }
    }
}

impl ToCypher for DropConstraint {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        // `DROP CONSTRAINT name IF EXISTS`: the clause follows the name.
        write!(w, "DROP CONSTRAINT ")?;
        self.name.write_cypher(w)?;
        if self.if_exists {
            write!(w, " IF EXISTS")?;
        }
        Ok(())
    }
}

impl ToCypher for Show {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        if let Some(use_clause) = &self.use_clause {
            use_clause.write_cypher(w)?;
            write!(w, " ")?;
        }
        if !matches!(self.kind, ShowKind::Terminate(_)) {
            write!(w, "SHOW ")?;
        }
        self.kind.write_cypher(w)?;
        if let Some(yield_spec) = &self.yield_items {
            write!(w, " YIELD ")?;
            match yield_spec {
                ShowYieldSpec::Star { .. } => write!(w, "*")?,
                ShowYieldSpec::Items(items) => {
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            write!(w, ", ")?;
                        }
                        item.write_cypher(w)?;
                    }
                }
            }
        }
        if let Some(order) = &self.order {
            write!(w, " ")?;
            order.write_cypher(w)?;
        }
        if let Some(skip) = &self.skip {
            write!(w, " SKIP ")?;
            skip.write_cypher(w)?;
        }
        if let Some(limit) = &self.limit {
            write!(w, " LIMIT ")?;
            limit.write_cypher(w)?;
        }
        if let Some(wc) = &self.where_clause {
            write!(w, " WHERE ")?;
            wc.write_cypher(w)?;
        }
        if let Some(ret) = &self.return_clause {
            write!(w, " ")?;
            ret.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for ShowKind {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            ShowKind::Indexes => write!(w, "INDEXES"),
            ShowKind::Constraints => write!(w, "CONSTRAINTS"),
            ShowKind::Functions(executable) => {
                write!(w, "FUNCTIONS")?;
                write_show_executable(executable.as_ref(), w)
            }
            ShowKind::Procedures(executable) => {
                write!(w, "PROCEDURES")?;
                write_show_executable(executable.as_ref(), w)
            }
            ShowKind::Databases => write!(w, "DATABASES"),
            ShowKind::Other(text) => write!(w, "{text}"),
            ShowKind::Terminate(text) => write!(w, "TERMINATE {text}"),
            ShowKind::Database(None) => write!(w, "DATABASE"),
            ShowKind::Database(Some(name)) => {
                write!(w, "DATABASE ")?;
                name.write_cypher(w)
            }
        }
    }
}

/// Writes the ` EXECUTABLE [BY …]` of `SHOW FUNCTIONS` or `SHOW PROCEDURES`,
/// with a leading space, or nothing for `None`.
fn write_show_executable(
    executable: Option<&ShowExecutable>,
    w: &mut dyn fmt::Write,
) -> fmt::Result {
    match executable {
        None => Ok(()),
        Some(ShowExecutable::Executable) => write!(w, " EXECUTABLE"),
        Some(ShowExecutable::ByCurrentUser) => write!(w, " EXECUTABLE BY CURRENT USER"),
        Some(ShowExecutable::ByUser(name)) => {
            write!(w, " EXECUTABLE BY ")?;
            write_name(&name.name, NamePosition::Command, w)
        }
    }
}

impl ToCypher for ReturnBody {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "RETURN ")?;
        if self.distinct {
            write!(w, "DISTINCT ")?;
        }
        if self.star {
            write!(w, "*")?;
        }
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 || self.star {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
        }
        if let Some(order) = &self.order {
            write!(w, " ")?;
            order.write_cypher(w)?;
        }
        if let Some(skip) = &self.skip {
            write!(w, " SKIP ")?;
            skip.write_cypher(w)?;
        }
        if let Some(limit) = &self.limit {
            write!(w, " LIMIT ")?;
            limit.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for Use {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write!(w, "USE ")?;
        self.graph.write_cypher(w)
    }
}

impl ToCypher for GraphReference {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            GraphReference::Name(parts) => {
                for (i, part) in parts.iter().enumerate() {
                    if i > 0 {
                        write!(w, ".")?;
                    }
                    write_name(&part.name, NamePosition::Variable, w)?;
                }
                Ok(())
            }
            GraphReference::Function(call) => call.write_cypher(w),
        }
    }
}

impl ToCypher for ShowYieldItem {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        write_name(&self.procedure_field.name, NamePosition::Variable, w)?;
        if let Some(alias) = &self.alias {
            write!(w, " AS ")?;
            alias.write_cypher(w)?;
        }
        Ok(())
    }
}

impl ToCypher for MapProjection {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        // `count{…}`, `exists{…}` or `collect{…}` would start a subquery.
        let base = &self.base.name.name;
        if base.eq_ignore_ascii_case("collect") {
            write!(w, "`{base}`")?;
        } else {
            write_name(base, NamePosition::Name, w)?;
        }
        write!(w, "{{")?;
        for (i, item) in self.items.iter().enumerate() {
            if i > 0 {
                write!(w, ", ")?;
            }
            item.write_cypher(w)?;
        }
        write!(w, "}}")
    }
}

impl ToCypher for MapProjectionItem {
    fn write_cypher(&self, w: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            MapProjectionItem::AllProperties { .. } => write!(w, ".*"),
            MapProjectionItem::PropertyLookup { property } => {
                write!(w, ".")?;
                property.write_cypher(w)
            }
            MapProjectionItem::Literal { key, value } => {
                key.write_cypher(w)?;
                write!(w, ": ")?;
                value.write_cypher(w)
            }
            MapProjectionItem::Variable { variable } => variable.write_cypher(w),
        }
    }
}

/// Prints a label check. `n:A:B` and `x IS A` build the same
/// [`Expression::NodeLabels`], but `:` binds like a property lookup while
/// `IS` binds like a predicate (looser than `+`). Neither may follow a
/// check (`n:A IS B`, `n IS A:B`), as in Neo4j. So:
///
/// - `base:A:B` when `base` binds at least as tightly as a property lookup
///   and is not itself a check (its labels would merge with these);
/// - `base IS A` for a single label on another base (`-x IS A`);
/// - `(base):A:B` otherwise (`(n:A):B`, `(x IS NULL):A:B`).
fn write_node_labels(
    w: &mut dyn fmt::Write,
    base: &Expression,
    labels: &[LabelExpression],
) -> fmt::Result {
    let write_chain = |w: &mut dyn fmt::Write, labels: &[LabelExpression]| -> fmt::Result {
        for label in labels {
            write!(w, ":")?;
            label.write_cypher(w)?;
        }
        Ok(())
    };
    // Not produced by the parser, but a public AST can hold it: print the
    // base alone rather than fail.
    if labels.is_empty() {
        return base.write_cypher(w);
    }
    if labels_print_postfix(base) {
        base.write_cypher(w)?;
        return write_chain(w, labels);
    }
    if let [label] = labels
        && !matches!(base, Expression::NodeLabels { .. })
    {
        write_left(base, Prec::PREDICATE, w)?;
        write!(w, " IS ")?;
        return label.write_cypher(w);
    }
    write_wrapped(base, true, w)?;
    write_chain(w, labels)
}

/// Whether a check on `base` prints as `base IS A`, which binds like a
/// predicate, rather than with a `:` chain (see [`write_node_labels`]).
fn labels_print_is(base: &Expression, labels: &[LabelExpression]) -> bool {
    !labels_print_postfix(base)
        && labels.len() == 1
        && !matches!(base, Expression::NodeLabels { .. })
}

/// Whether the labels of a check on `base` print as a postfix `:` chain
/// (`n:A`) rather than with `IS` (`a + b IS A`): the base takes a postfix
/// operator as a whole, is not itself a label check, and is not the empty
/// operand of `CASE x WHEN IS A`.
fn labels_print_postfix(base: &Expression) -> bool {
    !matches!(
        base,
        Expression::NodeLabels { .. } | Expression::CaseOperand { .. }
    ) && left_fits(base, Prec::POSTFIX)
}

/// Writes `expr`, in parentheses when `wrap` is set.
fn write_wrapped(expr: &Expression, wrap: bool, w: &mut dyn fmt::Write) -> fmt::Result {
    if wrap {
        write!(w, "(")?;
        expr.write_cypher(w)?;
        write!(w, ")")
    } else {
        expr.write_cypher(w)
    }
}

/// Writes `expr` as the left operand of an operator at `level`, which follows
/// it; see [`left_fits`].
fn write_left(expr: &Expression, level: Prec, w: &mut dyn fmt::Write) -> fmt::Result {
    write_wrapped(expr, !left_fits(expr, level), w)
}

/// Writes `expr` as the last operand of its parent, which the parser reads
/// at `slot`; see [`fits_slot`].
fn write_right(expr: &Expression, slot: Prec, w: &mut dyn fmt::Write) -> fmt::Result {
    write_wrapped(expr, !fits_slot(expr, slot), w)
}

/// Writes the right operand of a chronological comparison. Unless it starts
/// like an operand, `n IS BEFORE -1` would read as the label predicate
/// `n IS BEFORE` minus one, so it goes in parentheses.
fn write_chronological_operand(rhs: &Expression, w: &mut dyn fmt::Write) -> fmt::Result {
    let text = rhs.to_cypher();
    if fits_slot(rhs, Prec::ADD_SUB) && text_starts_chronological_operand(&text) {
        write!(w, "{text}")
    } else {
        write!(w, "({text})")
    }
}

/// The level of an infix operator. Every infix operator is
/// left-associative, `^` included.
fn binary_level(op: BinaryOperator) -> Prec {
    match op {
        BinaryOperator::Or => Prec::OR,
        BinaryOperator::Xor => Prec::XOR,
        BinaryOperator::And => Prec::AND,
        BinaryOperator::Add | BinaryOperator::Subtract | BinaryOperator::Concat => Prec::ADD_SUB,
        BinaryOperator::Multiply | BinaryOperator::Divide | BinaryOperator::Modulo => {
            Prec::MUL_DIV_MOD
        }
        BinaryOperator::Power => Prec::POWER,
    }
}

/// The level at which the parser reads the operand of a prefix operator.
fn unary_level(op: UnaryOperator) -> Prec {
    match op {
        UnaryOperator::Not => Prec::NOT,
        UnaryOperator::Negate | UnaryOperator::Plus => Prec::UNARY_ADD_SUB,
    }
}

/// The level of a comparison and the level its right operands are read at:
/// `STARTS WITH`, `ENDS WITH` and `CONTAINS` are predicates whose right side
/// is additive (`a STARTS WITH b + c`), the others are comparisons.
// shortcut: a chain mixing a string operator with others is not produced by
// the parser and prints at the level of its first operator; handle it if a
// rewrite ever builds one.
fn comparison_levels(operators: &[(ComparisonOperator, Box<Expression>)]) -> (Prec, Prec) {
    match operators.first() {
        Some((
            ComparisonOperator::StartsWith
            | ComparisonOperator::EndsWith
            | ComparisonOperator::Contains,
            _,
        )) => (Prec::PREDICATE, Prec::ADD_SUB),
        _ => (Prec::COMPARISON, Prec::PREDICATE),
    }
}

/// Whether `expr` is a chain of `=`, `<>`, `<`, `>`, `<=` and `>=`, which a
/// following one of these operators would extend instead of comparing.
fn is_relational_chain(expr: &Expression) -> bool {
    match expr {
        Expression::Comparison { operators, .. } => operators.iter().all(|(op, _)| {
            matches!(
                op,
                ComparisonOperator::Eq
                    | ComparisonOperator::Ne
                    | ComparisonOperator::Lt
                    | ComparisonOperator::Gt
                    | ComparisonOperator::Le
                    | ComparisonOperator::Ge
            )
        }),
        _ => false,
    }
}

/// The level of `expr`'s outermost operator, or `None` for an atom, which
/// fits anywhere.
fn level(expr: &Expression) -> Option<Prec> {
    match expr {
        Expression::BinaryOp { op, .. } => Some(binary_level(*op)),
        Expression::UnaryOp { op, .. } => Some(unary_level(*op)),
        Expression::Literal(Literal::Number { value, .. }) if is_negative(value) => {
            Some(Prec::UNARY_ADD_SUB)
        }
        Expression::Comparison { operators, .. } => Some(comparison_levels(operators).0),
        Expression::In { .. }
        | Expression::IsNull { .. }
        | Expression::IsTyped { .. }
        | Expression::IsNormalized { .. }
        | Expression::Chronological { .. } => Some(Prec::PREDICATE),
        Expression::NodeLabels { base, labels, .. } if labels_print_is(base, labels) => {
            Some(Prec::PREDICATE)
        }
        Expression::NodeLabels { .. }
        | Expression::PropertyLookup { .. }
        | Expression::ListIndex { .. }
        | Expression::ListSlice { .. } => Some(Prec::POSTFIX),
        _ => None,
    }
}

/// Whether a number literal prints with a leading `-`.
fn is_negative(value: &NumberLiteral) -> bool {
    match value {
        NumberLiteral::Integer(i) => *i < 0,
        NumberLiteral::Float(f) => f.is_sign_negative() && !f.is_nan(),
    }
}

/// Whether `expr`, printed bare as the last operand of its parent, stays
/// whole when the parser reads it at `slot`. A prefix `-` or `+` always
/// does (`1 * -x`); `NOT` only where the parser takes a `NOT` (`a AND NOT
/// b`, not `1 + NOT x`).
fn fits_slot(expr: &Expression, slot: Prec) -> bool {
    match expr {
        Expression::UnaryOp {
            op: UnaryOperator::Not,
            ..
        } => slot <= Prec::NOT,
        Expression::UnaryOp { .. } => true,
        Expression::Literal(Literal::Number { value, .. }) if is_negative(value) => true,
        _ => level(expr).is_none_or(|l| l >= slot),
    }
}

/// Whether `expr`, printed bare before an operator at `level`, stays its
/// left operand. The operator goes to the innermost operand still open on
/// `expr`'s right edge whose slot admits it (`a + b * c` takes `* c` into
/// `b`), so every such slot must be above `level`. A closed form (`x IS
/// NULL`, `n.p`, an atom) leaves nothing open, but takes no operator that
/// binds tighter than itself (`x IS NULL + 1` is no query).
fn left_fits(expr: &Expression, level: Prec) -> bool {
    let (operand, slot) = match expr {
        Expression::BinaryOp { op, rhs, .. } => (rhs.as_ref(), binary_level(*op).next()),
        Expression::UnaryOp { op, operand, .. } => (operand.as_ref(), unary_level(*op)),
        // `-5` is read as `-` before `5`.
        Expression::Literal(Literal::Number { value, .. }) if is_negative(value) => {
            return level < Prec::UNARY_ADD_SUB;
        }
        Expression::Comparison { operators, .. } => match operators.last() {
            Some((_, rhs)) => (rhs.as_ref(), comparison_levels(operators).1),
            None => return true,
        },
        Expression::In { rhs, .. } => (rhs.as_ref(), Prec::ADD_SUB),
        _ => return self::level(expr).is_none_or(|own| level <= own),
    };
    level < slot && (!fits_slot(operand, slot) || left_fits(operand, level))
}
