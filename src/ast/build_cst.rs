//! CST → typed AST lowering.
//!
//! Walks the rowan-based CST wrappers and builds the existing
//! `ast::query::Query` tree. This is the path used by `parse()`.

pub(crate) mod shared;

use self::shared::{
    decode_string_content, parse_double, parse_integer, parse_integer_magnitude, without_separators,
};
use crate::error::{CypherError, ErrorKind, Expected, NumberReason, Result, Span};
use crate::syntax::SyntaxKind;
use crate::syntax::ast::AstNode;

// ── CST module aliases (source) ─────────────────────────────────────
use cst_c::*;

mod cst_c {
    pub use crate::syntax::ast::clauses::*;
    pub use crate::syntax::ast::expressions;
    pub use crate::syntax::ast::expressions::*;

    pub use crate::syntax::ast::patterns::*;
    pub use crate::syntax::ast::projection::*;
    pub use crate::syntax::ast::schema as schema_cst;
    pub use crate::syntax::ast::top_level::*;
}

// ── AST module aliases (target) ─────────────────────────────────────
mod ast_c {
    pub use crate::ast::clause::*;
    pub use crate::ast::expr::*;
    pub use crate::ast::names::*;
    pub use crate::ast::pattern::*;
    pub use crate::ast::procedure::*;
    pub use crate::ast::query::*;
    pub use crate::ast::schema::*;
}

// ── Shared helpers ───────────────────────────────────────────────────

/// The span from `node`'s first to its last token that is not whitespace or
/// a comment: the parser keeps trivia inside nodes (`NOT x\n` ends in the
/// newline), which must not widen the span of the construct.
fn span_of(node: &rowan::SyntaxNode<crate::syntax::CypherLang>) -> Span {
    // Step inward from the edge tokens instead of scanning the subtree, so
    // the cost is the edge trivia only, not the size of the node.
    let range = node.text_range();
    let content = |token: &rowan::SyntaxToken<crate::syntax::CypherLang>| {
        !matches!(token.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT)
    };
    let inside = |token: &rowan::SyntaxToken<crate::syntax::CypherLang>| {
        range.contains_range(token.text_range())
    };
    let first = std::iter::successors(node.first_token(), |t| t.next_token())
        .take_while(inside)
        .find(content);
    let last = std::iter::successors(node.last_token(), |t| t.prev_token())
        .take_while(inside)
        .find(content);
    match (first, last) {
        (Some(first), Some(last)) => Span::new(
            first.text_range().start().into(),
            last.text_range().end().into(),
        ),
        _ => Span::new(range.start().into(), range.end().into()),
    }
}

fn token_span(token: &rowan::SyntaxToken<crate::syntax::CypherLang>) -> Span {
    let r = token.text_range();
    Span::new(r.start().into(), r.end().into())
}

fn symbolic_name_text(sym: &SymbolicName) -> String {
    if let Some(ident) = sym.ident_token() {
        ident.unescape()
    } else {
        // Fallback: get text from any child token (handles keyword-based names like COUNT)
        sym.syntax()
            .children_with_tokens()
            .find_map(|el| el.as_token().map(|t| t.text().to_string()))
            .unwrap_or_default()
    }
}

fn unexpected(expected: Vec<Expected>, found: String, span: Span) -> CypherError {
    CypherError {
        kind: ErrorKind::UnexpectedToken { expected, found },
        span,
        source_label: None,
        notes: Vec::new(),
        source: None,
    }
}

fn duplicate_return(r: &ReturnClause) -> CypherError {
    CypherError {
        kind: ErrorKind::DuplicateClause { clause: "RETURN" },
        span: span_of(r.syntax()),
        source_label: None,
        notes: Vec::new(),
        source: None,
    }
}

/// `RETURN` and `FINISH` end a query: a clause after them would be moved
/// before them or dropped from the AST, so it is reported instead. A second
/// `RETURN` is left to [`duplicate_return`].
fn end_is_last(clauses: &[Clause]) -> Result<()> {
    let Some(at) = clauses
        .iter()
        .position(|c| matches!(c, Clause::Return(_) | Clause::Finish(_)))
    else {
        return Ok(());
    };
    let is_return = matches!(clauses[at], Clause::Return(_));
    let reason = if is_return {
        "RETURN must be the last clause of a query"
    } else {
        "FINISH must be the last clause of a query"
    };
    match clauses.get(at + 1) {
        None => Ok(()),
        Some(Clause::Return(_)) if is_return => Ok(()),
        Some(next) => Err(CypherError {
            kind: ErrorKind::InvalidClauseComposition { reason },
            span: span_of(next.syntax()),
            source_label: None,
            notes: Vec::new(),
            source: None,
        }),
    }
}

/// An annotation stands before a clause of the query it is part of: a
/// reading or updating clause, `WITH`, `RETURN`, `FINISH` or another
/// annotation. Before `USE`, or at the end, it would be dropped from the
/// AST, so it is reported instead.
fn annotations_precede_query_clauses(clauses: &[Clause]) -> Result<()> {
    let misplaced = clauses.iter().enumerate().find_map(|(i, c)| {
        if !matches!(c, Clause::Annotation(_)) {
            return None;
        }
        match clauses.get(i + 1) {
            None => Some(c),
            Some(next @ (Clause::Use(_) | Clause::Show(_) | Clause::Where(_))) => Some(next),
            Some(_) => None,
        }
    });
    match misplaced {
        None => Ok(()),
        Some(clause) => Err(CypherError {
            kind: ErrorKind::InvalidClauseComposition {
                reason: "an annotation must stand before a clause of the query",
            },
            span: span_of(clause.syntax()),
            source_label: None,
            notes: Vec::new(),
            source: None,
        }),
    }
}

/// The error for a query part that ends without `RETURN` or an updating
/// clause (e.g. `MATCH (n)`), pointing at the clause the `RETURN` should follow.
fn missing_return(last: Option<&Clause>) -> CypherError {
    let (after, span) = match last {
        Some(c) => (clause_keyword(c), span_of(c.syntax())),
        None => ("query", Span::new(0, 0)),
    };
    CypherError {
        kind: ErrorKind::MissingClause {
            clause: "RETURN",
            after,
        },
        span,
        source_label: None,
        notes: Vec::new(),
        source: None,
    }
}

fn clause_keyword(c: &Clause) -> &'static str {
    match c {
        Clause::Match(_) => "MATCH",
        Clause::Return(_) => "RETURN",
        Clause::With(_) => "WITH",
        Clause::Unwind(_) => "UNWIND",
        Clause::Create(_) => "CREATE",
        Clause::Merge(_) => "MERGE",
        Clause::Set(_) => "SET",
        Clause::Delete(_) => "DELETE",
        Clause::Remove(_) => "REMOVE",
        Clause::Where(_) => "WHERE",
        Clause::Foreach(_) => "FOREACH",
        Clause::StandaloneCall(_) | Clause::CallSubquery(_) => "CALL",
        Clause::Show(_) => "SHOW",
        Clause::Use(_) => "USE",
        Clause::LoadCsv(_) => "LOAD CSV",
        Clause::Finish(_) => "FINISH",
        Clause::Annotation(_) => "annotation",
    }
}

/// Whether a query part may end without `RETURN`: its last clause updates,
/// or is a unit subquery, a `CALL { … }` that returns nothing (Neo4j's "a
/// query cannot conclude with CALL" check allows exactly that).
fn may_end_without_return(clauses: &[ast_c::QueryClause]) -> bool {
    let updates = || {
        clauses
            .iter()
            .any(|c| matches!(c, ast_c::QueryClause::Updating(_)))
    };
    match clauses.last() {
        Some(ast_c::QueryClause::Updating(_)) => true,
        Some(ast_c::QueryClause::Reading(ast_c::ReadingClause::CallSubquery(call))) => call
            .query
            .parts
            .last()
            .is_some_and(|q| q.final_return().is_none() && !q.returns_show_rows()),
        // shortcut: a procedure call may end a part that updates
        // (`SET … CALL db.foo()`), as before clauses kept their order, but
        // not a read-only one; the manual does not say which may end a
        // query, so check Neo4j before widening or narrowing this.
        Some(ast_c::QueryClause::Reading(ast_c::ReadingClause::InQueryCall(_))) => updates(),
        _ => false,
    }
}

fn internal(msg: &str, sp: Span) -> CypherError {
    CypherError {
        kind: ErrorKind::Internal {
            message: msg.into(),
        },
        span: sp,
        source_label: None,
        notes: Vec::new(),
        source: None,
    }
}

/// `lhs op rhs` for a relational operator. `a < b < c` means
/// `a < b AND b < c`, so a chain of them is one `Comparison` with several
/// operators; `(a < b) < c` keeps its `Parenthesized` left side and stays
/// nested, which tells the two apart.
fn chain_comparison(
    lhs: ast_c::Expression,
    op: ast_c::ComparisonOperator,
    rhs: ast_c::Expression,
    sp: Span,
) -> ast_c::Expression {
    use ast_c::ComparisonOperator::{Eq, Ge, Gt, Le, Lt, Ne};
    let relational = |op: &ast_c::ComparisonOperator| matches!(op, Eq | Ne | Lt | Gt | Le | Ge);
    match lhs {
        ast_c::Expression::Comparison {
            lhs: first,
            mut operators,
            span,
        } if operators.iter().all(|(op, _)| relational(op)) => {
            operators.push((op, Box::new(rhs)));
            ast_c::Expression::Comparison {
                lhs: first,
                operators,
                span: Span::new(span.start.min(sp.start), sp.end),
            }
        }
        lhs => ast_c::Expression::Comparison {
            lhs: Box::new(lhs),
            operators: vec![(op, Box::new(rhs))],
            span: sp,
        },
    }
}

// ── Entry point ──────────────────────────────────────────────────────

pub fn build_source_file(src: SourceFile) -> Result<ast_c::Query> {
    let sp = span_of(src.syntax());
    let mut statements = Vec::new();
    let mut options = Vec::new();

    // In source order: schema commands are siblings of the statements.
    for child in src.syntax().children() {
        let bodies = if child.kind() == SyntaxKind::QUERY_OPTION {
            options.push(build_query_option(&child));
            continue;
        } else if let Some(stmt) = Statement::cast(child.clone()) {
            build_statement(stmt)?
        } else if let Some(cmd) = schema_cst::SchemaCommand::cast(child) {
            vec![ast_c::QueryBody::SchemaCommand(build_schema_command(cmd)?)]
        } else {
            continue;
        };
        for body in bodies {
            statements.push(ast_c::Statement {
                options: std::mem::take(&mut options),
                body,
            });
        }
    }

    // Only comments and `;` (anything else is a syntax error by now).
    if statements.is_empty() {
        return Err(CypherError {
            kind: ErrorKind::EmptyInput,
            span: sp,
            source_label: None,
            notes: Vec::new(),
            source: None,
        });
    }

    Ok(ast_c::Query {
        statements,
        span: sp,
    })
}

/// Builds `EXPLAIN`, `PROFILE` or `CYPHER …` from its `QUERY_OPTION` node.
/// The settings of `CYPHER` are kept as written, from their first to their
/// last token, so a comment after them is left out.
fn build_query_option(node: &crate::syntax::SyntaxNode) -> ast_c::QueryOption {
    let mut tokens = node
        .children_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| !matches!(token.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT));
    let keyword = tokens.next().map(|token| token.text().to_ascii_uppercase());
    match keyword.as_deref() {
        Some("EXPLAIN") => ast_c::QueryOption::Explain,
        Some("PROFILE") => ast_c::QueryOption::Profile,
        _ => {
            let settings: Vec<_> = tokens.collect();
            let text = match (settings.first(), settings.last()) {
                (Some(first), Some(last)) => {
                    let base = node.text_range().start();
                    let start = usize::from(first.text_range().start() - base);
                    let end = usize::from(last.text_range().end() - base);
                    node.text().to_string()[start..end].to_owned()
                }
                _ => String::new(),
            };
            ast_c::QueryOption::Cypher(text)
        }
    }
}

fn build_statement(stmt: Statement) -> Result<Vec<ast_c::QueryBody>> {
    let clauses: Vec<_> = stmt.clauses().collect();
    if let Some(show) = standalone_show(&stmt, &clauses)? {
        return Ok(vec![ast_c::QueryBody::Show(show)]);
    }

    if let [clause] = clauses.as_slice()
        && stmt.syntax().children().count() == 1
    {
        match clause {
            Clause::Use(c) => return Ok(vec![ast_c::QueryBody::Use(build_use(c.clone())?)]),
            Clause::StandaloneCall(c) => {
                return Ok(vec![ast_c::QueryBody::Standalone(build_standalone_call(
                    c.clone(),
                )?)]);
            }
            _ => {}
        }
    }

    let mut query = build_next_statement(stmt.syntax(), build_single_query_from_clauses)?;
    // The plain one-query case keeps its own, simpler variant.
    if query.definitions.is_empty()
        && let [ast_c::RegularQuery::Union(union)] = query.parts.as_slice()
        && union.unions.is_empty()
        && let Some(ast_c::RegularQuery::Union(union)) = query.parts.pop()
    {
        return Ok(vec![ast_c::QueryBody::SingleQuery(union.single_query)]);
    }
    Ok(vec![ast_c::QueryBody::Composite(query)])
}

/// The statement as a standalone `SHOW` command: `[USE …] SHOW …` alone, or
/// `[USE …] SHOW … YIELD … RETURN …`, the only forms Neo4j 5 knows. Any
/// other use of `SHOW` is Cypher 25's composable `SHOW`, a clause of a query
/// (see [`build_show_clause`]).
fn standalone_show(stmt: &Statement, clauses: &[Clause]) -> Result<Option<ast_c::Show>> {
    if stmt.syntax().children().count() != clauses.len() {
        return Ok(None);
    }

    let Some((use_clause, show, ret)) = lone_show(clauses) else {
        return Ok(None);
    };
    let mut built = build_lone_show(show, ret)?;
    if let Some(use_clause) = use_clause {
        let use_clause = build_use(use_clause.clone())?;
        built.span = Span::new(use_clause.span.start, built.span.end);
        built.use_clause = Some(Box::new(use_clause));
    }

    Ok(Some(built))
}

/// The parts of a lone `SHOW` command among `clauses`: `[USE …] SHOW …`, or
/// `[USE …] SHOW … YIELD … RETURN …`. Neo4j runs such a statement, and such
/// a body of an unscoped `CALL { … }` or of `COUNT`, `EXISTS` or
/// `COLLECT { … }`, as the standalone command, which needs no `YIELD`.
fn lone_show(
    clauses: &[Clause],
) -> Option<(Option<&UseClause>, &ShowClause, Option<&ReturnClause>)> {
    let (use_clause, rest) = match clauses {
        [Clause::Use(use_clause), rest @ ..] => (Some(use_clause), rest),
        _ => (None, clauses),
    };
    match rest {
        [Clause::Show(show)] => Some((use_clause, show, None)),
        [Clause::Show(show), Clause::Return(ret)] if show.show_return().is_some() => {
            Some((use_clause, show, Some(ret)))
        }
        _ => None,
    }
}

/// Builds a lone `SHOW` command and the `RETURN` after its `YIELD`, if any,
/// into one [`ast_c::Show`].
fn build_lone_show(show: &ShowClause, ret: Option<&ReturnClause>) -> Result<ast_c::Show> {
    let mut built = build_show(show.clone())?;
    match ret {
        Some(ret) => {
            built.return_clause = Some(build_return_body(ret.clone())?);
            built.span = Span::new(built.span.start, span_of(ret.syntax()).end);
        }
        None => paging_needs_return(&built)?,
    }

    Ok(built)
}

/// Rejects a `SKIP` or `LIMIT` after `YIELD` that is not an integer literal
/// when nothing follows the command. Neo4j 5 takes only a literal there;
/// Cypher 25 reads any other value as an `ORDER BY`/`SKIP`/`LIMIT` clause of
/// its own, which cannot end a query.
fn paging_needs_return(show: &ast_c::Show) -> Result<()> {
    match non_literal_paging(show) {
        Some(span) => Err(clause_composition(
            "a SHOW command's SKIP or LIMIT that is not an integer literal needs a RETURN after it",
            span,
        )),
        None => Ok(()),
    }
}

/// The span of the first `SKIP` or `LIMIT` value of `show` that is not an
/// integer literal (`$p`, `1 + 1`).
fn non_literal_paging(show: &ast_c::Show) -> Option<Span> {
    show.skip
        .iter()
        .chain(&show.limit)
        .find(|e| {
            !matches!(
                e.as_ref(),
                ast_c::Expression::Literal(ast_c::Literal::Number {
                    value: ast_c::NumberLiteral::Integer(_),
                    ..
                })
            )
        })
        .map(|e| e.span())
}

/// An [`ErrorKind::InvalidClauseComposition`] error at `span`.
fn clause_composition(reason: &'static str, span: Span) -> CypherError {
    CypherError {
        kind: ErrorKind::InvalidClauseComposition { reason },
        span,
        source_label: None,
        notes: Vec::new(),
        source: None,
    }
}

/// Builds one [`ast_c::SingleQuery`] from its clauses: the top-level and
/// `CALL { … }` flavour, or the subquery-expression one.
type SingleQueryBuilder = fn(Vec<Clause>) -> Result<ast_c::SingleQuery>;

/// Builds the queries joined by `NEXT` in `node`: a statement, a braced
/// query or a subquery. The first query's parts are children of `node`, each
/// later one is a `NEXT` child.
fn build_next_statement(
    node: &crate::syntax::SyntaxNode,
    build: SingleQueryBuilder,
) -> Result<ast_c::NextStatement> {
    let definitions = node
        .children()
        .filter(|n| n.kind() == SyntaxKind::LOCAL_DEFINITION)
        .map(|n| build_local_definition(&n, build))
        .collect::<Result<_>>()?;
    let mut parts = vec![build_regular_query(node, build)?];
    for next in node.children().filter(|n| n.kind() == SyntaxKind::NEXT) {
        parts.push(build_regular_query(&next, build)?);
    }
    Ok(ast_c::NextStatement { definitions, parts })
}

/// Builds `DEFINE FUNCTION …` or `DEFINE PROCEDURE …` from a
/// `LOCAL_DEFINITION` node; `build` builds the queries of its body.
fn build_local_definition(
    node: &crate::syntax::SyntaxNode,
    build: SingleQueryBuilder,
) -> Result<ast_c::LocalDefinition> {
    let span = span_of(node);
    let child = |kind| node.children().find(|n| n.kind() == kind);
    if let Some(function) = child(SyntaxKind::LOCAL_FUNCTION) {
        let name = local_name(&function, SyntaxKind::FUNCTION_NAME)?;
        let mut fields = local_field_lists(&function);
        let parameters = build_local_fields(fields.next(), span)?;
        let return_type = local_type(&function)?;
        let body = if let Some(block) = function
            .children()
            .find(|n| n.kind() == SyntaxKind::QUERY_BLOCK)
        {
            ast_c::LocalFunctionBody::Query(Box::new(build_next_statement(&block, build)?))
        } else {
            let expr = expression_after_eq(&function)
                .ok_or_else(|| internal("missing local function body", span))?;
            ast_c::LocalFunctionBody::Expression(build_expression(expr)?)
        };
        return Ok(ast_c::LocalDefinition::Function(ast_c::LocalFunction {
            name,
            parameters,
            return_type,
            body,
            span,
        }));
    }
    let procedure = child(SyntaxKind::LOCAL_PROCEDURE)
        .ok_or_else(|| internal("missing local definition", span))?;
    let name = local_name(&procedure, SyntaxKind::PROCEDURE_NAME)?;
    let mut fields = local_field_lists(&procedure);
    let parameters = build_local_fields(fields.next(), span)?;
    let outputs = fields
        .next()
        .map(|list| build_local_fields(Some(list), span))
        .transpose()?;
    let block = procedure
        .children()
        .find(|n| n.kind() == SyntaxKind::QUERY_BLOCK)
        .ok_or_else(|| internal("missing local procedure body", span))?;
    Ok(ast_c::LocalDefinition::Procedure(ast_c::LocalProcedure {
        name,
        parameters,
        outputs,
        body: Box::new(build_next_statement(&block, build)?),
        span,
    }))
}

/// The expression after the `=` among the children of `node`: the root
/// expression, which the Pratt parser leaves last.
fn expression_after_eq(node: &crate::syntax::SyntaxNode) -> Option<Expression> {
    node.children_with_tokens()
        .skip_while(|el| el.kind() != SyntaxKind::EQ)
        .filter_map(|el| el.into_node().and_then(Expression::cast))
        .last()
}

/// The qualified name parts of the `kind` name node of a local definition.
fn local_name(
    node: &crate::syntax::SyntaxNode,
    kind: SyntaxKind,
) -> Result<Vec<ast_c::SymbolicName>> {
    let name = node
        .children()
        .find(|n| n.kind() == kind)
        .ok_or_else(|| internal("missing local definition name", span_of(node)))?;
    let parts: Vec<_> = name
        .children()
        .filter_map(SymbolicName::cast)
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .collect();
    if parts.is_empty() {
        return Err(internal("empty local definition name", span_of(&name)));
    }
    Ok(parts)
}

/// The `LOCAL_FIELDS` children of a local definition: the parameters, then
/// a procedure's output fields.
fn local_field_lists(
    node: &crate::syntax::SyntaxNode,
) -> impl Iterator<Item = crate::syntax::SyntaxNode> {
    node.children()
        .filter(|n| n.kind() == SyntaxKind::LOCAL_FIELDS)
}

/// The normalised `TYPE_EXPR` child of `node`, if any.
fn local_type(node: &crate::syntax::SyntaxNode) -> Result<Option<String>> {
    let Some(type_expr) = node.children().find(|n| n.kind() == SyntaxKind::TYPE_EXPR) else {
        return Ok(None);
    };
    let type_name = normalize_type_text(&type_expr);
    if type_name.is_empty() {
        return Err(unexpected(
            vec![Expected::Category("type".into())],
            String::new(),
            span_of(&type_expr),
        ));
    }
    Ok(Some(type_name))
}

/// Builds the fields of a `LOCAL_FIELDS` node.
fn build_local_fields(
    list: Option<crate::syntax::SyntaxNode>,
    span: Span,
) -> Result<Vec<ast_c::LocalField>> {
    let list = list.ok_or_else(|| internal("missing local definition fields", span))?;
    list.children()
        .filter(|n| n.kind() == SyntaxKind::LOCAL_FIELD)
        .map(|field| {
            let span = span_of(&field);
            let name = field
                .children()
                .find_map(expressions::Variable::cast)
                .map(build_variable)
                .ok_or_else(|| internal("missing local field name", span))?;
            let default = expression_after_eq(&field)
                .map(build_expression)
                .transpose()?;
            Ok(ast_c::LocalField {
                name,
                type_name: local_type(&field)?,
                default,
                span,
            })
        })
        .collect()
}

/// Builds the `WHEN` query, or the single query and its `UNION`s, among the
/// children of `node`.
fn build_regular_query(
    node: &crate::syntax::SyntaxNode,
    build: SingleQueryBuilder,
) -> Result<ast_c::RegularQuery> {
    if let Some(when) = node.children().find(|n| n.kind() == SyntaxKind::WHEN_QUERY) {
        return build_when(&when, build).map(ast_c::RegularQuery::When);
    }
    let single_query = build_single_query(node, build)?;
    let unions = node
        .children()
        .filter_map(Union::cast)
        .map(|union_node| {
            Ok(ast_c::Union {
                all: union_node.all_token().is_some(),
                single_query: build_single_query(union_node.syntax(), build)?,
                span: span_of(union_node.syntax()),
            })
        })
        .collect::<Result<_>>()?;
    Ok(ast_c::RegularQuery::Union(ast_c::UnionQuery {
        single_query,
        unions,
    }))
}

/// Builds `WHEN cond THEN q … [ELSE q]` from a `WHEN_QUERY` node.
fn build_when(node: &crate::syntax::SyntaxNode, build: SingleQueryBuilder) -> Result<ast_c::When> {
    let mut branches = Vec::new();
    let mut else_branch = None;
    for child in node.children() {
        match child.kind() {
            SyntaxKind::WHEN_BRANCH => {
                // The Pratt parser leaves the root expression last.
                let condition = child
                    .children()
                    .filter_map(Expression::cast)
                    .last()
                    .ok_or_else(|| internal("missing condition in WHEN", span_of(&child)))?;
                branches.push(ast_c::WhenBranch {
                    condition: build_expression(condition)?,
                    query: build_single_query(&child, build)?,
                    span: span_of(&child),
                });
            }
            SyntaxKind::ELSE_BRANCH => else_branch = Some(build_single_query(&child, build)?),
            _ => {}
        }
    }
    Ok(ast_c::When {
        branches,
        else_branch,
        span: span_of(node),
    })
}

/// Builds the single query among the children of `node`: its clauses, or a
/// braced `QUERY_BLOCK` after an optional `USE`.
fn build_single_query(
    node: &crate::syntax::SyntaxNode,
    build: SingleQueryBuilder,
) -> Result<ast_c::SingleQuery> {
    let clauses: Vec<_> = node.children().filter_map(Clause::cast).collect();
    if let Some(block) = node
        .children()
        .find(|n| n.kind() == SyntaxKind::QUERY_BLOCK)
    {
        let use_clause = match clauses.as_slice() {
            [Clause::Use(c)] => Some(build_use(c.clone())?),
            _ => None,
        };
        return Ok(ast_c::SingleQuery {
            use_clause,
            kind: ast_c::SingleQueryKind::Block(Box::new(build_next_statement(&block, build)?)),
        });
    }
    if clauses.is_empty() {
        return Err(internal("query is missing clauses", span_of(node)));
    }
    build(clauses)
}

fn build_single_query_from_clauses(clauses: Vec<Clause>) -> Result<ast_c::SingleQuery> {
    with_use_clause(clauses, build_single_query_parts)
}

/// Builds a single query whose first clause may be `USE`, which selects the
/// graph for the rest of the clauses.
fn with_use_clause(
    mut clauses: Vec<Clause>,
    build: fn(Vec<Clause>) -> Result<ast_c::SingleQuery>,
) -> Result<ast_c::SingleQuery> {
    let use_clause = match clauses.first() {
        Some(Clause::Use(c)) if clauses.len() > 1 => Some(build_use(c.clone())?),
        _ => None,
    };
    if use_clause.is_some() {
        clauses.remove(0);
    }
    let mut query = build(clauses)?;
    query.use_clause = use_clause;
    Ok(query)
}

fn build_single_query_parts(clauses: Vec<Clause>) -> Result<ast_c::SingleQuery> {
    build_query_parts(clauses, false)
}

/// Builds a single query from its clauses, splitting it into parts at each
/// `WITH` and keeping the reading and updating clauses of a part in source
/// order. A part that is not `lenient` must end with `RETURN`, `FINISH` or
/// a clause that may end a query (see [`may_end_without_return`]).
fn build_query_parts(clauses: Vec<Clause>, lenient: bool) -> Result<ast_c::SingleQuery> {
    end_is_last(&clauses)?;
    annotations_precede_query_clauses(&clauses)?;
    let missing = missing_return(clauses.last());
    let last = clauses.len().saturating_sub(1);
    let mut parts = Vec::new();
    let mut current = Vec::new();
    let mut body = None;

    for (i, c) in clauses.into_iter().enumerate() {
        if let Some(clause) = build_query_clause(&c)? {
            current.push(clause);
            continue;
        }
        match c {
            Clause::With(w) if i < last => parts.push(ast_c::MultiPartQueryPart {
                clauses: std::mem::take(&mut current),
                with: build_with(w)?,
            }),
            // A query cannot end with `WITH`; this used to rebuild it as a
            // `RETURN`, which changed what the query means.
            Clause::With(_) => return Err(missing),
            Clause::Return(r) => {
                if body.is_some() {
                    return Err(duplicate_return(&r));
                }
                body = Some(ast_c::SinglePartBody::Return(build_return(r)?));
            }
            Clause::Finish(f) => body = Some(ast_c::SinglePartBody::Finish(build_finish(f)?)),
            _ => {}
        }
    }

    let body = match body {
        Some(body) => body,
        None if lenient || may_end_without_return(&current) => ast_c::SinglePartBody::None,
        None => return Err(missing),
    };
    let final_part = ast_c::SinglePartQuery {
        clauses: current,
        body,
    };
    let kind = if parts.is_empty() {
        ast_c::SingleQueryKind::SinglePart(final_part)
    } else {
        ast_c::SingleQueryKind::MultiPart(ast_c::MultiPartQuery { parts, final_part })
    };
    Ok(ast_c::SingleQuery {
        use_clause: None,
        kind,
    })
}

/// Builds a reading or updating clause; `None` for any other clause.
fn build_query_clause(c: &Clause) -> Result<Option<ast_c::QueryClause>> {
    use ast_c::QueryClause::{Reading, Updating};
    use ast_c::{ReadingClause as R, UpdatingClause as U};
    Ok(Some(match c.clone() {
        Clause::Match(m) => Reading(R::Match(build_match(m)?)),
        Clause::Unwind(u) => Reading(R::Unwind(build_unwind(u)?)),
        Clause::StandaloneCall(sc) => {
            Reading(R::InQueryCall(build_in_query_call_from_standalone(sc)?))
        }
        Clause::CallSubquery(cs) => Reading(R::CallSubquery(Box::new(build_call_subquery(cs)?))),
        Clause::LoadCsv(lc) => Reading(R::LoadCsv(build_load_csv(lc)?)),
        Clause::Show(s) => Reading(R::Show(Box::new(build_show_clause(s)?))),
        Clause::Create(c) => Updating(U::Create(build_create(c)?)),
        Clause::Merge(m) => Updating(U::Merge(build_merge(m)?)),
        Clause::Set(s) => Updating(U::Set(build_set(s)?)),
        Clause::Remove(r) => Updating(U::Remove(build_remove(r)?)),
        Clause::Delete(d) => Updating(U::Delete(build_delete(d)?)),
        Clause::Foreach(f) => Updating(U::Foreach(build_foreach(f)?)),
        Clause::Annotation(a) => ast_c::QueryClause::Annotation(build_annotation(&a)?),
        _ => return Ok(None),
    }))
}

// ── Clauses ──────────────────────────────────────────────────────────

fn build_match(c: MatchClause) -> Result<ast_c::Match> {
    let sp = span_of(c.syntax());
    let optional = c.optional_token().is_some();
    let pattern = c
        .pattern()
        .map(build_pattern)
        .transpose()?
        .ok_or_else(|| internal("missing pattern in MATCH", sp))?;
    let where_clause = c
        .where_clause()
        .and_then(|w| w.expr())
        .map(build_expression)
        .transpose()?;
    // `REPEATABLE …` / `DIFFERENT …`: the match mode's words are tokens of
    // the clause itself (see `parse_match_mode`).
    let mode = c
        .syntax()
        .children_with_tokens()
        .filter_map(|t| t.into_token())
        .find_map(|t| match t.text().to_ascii_uppercase().as_str() {
            "REPEATABLE" => Some(ast_c::MatchMode::RepeatableElements),
            "DIFFERENT" => Some(ast_c::MatchMode::DifferentRelationships),
            _ => None,
        });
    let hints = c
        .syntax()
        .children()
        .filter(|n| n.kind() == SyntaxKind::HINT)
        .map(|h| build_hint(&h))
        .collect::<Result<Vec<_>>>()?;
    let search = c
        .syntax()
        .children()
        .find(|n| n.kind() == SyntaxKind::SEARCH_CLAUSE)
        .map(|s| build_search(&s, where_clause.is_some()))
        .transpose()?
        .map(Box::new);
    Ok(ast_c::Match {
        optional,
        mode,
        pattern,
        hints,
        where_clause,
        search,
        span: sp,
    })
}

/// A `SEARCH` subclause (Cypher 25), from its `SEARCH_CLAUSE` node.
/// `has_where` tells whether the `MATCH` has a `WHERE` of its own.
fn build_search(
    s: &rowan::SyntaxNode<crate::syntax::CypherLang>,
    has_where: bool,
) -> Result<ast_c::Search> {
    let sp = span_of(s);
    // The last expression of a wrapper node is the composed one.
    let expr_in = |kind: SyntaxKind| -> Result<Option<ast_c::Expression>> {
        s.children()
            .find(|n| n.kind() == kind)
            .and_then(|n| {
                n.children()
                    .filter_map(expressions::Expression::cast)
                    .last()
            })
            .map(build_expression)
            .transpose()
    };
    let mut variables = s
        .children()
        .filter_map(expressions::Variable::cast)
        .map(build_top_variable);
    let variable = variables
        .next()
        .ok_or_else(|| internal("missing SEARCH variable", sp))?;
    let score = variables.next();
    let vector = s
        .children_with_tokens()
        .filter_map(|t| t.into_token())
        .any(|t| t.text().eq_ignore_ascii_case("VECTOR"));
    let index = if let Some(name) = s.children().find_map(SymbolicName::cast) {
        ast_c::SearchIndex::Name(ast_c::SymbolicName {
            name: symbolic_name_text(&name),
            span: span_of(name.syntax()),
        })
    } else {
        let parameter = s
            .children()
            .find_map(expressions::Parameter::cast)
            .ok_or_else(|| internal("missing SEARCH index", sp))?;
        ast_c::SearchIndex::Parameter(build_parameter(parameter)?)
    };
    // A `WHERE` of the `MATCH` follows the `SEARCH` unless it came first.
    let before_where = has_where
        && s.siblings(rowan::Direction::Next)
            .skip(1)
            .any(|n| n.kind() == SyntaxKind::WHERE_CLAUSE);
    Ok(ast_c::Search {
        variable,
        vector,
        index,
        query: expr_in(SyntaxKind::SEARCH_QUERY)?
            .ok_or_else(|| internal("missing SEARCH query", sp))?,
        analyzer: expr_in(SyntaxKind::SEARCH_ANALYZER)?,
        where_clause: expr_in(SyntaxKind::WHERE_CLAUSE)?,
        skip: expr_in(SyntaxKind::SKIP_CLAUSE)?,
        limit: expr_in(SyntaxKind::LIMIT_CLAUSE)?
            .ok_or_else(|| internal("missing SEARCH LIMIT", sp))?,
        score,
        before_where,
        span: sp,
    })
}

/// The `ANY` or `ALL` of a dynamic label `$any(…)` / `$all(…)`.
fn dynamic_quantifier(
    node: &rowan::SyntaxNode<crate::syntax::CypherLang>,
) -> Option<ast_c::DynamicQuantifier> {
    node.children_with_tokens().find_map(|t| match t.kind() {
        SyntaxKind::KW_ANY => Some(ast_c::DynamicQuantifier::Any),
        SyntaxKind::KW_ALL => Some(ast_c::DynamicQuantifier::All),
        _ => None,
    })
}

/// A `USING …` planner hint, from its `HINT` node.
fn build_hint(h: &rowan::SyntaxNode<crate::syntax::CypherLang>) -> Result<ast_c::Hint> {
    let sp = span_of(h);
    let words: Vec<String> = h
        .children_with_tokens()
        .filter_map(|t| t.into_token())
        .filter(|t| !matches!(t.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
        .map(|t| t.text().to_ascii_uppercase())
        .collect();
    let names: Vec<ast_c::SymbolicName> = h
        .children()
        .filter_map(cst_c::SymbolicName::cast)
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .collect();
    let variables: Vec<ast_c::Variable> = h
        .children()
        .filter_map(expressions::Variable::cast)
        .map(build_top_variable)
        .collect();
    let first_variable = || {
        variables
            .first()
            .cloned()
            .ok_or_else(|| internal("missing hint variable", sp))
    };
    let first_name = || {
        names
            .first()
            .cloned()
            .ok_or_else(|| internal("missing hint label", sp))
    };
    match words.get(1).map(String::as_str) {
        Some("JOIN") => Ok(ast_c::Hint::Join { variables }),
        Some("SCAN") => Ok(ast_c::Hint::Scan {
            variable: first_variable()?,
            label: first_name()?,
        }),
        Some("EXPAND") => {
            // Each step starts at `ALL`, `INTO`, `FROM` or `VIA` after a comma
            // (or `EXPAND`); a variable belongs to the keyword before it.
            let mut steps = Vec::new();
            let mut step = ast_c::ExpandHintStep {
                mode: None,
                from: None,
                to: None,
                via: None,
            };
            let mut role = "";
            for child in h.children_with_tokens().skip(1) {
                if let Some(node) = child.as_node() {
                    let Some(v) = expressions::Variable::cast(node.clone()) else {
                        continue;
                    };
                    let v = build_top_variable(v);
                    match role {
                        "FROM" => step.from = Some(v),
                        "TO" => step.to = Some(v),
                        _ => step.via = Some(v),
                    }
                    continue;
                }
                let Some(token) = child.as_token() else {
                    continue;
                };
                match token.text().to_ascii_uppercase().as_str() {
                    "ALL" | "INTO" => step.mode = Some(token.text().to_ascii_uppercase()),
                    "," => {
                        steps.push(step.clone());
                        step = ast_c::ExpandHintStep {
                            mode: None,
                            from: None,
                            to: None,
                            via: None,
                        };
                    }
                    word @ ("FROM" | "TO" | "VIA") => role = word_role(word),
                    _ => {}
                }
            }
            steps.push(step);
            Ok(ast_c::Hint::Expand { steps })
        }
        _ => {
            let kind = h
                .children()
                .find(|n| n.kind() == SyntaxKind::INDEX_KIND)
                .map(
                    |k| match k.text().to_string().trim().to_ascii_uppercase().as_str() {
                        "TEXT" => ast_c::IndexKind::Text,
                        "POINT" => ast_c::IndexKind::Point,
                        "BTREE" => ast_c::IndexKind::Btree,
                        _ => ast_c::IndexKind::Range,
                    },
                );
            Ok(ast_c::Hint::Index {
                kind,
                seek: words.iter().any(|w| w == "SEEK"),
                variable: first_variable()?,
                label: first_name()?,
                properties: names.iter().skip(1).cloned().collect(),
            })
        }
    }
}

/// The role a keyword of a `USING EXPAND` step gives the variable after it.
fn word_role(word: &str) -> &'static str {
    match word {
        "FROM" => "FROM",
        "TO" => "TO",
        _ => "VIA",
    }
}

fn build_unwind(c: UnwindClause) -> Result<ast_c::Unwind> {
    let sp = span_of(c.syntax());
    let expr = c
        .expr()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing expression in UNWIND", sp))?;
    let variable = c
        .as_name()
        .map(build_top_variable)
        .ok_or_else(|| internal("missing variable in UNWIND", sp))?;
    Ok(ast_c::Unwind {
        expression: expr,
        variable,
        span: sp,
    })
}

fn build_create(c: CreateClause) -> Result<ast_c::Create> {
    let sp = span_of(c.syntax());
    let pattern = c
        .pattern()
        .map(build_pattern)
        .transpose()?
        .ok_or_else(|| internal("missing pattern in CREATE", sp))?;
    let insert = c
        .syntax()
        .first_token()
        .is_some_and(|t| t.text().eq_ignore_ascii_case("INSERT"));
    Ok(ast_c::Create {
        insert,
        pattern,
        span: sp,
    })
}

fn build_merge(c: MergeClause) -> Result<ast_c::Merge> {
    let sp = span_of(c.syntax());
    let pattern = c
        .pattern()
        .map(build_pattern_part)
        .transpose()?
        .ok_or_else(|| internal("missing pattern in MERGE", sp))?;
    let actions: Result<Vec<_>> = c.actions().map(build_merge_action).collect();
    Ok(ast_c::Merge {
        pattern,
        actions: actions?,
        span: sp,
    })
}

fn build_merge_action(a: MergeAction) -> Result<ast_c::MergeAction> {
    let sp = span_of(a.syntax());
    let on_match = a
        .match_or_create_token()
        .map(|t| t.kind() == SyntaxKind::KW_MATCH)
        .unwrap_or(false);
    let items: Result<Vec<_>> = a.set_items().map(build_set_item).collect();
    Ok(ast_c::MergeAction {
        on_match,
        set_items: items?,
        span: sp,
    })
}

fn build_set(c: SetClause) -> Result<ast_c::Set> {
    let sp = span_of(c.syntax());
    let items: Result<Vec<_>> = c.items().map(build_set_item).collect();
    Ok(ast_c::Set {
        items: items?,
        span: sp,
    })
}

fn build_set_item(item: SetItem) -> Result<ast_c::SetItem> {
    let sp = span_of(item.syntax());

    if item.node_labels().is_some() {
        let (variable, labels) = build_label_item(item.syntax(), sp)?;
        return Ok(ast_c::SetItem::Labels { variable, labels });
    }

    let property = item
        .property_expr()
        .ok_or_else(|| internal("missing property expression in SET item", sp))?;
    let value = item
        .value_expr()
        .ok_or_else(|| internal("missing value expression in SET item", sp))?;
    let value_ast = build_expression(value)?;
    let operator = if item.plus_eq_token().is_some() {
        ast_c::SetOperator::Add
    } else {
        ast_c::SetOperator::Assign
    };

    // Dynamic property key: `n[$key] = $value`
    if let Some(dyn_key) = item.dynamic_key_expr() {
        let base_ast = build_expression(property)?;
        let key_ast = build_expression(dyn_key)?;
        return Ok(ast_c::SetItem::DynamicProperty {
            property: base_ast,
            key: key_ast,
            value: value_ast,
            operator,
        });
    }

    let prop_ast = build_expression(property)?;
    match &prop_ast {
        ast_c::Expression::Variable(v) => Ok(ast_c::SetItem::Variable {
            variable: v.clone(),
            value: value_ast,
            operator,
        }),
        _ => Ok(ast_c::SetItem::Property {
            property: prop_ast,
            value: value_ast,
            operator,
        }),
    }
}

/// Builds the `n:A:B` form of a `SET` or `REMOVE` item: the target variable
/// and every label of every `:Label` group.
fn build_label_item(
    item: &rowan::SyntaxNode<crate::syntax::CypherLang>,
    sp: Span,
) -> Result<(ast_c::Variable, Vec<ast_c::LabelExpression>)> {
    let variable = item
        .children()
        .find_map(Variable::cast)
        .map(build_variable)
        .ok_or_else(|| internal("missing variable in label item", sp))?;
    let labels = item
        .children()
        .filter_map(NodeLabels::cast)
        .flat_map(|group| group.syntax().children().collect::<Vec<_>>())
        .filter_map(|node| {
            if let Some(dynamic) = DynamicLabel::cast(node.clone()) {
                return Some(
                    dynamic
                        .expression()
                        .ok_or_else(|| internal("missing dynamic label expression", sp))
                        .and_then(build_expression)
                        .map(|expression| ast_c::LabelExpression::Dynamic {
                            quantifier: None,
                            expression: Box::new(expression),
                            span: span_of(dynamic.syntax()),
                        }),
                );
            }
            let label = NodeLabel::cast(node)?;
            Some(
                label
                    .name()
                    .and_then(|ln| ln.symbolic_name())
                    .map(|s| {
                        ast_c::LabelExpression::Static(ast_c::SymbolicName {
                            name: symbolic_name_text(&s),
                            span: span_of(s.syntax()),
                        })
                    })
                    .ok_or_else(|| internal("missing label name", sp)),
            )
        })
        .collect::<Result<_>>()?;
    Ok((variable, labels))
}

fn build_delete(c: DeleteClause) -> Result<ast_c::Delete> {
    let sp = span_of(c.syntax());
    let detach = c.detach_token().is_some();
    let targets: Result<Vec<_>> = c.exprs().map(build_expression).collect();
    Ok(ast_c::Delete {
        detach,
        targets: targets?,
        span: sp,
    })
}

fn build_remove(c: RemoveClause) -> Result<ast_c::Remove> {
    let sp = span_of(c.syntax());
    let items: Result<Vec<_>> = c.items().map(build_remove_item).collect();
    Ok(ast_c::Remove {
        items: items?,
        span: sp,
    })
}

fn build_remove_item(item: RemoveItem) -> Result<ast_c::RemoveItem> {
    let sp = span_of(item.syntax());
    if item.node_labels().is_some() {
        let (variable, labels) = build_label_item(item.syntax(), sp)?;
        return Ok(ast_c::RemoveItem::Labels { variable, labels });
    }
    let prop = item
        .property_expr()
        .ok_or_else(|| internal("missing property in REMOVE item", sp))?;
    let prop_ast = build_expression(prop)?;
    if let Some(key) = item.dynamic_key_expr() {
        return Ok(ast_c::RemoveItem::DynamicProperty {
            property: prop_ast,
            key: build_expression(key)?,
        });
    }
    Ok(ast_c::RemoveItem::Property(prop_ast))
}

fn build_with(c: WithClause) -> Result<ast_c::With> {
    let sp = span_of(c.syntax());
    let proj = c
        .projection_body()
        .map(build_projection_body)
        .transpose()?
        .ok_or_else(|| internal("missing projection in WITH", sp))?;
    let where_clause = c
        .where_clause()
        .and_then(|w| w.expr())
        .map(build_expression)
        .transpose()?;
    // `FILTER`, `LET` (Cypher 25) and a clause of its own `ORDER BY` / `SKIP`
    // / `LIMIT` are `WITH_CLAUSE`s without `WITH`; they keep every variable,
    // as `WITH *` does.
    let implicit_star = !c
        .syntax()
        .children_with_tokens()
        .any(|t| t.kind() == SyntaxKind::KW_WITH);
    let let_clause = c
        .syntax()
        .first_token()
        .is_some_and(|t| t.kind() == SyntaxKind::IDENT && t.text().eq_ignore_ascii_case("LET"));
    Ok(ast_c::With {
        group_by: proj.group_by,
        distinct: proj.distinct,
        star: proj.star || implicit_star,
        let_clause,
        items: proj.items,
        order: proj.order,
        skip: proj.skip,
        limit: proj.limit,
        where_clause,
        span: sp,
    })
}

fn build_return(c: ReturnClause) -> Result<ast_c::Return> {
    let sp = span_of(c.syntax());
    let proj = c.projection_body().map(build_projection_body).transpose()?;
    let proj = match proj {
        Some(p) if !p.items.is_empty() || p.star => p,
        _ => {
            return Err(CypherError {
                kind: ErrorKind::MissingClause {
                    clause: "projection",
                    after: "RETURN",
                },
                span: sp,
                source_label: None,
                notes: Vec::new(),
                source: None,
            });
        }
    };
    Ok(ast_c::Return {
        group_by: proj.group_by,
        distinct: proj.distinct,
        star: proj.star,
        items: proj.items,
        order: proj.order,
        skip: proj.skip,
        limit: proj.limit,
        span: sp,
    })
}

fn build_foreach(c: ForeachClause) -> Result<ast_c::Foreach> {
    let sp = span_of(c.syntax());
    let variable = c
        .variable()
        .map(build_top_variable)
        .ok_or_else(|| internal("missing variable in FOREACH", sp))?;
    let list = c
        .list()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing list in FOREACH", sp))?;
    let updates: Result<Vec<_>> = c
        .clauses()
        .filter_map(|cl| match cl {
            Clause::Create(cc) => Some(build_create(cc).map(ast_c::ForeachUpdate::Create)),
            Clause::Merge(mc) => Some(build_merge(mc).map(ast_c::ForeachUpdate::Merge)),
            Clause::Set(sc) => Some(build_set(sc).map(ast_c::ForeachUpdate::Set)),
            Clause::Remove(rc) => Some(build_remove(rc).map(ast_c::ForeachUpdate::Remove)),
            Clause::Delete(dc) => Some(build_delete(dc).map(ast_c::ForeachUpdate::Delete)),
            Clause::Foreach(fc) => Some(build_foreach(fc).map(ast_c::ForeachUpdate::Foreach)),
            _ => None,
        })
        .collect();
    Ok(ast_c::Foreach {
        variable,
        list,
        updates: updates?,
        span: sp,
    })
}

// ── Projection ───────────────────────────────────────────────────────

struct ProjResult {
    group_by: Option<ast_c::GroupBy>,
    distinct: bool,
    star: bool,
    items: Vec<ast_c::ProjectionItem>,
    order: Option<ast_c::Order>,
    skip: Option<ast_c::Expression>,
    limit: Option<ast_c::Expression>,
}

fn build_projection_body(body: ProjectionBody) -> Result<ProjResult> {
    let distinct = body.distinct_token().is_some();
    let star = body.star_token().is_some();
    let items: Result<Vec<_>> = body.items().map(build_projection_item).collect();
    let order = body.order_by().map(build_order).transpose()?;
    let skip = body
        .skip()
        .and_then(|s| s.expr().map(build_expression))
        .transpose()?;
    let limit = body
        .limit()
        .and_then(|l| l.expr().map(build_expression))
        .transpose()?;
    let group_by = body
        .syntax()
        .children()
        .find(|n| n.kind() == SyntaxKind::GROUP_BY)
        .map(|g| -> Result<ast_c::GroupBy> {
            if g.children_with_tokens()
                .any(|t| t.kind() == SyntaxKind::KW_ALL)
            {
                return Ok(ast_c::GroupBy::All);
            }
            let keys = expressions::comma_separated_exprs(&g)
                .into_iter()
                .map(build_expression)
                .collect::<Result<Vec<_>>>()?;
            Ok(ast_c::GroupBy::Keys(keys))
        })
        .transpose()?;
    Ok(ProjResult {
        group_by,
        distinct,
        star,
        items: items?,
        order,
        skip,
        limit,
    })
}

fn build_projection_item(item: ProjectionItem) -> Result<ast_c::ProjectionItem> {
    let sp = span_of(item.syntax());
    let expr = if let Some(e) = item.expr() {
        build_expression(e)?
    } else {
        // A bare literal token directly under the item.
        let token = |kind: SyntaxKind| {
            item.syntax()
                .children_with_tokens()
                .filter_map(|t| t.into_token())
                .find(|t| t.kind() == kind)
        };
        if let Some(t) = token(SyntaxKind::NULL_KW) {
            ast_c::Expression::Literal(ast_c::Literal::Null {
                span: token_span(&t),
            })
        } else if let Some(t) = token(SyntaxKind::INTEGER) {
            let val = parse_integer(t.text()).ok_or_else(|| internal("invalid integer", sp))?;
            ast_c::Expression::Literal(ast_c::Literal::Number {
                value: ast_c::NumberLiteral::Integer(val),
                span: token_span(&t),
            })
        } else if let Some(t) = token(SyntaxKind::FLOAT) {
            let val = parse_double(t.text()).ok_or_else(|| internal("invalid float", sp))?;
            ast_c::Expression::Literal(ast_c::Literal::Number {
                value: ast_c::NumberLiteral::Float(val),
                span: token_span(&t),
            })
        } else {
            return Err(internal("missing expr in projection item", sp));
        }
    };
    let alias = item.as_name().map(build_top_variable);
    // Everything before `AS`, without surrounding whitespace and comments.
    let range = item
        .syntax()
        .children_with_tokens()
        .take_while(|c| c.kind() != SyntaxKind::KW_AS)
        .filter(|c| !matches!(c.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
        .map(|c| match c.as_node() {
            // A node keeps the trivia that follows its last token.
            Some(node) => {
                let span = span_of(node);
                rowan::TextRange::new((span.start as u32).into(), (span.end as u32).into())
            }
            None => c.text_range(),
        })
        .reduce(|a, b| a.cover(b))
        .unwrap_or_else(|| item.syntax().text_range());
    let base = item.syntax().text_range().start();
    let text = item.syntax().text().to_string();
    Ok(ast_c::ProjectionItem {
        expression: expr,
        alias,
        expression_text: text[usize::from(range.start() - base)..usize::from(range.end() - base)]
            .to_string(),
        expression_span: Span::new(range.start().into(), range.end().into()),
    })
}

fn build_order(o: OrderBy) -> Result<ast_c::Order> {
    let items: Result<Vec<_>> = o.items().map(build_sort_item).collect();
    Ok(ast_c::Order { items: items? })
}

fn build_sort_item(s: SortItem) -> Result<ast_c::SortItem> {
    let expr = s
        .expr()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing expr in sort item", span_of(s.syntax())))?;
    let direction = s.direction().map(|d| match d {
        SortDirection::Ascending => ast_c::SortDirection::Ascending,
        SortDirection::Descending => ast_c::SortDirection::Descending,
    });
    Ok(ast_c::SortItem {
        expression: expr,
        direction,
    })
}

// ── Patterns ─────────────────────────────────────────────────────────

fn build_pattern(p: Pattern) -> Result<ast_c::Pattern> {
    let sp = span_of(p.syntax());
    let parts: Result<Vec<_>> = p.parts().map(build_pattern_part).collect();
    Ok(ast_c::Pattern {
        parts: parts?,
        span: sp,
    })
}

fn build_pattern_part(pp: PatternPart) -> Result<ast_c::PatternPart> {
    let sp = span_of(pp.syntax());
    let variable = pp.variable().map(build_top_variable);
    let selector = build_path_selector(&pp)?;
    let anonymous = pp
        .anonymous_part()
        .map(build_anonymous_pattern_part)
        .transpose()?
        .ok_or_else(|| internal("missing anonymous part", sp))?;
    Ok(ast_c::PatternPart {
        variable,
        selector,
        anonymous,
        span: sp,
    })
}

/// Builds the path selector of a pattern part: the `shortestPath(…)` or
/// `allShortestPaths(…)` wrapper, or a GQL selector such as `ANY SHORTEST`.
fn build_path_selector(pp: &PatternPart) -> Result<Option<ast_c::PathSelector>> {
    use ast_c::PathSelectorKind as K;

    if let Some(name) = pp.shortest_path_function() {
        let kind = if name.text().eq_ignore_ascii_case("shortestPath") {
            K::ShortestPathFunction
        } else {
            K::AllShortestPathsFunction
        };
        return Ok(Some(ast_c::PathSelector {
            kind,
            mode: None,
            span: token_span(&name),
        }));
    }

    pp.selector().map(build_gql_selector).transpose()
}

/// Builds a GQL path selector such as `ANY SHORTEST` or `SHORTEST 2 GROUPS`,
/// or a bare path mode, from its `PATH_SELECTOR` node.
fn build_gql_selector(selector: PathSelector) -> Result<ast_c::PathSelector> {
    use ast_c::PathSelectorKind as K;

    let span = span_of(selector.syntax());
    let count = match selector.syntax().children().find_map(|n| {
        expressions::Parameter::cast(n.clone())
            .map(Ok)
            .or_else(|| Literal::cast(n).map(Err))
    }) {
        Some(Ok(param)) => match build_parameter(param)? {
            ast_c::Expression::Parameter(param) => Some(ast_c::SelectorCount::Parameter(param)),
            _ => return Err(internal("expected a parameter path count", span)),
        },
        Some(Err(lit)) => Some(ast_c::SelectorCount::Literal(build_selector_count(
            lit, span,
        )?)),
        None => None,
    };
    let mut mode = None;
    let words: Vec<String> = selector
        .words()
        .map(|w| w.text().to_ascii_uppercase())
        .filter(|w| match w.as_str() {
            "WALK" => {
                mode = Some(ast_c::PathMode::Walk);
                false
            }
            "TRAIL" => {
                mode = Some(ast_c::PathMode::Trail);
                false
            }
            "ACYCLIC" => {
                mode = Some(ast_c::PathMode::Acyclic);
                false
            }
            w => w != "PATH" && w != "PATHS",
        })
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let kind = match (words.as_slice(), count) {
        ([], None) => K::Unspecified,
        (["ALL"], None) => K::All,
        (["ANY"], count) => K::Any { count },
        (["ALL", "SHORTEST"], None) => K::AllShortest,
        (["ANY", "SHORTEST"], None) => K::AnyShortest,
        (["SHORTEST"], Some(count)) => K::Shortest { count },
        (["SHORTEST", "GROUP" | "GROUPS"], count) => K::ShortestGroups { count },
        _ => return Err(internal("malformed path selector", span)),
    };

    Ok(ast_c::PathSelector { kind, mode, span })
}

fn build_selector_count(lit: Literal, span: Span) -> Result<i64> {
    match build_literal(lit)? {
        ast_c::Expression::Literal(ast_c::Literal::Number {
            value: ast_c::NumberLiteral::Integer(count),
            ..
        }) => Ok(count),
        _ => Err(internal("expected an integer path count", span)),
    }
}

fn build_anonymous_pattern_part(app: AnonymousPatternPart) -> Result<ast_c::AnonymousPatternPart> {
    let element = build_element_sequence(app.elements(), span_of(app.syntax()))?;
    Ok(ast_c::AnonymousPatternPart { element })
}

/// Builds the elements of one path: the single element, or a
/// [`ast_c::PatternElement::Sequence`] of juxtaposed ones.
///
/// A juxtaposed element keeps its plain parentheses: Neo4j juxtaposes
/// quantified path patterns, but not a parenthesized path around one
/// (`(x) (((a)-->(b))+)`).
fn build_element_sequence(
    elements: impl Iterator<Item = PatternElement>,
    span: Span,
) -> Result<ast_c::PatternElement> {
    let mut elements = elements.peekable();
    let first = elements
        .next()
        .ok_or_else(|| internal("missing element", span))?;
    if elements.peek().is_none() {
        return build_pattern_element(first);
    }

    let built = std::iter::once(first)
        .chain(elements)
        .map(build_juxtaposed_element)
        .collect::<Result<Vec<_>>>()?;
    Ok(ast_c::PatternElement::Sequence(built))
}

/// Builds one of several juxtaposed elements, keeping plain parentheses
/// as a [`ast_c::PatternElement::Parenthesized`] without variable, selector
/// or `WHERE`.
fn build_juxtaposed_element(pe: PatternElement) -> Result<ast_c::PatternElement> {
    let parenthesized = is_parenthesized(&pe);
    let element = build_pattern_element(pe)?;
    if !parenthesized || matches!(element, ast_c::PatternElement::Parenthesized { .. }) {
        return Ok(element);
    }

    Ok(ast_c::PatternElement::Parenthesized {
        variable: None,
        selector: None,
        element: Box::new(element),
        where_clause: None,
    })
}

/// Builds a pattern element. Nested groups recurse through here, so it only
/// dispatches: each form is built out of line, which keeps the frame on the
/// recursive path small in debug builds.
fn build_pattern_element(pe: PatternElement) -> Result<ast_c::PatternElement> {
    if pe.syntax().kind() == SyntaxKind::QUANTIFIED_PATH_PATTERN {
        return build_quantified_element(pe);
    }
    if is_parenthesized(&pe) {
        return build_parenthesized_element(&pe);
    }
    build_path_element(pe)
}

/// Whether `pe` is written in parentheses around other elements,
/// `([p =] … [WHERE …])`, and not a quantified path pattern.
fn is_parenthesized(pe: &PatternElement) -> bool {
    pe.syntax().kind() == SyntaxKind::PATTERN_ELEMENT
        && pe
            .syntax()
            .children()
            .any(|n| PatternElement::can_cast(n.kind()))
}

/// Builds a quantified path pattern, `((a)-->(b)){1,2}`.
#[inline(never)]
fn build_quantified_element(pe: PatternElement) -> Result<ast_c::PatternElement> {
    let inner = pe
        .inner()
        .map(build_pattern_element)
        .transpose()?
        .ok_or_else(|| {
            internal(
                "missing inner quantified path element",
                span_of(pe.syntax()),
            )
        })?;
    let quantifier = pe
        .quantifier()
        .map(build_quantifier)
        .transpose()?
        .ok_or_else(|| internal("missing quantified path quantifier", span_of(pe.syntax())))?;
    Ok(ast_c::PatternElement::Quantified {
        element: Box::new(inner),
        quantifier,
        span: span_of(pe.syntax()),
    })
}

/// Builds a parenthesised pattern element
/// `([p =] [selector] elements [WHERE predicate])`.
#[inline(never)]
fn build_parenthesized_element(pe: &PatternElement) -> Result<ast_c::PatternElement> {
    let inner = pe.syntax().children().filter_map(PatternElement::cast);
    let element = build_element_sequence(inner, span_of(pe.syntax()))?;
    let variable = pe
        .syntax()
        .children()
        .find_map(expressions::Variable::cast)
        .map(build_variable);
    let selector = pe
        .syntax()
        .children()
        .find_map(PathSelector::cast)
        .map(build_gql_selector)
        .transpose()?;
    let where_clause = pe
        .syntax()
        .children()
        .find(|n| n.kind() == SyntaxKind::WHERE_CLAUSE)
        .and_then(|w| expressions::comma_separated_exprs(&w).pop())
        .map(build_expression)
        .transpose()?;
    // Plain parentheses are dropped, unless they wrap a subpath variable:
    // `SHORTEST 1 ((p = …))` does not name the whole path.
    let wraps_subpath_variable = matches!(
        element,
        ast_c::PatternElement::Parenthesized {
            variable: Some(_),
            ..
        }
    );
    Ok(
        if variable.is_none()
            && selector.is_none()
            && where_clause.is_none()
            && !wraps_subpath_variable
        {
            element
        } else {
            ast_c::PatternElement::Parenthesized {
                variable,
                selector,
                element: Box::new(element),
                where_clause: where_clause.map(Box::new),
            }
        },
    )
}

/// Builds a path pattern element, a node and its relationship chains.
#[inline(never)]
fn build_path_element(pe: PatternElement) -> Result<ast_c::PatternElement> {
    let node = pe
        .syntax()
        .children()
        .find_map(NodePattern::cast)
        .or_else(|| pe.node());
    let chains: Vec<_> = pe.chains().collect();
    if chains.is_empty()
        && let Some(n) = node
    {
        return Ok(ast_c::PatternElement::Path {
            start: build_node_pattern(n)?,
            chains: Vec::new(),
        });
    }
    let start = node
        .map(build_node_pattern)
        .transpose()?
        .ok_or_else(|| internal("missing node", span_of(pe.syntax())))?;
    let built: Result<Vec<_>> = chains
        .into_iter()
        .map(build_pattern_element_chain)
        .collect();
    Ok(ast_c::PatternElement::Path {
        start,
        chains: built?,
    })
}

fn build_node_pattern(np: NodePattern) -> Result<ast_c::NodePattern> {
    let sp = span_of(np.syntax());
    let variable = np.variable().map(build_top_variable);
    let labels: Result<Vec<_>> = np
        .labels()
        .map(|container| {
            container
                .expression()
                .map(build_label_expression)
                .transpose()?
                .ok_or_else(|| internal("missing label expression", sp))
        })
        .collect();
    let properties = np.properties().map(build_properties).transpose()?;
    let where_clause = build_inline_where(np.where_clause())?;
    Ok(ast_c::NodePattern {
        variable,
        labels: labels?,
        properties,
        where_clause,
        span: sp,
    })
}

/// Builds a relationship pattern from its first node and the following
/// relationship/node chains, as used by pattern expressions and pattern
/// comprehensions.
fn build_relationships_pattern(
    start: NodePattern,
    chains: impl Iterator<Item = PatternElementChain>,
    span: Span,
) -> Result<ast_c::RelationshipsPattern> {
    Ok(ast_c::RelationshipsPattern {
        start: build_node_pattern(start)?,
        chains: chains
            .map(build_pattern_element_chain)
            .collect::<Result<_>>()?,
        span,
    })
}

fn build_pattern_element_chain(pec: PatternElementChain) -> Result<ast_c::PatternElementChain> {
    let sp = span_of(pec.syntax());
    let rel = pec
        .relationship()
        .ok_or_else(|| internal("missing relationship pattern in chain", sp))?;
    let has_left = rel.syntax().children_with_tokens().any(|t| {
        t.as_token()
            .is_some_and(|t| t.kind() == SyntaxKind::ARROW_LEFT || t.kind() == SyntaxKind::LT)
    });
    let has_right = rel.syntax().children_with_tokens().any(|t| {
        t.as_token()
            .is_some_and(|t| t.kind() == SyntaxKind::ARROW_RIGHT || t.kind() == SyntaxKind::GT)
    });
    let direction = match (has_left, has_right) {
        (true, true) => ast_c::RelationshipDirection::Both,
        (true, false) => ast_c::RelationshipDirection::Left,
        (false, true) => ast_c::RelationshipDirection::Right,
        (false, false) => ast_c::RelationshipDirection::Undirected,
    };
    let detail = rel.detail().map(build_relationship_detail).transpose()?;
    let relationship = ast_c::RelationshipPattern {
        direction,
        detail,
        quantifier: rel.quantifier().map(build_quantifier).transpose()?,
        span: span_of(rel.syntax()),
    };
    let node = pec
        .node()
        .map(build_node_pattern)
        .transpose()?
        .ok_or_else(|| internal("missing node in chain", span_of(pec.syntax())))?;
    Ok(ast_c::PatternElementChain { relationship, node })
}

fn build_relationship_detail(rd: RelationshipDetail) -> Result<ast_c::RelationshipDetail> {
    let sp = span_of(rd.syntax());
    let variable = rd.variable().map(build_top_variable);
    let types = rd
        .types()
        .map(|container| {
            container
                .expression()
                .map(build_label_expression)
                .transpose()?
                .ok_or_else(|| internal("missing relationship type expression", sp))
        })
        .transpose()?;
    let range = rd.range().map(build_range_literal).transpose()?;
    let properties = rd.properties().map(build_properties).transpose()?;
    let where_clause = build_inline_where(rd.where_clause())?;
    Ok(ast_c::RelationshipDetail {
        variable,
        types,
        range,
        properties,
        where_clause,
        span: sp,
    })
}

/// Builds the predicate of an inline `WHERE` in a node or relationship
/// pattern. A `WHERE` without an expression gives `None`; the parser has
/// already reported it.
fn build_inline_where(
    where_clause: Option<crate::syntax::ast::clauses::WhereClause>,
) -> Result<Option<Box<ast_c::Expression>>> {
    where_clause
        .and_then(|w| w.expr())
        .map(|e| build_expression(e).map(Box::new))
        .transpose()
}

fn build_quantifier(rq: RelationshipQuantifier) -> Result<ast_c::Quantifier> {
    let sp = span_of(rq.syntax());
    let (start, end) = match quantifier_shorthand(&rq) {
        Some(bounds) => bounds,
        None => quantifier_bounds(&rq, sp)?,
    };
    Ok(ast_c::Quantifier {
        start,
        end,
        span: sp,
    })
}

/// The bounds of a `+` (`{1,}`) or `*` (`{0,}`) quantifier, or `None` for a
/// quantifier in braces.
fn quantifier_shorthand(rq: &RelationshipQuantifier) -> Option<(Option<i64>, Option<i64>)> {
    let first = rq.syntax().first_token()?;
    match first.kind() {
        SyntaxKind::PLUS => Some((Some(1), None)),
        SyntaxKind::STAR => Some((Some(0), None)),
        _ => None,
    }
}

/// The bounds of a quantifier in braces: `{n}` is exactly `n`, `{n,}` at
/// least `n`, `{,m}` at most `m`, and `{n,m}` between `n` and `m`.
fn quantifier_bounds(rq: &RelationshipQuantifier, sp: Span) -> Result<(Option<i64>, Option<i64>)> {
    let nums: Vec<i64> = rq
        .numbers()
        .map(|lit| match build_literal(lit)? {
            ast_c::Expression::Literal(ast_c::Literal::Number {
                value: ast_c::NumberLiteral::Integer(i),
                ..
            }) => Ok(i),
            _ => Err(internal("expected integer quantifier bound", sp)),
        })
        .collect::<Result<_>>()?;
    let comma = rq
        .syntax()
        .children_with_tokens()
        .filter_map(|t| t.into_token())
        .find(|tok| tok.kind() == SyntaxKind::COMMA)
        .map(|tok| tok.text_range().start());
    let number_before_comma = |comma| {
        rq.numbers()
            .next()
            .is_some_and(|n| n.syntax().text_range().start() < comma)
    };

    Ok(match (nums.as_slice(), comma) {
        ([a, b], _) => (Some(*a), Some(*b)),
        ([a], None) => (Some(*a), Some(*a)),
        ([a], Some(comma)) if number_before_comma(comma) => (Some(*a), None),
        ([b], Some(_)) => (None, Some(*b)),
        _ => (None, None),
    })
}

fn build_label_expression(expr: LabelExpression) -> Result<ast_c::LabelExpression> {
    let root = expr
        .root()
        .ok_or_else(|| internal("missing label expression root", span_of(expr.syntax())))?;
    build_label_expr_node(root)
}

fn build_label_expr_node(node: LabelExprNode) -> Result<ast_c::LabelExpression> {
    let sp = span_of(node.syntax());
    match node {
        LabelExprNode::Or(or) => {
            // `A|B|…|Z` folds into a chain one level deeper per operand.
            let _chain = charge_depth(or.items().count().saturating_sub(1), sp)?;
            let mut items = or.items();
            let lhs = items
                .next()
                .map(build_label_expr_node)
                .transpose()?
                .ok_or_else(|| internal("missing lhs in label OR", sp))?;
            let Some(rhs) = items.next().map(build_label_expr_node).transpose()? else {
                return Ok(lhs);
            };
            let mut acc = ast_c::LabelExpression::Or {
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span: sp,
            };
            for item in items {
                acc = ast_c::LabelExpression::Or {
                    lhs: Box::new(acc),
                    rhs: Box::new(build_label_expr_node(item)?),
                    span: sp,
                };
            }
            Ok(acc)
        }
        LabelExprNode::And(and) => {
            // `A|B|…|Z` folds into a chain one level deeper per operand.
            let _chain = charge_depth(and.items().count().saturating_sub(1), sp)?;
            let mut items = and.items();
            let lhs = items
                .next()
                .map(build_label_expr_node)
                .transpose()?
                .ok_or_else(|| internal("missing lhs in label AND", sp))?;
            let Some(rhs) = items.next().map(build_label_expr_node).transpose()? else {
                return Ok(lhs);
            };
            let mut acc = ast_c::LabelExpression::And {
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span: sp,
            };
            for item in items {
                acc = ast_c::LabelExpression::And {
                    lhs: Box::new(acc),
                    rhs: Box::new(build_label_expr_node(item)?),
                    span: sp,
                };
            }
            Ok(acc)
        }
        LabelExprNode::Not(not) => Ok(ast_c::LabelExpression::Not {
            inner: Box::new(build_label_expr_node(
                not.inner()
                    .ok_or_else(|| internal("missing inner label NOT", sp))?,
            )?),
            span: sp,
        }),
        LabelExprNode::Paren(paren) => Ok(ast_c::LabelExpression::Group {
            inner: Box::new(build_label_expr_node(
                paren
                    .inner()
                    .ok_or_else(|| internal("missing inner label paren", sp))?,
            )?),
            span: sp,
        }),
        LabelExprNode::Atom(atom) => {
            if atom.is_wildcard() {
                return Ok(ast_c::LabelExpression::Wildcard { span: sp });
            }
            if let Some(label) = atom.node_label() {
                let sym = label
                    .name()
                    .and_then(|ln| ln.symbolic_name())
                    .ok_or_else(|| internal("missing node label name", sp))?;
                return Ok(ast_c::LabelExpression::Static(ast_c::SymbolicName {
                    name: symbolic_name_text(&sym),
                    span: span_of(sym.syntax()),
                }));
            }
            if let Some(rel_type) = atom.rel_type_name() {
                let sym = rel_type
                    .symbolic_name()
                    .ok_or_else(|| internal("missing relationship type name", sp))?;
                return Ok(ast_c::LabelExpression::Static(ast_c::SymbolicName {
                    name: symbolic_name_text(&sym),
                    span: span_of(sym.syntax()),
                }));
            }
            if let Some(dynamic) = atom.dynamic_label() {
                return Ok(ast_c::LabelExpression::Dynamic {
                    quantifier: dynamic_quantifier(dynamic.syntax()),
                    expression: Box::new(build_expression(
                        dynamic
                            .expression()
                            .ok_or_else(|| internal("missing dynamic label expression", sp))?,
                    )?),
                    span: sp,
                });
            }
            if let Some(dynamic) = atom.dynamic_rel_type() {
                return Ok(ast_c::LabelExpression::Dynamic {
                    quantifier: dynamic_quantifier(dynamic.syntax()),
                    expression: Box::new(build_expression(
                        dynamic
                            .expression()
                            .ok_or_else(|| internal("missing dynamic rel type expression", sp))?,
                    )?),
                    span: sp,
                });
            }
            Err(internal("unsupported label atom", sp))
        }
    }
}

fn build_range_literal(rl: RangeLiteral) -> Result<ast_c::RangeLiteral> {
    let sp = span_of(rl.syntax());
    // The CST stores a RANGE_LITERAL as `*` plus up to two INTEGER tokens,
    // separated by a DOT_DOT token. Determine which INTEGER is start vs end
    // by its position relative to the DOT_DOT.
    let mut start: Option<i64> = None;
    let mut end: Option<i64> = None;
    let mut seen_dot_dot = false;
    let mut seen_star = false;
    // Each side of `..` holds at most one bound; refuse to silently replace
    // one that was already recorded.
    let mut record = |val: i64, after_dot_dot: bool| -> Result<()> {
        let slot = if after_dot_dot { &mut end } else { &mut start };
        if slot.replace(val).is_some() {
            return Err(internal("duplicate bound in range literal", sp));
        }
        Ok(())
    };
    for child in rl.syntax().children_with_tokens() {
        if let Some(tok) = child.as_token() {
            match tok.kind() {
                SyntaxKind::STAR => seen_star = true,
                SyntaxKind::DOT_DOT => seen_dot_dot = true,
                SyntaxKind::INTEGER => {
                    record(integer_value(tok.text(), token_span(tok))?, seen_dot_dot)?;
                }
                _ => {}
            }
        } else if let Some(node) = child.as_node() {
            // Some grammars wrap integers in NUMBER_LITERAL nodes; descend.
            for inner in node.children_with_tokens() {
                if let Some(tok) = inner.as_token()
                    && tok.kind() == SyntaxKind::INTEGER
                {
                    record(integer_value(tok.text(), token_span(tok))?, seen_dot_dot)?;
                }
            }
        }
    }
    // If no DOT_DOT was present, a single integer after `*` means both bounds
    // are the same (e.g. `*3` is shorthand for `*3..3`). Cypher also allows
    // `*` alone for unbounded; leave both as None in that case.
    if !seen_dot_dot && seen_star && start.is_some() {
        end = start;
    }
    Ok(ast_c::RangeLiteral {
        start,
        end,
        span: sp,
    })
}

fn build_properties(p: Properties) -> Result<ast_c::Properties> {
    if let Some(map) = p.map_literal() {
        let entries: Result<Vec<_>> = map
            .entries()
            .map(|e| {
                let key = e
                    .key()
                    .map(|k| {
                        k.symbolic_name()
                            .map(|s| ast_c::PropertyKeyName {
                                name: ast_c::SymbolicName {
                                    name: symbolic_name_text(&s),
                                    span: span_of(s.syntax()),
                                },
                            })
                            .ok_or_else(|| internal("missing prop key", span_of(k.syntax())))
                    })
                    .transpose()?
                    .ok_or_else(|| internal("missing key", span_of(e.syntax())))?;
                let value = e
                    .value()
                    .map(build_expression)
                    .transpose()?
                    .ok_or_else(|| internal("missing value", span_of(e.syntax())))?;
                Ok((key, value))
            })
            .collect();
        Ok(ast_c::Properties::Map(ast_c::MapLiteral {
            entries: entries?,
            span: span_of(map.syntax()),
        }))
    } else if let Some(param) = p.parameter() {
        match build_parameter(param)? {
            ast_c::Expression::Parameter(param) => Ok(ast_c::Properties::Parameter(param)),
            _ => Err(internal("expected parameter", span_of(p.syntax()))),
        }
    } else {
        Err(internal(
            "unsupported properties shape",
            span_of(p.syntax()),
        ))
    }
}

// ── Expressions ──────────────────────────────────────────────────────

/// How deeply the AST builder nests expressions. The parser bounds nested
/// brackets, but operator chains (`1 + 1 + … + 1`, `a.b.c…`, `l[0][0]…`)
/// and label alternatives (`:A|B|…`) nest in the AST without nesting in the
/// parser, and building, analysing, printing and dropping the AST all
/// recurse once per level.
pub(crate) const MAX_EXPRESSION_DEPTH: usize = 256;

thread_local! {
    static EXPRESSION_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Levels charged against [`MAX_EXPRESSION_DEPTH`], released on drop however
/// the build returns.
struct DepthCharge(usize);

impl Drop for DepthCharge {
    fn drop(&mut self) {
        EXPRESSION_DEPTH.with(|d| d.set(d.get() - self.0));
    }
}

/// Charges `levels` of AST depth for as long as the returned guard lives,
/// or reports [`ErrorKind::NestingTooDeep`] at `span` past the limit.
fn charge_depth(levels: usize, span: Span) -> Result<DepthCharge> {
    let depth = EXPRESSION_DEPTH.with(|d| {
        d.set(d.get() + levels);
        d.get()
    });
    let charge = DepthCharge(levels);
    if depth > MAX_EXPRESSION_DEPTH {
        return Err(CypherError {
            kind: ErrorKind::NestingTooDeep {
                limit: MAX_EXPRESSION_DEPTH,
            },
            span,
            source_label: None,
            notes: Vec::new(),
            source: None,
        });
    }
    Ok(charge)
}

fn build_expression(e: Expression) -> Result<ast_c::Expression> {
    let _level = charge_depth(1, span_of(e.syntax()))?;
    match e {
        Expression::BinaryExpr(b) => build_binary_expr(b),
        Expression::UnaryExpr(u) => build_unary_expr(u),
        // Nested parentheses recurse here directly rather than through the
        // large `build_atom` frame.
        Expression::Atom(Atom::Parenthesized(pe)) => build_parenthesized(pe),
        Expression::Atom(a) => build_atom(a),
    }
}

/// Renders a TYPE_EXPR as normalised text: upper-case words separated by
/// single spaces, `<`/`>` and `!` attached, ` | ` between union members
/// (`list < string not null >` → `LIST<STRING NOT NULL>`).
fn normalize_type_text(node: &rowan::SyntaxNode<crate::syntax::CypherLang>) -> String {
    let mut out = String::new();
    for token in node
        .descendants_with_tokens()
        .filter_map(|el| el.into_token())
        .filter(|t| !matches!(t.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
    {
        match token.kind() {
            SyntaxKind::LT
            | SyntaxKind::GT
            | SyntaxKind::BANG
            | SyntaxKind::L_PAREN
            | SyntaxKind::R_PAREN => out.push_str(token.text()),
            SyntaxKind::PIPE => out.push_str(" | "),
            SyntaxKind::COMMA => out.push_str(", "),
            _ => {
                if out.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '>') {
                    out.push(' ');
                }
                out.push_str(&token.text().to_ascii_uppercase());
            }
        }
    }
    out
}

/// Builds the left operand, then the operator in [`finish_binary_expr`]:
/// operator chains (`1 + 1 + …`) recurse through the left operand, and
/// keeping that recursion out of the large operator match keeps each level's
/// stack frame small (debug builds especially).
fn build_binary_expr(b: BinaryExpr) -> Result<ast_c::Expression> {
    let sp = span_of(b.syntax());
    let lhs = b
        .lhs()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing lhs", sp))?;
    // The CST node holds only `op rhs` (the left operand is its preceding
    // sibling); the expression spans from its left operand on.
    let sp = Span::new(lhs.span().start.min(sp.start), sp.end);
    finish_binary_expr(b, lhs, sp)
}

#[inline(never)]
fn finish_binary_expr(
    b: BinaryExpr,
    lhs: ast_c::Expression,
    sp: Span,
) -> Result<ast_c::Expression> {
    match b.op_kind() {
        Some(BinOp::IsNull) => Ok(ast_c::Expression::IsNull {
            operand: Box::new(lhs),
            negated: false,
            span: sp,
        }),
        Some(BinOp::IsNotNull) => Ok(ast_c::Expression::IsNull {
            operand: Box::new(lhs),
            negated: true,
            span: sp,
        }),
        Some(BinOp::IsNormalized) => {
            let tokens = || {
                b.syntax()
                    .children_with_tokens()
                    .filter_map(|el| el.into_token())
            };
            let form = tokens().find_map(|t| normal_form(t.text()));
            Ok(ast_c::Expression::IsNormalized {
                operand: Box::new(lhs),
                // Only a `NOT` between `IS` and the operator word negates.
                negated: tokens()
                    .take_while(|t| chronological_operator(t.text()).is_none())
                    .any(|t| t.kind() == SyntaxKind::KW_NOT),
                form,
                span: sp,
            })
        }
        Some(BinOp::IsTyped) => {
            let negated = b
                .syntax()
                .children_with_tokens()
                .any(|el| el.kind() == SyntaxKind::KW_NOT);
            let type_expr = b
                .syntax()
                .children()
                .find(|n| n.kind() == SyntaxKind::TYPE_EXPR)
                .ok_or_else(|| internal("missing type in type predicate", sp))?;
            let type_name = normalize_type_text(&type_expr);
            if type_name.is_empty() {
                return Err(unexpected(
                    vec![Expected::Category("type".into())],
                    String::new(),
                    span_of(&type_expr),
                ));
            }
            Ok(ast_c::Expression::IsTyped {
                operand: Box::new(lhs),
                negated,
                type_name,
                span: sp,
            })
        }
        Some(BinOp::HasLabel) => {
            let labels: Result<Vec<_>> = b
                .syntax()
                .children()
                .filter_map(NodeLabels::cast)
                .map(|labels| {
                    labels
                        .expression()
                        .map(build_label_expression)
                        .transpose()?
                        .ok_or_else(|| internal("missing postfix label expression", sp))
                })
                .collect();
            let check = ast_c::Expression::NodeLabels {
                base: Box::new(lhs),
                labels: labels?,
                span: sp,
            };
            // `n IS NOT A` (Cypher 25) is `NOT n:A`.
            if b.syntax()
                .children_with_tokens()
                .any(|t| t.kind() == SyntaxKind::KW_NOT)
            {
                return Ok(ast_c::Expression::UnaryOp {
                    op: ast_c::UnaryOperator::Not,
                    operand: Box::new(check),
                    span: sp,
                });
            }
            Ok(check)
        }
        // A slice (`[start..end]`, `[..end]`, `[start..]`, `[..]`) may have
        // no bound at all, so it is built before the right-hand side is
        // required.
        Some(BinOp::Index)
            if b.syntax()
                .children_with_tokens()
                .any(|c| c.kind() == SyntaxKind::DOT_DOT) =>
        {
            build_list_slice(&b, lhs, sp)
        }
        _ => {
            let rhs = b
                .rhs()
                .map(build_expression)
                .transpose()?
                .ok_or_else(|| internal("missing rhs", sp))?;

            match b.op_kind() {
                Some(BinOp::Or) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Or,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Xor) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Xor,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::And) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::And,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Eq) => Ok(chain_comparison(
                    lhs,
                    ast_c::ComparisonOperator::Eq,
                    rhs,
                    sp,
                )),
                Some(BinOp::Ne) => Ok(chain_comparison(
                    lhs,
                    ast_c::ComparisonOperator::Ne,
                    rhs,
                    sp,
                )),
                Some(BinOp::Lt) => Ok(chain_comparison(
                    lhs,
                    ast_c::ComparisonOperator::Lt,
                    rhs,
                    sp,
                )),
                Some(BinOp::Gt) => Ok(chain_comparison(
                    lhs,
                    ast_c::ComparisonOperator::Gt,
                    rhs,
                    sp,
                )),
                Some(BinOp::Le) => Ok(chain_comparison(
                    lhs,
                    ast_c::ComparisonOperator::Le,
                    rhs,
                    sp,
                )),
                Some(BinOp::Ge) => Ok(chain_comparison(
                    lhs,
                    ast_c::ComparisonOperator::Ge,
                    rhs,
                    sp,
                )),
                Some(BinOp::RegexMatch) => Ok(ast_c::Expression::Comparison {
                    lhs: Box::new(lhs),
                    operators: vec![(ast_c::ComparisonOperator::RegexMatch, Box::new(rhs))],
                    span: sp,
                }),
                Some(BinOp::Add) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Add,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Concat) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Concat,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Sub) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Subtract,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Mul) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Multiply,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Div) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Divide,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Mod) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Modulo,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Power) => Ok(ast_c::Expression::BinaryOp {
                    op: ast_c::BinaryOperator::Power,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::StartsWith) => Ok(ast_c::Expression::Comparison {
                    lhs: Box::new(lhs),
                    operators: vec![(ast_c::ComparisonOperator::StartsWith, Box::new(rhs))],
                    span: sp,
                }),
                Some(BinOp::EndsWith) => Ok(ast_c::Expression::Comparison {
                    lhs: Box::new(lhs),
                    operators: vec![(ast_c::ComparisonOperator::EndsWith, Box::new(rhs))],
                    span: sp,
                }),
                Some(BinOp::Chronological) => build_chronological(&b, lhs, rhs, sp),
                Some(BinOp::Contains) => Ok(ast_c::Expression::Comparison {
                    lhs: Box::new(lhs),
                    operators: vec![(ast_c::ComparisonOperator::Contains, Box::new(rhs))],
                    span: sp,
                }),
                Some(BinOp::In) => Ok(ast_c::Expression::In {
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::Index) => Ok(ast_c::Expression::ListIndex {
                    list: Box::new(lhs),
                    index: Box::new(rhs),
                    span: sp,
                }),
                Some(BinOp::PropertyLookup) => Ok(ast_c::Expression::PropertyLookup {
                    base: Box::new(lhs),
                    property: extract_property_key(&rhs)?,
                    span: sp,
                }),
                None => Err(internal("unknown binary op", sp)),
                _ => Err(internal("unexpected binary op", sp)),
            }
        }
    }
}

/// Builds `list[start..end]` from a `LIST_OP_EXPR` with `..`; either bound
/// may be missing.
fn build_list_slice(
    b: &BinaryExpr,
    list: ast_c::Expression,
    sp: Span,
) -> Result<ast_c::Expression> {
    let mut seen_dot_dot = false;
    let mut start = None;
    let mut end = None;
    for child in b.syntax().children_with_tokens() {
        if let Some(tok) = child.as_token() {
            if tok.kind() == SyntaxKind::DOT_DOT {
                seen_dot_dot = true;
            }
            continue;
        }
        if let Some(node) = child.as_node()
            && let Some(e) = Expression::cast(node.clone())
        {
            // The flat CST exposes a binary bound such as `a + 1` as sibling
            // nodes (`a`, `+ 1`); the last node on each side is the composed
            // expression, so later nodes replace earlier ones on purpose.
            let built = build_expression(e)?;
            if seen_dot_dot {
                end = Some(built);
            } else {
                start = Some(built);
            }
        }
    }
    Ok(ast_c::Expression::ListSlice {
        list: Box::new(list),
        start: start.map(Box::new),
        end: end.map(Box::new),
        span: sp,
    })
}

fn extract_property_key(e: &ast_c::Expression) -> Result<ast_c::PropertyKeyName> {
    if let ast_c::Expression::Literal(ast_c::Literal::String(s)) = e {
        Ok(ast_c::PropertyKeyName {
            name: ast_c::SymbolicName {
                name: s.value.clone(),
                span: s.span,
            },
        })
    } else if let ast_c::Expression::Variable(v) = e {
        Ok(ast_c::PropertyKeyName {
            name: v.name.clone(),
        })
    } else {
        Err(internal("expected property key", Span::new(0, 0)))
    }
}

fn build_unary_expr(u: UnaryExpr) -> Result<ast_c::Expression> {
    let sp = span_of(u.syntax());
    // `-9223372036854775808` (`i64::MIN`): the magnitude alone doesn't fit an
    // i64, so fold the sign into the literal instead of negating it.
    if matches!(u.op(), Some(UnOp::Neg))
        && let Some(operand) = u.operand()
        && operand.syntax().kind() == SyntaxKind::NUMBER_LITERAL
        && let Some(tok) = operand.syntax().first_token()
        && tok.kind() == SyntaxKind::INTEGER
        && parse_integer_magnitude(tok.text()) == Ok(1 << 63)
    {
        return Ok(ast_c::Expression::Literal(ast_c::Literal::Number {
            value: ast_c::NumberLiteral::Integer(i64::MIN),
            span: span_of(u.syntax()),
        }));
    }
    let operand = u
        .operand()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing operand", sp))?;
    match u.op() {
        Some(UnOp::Not) => Ok(ast_c::Expression::UnaryOp {
            op: ast_c::UnaryOperator::Not,
            operand: Box::new(operand),
            span: sp,
        }),
        Some(UnOp::Neg) => Ok(ast_c::Expression::UnaryOp {
            op: ast_c::UnaryOperator::Negate,
            operand: Box::new(operand),
            span: sp,
        }),
        Some(UnOp::Pos) => Ok(ast_c::Expression::UnaryOp {
            op: ast_c::UnaryOperator::Plus,
            operand: Box::new(operand),
            span: sp,
        }),
        None => Err(internal("unknown unary op", sp)),
    }
}

fn build_atom(a: Atom) -> Result<ast_c::Expression> {
    match a {
        Atom::Literal(l) => build_literal(l),
        Atom::Variable(v) => Ok(ast_c::Expression::Variable(build_variable(v))),
        Atom::Parameter(p) => build_parameter(p),
        Atom::CaseOperand(o) => Ok(ast_c::Expression::CaseOperand {
            span: span_of(o.syntax()),
        }),
        Atom::FunctionInvocation(f) => build_function_invocation(f),
        Atom::Parenthesized(pe) => build_parenthesized(pe),
        Atom::Case(c) => build_case(c),
        Atom::ListLiteral(ll) => build_list_literal(ll),
        Atom::MapLiteral(ml) => build_map_literal(ml),
        Atom::ListComprehension(lc) => build_list_comprehension(lc),
        Atom::MapComprehension(mc) => build_map_comprehension(&mc),
        Atom::PatternComprehension(pc) => build_pattern_comprehension(pc),
        Atom::RelationshipsPattern(rp) => build_relationships_pattern_atom(rp),
        Atom::FilterExpression(fe) => build_filter_expression(fe),
        Atom::ExistsSubquery(es) => build_exists_subquery(es),
        Atom::CountSubquery(cs) => build_count_subquery(cs),
        Atom::CollectSubquery(cs) => build_collect_subquery(cs),
        Atom::MapProjection(mp) => build_map_projection(mp),
        Atom::ImplicitProcedureInvocation(ipi) => {
            let proc = build_procedure_invocation(ipi)?;
            Ok(ast_c::Expression::FunctionCall(proc.name))
        }
        Atom::PropertyLookup(pl) => build_property_lookup_atom(pl),
        Atom::Null(n) => Ok(ast_c::Expression::Literal(ast_c::Literal::Null {
            span: span_of(n.syntax()),
        })),
        Atom::InterpolatedString(s) => build_interpolated_string(s),
    }
}

/// Builds `s'text {expr} text'`: each text run keeps its raw form and gets
/// its escapes decoded, each `{…}` becomes the expression inside it.
fn build_interpolated_string(s: InterpolatedString) -> Result<ast_c::Expression> {
    let sp = span_of(s.syntax());
    let double_quoted = s
        .start_token()
        .ok_or_else(|| internal("missing interpolated string start", sp))?
        .text()
        .ends_with('"');
    let parts = s
        .elements()
        .map(|element| match element {
            InterpolatedElement::Text(tok) => {
                let raw = tok.text();
                // A `{` or `}` in the text is always escaped (the lexer ends
                // the text at a bare one), so dropping the backslash before
                // each is exact; the shared decoder handles the rest.
                let unbraced = raw.replace("\\{", "{").replace("\\}", "}");
                let (value, err) = decode_string_content(&unbraced, token_span(&tok));
                match err {
                    Some(e) => Err(e),
                    None => Ok(ast_c::InterpolatedPart::Text {
                        raw: raw.to_owned(),
                        value,
                    }),
                }
            }
            InterpolatedElement::Interpolation(i) => i
                .expr()
                .map(build_expression)
                .transpose()?
                .map(ast_c::InterpolatedPart::Expression)
                .ok_or_else(|| internal("missing interpolated expression", span_of(i.syntax()))),
        })
        .collect::<Result<_>>()?;
    Ok(ast_c::Expression::InterpolatedString(
        ast_c::InterpolatedString {
            parts,
            double_quoted,
            span: sp,
        },
    ))
}

#[inline(never)]
fn build_property_lookup_atom(pl: PropertyLookup) -> Result<ast_c::Expression> {
    let sp = span_of(pl.syntax());
    let key = pl
        .key()
        .ok_or_else(|| internal("missing property key", sp))?;
    let base = pl
        .base()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing base in property lookup", sp))?;
    // Like an infix node, the lookup's node holds only `.key`; the
    // expression spans from its base on.
    let sp = Span::new(base.span().start.min(sp.start), sp.end);
    Ok(ast_c::Expression::PropertyLookup {
        base: Box::new(base),
        property: ast_c::PropertyKeyName {
            name: ast_c::SymbolicName {
                name: symbolic_name_text(
                    &key.symbolic_name()
                        .ok_or_else(|| internal("missing symbolic name", span_of(key.syntax())))?,
                ),
                span: span_of(key.syntax()),
            },
        },
        span: sp,
    })
}

#[inline(never)]
fn build_relationships_pattern_atom(rp: RelationshipsPattern) -> Result<ast_c::Expression> {
    let sp = span_of(rp.syntax());
    let start = rp
        .node_pattern()
        .ok_or_else(|| internal("missing node pattern", sp))?;
    Ok(ast_c::Expression::Pattern(build_relationships_pattern(
        start,
        rp.chains(),
        sp,
    )?))
}

fn build_literal(l: Literal) -> Result<ast_c::Expression> {
    match l {
        Literal::Number(n) => {
            let span = span_of(n.syntax());
            let value = build_number_literal(n)?;
            Ok(ast_c::Expression::Literal(ast_c::Literal::Number {
                value,
                span,
            }))
        }
        Literal::String(s) => {
            let sl = build_string_literal(s)?;
            Ok(ast_c::Expression::Literal(ast_c::Literal::String(sl)))
        }
        Literal::Boolean(b) => Ok(ast_c::Expression::Literal(ast_c::Literal::Boolean {
            value: b.value(),
            span: span_of(b.syntax()),
        })),
        Literal::Null(n) => Ok(ast_c::Expression::Literal(ast_c::Literal::Null {
            span: span_of(n.syntax()),
        })),
    }
}

fn build_number_literal(n: NumberLiteral) -> Result<ast_c::NumberLiteral> {
    let sp = span_of(n.syntax());
    let tok = n
        .token()
        .ok_or_else(|| internal("missing number token", sp))?;
    let text = tok.text();
    let invalid = |reason| invalid_number(text, reason, sp);
    match tok.kind() {
        SyntaxKind::INTEGER => integer_value(text, sp).map(ast_c::NumberLiteral::Integer),
        SyntaxKind::FLOAT => match without_separators(text.trim()).parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(ast_c::NumberLiteral::Float(v)),
            Ok(_) => Err(invalid(NumberReason::Overflow)),
            Err(_) => Err(invalid(NumberReason::Other)),
        },
        SyntaxKind::IDENT if text.eq_ignore_ascii_case("nan") => {
            Ok(ast_c::NumberLiteral::Float(f64::NAN))
        }
        SyntaxKind::IDENT => Ok(ast_c::NumberLiteral::Float(f64::INFINITY)),
        _ => Err(internal("invalid number token", sp)),
    }
}

/// The value of an INTEGER token, or `InvalidNumber` when it does not fit
/// an `i64`.
fn integer_value(text: &str, sp: Span) -> Result<i64> {
    let magnitude = parse_integer_magnitude(text).map_err(|r| invalid_number(text, r, sp))?;
    i64::try_from(magnitude).map_err(|_| invalid_number(text, NumberReason::Overflow, sp))
}

/// An `InvalidNumber` error for the literal `text`.
fn invalid_number(text: &str, reason: NumberReason, sp: Span) -> CypherError {
    CypherError {
        kind: ErrorKind::InvalidNumber {
            raw: text.to_owned(),
            reason,
        },
        span: sp,
        source_label: None,
        notes: Vec::new(),
        source: None,
    }
}

fn build_string_literal(s: StringLiteral) -> Result<ast_c::StringLiteral> {
    let sp = span_of(s.syntax());
    if let Some(tok) = s.token() {
        let raw = tok.text();
        let content = if (raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\''))
        {
            &raw[1..raw.len() - 1]
        } else {
            raw
        };
        let (value, err) = decode_string_content(content, sp);
        if let Some(e) = err {
            return Err(e);
        }
        return Ok(ast_c::StringLiteral {
            value,
            span: sp,
            raw: Some(raw.to_string()),
        });
    }
    Err(internal("missing string token", sp))
}

fn build_parameter(p: expressions::Parameter) -> Result<ast_c::Expression> {
    let sp = span_of(p.syntax());
    let tok = p
        .name_token()
        .ok_or_else(|| internal("missing parameter name", sp))?;
    let name_span = Span::new(
        tok.text_range().start().into(),
        tok.text_range().end().into(),
    );
    // `$`odd param`` names the parameter `odd param`, without the backticks.
    let name_text = match tok.kind() {
        SyntaxKind::ESCAPED_IDENT => {
            let inner = tok.text().strip_prefix('`').unwrap_or(tok.text());
            inner.strip_suffix('`').unwrap_or(inner).replace("``", "`")
        }
        _ => tok.text().to_string(),
    };
    Ok(ast_c::Expression::Parameter(ast_c::Parameter {
        name: ast_c::SymbolicName {
            name: name_text,
            span: name_span,
        },
        span: sp,
    }))
}

fn build_function_invocation(f: FunctionInvocation) -> Result<ast_c::Expression> {
    let sp = span_of(f.syntax());
    let name_parts: Vec<ast_c::SymbolicName> = f
        .name()
        .into_iter()
        .flat_map(|fn_name| {
            fn_name
                .symbolic_names()
                .map(|s| ast_c::SymbolicName {
                    name: symbolic_name_text(&s),
                    span: span_of(s.syntax()),
                })
                .collect::<Vec<_>>()
        })
        .collect();
    if let (Some(acc), [name]) = (f.reduce_accumulator(), name_parts.as_slice())
        && (name.name.eq_ignore_ascii_case("reduce") || name.name.eq_ignore_ascii_case("allReduce"))
    {
        return build_reduce(&f, acc, sp);
    }
    build_call(f, name_parts, sp)
}

/// Builds a function call other than `reduce`. Out of line, so that nested
/// `reduce(…)` levels do not carry this large frame in debug builds.
#[inline(never)]
fn build_call(
    f: FunctionInvocation,
    name_parts: Vec<ast_c::SymbolicName>,
    sp: Span,
) -> Result<ast_c::Expression> {
    let distinct = f.distinct_token().is_some();
    let star = f.star_token().is_some();

    if let (Some(fe), [name]) = (f.filter_expression(), name_parts.as_slice()) {
        let parts = Box::new(build_filter_parts(&fe, sp)?);
        match name.name.to_lowercase().as_str() {
            "all" => return Ok(ast_c::Expression::All(parts)),
            "any" => return Ok(ast_c::Expression::Any(parts)),
            "none" => return Ok(ast_c::Expression::None(parts)),
            "single" => return Ok(ast_c::Expression::Single(parts)),
            _ => {}
        }
    }

    let args: Result<Vec<_>> = f.arguments().map(build_expression).collect();
    let mut args = args?;

    // Cypher 25's `vector(v, n, INT8)`, `vector_distance(a, b, EUCLIDEAN)`,
    // `vector_norm(v, EUCLIDEAN)` and `property_exists(n, key)` take a keyword
    // or a property key, not an expression: it becomes a string that prints
    // as written.
    let keyword_argument = match name_parts.as_slice() {
        [name] => match name.name.to_ascii_lowercase().as_str() {
            "vector" | "vector_distance" => Some(2),
            "vector_norm" | "property_exists" => Some(1),
            _ => None,
        },
        _ => None,
    };
    // A keyword is never escaped; a property key may be (`` `my key` ``).
    let key_argument = matches!(name_parts.as_slice(), [name] if name.name.eq_ignore_ascii_case("property_exists"));
    if let Some(index) = keyword_argument
        && let Some(ast_c::Expression::Variable(variable)) = args.get(index)
        && let Some(token) = f
            .arguments()
            .nth(index)
            .and_then(|a| a.syntax().first_token())
            .filter(|t| key_argument || t.kind() != SyntaxKind::ESCAPED_IDENT)
    {
        args[index] = ast_c::Expression::Literal(ast_c::Literal::String(ast_c::StringLiteral {
            value: variable.name.name.clone(),
            span: token_span(&token),
            raw: Some(token.text().to_owned()),
        }));
    }

    // Only `trim` takes `FROM`; elsewhere the parser reports it.
    if let (Some(_), [name]) = (f.from_token(), name_parts.as_slice())
        && name.name.eq_ignore_ascii_case("trim")
    {
        let spec = f
            .trim_spec()
            .map(|t| match t.text().to_ascii_uppercase().as_str() {
                "LEADING" => ast_c::TrimSpec::Leading,
                "TRAILING" => ast_c::TrimSpec::Trailing,
                _ => ast_c::TrimSpec::Both,
            });
        let source = args
            .pop()
            .ok_or_else(|| internal("missing source in trim", sp))?;
        return Ok(ast_c::Expression::Trim {
            spec,
            character: args.pop().map(Box::new),
            source: Box::new(source),
            span: sp,
        });
    }

    // `normalize(s, NFKD)`: the normal form is a keyword, not a variable;
    // an escaped name (`` `NFKD` ``) stays a variable.
    if let ([name], [_, ast_c::Expression::Variable(_)]) = (name_parts.as_slice(), args.as_slice())
        && name.name.eq_ignore_ascii_case("normalize")
        && let Some(form) = f
            .arguments()
            .nth(1)
            .and_then(|a| a.syntax().first_token())
            .filter(|t| t.kind() == SyntaxKind::IDENT)
            .and_then(|t| normal_form(t.text()))
    {
        args.pop();
        let source = args
            .pop()
            .ok_or_else(|| internal("missing source in normalize", sp))?;
        return Ok(ast_c::Expression::Normalize {
            source: Box::new(source),
            form,
            span: sp,
        });
    }

    if star
        && args.is_empty()
        && name_parts.len() == 1
        && name_parts[0].name.to_lowercase() == "count"
    {
        return Ok(ast_c::Expression::CountStar { span: sp });
    }

    Ok(ast_c::Expression::FunctionCall(ast_c::FunctionInvocation {
        name: name_parts,
        distinct,
        arguments: args,
        span: sp,
    }))
}

/// Builds `lhs IS [NOT] <op> rhs` from the `IS`, `NOT` and operator words
/// of its `CHRONOLOGICAL_PREDICATE_EXPR`.
fn build_chronological(
    b: &BinaryExpr,
    lhs: ast_c::Expression,
    rhs: ast_c::Expression,
    sp: Span,
) -> Result<ast_c::Expression> {
    let tokens = || {
        b.syntax()
            .children_with_tokens()
            .filter_map(|el| el.into_token())
    };
    let op = tokens()
        .find_map(|t| chronological_operator(t.text()))
        .ok_or_else(|| internal("missing chronological operator", sp))?;
    Ok(ast_c::Expression::Chronological {
        lhs: Box::new(lhs),
        op,
        negated: tokens().any(|t| t.kind() == SyntaxKind::KW_NOT),
        rhs: Box::new(rhs),
        span: sp,
    })
}

/// The chronological operator that the word `text` names, if any. `SAME`
/// is skipped; the word after it decides.
fn chronological_operator(text: &str) -> Option<ast_c::ChronologicalOperator> {
    match text.to_ascii_uppercase().as_str() {
        "BEFORE" => Some(ast_c::ChronologicalOperator::Before),
        "AFTER" => Some(ast_c::ChronologicalOperator::After),
        "INSTANT" => Some(ast_c::ChronologicalOperator::SameInstant),
        "REPRESENTATION" => Some(ast_c::ChronologicalOperator::SameRepresentation),
        _ => None,
    }
}

/// The normal form a keyword names (`NFC`, `NFD`, `NFKC`, `NFKD`, in any case).
fn normal_form(text: &str) -> Option<ast_c::NormalForm> {
    match text.to_ascii_uppercase().as_str() {
        "NFC" => Some(ast_c::NormalForm::Nfc),
        "NFD" => Some(ast_c::NormalForm::Nfd),
        "NFKC" => Some(ast_c::NormalForm::Nfkc),
        "NFKD" => Some(ast_c::NormalForm::Nfkd),
        _ => None,
    }
}

fn build_parenthesized(pe: ParenthesizedExpr) -> Result<ast_c::Expression> {
    let inner = pe
        .expr()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing expr in parens", span_of(pe.syntax())))?;
    Ok(ast_c::Expression::Parenthesized {
        expression: Box::new(inner),
        span: span_of(pe.syntax()),
    })
}

fn build_case(c: CaseExpr) -> Result<ast_c::Expression> {
    let sp = span_of(c.syntax());
    let scrutinee = c.value().map(build_expression).transpose()?;
    // `WHEN a, b THEN r` (an extended alternative) is `WHEN a THEN r WHEN b
    // THEN r`: the first operand that matches picks `r` either way.
    let mut alts = Vec::new();
    for a in c.alternatives() {
        let then = a
            .then_expr()
            .map(build_expression)
            .transpose()?
            .ok_or_else(|| internal("missing then", span_of(a.syntax())))?;
        let whens = case_when_operands(&a);
        if whens.is_empty() {
            return Err(internal("missing when", span_of(a.syntax())));
        }
        for when in whens {
            alts.push(ast_c::CaseAlternative {
                when: build_expression(when)?,
                then: then.clone(),
            });
        }
    }
    let alts: Result<Vec<_>> = Ok(alts);
    let default = c.else_expr().map(build_expression).transpose()?;
    Ok(ast_c::Expression::Case(ast_c::CaseExpression {
        scrutinee: scrutinee.map(Box::new),
        alternatives: alts?,
        default: default.map(Box::new),
        span: sp,
    }))
}

/// The comma-separated `WHEN` operands of a `CASE` alternative, before `THEN`.
fn case_when_operands(a: &cst_c::CaseAlternative) -> Vec<Expression> {
    let mut operands = Vec::new();
    let mut current = None;
    for child in a.syntax().children_with_tokens() {
        match child.kind() {
            SyntaxKind::KW_THEN => break,
            SyntaxKind::COMMA => operands.extend(current.take()),
            _ => {
                if let Some(e) = child.into_node().and_then(Expression::cast) {
                    current = Some(e);
                }
            }
        }
    }
    operands.extend(current);
    operands
}

fn build_list_literal(ll: ListLiteral) -> Result<ast_c::Expression> {
    let sp = span_of(ll.syntax());
    let elems: Result<Vec<_>> = ll.elements().map(build_expression).collect();
    Ok(ast_c::Expression::Literal(ast_c::Literal::List(
        ast_c::ListLiteral {
            elements: elems?,
            span: sp,
        },
    )))
}

fn build_map_literal(ml: MapLiteral) -> Result<ast_c::Expression> {
    let sp = span_of(ml.syntax());
    let entries: Result<Vec<_>> = ml
        .entries()
        .map(|e| {
            let key = e
                .key()
                .map(|k| {
                    k.symbolic_name()
                        .map(|s| ast_c::PropertyKeyName {
                            name: ast_c::SymbolicName {
                                name: symbolic_name_text(&s),
                                span: span_of(s.syntax()),
                            },
                        })
                        .ok_or_else(|| internal("missing prop key", span_of(k.syntax())))
                })
                .transpose()?
                .ok_or_else(|| internal("missing key", span_of(e.syntax())))?;
            let value = e
                .value()
                .map(build_expression)
                .transpose()?
                .ok_or_else(|| internal("missing value", span_of(e.syntax())))?;
            Ok((key, value))
        })
        .collect();
    Ok(ast_c::Expression::Literal(ast_c::Literal::Map(
        ast_c::MapLiteral {
            entries: entries?,
            span: sp,
        },
    )))
}

fn build_list_comprehension(lc: ListComprehension) -> Result<ast_c::Expression> {
    let sp = span_of(lc.syntax());
    if let Some(filter) = lc.filter() {
        let parts = build_filter_parts(&filter, sp)?;
        let map = lc.body().map(build_expression).transpose()?;
        Ok(ast_c::Expression::ListComprehension(Box::new(
            ast_c::ListComprehension {
                variable: parts.variable,
                collection: parts.collection,
                filter: parts.predicate,
                map,
                span: sp,
            },
        )))
    } else {
        Err(internal("missing filter in list comp", sp))
    }
}

/// Builds a [`ast_c::MapComprehension`] from its CST node.
fn build_map_comprehension(mc: &MapComprehension) -> Result<ast_c::Expression> {
    let sp = span_of(mc.syntax());
    let filter = mc
        .filter()
        .ok_or_else(|| internal("missing filter in map comp", sp))?;
    let parts = build_filter_parts(&filter, sp)?;
    let key = mc
        .key()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing key in map comp", sp))?;
    let value = mc
        .value()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing value in map comp", sp))?;

    Ok(ast_c::Expression::MapComprehension(Box::new(
        ast_c::MapComprehension {
            key_variable: mc.key_variable().map(build_variable),
            variable: parts.variable,
            source: parts.collection,
            filter: parts.predicate,
            key: Box::new(key),
            value: Box::new(value),
            span: sp,
        },
    )))
}

fn build_pattern_comprehension(pc: PatternComprehension) -> Result<ast_c::Expression> {
    let sp = span_of(pc.syntax());
    let variable = pc.variable().map(build_variable);
    let start = pc
        .node_pattern()
        .ok_or_else(|| internal("missing pattern in pattern comp", sp))?;
    let pattern = build_relationships_pattern(start, pc.chains(), sp)?;
    let where_clause = pc
        .where_clause()
        .and_then(|w| w.expr())
        .map(build_expression)
        .transpose()?;
    let map = pc
        .body()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing body in pattern comp", sp))?;
    Ok(ast_c::Expression::PatternComprehension(Box::new(
        ast_c::PatternComprehension {
            variable,
            pattern,
            where_clause,
            map,
            span: sp,
        },
    )))
}

fn build_filter_expression(fe: FilterExpression) -> Result<ast_c::Expression> {
    let sp = span_of(fe.syntax());
    Ok(ast_c::Expression::Any(Box::new(build_filter_parts(
        &fe, sp,
    )?)))
}

/// Builds `reduce(…)` and `allReduce(…)`. Each sub-expression is built by
/// [`build_required`], so this frame holds no `Expression` temporaries while
/// nested levels recurse (debug builds give every temporary its own slot).
fn build_reduce(
    f: &FunctionInvocation,
    acc: ReduceAccumulator,
    sp: Span,
) -> Result<ast_c::Expression> {
    let accumulator = acc
        .variable()
        .map(build_variable)
        .ok_or_else(|| internal("missing accumulator in reduce", sp))?;
    let init = build_required(acc.init(), "missing initial value in reduce", sp)?;
    let id = f
        .id_in_coll()
        .ok_or_else(|| internal("missing `variable IN list` in reduce", sp))?;
    let variable = id
        .variable()
        .map(build_variable)
        .ok_or_else(|| internal("missing variable in reduce", sp))?;
    let list = build_required(id.collection(), "missing list in reduce", sp)?;
    let expression = build_required(f.reduce_expression(), "missing expression in reduce", sp)?;
    let predicate = f
        .all_reduce_predicate()
        .map(|p| build_required(Some(p), "missing predicate in allReduce", sp))
        .transpose()?;
    Ok(ast_c::Expression::Reduce(Box::new(
        ast_c::ReduceExpression {
            accumulator,
            init,
            variable,
            list,
            expression,
            predicate,
            span: sp,
        },
    )))
}

/// Builds `expr`, boxed, or reports `missing` at `sp` when it is absent.
#[inline(never)]
fn build_required(
    expr: Option<Expression>,
    missing: &str,
    sp: Span,
) -> Result<Box<ast_c::Expression>> {
    let expr = expr.ok_or_else(|| internal(missing, sp))?;
    Ok(Box::new(build_expression(expr)?))
}

/// Builds the `variable IN collection [WHERE predicate]` parts shared by list
/// comprehensions and the `ALL`/`ANY`/`NONE`/`SINGLE` quantifiers.
fn build_filter_parts(fe: &FilterExpression, sp: Span) -> Result<ast_c::FilterExpression> {
    let id = fe
        .id_in_coll()
        .ok_or_else(|| internal("missing IdInColl", sp))?;
    let var = id
        .variable()
        .map(build_variable)
        .ok_or_else(|| internal("missing variable", sp))?;
    let coll = id
        .collection()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing collection", sp))?;
    let pred = fe
        .where_clause()
        .and_then(|w| w.expr())
        .map(build_expression)
        .transpose()?;
    Ok(ast_c::FilterExpression {
        variable: var,
        collection: Box::new(coll),
        predicate: pred.map(Box::new),
        span: sp,
    })
}

fn build_exists_subquery(es: ExistsSubquery) -> Result<ast_c::Expression> {
    Ok(ast_c::Expression::Exists(Box::new(
        ast_c::ExistsExpression {
            inner: Box::new(build_pattern_or_subquery(es.syntax())?),
            span: span_of(es.syntax()),
        },
    )))
}

/// Builds the body of `EXISTS { … }` or `COUNT { … }`.
fn build_pattern_or_subquery(
    syntax: &rowan::SyntaxNode<crate::syntax::CypherLang>,
) -> Result<ast_c::ExistsInner> {
    let sp = span_of(syntax);
    // `EXISTS { (a)-->(b) WHERE … }` has a top-level node pattern; anything
    // else is a full subquery. (A pattern's WHERE_CLAUSE also casts to
    // `Clause`, so the presence of clauses alone doesn't decide it.)
    let is_pattern_form = syntax
        .children()
        .any(|n| n.kind() == SyntaxKind::NODE_PATTERN);
    if !is_pattern_form {
        return Ok(ast_c::ExistsInner::Query(Box::new(build_next_statement(
            syntax,
            build_subquery_single_query_from_clauses,
        )?)));
    }

    let mut parts = Vec::new();
    if let Some(node) = syntax.children().find_map(NodePattern::cast) {
        let mut text_children: Vec<rowan::SyntaxNode<crate::syntax::CypherLang>> =
            syntax.children().collect();
        if let Some(first) = text_children.first()
            && first.kind() == SyntaxKind::NODE_PATTERN
        {
            let _ = text_children.remove(0);
        }
        let mut chains = Vec::new();
        for child in text_children {
            if let Some(chain) = PatternElementChain::cast(child) {
                chains.push(build_pattern_element_chain(chain)?);
            }
        }
        parts.push(ast_c::PatternPart {
            variable: None,
            selector: None,
            anonymous: ast_c::AnonymousPatternPart {
                element: ast_c::PatternElement::Path {
                    start: build_node_pattern(node)?,
                    chains,
                },
            },
            span: sp,
        });
    }
    let where_clause = syntax
        .children()
        .find_map(crate::syntax::ast::clauses::WhereClause::cast)
        .and_then(|w| w.expr())
        .map(build_expression)
        .transpose()?;
    Ok(ast_c::ExistsInner::Pattern(
        ast_c::Pattern { parts, span: sp },
        where_clause.map(Box::new),
    ))
}

fn build_count_subquery(cs: CountSubquery) -> Result<ast_c::Expression> {
    Ok(ast_c::Expression::CountSubquery(Box::new(
        ast_c::CountSubqueryExpression {
            inner: Box::new(build_pattern_or_subquery(cs.syntax())?),
            span: span_of(cs.syntax()),
        },
    )))
}

fn build_collect_subquery(cs: CollectSubquery) -> Result<ast_c::Expression> {
    Ok(ast_c::Expression::CollectSubquery(Box::new(
        ast_c::CollectSubqueryExpression {
            query: Box::new(build_next_statement(
                cs.syntax(),
                build_subquery_single_query_from_clauses,
            )?),
            span: span_of(cs.syntax()),
        },
    )))
}

fn build_subquery_single_query_from_clauses(clauses: Vec<Clause>) -> Result<ast_c::SingleQuery> {
    with_use_clause(clauses, |clauses| {
        build_lone_show_query(&clauses)
            .unwrap_or_else(|| build_subquery_single_query_parts(clauses))
    })
}

/// Builds a branch of the body of an unscoped `CALL { … }`, where a lone
/// `SHOW` is the standalone command (see [`lone_show`]).
fn build_call_body_from_clauses(clauses: Vec<Clause>) -> Result<ast_c::SingleQuery> {
    with_use_clause(clauses, |clauses| {
        build_lone_show_query(&clauses).unwrap_or_else(|| build_single_query_parts(clauses))
    })
}

/// Builds `clauses` as a query of one `SHOW` clause and the `RETURN` after
/// it, if they are a lone `SHOW` command (see [`lone_show`]); `None`
/// otherwise. The `SHOW` then needs no `YIELD`, and may `YIELD *`.
fn build_lone_show_query(clauses: &[Clause]) -> Option<Result<ast_c::SingleQuery>> {
    let (None, show, ret) = lone_show(clauses)? else {
        return None;
    };

    Some(build_lone_show_parts(show, ret))
}

/// Builds a lone `SHOW` command, and the `RETURN` after its `YIELD`, as a
/// single-part query.
fn build_lone_show_parts(
    show: &ShowClause,
    ret: Option<&ReturnClause>,
) -> Result<ast_c::SingleQuery> {
    let built = build_show(show.clone())?;
    let body = match ret {
        Some(ret) => ast_c::SinglePartBody::Return(build_return(ret.clone())?),
        None => {
            paging_needs_return(&built)?;
            ast_c::SinglePartBody::None
        }
    };
    let clauses = vec![ast_c::QueryClause::Reading(ast_c::ReadingClause::Show(
        Box::new(built),
    ))];

    Ok(ast_c::SingleQuery {
        use_clause: None,
        kind: ast_c::SingleQueryKind::SinglePart(ast_c::SinglePartQuery { clauses, body }),
    })
}

/// Builds the body of a subquery-expression part. Unlike top-level queries
/// and `CALL { … }`, `EXISTS { … }` and `COUNT { … }` bodies may end without
/// `RETURN` (`EXISTS { MATCH (n)-->(m) }`).
fn build_subquery_single_query_parts(clauses: Vec<Clause>) -> Result<ast_c::SingleQuery> {
    build_query_parts(clauses, true)
}

fn build_map_projection(mp: MapProjection) -> Result<ast_c::Expression> {
    let sp = span_of(mp.syntax());
    let base = mp
        .variable()
        .map(build_variable)
        .ok_or_else(|| internal("missing base in map proj", sp))?;
    let items: Result<Vec<_>> = mp.items().map(build_map_projection_item).collect();
    Ok(ast_c::Expression::MapProjection(Box::new(
        ast_c::MapProjection {
            base,
            items: items?,
            span: sp,
        },
    )))
}

fn build_map_projection_item(mi: MapProjectionItem) -> Result<ast_c::MapProjectionItem> {
    let sp = span_of(mi.syntax());
    if mi.is_star() {
        return Ok(ast_c::MapProjectionItem::AllProperties { span: sp });
    }
    if let Some(key) = mi.property_name() {
        let pk = ast_c::PropertyKeyName {
            name: key
                .symbolic_name()
                .map(|s| ast_c::SymbolicName {
                    name: symbolic_name_text(&s),
                    span: span_of(s.syntax()),
                })
                .ok_or_else(|| internal("missing prop key", sp))?,
        };
        if let Some(expr) = mi.expression() {
            let expr_ast = build_expression(expr)?;
            if let ast_c::Expression::Variable(v) = &expr_ast
                && v.name.name == pk.name.name
            {
                return Ok(ast_c::MapProjectionItem::PropertyLookup { property: pk });
            }
            return Ok(ast_c::MapProjectionItem::Literal {
                key: pk,
                value: expr_ast,
            });
        }
        if !mi.has_dot() {
            // `n {c}` selects the variable `c`.
            return Ok(ast_c::MapProjectionItem::Variable {
                variable: ast_c::Variable { name: pk.name },
            });
        }
        return Ok(ast_c::MapProjectionItem::PropertyLookup { property: pk });
    }
    Err(internal("unrecognized map proj item", sp))
}

// ── Procedure calls ──────────────────────────────────────────────────

fn build_standalone_call(c: StandaloneCall) -> Result<ast_c::StandaloneCall> {
    let sp = span_of(c.syntax());
    let call = c
        .implicit_invocation()
        .map(build_procedure_invocation)
        .transpose()?
        .ok_or_else(|| internal("missing proc invocation", sp))?;
    let yield_items = c
        .yield_items()
        .map(|y| -> Result<ast_c::YieldSpec> {
            if y.star_token().is_some() {
                Ok(ast_c::YieldSpec::Star {
                    span: span_of(y.syntax()),
                })
            } else {
                Ok(ast_c::YieldSpec::Items(build_yield_items(&y)?))
            }
        })
        .transpose()?;
    Ok(ast_c::StandaloneCall {
        optional: c
            .syntax()
            .children_with_tokens()
            .any(|t| t.kind() == SyntaxKind::KW_OPTIONAL),
        call,
        yield_items,
        span: sp,
    })
}

/// Builds a procedure call that is followed or preceded by other clauses.
///
/// The grammar parses every `CALL proc…` as a standalone call; inside a
/// larger query it is an in-query call, which openCypher restricts to an
/// explicit argument list and named `YIELD` items.
fn build_in_query_call_from_standalone(c: StandaloneCall) -> Result<ast_c::InQueryCall> {
    let sp = span_of(c.syntax());
    let imp = c
        .implicit_invocation()
        .ok_or_else(|| internal("missing proc invocation", sp))?;
    let call = build_procedure_invocation(imp.clone())?;
    if call.implicit_arguments {
        // Point at whatever follows the procedure name.
        let next = imp
            .syntax()
            .siblings_with_tokens(rowan::Direction::Next)
            .skip(1)
            .find(|el| !matches!(el.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT));
        let (found, span) = match next {
            Some(el) => {
                let r = el.text_range();
                let text = match &el {
                    rowan::NodeOrToken::Node(n) => n.text().to_string(),
                    rowan::NodeOrToken::Token(t) => t.text().to_string(),
                };
                (text, Span::new(r.start().into(), r.end().into()))
            }
            None => (String::new(), Span::new(sp.end, sp.end)),
        };
        return Err(unexpected(vec![Expected::Symbol("(".into())], found, span));
    }
    let yield_items = c
        .yield_items()
        .map(|y| -> Result<ast_c::YieldItems> {
            if let Some(star) = y.star_token() {
                let r = star.text_range();
                return Err(unexpected(
                    vec![Expected::Category("yield item".into())],
                    "*".into(),
                    Span::new(r.start().into(), r.end().into()),
                ));
            }
            build_yield_items(&y)
        })
        .transpose()?;
    Ok(ast_c::InQueryCall {
        optional: c
            .syntax()
            .children_with_tokens()
            .any(|t| t.kind() == SyntaxKind::KW_OPTIONAL),
        call,
        yield_items,
        span: sp,
    })
}

fn build_yield_items(y: &YieldItems) -> Result<ast_c::YieldItems> {
    let items: Result<Vec<_>> = y.items().map(build_yield_item).collect();
    let where_clause = y.where_expr().map(build_expression).transpose()?;
    Ok(ast_c::YieldItems {
        items: items?,
        where_clause,
    })
}

fn build_procedure_invocation(
    i: ImplicitProcedureInvocation,
) -> Result<ast_c::ProcedureInvocation> {
    let sp = span_of(i.syntax());
    let mut name = i
        .procedure_name()
        .map(build_procedure_name)
        .transpose()?
        .ok_or_else(|| internal("missing proc name", sp))?;
    let explicit = i.explicit_invocation();
    if let Some(e) = &explicit {
        name.arguments = e.arguments().map(build_expression).collect::<Result<_>>()?;
    }
    Ok(ast_c::ProcedureInvocation {
        name,
        implicit_arguments: explicit.is_none(),
        span: sp,
    })
}

fn build_procedure_name(pn: ProcedureName) -> Result<ast_c::FunctionInvocation> {
    let sp = span_of(pn.syntax());
    let names: Vec<_> = pn
        .symbolic_names()
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .collect();
    let (ns, pn_name) = if names.is_empty() {
        (
            Vec::new(),
            ast_c::SymbolicName {
                name: String::new(),
                span: sp,
            },
        )
    } else {
        let last = names.last().unwrap().clone();
        (names[..names.len() - 1].to_vec(), last)
    };
    let full: Vec<_> = ns.into_iter().chain(std::iter::once(pn_name)).collect();
    Ok(ast_c::FunctionInvocation {
        name: full,
        distinct: false,
        arguments: Vec::new(),
        span: sp,
    })
}

fn build_yield_item(yi: YieldItem) -> Result<ast_c::YieldItem> {
    let pf = yi
        .field_name()
        .and_then(|f| f.symbolic_name())
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .ok_or_else(|| internal("missing proc field", span_of(yi.syntax())))?;
    let alias = yi.alias().map(build_top_variable);
    Ok(ast_c::YieldItem {
        procedure_field: pf,
        alias,
    })
}

fn build_call_subquery(c: CallSubqueryClause) -> Result<ast_c::CallSubquery> {
    let sp = span_of(c.syntax());
    let scope_node = c
        .syntax()
        .children()
        .find(|n| n.kind() == SyntaxKind::SUBQUERY_SCOPE);
    // Neo4j runs a lone `SHOW` in an unscoped `CALL { … }` as the standalone
    // command, but composes it in `CALL (…) { … }`.
    let build: SingleQueryBuilder = if scope_node.is_some() {
        build_single_query_from_clauses
    } else {
        build_call_body_from_clauses
    };
    let query = build_next_statement(c.syntax(), build)?;
    let in_tx = c.in_transactions().map(build_in_transactions).transpose()?;
    let scope = scope_node.map(|s| {
        if s.children_with_tokens()
            .any(|t| t.kind() == SyntaxKind::STAR)
        {
            ast_c::SubqueryScope::All
        } else {
            ast_c::SubqueryScope::Variables(
                s.children()
                    .filter_map(expressions::Variable::cast)
                    .map(build_top_variable)
                    .collect(),
            )
        }
    });
    Ok(ast_c::CallSubquery {
        optional: c
            .syntax()
            .children_with_tokens()
            .any(|t| t.kind() == SyntaxKind::KW_OPTIONAL),
        scope,
        query,
        in_transactions: in_tx,
        span: sp,
    })
}

fn build_in_transactions(it: InTransactions) -> Result<ast_c::InTransactions> {
    /// Which parameter the expressions seen so far belong to.
    #[derive(Clone, Copy, PartialEq)]
    enum Role {
        Concurrency,
        Rows,
        Retry,
        Disjoint,
        Report,
        Other,
    }
    let sp = span_of(it.syntax());
    let mut out = ast_c::InTransactions {
        concurrency: None,
        of_rows: None,
        on_error: None,
        retry: None,
        report_status: None,
        disjoint_by: None,
        span: sp,
    };
    let mut role = Role::Concurrency;
    let mut current: Option<Expression> = None;
    let mut disjoint = Vec::new();
    // An expression is a run of sibling nodes (`n`, `.x`); its last node
    // holds it. It belongs to the role that the keywords before it set.
    let flush = |role: Role,
                 current: &mut Option<Expression>,
                 out: &mut ast_c::InTransactions,
                 disjoint: &mut Vec<ast_c::Expression>|
     -> Result<()> {
        if let Some(e) = current.take() {
            let e = build_expression(e)?;
            match role {
                Role::Concurrency => out.concurrency = Some(Some(e)),
                Role::Rows => out.of_rows = Some(e),
                Role::Retry => out.retry = Some(Some(e)),
                Role::Disjoint => disjoint.push(e),
                Role::Report | Role::Other => {}
            }
        }
        Ok(())
    };
    for child in it.syntax().children_with_tokens() {
        if let Some(node) = child.as_node() {
            if role == Role::Report {
                out.report_status =
                    expressions::Variable::cast(node.clone()).map(build_top_variable);
                role = Role::Other;
            } else if let Some(e) = Expression::cast(node.clone()) {
                current = Some(e);
            }
            continue;
        }
        let Some(token) = child.as_token() else {
            continue;
        };
        if matches!(token.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) {
            continue;
        }
        flush(role, &mut current, &mut out, &mut disjoint)?;
        let word = token.text().to_ascii_uppercase();
        match (token.kind(), word.as_str()) {
            (_, "CONCURRENT") => {
                out.concurrency.get_or_insert(None);
                role = Role::Other;
            }
            (SyntaxKind::KW_OF, _) => role = Role::Rows,
            (_, "RETRY") => {
                out.retry = Some(None);
                role = Role::Retry;
            }
            (SyntaxKind::KW_CONTINUE, _) => out.on_error = Some(ast_c::OnErrorBehavior::Continue),
            (SyntaxKind::KW_BREAK, _) => out.on_error = Some(ast_c::OnErrorBehavior::Break),
            (SyntaxKind::KW_FAIL, _) => out.on_error = Some(ast_c::OnErrorBehavior::Fail),
            (_, "AUTO") => out.disjoint_by = Some(ast_c::DisjointBy::Auto),
            (SyntaxKind::KW_NONE, _) => out.disjoint_by = Some(ast_c::DisjointBy::None),
            (SyntaxKind::L_PAREN, _) if role == Role::Disjoint => {}
            (SyntaxKind::COMMA, _) if role == Role::Disjoint => {}
            (_, "DISJOINT") | (SyntaxKind::KW_BY, _) => role = Role::Disjoint,
            (SyntaxKind::R_PAREN, _) if role == Role::Disjoint => {
                out.disjoint_by = Some(ast_c::DisjointBy::Expressions(std::mem::take(
                    &mut disjoint,
                )));
                role = Role::Other;
            }
            (SyntaxKind::KW_IN, _) => role = Role::Concurrency,
            (SyntaxKind::KW_FOR, _) if role == Role::Retry => {}
            (SyntaxKind::KW_AS, _) => role = Role::Report,
            _ => role = Role::Other,
        }
    }
    flush(role, &mut current, &mut out, &mut disjoint)?;
    Ok(out)
}

// ── Schema commands ──────────────────────────────────────────────────

fn build_schema_command(cmd: cst_c::schema_cst::SchemaCommand) -> Result<ast_c::SchemaCommand> {
    match cmd {
        cst_c::schema_cst::SchemaCommand::CreateIndex(c) => {
            Ok(ast_c::SchemaCommand::CreateIndex(build_create_index(c)?))
        }
        cst_c::schema_cst::SchemaCommand::DropIndex(d) => {
            Ok(ast_c::SchemaCommand::DropIndex(build_drop_index(d)?))
        }
        cst_c::schema_cst::SchemaCommand::CreateConstraint(c) => Ok(
            ast_c::SchemaCommand::CreateConstraint(build_create_constraint(c)?),
        ),
        cst_c::schema_cst::SchemaCommand::DropConstraint(d) => Ok(
            ast_c::SchemaCommand::DropConstraint(build_drop_constraint(d)?),
        ),
        cst_c::schema_cst::SchemaCommand::Administration(node) => Ok(
            ast_c::SchemaCommand::Administration(ast_c::Administration {
                text: node.text().to_string().trim().to_owned(),
                span: span_of(&node),
            }),
        ),
    }
}

fn build_create_index(c: cst_c::schema_cst::CreateIndex) -> Result<ast_c::CreateIndex> {
    let sp = span_of(c.syntax());
    let kind = c
        .syntax()
        .children()
        .find(|n| n.kind() == SyntaxKind::INDEX_KIND)
        .map(
            |k| match k.text().to_string().trim().to_ascii_uppercase().as_str() {
                "TEXT" => ast_c::IndexKind::Text,
                "POINT" => ast_c::IndexKind::Point,
                "VECTOR" => ast_c::IndexKind::Vector,
                "LOOKUP" => ast_c::IndexKind::Lookup,
                "FULLTEXT" => ast_c::IndexKind::Fulltext,
                "BTREE" => ast_c::IndexKind::Btree,
                _ => ast_c::IndexKind::Range,
            },
        );
    // `ON EACH` belongs to full-text and token-lookup indexes, and each of
    // them needs it (a relationship lookup may leave it out).
    let each = c
        .syntax()
        .children_with_tokens()
        .any(|t| t.kind() == SyntaxKind::KW_EACH);
    let pattern = build_schema_pattern(c.syntax(), sp)?;
    let each_ok = match kind {
        Some(ast_c::IndexKind::Fulltext) => each,
        Some(ast_c::IndexKind::Lookup) => {
            each || pattern.entity == ast_c::SchemaEntity::Relationship
        }
        _ => !each,
    };
    if !each_ok {
        return Err(CypherError {
            kind: ErrorKind::InvalidClauseComposition {
                reason: "ON EACH is required by FULLTEXT and LOOKUP indexes and not allowed for others",
            },
            span: sp,
            source_label: None,
            notes: Vec::new(),
            source: None,
        });
    }

    let with_properties = c
        .syntax()
        .children()
        .find(|n| n.kind() == SyntaxKind::INDEX_WITH_PROPERTIES);
    if let Some(with) = &with_properties
        && kind != Some(ast_c::IndexKind::Vector)
    {
        return Err(CypherError {
            kind: ErrorKind::InvalidClauseComposition {
                reason: "WITH [properties] is only allowed for VECTOR indexes",
            },
            span: span_of(with),
            source_label: None,
            notes: Vec::new(),
            source: None,
        });
    }

    Ok(ast_c::CreateIndex {
        kind,
        name: command_name(c.name())?,
        if_not_exists: c.if_not_exists(),
        pattern,
        properties: schema_properties(c.syntax())?,
        with_properties: with_properties
            .map(|with| {
                expressions::comma_separated_exprs(&with)
                    .into_iter()
                    .map(build_expression)
                    .collect()
            })
            .transpose()?
            .unwrap_or_default(),
        options: schema_options(c.syntax())?,
        span: sp,
    })
}

/// The name in a `SCHEMA_NAME` node: a symbolic name or a `$parameter`.
/// `None` when the command has no name node.
///
/// # Errors
///
/// Returns an internal error when the node holds neither form.
fn command_name(name: Option<cst_c::schema_cst::SchemaName>) -> Result<Option<ast_c::CommandName>> {
    let Some(name) = name else {
        return Ok(None);
    };
    let sp = span_of(name.syntax());
    if let Some(s) = name.symbolic_name() {
        return Ok(Some(ast_c::CommandName::Name(ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })));
    }
    let param = name
        .parameter()
        .ok_or_else(|| internal("missing command name", sp))?;
    match build_parameter(param)? {
        ast_c::Expression::Parameter(param) => Ok(Some(ast_c::CommandName::Parameter(param))),
        _ => Err(internal("expected a parameter name", sp)),
    }
}

/// The expressions in the `PROPERTIES` node of an index or constraint.
fn schema_properties(
    command: &rowan::SyntaxNode<crate::syntax::CypherLang>,
) -> Result<Vec<ast_c::Expression>> {
    command
        .children()
        .find(|n| n.kind() == SyntaxKind::PROPERTIES)
        .map(|props| {
            expressions::comma_separated_exprs(&props)
                .into_iter()
                .map(build_expression)
                .collect()
        })
        .unwrap_or_else(|| Ok(Vec::new()))
}

/// The map or parameter after `OPTIONS`, if any.
fn schema_options(
    command: &rowan::SyntaxNode<crate::syntax::CypherLang>,
) -> Result<Option<ast_c::Expression>> {
    command
        .children()
        .find(|n| n.kind() == SyntaxKind::OPTIONS_CLAUSE)
        .and_then(|o| expressions::comma_separated_exprs(&o).into_iter().next())
        .map(build_expression)
        .transpose()
}

/// The `(n:Label)` or `()-[r:TYPE]-()` pattern of an index or constraint.
fn build_schema_pattern(
    command: &rowan::SyntaxNode<crate::syntax::CypherLang>,
    sp: Span,
) -> Result<ast_c::SchemaPattern> {
    let nodes: Vec<_> = command
        .children()
        .filter(|n| n.kind() == SyntaxKind::NODE_PATTERN)
        .collect();
    let first = nodes
        .first()
        .ok_or_else(|| internal("missing schema pattern", sp))?;
    let relationship = command
        .children()
        .find(|n| n.kind() == SyntaxKind::RELATIONSHIP_DETAIL);
    let (entity, holder, names_kind) = match &relationship {
        Some(rel) => (
            ast_c::SchemaEntity::Relationship,
            rel,
            SyntaxKind::RELATIONSHIP_TYPES,
        ),
        None => (ast_c::SchemaEntity::Node, first, SyntaxKind::NODE_LABELS),
    };
    let variable = holder
        .children()
        .find_map(expressions::Variable::cast)
        .map(build_top_variable)
        .ok_or_else(|| internal("missing schema pattern variable", sp))?;
    let labels = holder
        .children()
        .filter(|n| n.kind() == names_kind)
        .flat_map(|n| n.descendants())
        .filter_map(cst_c::SymbolicName::cast)
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .collect();
    let last = nodes.last().unwrap_or(first);
    let start = span_of(first).start;
    Ok(ast_c::SchemaPattern {
        entity,
        variable,
        labels,
        span: Span::new(start, span_of(last).end),
    })
}

fn build_drop_index(d: cst_c::schema_cst::DropIndex) -> Result<ast_c::DropIndex> {
    let sp = span_of(d.syntax());
    let if_exists = d.if_exists();
    let name = command_name(d.name())?.ok_or_else(|| internal("missing index name", sp))?;
    Ok(ast_c::DropIndex {
        if_exists,
        name,
        span: sp,
    })
}

fn build_create_constraint(
    c: cst_c::schema_cst::CreateConstraint,
) -> Result<ast_c::CreateConstraint> {
    let sp = span_of(c.syntax());
    let kind_node = c
        .syntax()
        .children()
        .find(|n| n.kind() == SyntaxKind::CONSTRAINT_KIND)
        .ok_or_else(|| internal("missing constraint kind", sp))?;
    let kind = if let Some(type_expr) = kind_node
        .children()
        .find(|n| n.kind() == SyntaxKind::TYPE_EXPR)
    {
        ast_c::ConstraintKind::PropertyType {
            type_name: normalize_type_text(&type_expr),
        }
    } else {
        let tokens: Vec<_> = kind_node
            .children_with_tokens()
            .filter_map(|e| e.into_token())
            .collect();
        let entity = tokens.iter().find_map(|t| match t.kind() {
            SyntaxKind::KW_NODE => Some(ast_c::SchemaEntity::Node),
            SyntaxKind::IDENT
                if t.text().eq_ignore_ascii_case("REL")
                    || t.text().eq_ignore_ascii_case("RELATIONSHIP") =>
            {
                Some(ast_c::SchemaEntity::Relationship)
            }
            _ => None,
        });
        if tokens.iter().any(|t| t.kind() == SyntaxKind::KW_NOT) {
            ast_c::ConstraintKind::NotNull
        } else if tokens.iter().any(|t| t.kind() == SyntaxKind::KW_KEY) {
            ast_c::ConstraintKind::Key { entity }
        } else {
            ast_c::ConstraintKind::Unique { entity }
        }
    };
    Ok(ast_c::CreateConstraint {
        name: command_name(c.name())?,
        if_not_exists: c.if_not_exists(),
        pattern: build_schema_pattern(c.syntax(), sp)?,
        properties: schema_properties(c.syntax())?,
        kind,
        options: schema_options(c.syntax())?,
        span: sp,
    })
}

fn build_drop_constraint(d: cst_c::schema_cst::DropConstraint) -> Result<ast_c::DropConstraint> {
    let sp = span_of(d.syntax());
    let if_exists = d.if_exists();
    let name = command_name(d.name())?.ok_or_else(|| internal("missing constraint name", sp))?;
    Ok(ast_c::DropConstraint {
        if_exists,
        name,
        span: sp,
    })
}

/// A `SHOW` command as a clause of a query (Cypher 25's composable `SHOW`:
/// `SHOW FUNCTIONS YIELD name WITH …`, `… UNION SHOW …`). Neo4j requires a
/// `YIELD` with named columns there, so the clauses after it know what the
/// command binds.
fn build_show_clause(c: ShowClause) -> Result<ast_c::Show> {
    let reason = match c.show_return() {
        None => "a SHOW command combined with other clauses needs YIELD",
        Some(sr) if sr.star_token().is_some() => {
            "a SHOW command combined with other clauses cannot YIELD *"
        }
        Some(_) => return build_show(c),
    };

    Err(clause_composition(reason, span_of(c.syntax())))
}

fn build_show(c: ShowClause) -> Result<ast_c::Show> {
    let sp = span_of(c.syntax());
    let kind = c
        .kind()
        .map(build_show_kind)
        .transpose()?
        .ok_or_else(|| internal("missing SHOW kind", sp))?;
    let yield_items = c
        .show_return()
        .map(|sr| -> Result<ast_c::ShowYieldSpec> {
            if sr.star_token().is_some() {
                Ok(ast_c::ShowYieldSpec::Star {
                    span: span_of(sr.syntax()),
                })
            } else {
                let items: Result<Vec<_>> = sr
                    .yield_items()
                    .map(|yi| {
                        let pf = yi
                            .field_name()
                            .and_then(|f| f.symbolic_name())
                            .map(|s| ast_c::SymbolicName {
                                name: symbolic_name_text(&s),
                                span: span_of(s.syntax()),
                            })
                            .ok_or_else(|| internal("missing proc field", span_of(yi.syntax())))?;
                        let alias = yi.alias().map(build_top_variable);
                        Ok(ast_c::ShowYieldItem {
                            procedure_field: pf,
                            alias,
                        })
                    })
                    .collect();
                Ok(ast_c::ShowYieldSpec::Items(items?))
            }
        })
        .transpose()?;
    let show_return = c.show_return();
    let order = show_return
        .as_ref()
        .and_then(ShowReturn::order_by)
        .map(build_order)
        .transpose()?;
    let skip = show_return
        .as_ref()
        .and_then(|sr| sr.skip()?.expr())
        .map(|e| build_expression(e).map(Box::new))
        .transpose()?;
    let limit = show_return
        .as_ref()
        .and_then(|sr| sr.limit()?.expr())
        .map(|e| build_expression(e).map(Box::new))
        .transpose()?;
    let yield_where = show_return.and_then(|sr| sr.where_expr());
    let yield_has_where = yield_where.is_some();
    let where_clause = yield_where
        .or_else(|| c.where_expr())
        .map(build_expression)
        .transpose()?;
    let show = ast_c::Show {
        use_clause: None,
        kind,
        yield_items,
        order,
        skip,
        limit,
        where_clause,
        return_clause: None,
        span: sp,
    };
    // Cypher 25 reads a `SKIP` or `LIMIT` that is not a literal as a clause
    // of its own, after which the `YIELD`'s `WHERE` cannot follow.
    if yield_has_where && let Some(span) = non_literal_paging(&show) {
        return Err(clause_composition(
            "a SHOW command's SKIP or LIMIT before WHERE must be an integer literal",
            span,
        ));
    }

    Ok(show)
}

fn build_show_kind(k: ShowKind) -> Result<ast_c::ShowKind> {
    // The first token picks the kind; a name after it (`SHOW DATABASE
    // my_index`) must not.
    let first = k
        .syntax()
        .first_token()
        .map(|t| t.text().to_uppercase())
        .unwrap_or_default();
    if is_terminate(&k) {
        check_show_arguments(&k)?;
        Ok(ast_c::ShowKind::Terminate(show_kind_text(&k)))
    } else if first.starts_with("INDEX") {
        Ok(ast_c::ShowKind::Indexes)
    } else if first.starts_with("CONSTRAINT") {
        Ok(ast_c::ShowKind::Constraints)
    } else if first.starts_with("FUNCTION") {
        Ok(ast_c::ShowKind::Functions(show_executable(&k)))
    } else if first.starts_with("PROCEDURE") {
        Ok(ast_c::ShowKind::Procedures(show_executable(&k)))
    } else if first == "DATABASES" {
        Ok(ast_c::ShowKind::Databases)
    } else if first == "DATABASE" {
        let name = k
            .syntax()
            .children()
            .find_map(cst_c::schema_cst::SchemaName::cast);
        Ok(ast_c::ShowKind::Database(command_name(name)?))
    } else if is_composable_show_kind(&show_kind_words(&k)) {
        check_show_arguments(&k)?;
        Ok(ast_c::ShowKind::Other(show_kind_text(&k)))
    } else {
        // `SHOW USERS`, `SHOW PRIVILEGES`, … are administration commands,
        // which are no clause of a query.
        Err(CypherError {
            kind: ErrorKind::Unsupported {
                production: std::borrow::Cow::Owned(format!(
                    "SHOW {}",
                    show_kind_text(&k).to_uppercase()
                )),
            },
            span: span_of(k.syntax()),
            source_label: None,
            notes: Vec::new(),
            source: None,
        })
    }
}

/// Checks the ids of `SHOW`/`TERMINATE TRANSACTIONS` and the names of `SHOW
/// SETTINGS` (Neo4j's `stringsOrExpression`): one expression, or several
/// string literals separated by commas.
fn check_show_arguments(k: &ShowKind) -> Result<()> {
    let is_list = k
        .syntax()
        .children_with_tokens()
        .any(|t| t.kind() == SyntaxKind::COMMA);
    if !is_list {
        return Ok(());
    }

    for argument in k.syntax().children().filter_map(Expression::cast) {
        let built = build_expression(argument)?;
        if !matches!(built, ast_c::Expression::Literal(ast_c::Literal::String(_))) {
            return Err(CypherError {
                kind: ErrorKind::InvalidClauseComposition {
                    reason: "a list of SHOW or TERMINATE arguments must be string literals",
                },
                span: built.span(),
                source_label: None,
                notes: Vec::new(),
                source: None,
            });
        }
    }

    Ok(())
}

/// Whether `k` belongs to `TERMINATE TRANSACTIONS …` rather than `SHOW …`.
fn is_terminate(k: &ShowKind) -> bool {
    k.syntax()
        .parent()
        .and_then(|clause| clause.first_token())
        .is_some_and(|t| t.text().eq_ignore_ascii_case("TERMINATE"))
}

/// The text of a `SHOW` kind without its comments: its tokens as written,
/// with one space where whitespace or a comment separated two of them
/// (`SHOW RANGE /* x */ INDEXES` gives `RANGE INDEXES`).
fn show_kind_text(k: &ShowKind) -> String {
    let mut text = String::new();
    let mut separated = false;
    for token in k
        .syntax()
        .descendants_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
    {
        if matches!(token.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) {
            separated = true;
            continue;
        }

        if separated && !text.is_empty() {
            text.push(' ');
        }
        separated = false;
        text.push_str(token.text());
    }

    text
}

/// The words of a `SHOW` kind, upper-cased, before its arguments and its
/// `EXECUTABLE BY …`.
fn show_kind_words(k: &ShowKind) -> Vec<String> {
    k.syntax()
        .children_with_tokens()
        .map_while(rowan::NodeOrToken::into_token)
        .filter(|t| !matches!(t.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
        .map(|t| t.text().to_ascii_uppercase())
        .take_while(|word| word != "EXECUTABLE")
        .collect()
}

/// Whether `words` name a kind of Cypher 25's
/// `composableShowCommandClauses` that has no variant of its own.
///
/// shortcut: the words before `CONSTRAINTS` are checked as a set, not in
/// the grammar's order; check the order when the kinds get modelled.
fn is_composable_show_kind(words: &[String]) -> bool {
    const INDEX_TYPES: &[&str] = &[
        "ALL", "FULLTEXT", "LOOKUP", "POINT", "RANGE", "TEXT", "VECTOR",
    ];
    const CONSTRAINT_WORDS: &[&str] = &[
        "ALL",
        "NODE",
        "RELATIONSHIP",
        "REL",
        "EXISTENCE",
        "EXIST",
        "PROPERTY",
        "KEY",
        "TYPE",
        "UNIQUE",
        "UNIQUENESS",
    ];
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        [kind @ .., "INDEX" | "INDEXES"] => match kind {
            [] => true,
            [index_type] => INDEX_TYPES.contains(index_type),
            _ => false,
        },
        [kind @ .., "CONSTRAINT" | "CONSTRAINTS"] => {
            kind.iter().all(|word| CONSTRAINT_WORDS.contains(word))
        }
        [kind @ .., "FUNCTION" | "FUNCTIONS"] => {
            matches!(kind, [] | ["ALL"] | ["BUILT", "IN"] | ["USER", "DEFINED"])
        }
        ["PROCEDURE" | "PROCEDURES" | "TRANSACTION" | "TRANSACTIONS" | "SETTING" | "SETTINGS"]
        | ["CURRENT", "USER"]
        | ["CURRENT", "GRAPH", "TYPE"]
        | ["CURRENT", "GRAPH", "TYPE", "AS", "GRAPH"]
        | ["DEFAULT" | "HOME", "DATABASE"] => true,
        _ => false,
    }
}

/// The `EXECUTABLE [BY …]` of a `SHOW FUNCTIONS` or `SHOW PROCEDURES` kind,
/// if one is written. The user name is the only `SYMBOLIC_NAME` child.
fn show_executable(k: &ShowKind) -> Option<ast_c::ShowExecutable> {
    let mut tokens = k
        .syntax()
        .children_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token);
    tokens.find(|t| t.text().eq_ignore_ascii_case("EXECUTABLE"))?;
    if let Some(name) = k.syntax().children().find_map(cst_c::SymbolicName::cast) {
        return Some(ast_c::ShowExecutable::ByUser(ast_c::SymbolicName {
            name: symbolic_name_text(&name),
            span: span_of(name.syntax()),
        }));
    }

    if tokens.any(|t| t.kind() == SyntaxKind::KW_BY) {
        Some(ast_c::ShowExecutable::ByCurrentUser)
    } else {
        Some(ast_c::ShowExecutable::Executable)
    }
}

fn build_return_body(rc: ReturnClause) -> Result<ast_c::ReturnBody> {
    let proj = rc
        .projection_body()
        .map(build_projection_body)
        .transpose()?
        .ok_or_else(|| internal("missing projection", span_of(rc.syntax())))?;
    Ok(ast_c::ReturnBody {
        distinct: proj.distinct,
        star: proj.star,
        items: proj.items,
        order: proj.order,
        skip: proj.skip,
        limit: proj.limit,
    })
}

fn build_use(c: UseClause) -> Result<ast_c::Use> {
    let sp = span_of(c.syntax());
    let expr = c
        .expr()
        .ok_or_else(|| internal("missing graph reference in USE", sp))?;
    let graph = graph_reference(build_expression(expr)?).ok_or_else(|| CypherError {
        kind: ErrorKind::InvalidGraphReference,
        span: sp,
        source_label: None,
        notes: Vec::new(),
        source: None,
    })?;
    Ok(ast_c::Use { graph, span: sp })
}

/// The graph a `USE` expression names: a variable or property chain
/// (`composite.part`), or a function call.
fn graph_reference(expr: ast_c::Expression) -> Option<ast_c::GraphReference> {
    fn names(expr: ast_c::Expression, out: &mut Vec<ast_c::SymbolicName>) -> Option<()> {
        match expr {
            ast_c::Expression::Variable(var) => out.push(var.name),
            ast_c::Expression::PropertyLookup { base, property, .. } => {
                names(*base, out)?;
                out.push(property.name);
            }
            _ => return None,
        }
        Some(())
    }
    match expr {
        ast_c::Expression::FunctionCall(call) => Some(ast_c::GraphReference::Function(call)),
        expr => {
            let mut parts = Vec::new();
            names(expr, &mut parts)?;
            Some(ast_c::GraphReference::Name(parts))
        }
    }
}

fn build_load_csv(c: LoadCsvClause) -> Result<ast_c::LoadCsv> {
    let sp = span_of(c.syntax());
    let with_headers = c.with_headers();
    let source = c
        .source()
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing source in LOAD CSV", sp))?;
    let variable = c
        .variable()
        .map(build_top_variable)
        .ok_or_else(|| internal("missing variable in LOAD CSV", sp))?;
    let field_terminator = c.field_terminator().map(build_string_literal).transpose()?;
    Ok(ast_c::LoadCsv {
        with_headers,
        source,
        variable,
        field_terminator,
        span: sp,
    })
}

fn build_finish(c: FinishClause) -> Result<ast_c::Finish> {
    let sp = span_of(c.syntax());
    Ok(ast_c::Finish { span: sp })
}

// ── Names ────────────────────────────────────────────────────────────

fn build_variable(v: expressions::Variable) -> ast_c::Variable {
    let name = v
        .name()
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .unwrap_or_else(|| ast_c::SymbolicName {
            name: String::new(),
            span: span_of(v.syntax()),
        });
    ast_c::Variable { name }
}

fn build_top_variable(v: expressions::Variable) -> ast_c::Variable {
    let name = v
        .name()
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .unwrap_or_else(|| ast_c::SymbolicName {
            name: String::new(),
            span: span_of(v.syntax()),
        });
    ast_c::Variable { name }
}

/// Builds a query annotation, `@Name([argument, …])`, checking the rules of
/// the manual: each value is a literal (see [`check_annotation_value`]),
/// and with more than one argument each is named, with unique names.
fn build_annotation(a: &cst_c::AnnotationClause) -> Result<ast_c::Annotation> {
    let sp = span_of(a.syntax());
    let name = a
        .name()
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        })
        .ok_or_else(|| internal("missing annotation name", sp))?;
    let arguments = a
        .arguments()
        .map(|node| build_annotation_argument(&node))
        .collect::<Result<Vec<_>>>()?;

    let several = arguments.len() > 1;
    for (i, argument) in arguments.iter().enumerate() {
        let reason = match &argument.name {
            None if several => Some("each argument of an annotation with several is named"),
            Some(name)
                if arguments[..i]
                    .iter()
                    .any(|a| a.name.as_ref().is_some_and(|n| n.name == name.name)) =>
            {
                Some("the argument names of an annotation are unique")
            }
            _ => None,
        };
        if let Some(reason) = reason {
            return Err(annotation_error(reason, argument.value.span()));
        }
        check_annotation_value(&argument.value, true)?;
    }

    Ok(ast_c::Annotation {
        name,
        arguments,
        span: sp,
    })
}

/// Builds one `[name:] value` argument of an annotation.
fn build_annotation_argument(
    node: &crate::syntax::SyntaxNode,
) -> Result<ast_c::AnnotationArgument> {
    let name = node
        .children()
        .find_map(SymbolicName::cast)
        .map(|s| ast_c::SymbolicName {
            name: symbolic_name_text(&s),
            span: span_of(s.syntax()),
        });
    let value = node
        .children()
        .find_map(Expression::cast)
        .map(build_expression)
        .transpose()?
        .ok_or_else(|| internal("missing annotation value", span_of(node)))?;

    Ok(ast_c::AnnotationArgument { name, value })
}

/// Checks that an annotation value is a string, number or boolean literal,
/// a list of those, or (when `map_allowed`) a map of those and such lists.
/// The manual allows nothing else: no `null`, no expressions, no nested
/// maps. shortcut: lists may mix element types, which the manual's
/// `LIST<…>` types rule out; check that if Neo4j turns out to.
fn check_annotation_value(value: &ast_c::Expression, map_allowed: bool) -> Result<()> {
    use ast_c::{Expression as E, Literal as L};
    match value {
        E::Literal(L::List(list)) => list.elements.iter().try_for_each(check_annotation_scalar),
        E::Literal(L::Map(map)) if map_allowed => map
            .entries
            .iter()
            .try_for_each(|(_, v)| check_annotation_value(v, false)),
        E::Literal(L::Map(map)) => Err(annotation_error(
            "the maps of an annotation cannot be nested",
            map.span,
        )),
        _ => check_annotation_scalar(value),
    }
}

/// Checks that an annotation value is a string, number or boolean literal;
/// a number may have a sign.
fn check_annotation_scalar(value: &ast_c::Expression) -> Result<()> {
    use ast_c::{Expression as E, Literal as L};
    let operand = match value {
        E::UnaryOp {
            op: ast_c::UnaryOperator::Negate | ast_c::UnaryOperator::Plus,
            operand,
            ..
        } if matches!(operand.as_ref(), E::Literal(L::Number { .. })) => operand,
        _ => value,
    };
    match operand {
        E::Literal(L::String(_) | L::Number { .. } | L::Boolean { .. }) => Ok(()),
        _ => Err(annotation_error(
            "an annotation value is a string, number or boolean literal, or a list or map of them",
            value.span(),
        )),
    }
}

/// An `InvalidClauseComposition` error for a malformed annotation.
fn annotation_error(reason: &'static str, span: Span) -> CypherError {
    CypherError {
        kind: ErrorKind::InvalidClauseComposition { reason },
        span,
        source_label: None,
        notes: Vec::new(),
        source: None,
    }
}
