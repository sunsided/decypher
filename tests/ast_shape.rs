//! Integration tests that verify the structural shape of the parsed AST.
//!
//! These tests exercise the typed AST node hierarchy by inspecting fields
//! such as `statements`, `reading_clauses`, `body`, etc. to confirm that
//! the parser constructs the correct AST variants for various query shapes.

use assert2::check;
use decypher::ast::query::{QueryBody, RegularQuery, SinglePartBody};
use decypher::parse;

/// A `MATCH … RETURN n` query produces a `SinglePartBody::Return` with one
/// projection item.
///
/// Unit: `parse()` / AST `SinglePartBody`
/// Precondition: `MATCH (n) RETURN n;` — single MATCH and a RETURN with one item.
/// Expectation: AST has `SinglePartBody::Return` with `items.len() == 1`.
#[test]
fn test_match_return_has_return_body() {
    let query = parse("MATCH (n) RETURN n;").unwrap();
    match &query.statements[0].body {
        QueryBody::SingleQuery(sq) => match &sq.kind {
            decypher::ast::query::SingleQueryKind::SinglePart(spq) => match &spq.body {
                SinglePartBody::Return(ret) => {
                    check!(ret.items.len() == 1);
                }
                _ => panic!("expected Return body"),
            },
            _ => panic!("expected SinglePart query"),
        },
        _ => panic!("expected SingleQuery"),
    }
}

/// A `MATCH … CREATE …` query produces a `SinglePartBody::Updating` with one
/// updating clause and no RETURN.
///
/// Unit: `parse()` / AST `SinglePartBody`
/// Precondition: `MATCH (a) CREATE (a)-[:KNOWS]->(b);`.
/// Expectation: `updating.len() == 1` and `return_clause.is_none()`.
#[test]
fn test_match_create_has_updating_body() {
    let query = parse("MATCH (a) CREATE (a)-[:KNOWS]->(b);").unwrap();
    match &query.statements[0].body {
        QueryBody::SingleQuery(sq) => match &sq.kind {
            decypher::ast::query::SingleQueryKind::SinglePart(spq) => match &spq.body {
                SinglePartBody::Updating {
                    updating,
                    return_clause,
                } => {
                    check!(updating.len() == 1);
                    check!(return_clause.is_none());
                }
                _ => panic!("expected Updating body"),
            },
            _ => panic!("expected SinglePart query"),
        },
        _ => panic!("expected SingleQuery"),
    }
}

/// An `OPTIONAL MATCH` clause has `optional == true` on the `Match` AST node.
///
/// Unit: `parse()` / AST `Match::optional`
/// Precondition: `OPTIONAL MATCH (n) RETURN n;`.
/// Expectation: `m.optional == true`.
#[test]
fn test_optional_match_flag() {
    let query = parse("OPTIONAL MATCH (n) RETURN n;").unwrap();
    match &query.statements[0].body {
        QueryBody::SingleQuery(sq) => match &sq.kind {
            decypher::ast::query::SingleQueryKind::SinglePart(spq) => {
                match &spq.reading_clauses[0] {
                    decypher::ast::query::ReadingClause::Match(m) => {
                        check!(m.optional);
                    }
                    _ => panic!("expected Match clause"),
                }
            }
            _ => panic!("expected SinglePart query"),
        },
        _ => panic!("expected SingleQuery"),
    }
}

/// An `UNWIND … AS x` clause stores the binding variable name `"x"`.
///
/// Unit: `parse()` / AST `Unwind::variable`
/// Precondition: `UNWIND [1, 2, 3] AS x RETURN x;`.
/// Expectation: `u.variable.name.name == "x"`.
#[test]
fn test_unwind_has_expression_and_variable() {
    let query = parse("UNWIND [1, 2, 3] AS x RETURN x;").unwrap();
    match &query.statements[0].body {
        QueryBody::SingleQuery(sq) => match &sq.kind {
            decypher::ast::query::SingleQueryKind::SinglePart(spq) => {
                match &spq.reading_clauses[0] {
                    decypher::ast::query::ReadingClause::Unwind(u) => {
                        check!(u.variable.name.name == "x");
                    }
                    _ => panic!("expected Unwind clause"),
                }
            }
            _ => panic!("expected SinglePart query"),
        },
        _ => panic!("expected SingleQuery"),
    }
}

/// A node pattern `(n:Person)` has a bound variable `"n"` and one label.
///
/// Unit: `parse()` / AST `NodePattern`
/// Precondition: `MATCH (n:Person) RETURN n;`.
/// Expectation: The start node of the first path has `variable.name == "n"` and
///   `labels.len() == 1`.
#[test]
fn test_pattern_has_node() {
    let query = parse("MATCH (n:Person) RETURN n;").unwrap();
    match &query.statements[0].body {
        QueryBody::SingleQuery(sq) => {
            match &sq.kind {
                decypher::ast::query::SingleQueryKind::SinglePart(spq) => {
                    match &spq.reading_clauses[0] {
                        decypher::ast::query::ReadingClause::Match(m) => {
                            check!(m.pattern.parts.len() == 1);
                            let part = &m.pattern.parts[0];
                            // The node variable is inside the anonymous pattern part
                            match &part.anonymous.element {
                                decypher::ast::pattern::PatternElement::Path { start, .. } => {
                                    check!(start.variable.is_some());
                                    check!(start.variable.as_ref().unwrap().name.name == "n");
                                    check!(start.labels.len() == 1);
                                }
                                _ => panic!("expected Path pattern element"),
                            }
                        }
                        _ => panic!("expected Match clause"),
                    }
                }
                _ => panic!("expected SinglePart query"),
            }
        }
        _ => panic!("expected SingleQuery"),
    }
}

/// A `UNION` query is one composite statement holding both branches.
///
/// Unit: `parse()` / AST `UnionQuery::unions`
/// Precondition: Two MATCH/RETURN branches joined by `UNION`.
/// Expectation: One `QueryBody::Composite` statement with one
///              `RegularQuery::Union` part, whose `unions` holds the second
///              branch.
#[test]
fn test_union_has_two_queries() {
    let query =
        parse("MATCH (n:Person) RETURN n.name UNION MATCH (m:Movie) RETURN m.title;").unwrap();
    check!(query.statements.len() == 1);
    let QueryBody::Composite(ns) = &query.statements[0].body else {
        panic!("expected a composite statement");
    };
    check!(ns.parts.len() == 1);
    let RegularQuery::Union(union) = &ns.parts[0] else {
        panic!("expected a UNION query");
    };
    check!(union.unions.len() == 1);
    check!(!union.unions[0].all);
}

/// A parsed query's top-level span is a non-empty range.
///
/// Unit: `parse()` / AST `Query::span`
/// Precondition: `MATCH (n) RETURN n;` — non-empty input.
/// Expectation: `query.span.start < query.span.end`.
#[test]
fn test_span_is_nonzero() {
    let query = parse("MATCH (n) RETURN n;").unwrap();
    check!(query.span.start < query.span.end);
}

/// `range(start, end)` in expression position parses as an ordinary function
/// invocation — not an error, and not a bare variable followed by a stray
/// parenthesis. `range` is a contextual keyword (reserved only in the schema
/// `CREATE RANGE INDEX …` position), so as an expression it is the standard
/// openCypher list function.
///
/// Unit: `parse()` / AST `Expression::FunctionCall`
/// Precondition: `RETURN range(0, 3) AS r;`.
/// Expectation: the projection expression is a `FunctionCall` named `range`
/// with two arguments.
#[test]
fn test_range_is_a_function_invocation() {
    use decypher::ast::expr::Expression;

    let query = parse("RETURN range(0, 3) AS r;").unwrap();
    let QueryBody::SingleQuery(sq) = &query.statements[0].body else {
        panic!("expected SingleQuery");
    };
    let decypher::ast::query::SingleQueryKind::SinglePart(spq) = &sq.kind else {
        panic!("expected SinglePart query");
    };
    let SinglePartBody::Return(ret) = &spq.body else {
        panic!("expected Return body");
    };
    match &ret.items[0].expression {
        Expression::FunctionCall(fi) => {
            check!(fi.name.len() == 1);
            check!(fi.name[0].name == "range");
            check!(fi.arguments.len() == 2);
        }
        other => panic!("expected a FunctionCall, got {other:?}"),
    }
}

/// A three-argument `range(start, end, step)` also parses (the optional step is
/// just another ordinary argument).
///
/// Unit: `parse()` / AST `Expression::FunctionCall`
/// Precondition: `RETURN range(0, 10, 2) AS r;`.
/// Expectation: a `FunctionCall` named `range` with three arguments.
#[test]
fn test_range_with_step_has_three_arguments() {
    use decypher::ast::expr::Expression;

    let query = parse("RETURN range(0, 10, 2) AS r;").unwrap();
    let QueryBody::SingleQuery(sq) = &query.statements[0].body else {
        panic!("expected SingleQuery");
    };
    let decypher::ast::query::SingleQueryKind::SinglePart(spq) = &sq.kind else {
        panic!("expected SinglePart query");
    };
    let SinglePartBody::Return(ret) = &spq.body else {
        panic!("expected Return body");
    };
    match &ret.items[0].expression {
        Expression::FunctionCall(fi) => {
            check!(fi.arguments.len() == 3);
        }
        other => panic!("expected a FunctionCall, got {other:?}"),
    }
}

/// `range` remains usable as an ordinary variable name (it is only a contextual
/// keyword). Adding it to the expression function-call arm must not regress
/// this.
///
/// Unit: `parse()`
/// Precondition: `WITH 1 AS range RETURN range;`.
/// Expectation: parser returns `Ok`.
#[test]
fn test_range_is_still_a_valid_variable_name() {
    let result = parse("WITH 1 AS range RETURN range;");
    check!(result.is_ok(), "{:?}", result.err());
}

/// Drops the source text of every projection item, so that items print in
/// the printer's own form, as in an AST built in code, rather than as
/// written.
struct ForgetSourceText;

impl decypher::ast::visit::VisitMut for ForgetSourceText {
    fn visit_projection_item(&mut self, node: &mut decypher::ast::clause::ProjectionItem) {
        node.expression_text.clear();
        decypher::ast::visit::walk_projection_item_mut(self, node);
    }
}

/// Asserts that `input` parses and, without the source text of its items,
/// prints as `expected`.
fn check_roundtrip(input: &str, expected: &str) {
    use decypher::ast::ToCypher;
    use decypher::ast::visit::VisitMut;
    let mut query = parse(input).unwrap_or_else(|e| panic!("failed to parse {input:?}: {e}"));
    ForgetSourceText.visit_query(&mut query);
    check!(query.to_cypher() == expected, "input: {input}");
}

/// Variable references are kept as function arguments (#44, #42, #43).
///
/// Unit: `parse()` / AST `FunctionInvocation`
/// Precondition: Function calls whose arguments are bare variables, mixed
///               with binary expressions, nested calls, and a trailing index.
/// Expectation: Every argument survives the round trip.
#[test]
fn test_variable_function_arguments_are_kept() {
    check_roundtrip(
        "WITH 42 AS s1 RETURN abs(s1)",
        "WITH 42 AS s1 RETURN abs(s1);",
    );
    check_roundtrip(
        "WITH 1 AS a, 2 AS b RETURN coalesce(a, b + 1, a * b) AS r",
        "WITH 1 AS a, 2 AS b RETURN coalesce(a, b + 1, a * b) AS r;",
    );
    check_roundtrip(
        "MATCH (n:Person) RETURN labels(n)[0] AS first_label LIMIT 1",
        "MATCH (n:Person) RETURN labels(n)[0] AS first_label LIMIT 1;",
    );
    check_roundtrip(
        "MATCH (x) RETURN head(labels(x)) AS h, x",
        "MATCH (x) RETURN head(labels(x)) AS h, x;",
    );
}

/// List comprehensions keep their collection and `WHERE` filter, including
/// an `IN` inside the filter (#41).
///
/// Unit: `parse()` / AST `ListComprehension`
/// Precondition: Comprehensions over variables and binary expressions.
/// Expectation: Collection, filter and map all survive the round trip.
#[test]
fn test_list_comprehension_keeps_collection_and_filter() {
    check_roundtrip(
        "WITH [1, 2] AS s1, [2] AS s2 RETURN [x IN s1 WHERE x IN s2] AS i",
        "WITH [1, 2] AS s1, [2] AS s2 RETURN [x IN s1 WHERE x IN s2] AS i;",
    );
    check_roundtrip(
        "WITH [1] AS a RETURN [x IN a + [2] WHERE x > 0 | x * 2] AS r",
        "WITH [1] AS a RETURN [x IN a + [2] WHERE x > 0 | x * 2] AS r;",
    );
    check_roundtrip("RETURN [x IN [1, 2]] AS r", "RETURN [x IN [1, 2]] AS r;");
}

/// `all`/`any`/`none`/`single` calls build quantifier expressions (#41).
///
/// Unit: `parse()` / AST `Expression::{All, Any, None, Single}`
/// Precondition: Quantifier calls with and without `WHERE`.
/// Expectation: Variable, collection and predicate survive the round trip.
#[test]
fn test_quantifiers_keep_variable_and_collection() {
    check_roundtrip(
        "WITH [1] AS s RETURN any(y IN s WHERE y = 1) AS r",
        "WITH [1] AS s RETURN ANY(y IN s WHERE y = 1) AS r;",
    );
    check_roundtrip(
        "RETURN all(y IN [1] WHERE y > 0), none(y IN [1] WHERE y < 0), single(y IN [1])",
        "RETURN ALL(y IN [1] WHERE y > 0), NONE(y IN [1] WHERE y < 0), SINGLE(y IN [1]);",
    );
}

/// `reduce` keeps its accumulator, list and expression (#45).
///
/// Unit: `parse()` / AST `Expression::Reduce`
/// Precondition: `reduce` with a binary list and a binary expression.
/// Expectation: All parts survive the round trip.
#[test]
fn test_reduce_round_trip() {
    check_roundtrip(
        "WITH [1] AS l RETURN reduce(acc = 0, x IN l + [2] | acc + x * 2) AS t",
        "WITH [1] AS l RETURN reduce(acc = 0, x IN l + [2] | acc + x * 2) AS t;",
    );
}

/// Updating clauses after the last `WITH` are kept, with or without a
/// trailing `RETURN` (#44).
///
/// Unit: `parse()` / AST multi-part final part
/// Precondition: `WITH` followed by `FOREACH` over a variable, and by
///               `CREATE … RETURN`.
/// Expectation: The updating clauses survive the round trip.
#[test]
fn test_multi_part_final_updating_clauses_are_kept() {
    check_roundtrip(
        "MATCH (n) WITH collect(n) AS ns FOREACH (m IN ns | DETACH DELETE m)",
        "MATCH (n) WITH collect(n) AS ns FOREACH (m IN ns | DETACH DELETE m);",
    );
    check_roundtrip(
        "MATCH (n) WITH n CREATE (m:M) RETURN m",
        "MATCH (n) WITH n CREATE (m:M) RETURN m;",
    );
}

/// Slice bounds made of binary expressions keep the composed expression.
///
/// Unit: `parse()` / AST `Expression::ListSlice`
/// Precondition: `l[a + 1..b * 2]`.
/// Expectation: Both bounds survive the round trip.
#[test]
fn test_list_slice_binary_bounds() {
    check_roundtrip(
        "WITH [1] AS l, 0 AS a, 1 AS b RETURN l[a + 1..b * 2] AS r",
        "WITH [1] AS l, 0 AS a, 1 AS b RETURN l[a + 1..b * 2] AS r;",
    );
}

/// Composed expressions in comma-separated lists and single-expression slots
/// keep their full composition instead of only the first node of the flat CST
/// chain (#56, #58, #59).
///
/// Unit: `parse()` / CST accessors over flat binary chains
/// Precondition: Binary, comparison, property and index chains in map values,
///               list elements, `DELETE`, `UNWIND`, `SKIP`/`LIMIT`,
///               `LOAD CSV`, map projections and dynamic property keys.
/// Expectation: Every expression survives the round trip unchanged.
#[test]
fn test_flat_chains_are_kept_whole() {
    for q in [
        "RETURN {a: 1 + 2, b: 1 < 2, c: true AND false} AS m",
        "MATCH (n {flag: 1 = $x}) RETURN n",
        "MATCH (a) RETURN [a.l[1], a.l[0]] AS x",
        "MATCH (a) WITH a ORDER BY [a.l[1]] + a.l RETURN a",
        "MATCH (u) WITH {k: collect(u)} AS m DETACH DELETE m.k[0], u",
        "UNWIND [[1]] AS l WITH l UNWIND l AS x RETURN x",
        "UNWIND a.b[0] AS x RETURN x",
        "MATCH (n) RETURN n SKIP $s + 1 LIMIT $l * 2",
        "LOAD CSV FROM $base + 'x.csv' AS line RETURN line",
        "MATCH (n) RETURN n{.a, b: n.x + 1} AS m",
        "MATCH (n) SET n[$k + 'x'] = 1 RETURN n",
    ] {
        check_roundtrip(q, &format!("{q};"));
    }
}

/// A parenthesis is only read as a relationship pattern when a relationship
/// actually follows it, so parenthesised arguments and operands survive (#60).
///
/// Unit: `parse()` / pattern-vs-parenthesis lookahead
/// Precondition: Parenthesised operands followed by arithmetic or comparison
///               operators that share prefixes with ASCII arrows, and
///               `exists(...)` around real patterns.
/// Expectation: Each query round-trips with its original meaning.
#[test]
fn test_parenthesis_vs_relationship_pattern() {
    for q in [
        "RETURN a - f((b)) - c",
        "RETURN (1) - 2 AS b",
        "WITH 1 AS a RETURN (a) - 1 AS b",
        "WITH 1 AS a RETURN (a) - -1 AS b",
        "WITH 1 AS a RETURN (a) < -1 AS b",
    ] {
        check_roundtrip(q, &format!("{q};"));
    }
    check_roundtrip(
        "MATCH (n) WHERE exists((n)<--()) RETURN n",
        "MATCH (n) WHERE EXISTS { (n)<--() } RETURN n;",
    );
    check_roundtrip(
        "MATCH (a {x: (1)})-->(b) RETURN a",
        "MATCH (a {x: (1)})-->(b) RETURN a;",
    );
}

/// Procedure calls keep their arguments, the `CALL` keyword and their
/// `YIELD` items, and an in-query call is kept as a reading clause (#57).
///
/// Unit: `parse()` / procedure calls
/// Precondition: Standalone calls with explicit and implicit arguments, and
///               in-query calls with `YIELD … WHERE`, aliases and more clauses.
/// Expectation: Each query round-trips unchanged.
#[test]
fn test_procedure_calls_round_trip() {
    check_roundtrip("CALL foo(1, 2)", "CALL foo(1, 2);");
    check_roundtrip("CALL foo", "CALL foo;");
    check_roundtrip("CALL test.my.proc YIELD *", "CALL test.my.proc YIELD *;");
    for q in [
        "CALL db.labels() YIELD label",
        "CALL foo() YIELD x RETURN x",
        "MATCH (n) CALL foo(n, 1 + 2) YIELD x WHERE x > 1 RETURN x",
        "CALL test.my.proc(NULL) YIELD a AS c, b RETURN c, b",
    ] {
        check_roundtrip(q, &format!("{q};"));
    }
}

/// Relationship patterns used as expressions and pattern comprehensions keep
/// their full pattern, predicate and projection (#61, #62).
///
/// Unit: `parse()` / pattern expressions and pattern comprehensions
/// Precondition: Patterns as `WHERE` predicates, function arguments and
///               projections, and pattern comprehensions with a path variable,
///               labels, properties, `WHERE` and a composed map expression.
/// Expectation: Each query round-trips with the pattern intact.
#[test]
fn test_pattern_expressions_and_comprehensions_round_trip() {
    for (input, printed) in [
        (
            "MATCH (a) WHERE (a)-[:T]->(:L) RETURN a",
            "MATCH (a) WHERE (a)-[:T]->(:L) RETURN a;",
        ),
        (
            "MATCH (n) WHERE NOT (n)-->() RETURN n",
            "MATCH (n) WHERE NOT (n)-->() RETURN n;",
        ),
        (
            "MATCH (n) WHERE (n)-[r:REL*0..2]->(m {num: 5}) RETURN n",
            "MATCH (n) WHERE (n)-[r:REL*0..2]->(m {num: 5}) RETURN n;",
        ),
        (
            "MATCH (a) RETURN size((a)-->()) AS n",
            "MATCH (a) RETURN size((a)-->()) AS n;",
        ),
        (
            "MATCH (a) RETURN [(a)-->(b) | b] AS x",
            "MATCH (a) RETURN [(a)-->(b) | b] AS x;",
        ),
        (
            "MATCH (a) RETURN [p = (a:L {x: 1})-[r:T]->(b) WHERE b.x > 1 | b.name + 'x'] AS x",
            "MATCH (a) RETURN [p = (a:L {x: 1})-[r:T]->(b) WHERE b.x > 1 | b.name + 'x'] AS x;",
        ),
    ] {
        check_roundtrip(input, printed);
    }
}

/// Label items in `SET`/`REMOVE` keep their variable and every label (#77).
///
/// Unit: `parse()` / `SetItem::Labels`, `RemoveItem::Labels`
/// Precondition: Single and multiple labels, mixed with property items, in
///               `SET`, `REMOVE` and `MERGE … ON MATCH/ON CREATE SET`.
/// Expectation: Each query round-trips unchanged.
#[test]
fn test_label_items_keep_variable_and_labels() {
    for q in [
        "MATCH (n) SET n:Foo RETURN n",
        "MATCH (n) SET n:Foo:Bar, n.x = 1 RETURN n",
        "MATCH (n) REMOVE n:A:B RETURN n",
        "MATCH (n) REMOVE n:`My Label`, n.x RETURN n",
        "MERGE (a) ON MATCH SET a:M1 ON CREATE SET a:M2",
    ] {
        check_roundtrip(q, &format!("{q};"));
    }
}

/// `EXISTS { pattern WHERE … }` keeps its pattern and predicate (#78), and
/// parameter and identifier names print in a form that parses back to the
/// same name (#66).
///
/// Unit: `parse()` / `ExistsExpression`, `Parameter`, `SymbolicName` printing
/// Precondition: Pattern-form `exists` with `WHERE`, nested in a subquery;
///               numeric, escaped and plain parameters; names containing
///               backticks.
/// Expectation: Each query round-trips with the same names and content.
#[test]
fn test_exists_patterns_and_names_round_trip() {
    check_roundtrip(
        "MATCH (n) WHERE exists { (n)-->(m) WHERE n.p = m.p } RETURN n",
        "MATCH (n) WHERE EXISTS { (n)-->(m) WHERE n.p = m.p } RETURN n;",
    );
    check_roundtrip(
        "MATCH (n) WHERE exists { MATCH (m) WHERE exists { (n)-[]->(m) WHERE n.prop = m.prop } RETURN true } RETURN n",
        "MATCH (n) WHERE EXISTS { MATCH (m) WHERE EXISTS { (n)-[]->(m) WHERE n.prop = m.prop } RETURN true } RETURN n;",
    );
    for q in [
        "RETURN $1 AS a, $`odd param` AS b, $p AS c",
        "MATCH (n:`we``ird`) RETURN n.`a``b` AS `x``y`",
    ] {
        check_roundtrip(q, &format!("{q};"));
    }
}

/// Map projection variable selectors stay variable selectors, and
/// `FIELDTERMINATOR` is kept (#74).
///
/// Unit: `parse()` / `MapProjectionItem::Variable`, `LoadCsv::field_terminator`
/// Precondition: A map projection mixing `.prop`, a variable selector and
///               `.*`; `LOAD CSV` with and without `FIELDTERMINATOR`.
/// Expectation: Each query round-trips unchanged.
#[test]
fn test_map_projection_variables_and_field_terminator() {
    for q in [
        "MATCH (n) WITH n, 1 AS c RETURN n{.a, c, .*} AS m",
        "LOAD CSV WITH HEADERS FROM 'f' AS line FIELDTERMINATOR ';' RETURN line",
        "LOAD CSV FROM 'f' AS line RETURN line",
    ] {
        check_roundtrip(q, &format!("{q};"));
    }
}

/// A list starting with `(` or `-` is only a pattern comprehension when a
/// relationship pattern follows; otherwise it is a list literal.
///
/// Unit: `parse()` / bracket disambiguation
/// Precondition: Lists starting with a negative number, a negated variable,
///               a parenthesised expression, or a comparison `x = 1`, next to
///               real pattern comprehensions.
/// Expectation: Each query round-trips unchanged.
#[test]
fn test_bracket_list_vs_pattern_comprehension() {
    for q in [
        "RETURN [-1000, -3]",
        "WITH 1 AS x RETURN [-x]",
        "RETURN [(1), 2]",
        "RETURN [(1 + 2) * 3]",
        "WITH 1 AS x RETURN [x = 1]",
    ] {
        check_roundtrip(q, &format!("{q};"));
    }
    check_roundtrip(
        "MATCH (a) RETURN [p = (a)-->(b) | p] AS x",
        "MATCH (a) RETURN [p = (a)-->(b) | p] AS x;",
    );
}

/// Number literals: octal, leading-dot floats and `i64::MIN` parse (#63).
///
/// Unit: `parse()` / number literals
/// Precondition: `0o` and legacy octal, floats without a leading zero, and
///               the minimum 64-bit integer in decimal and hex.
/// Expectation: Each parses to the expected value.
#[test]
fn test_number_literals() {
    for (input, printed) in [
        ("RETURN 0o17, -0o17, 017", "RETURN 15, -15, 15;"),
        ("RETURN .5, -.5e-3", "RETURN 0.5, -0.0005;"),
        ("RETURN [-.1e-5]", "RETURN [-1e-6];"),
        (
            "RETURN -9223372036854775808",
            "RETURN -9223372036854775808;",
        ),
        ("RETURN -0x8000000000000000", "RETURN -9223372036854775808;"),
        (
            "WITH [1, 2, 3] AS l RETURN l[1..2]",
            "WITH [1, 2, 3] AS l RETURN l[1..2];",
        ),
    ] {
        check_roundtrip(input, printed);
    }
}

/// Non-reserved keywords can be used as variables, and the reserved literals
/// as map keys (#64).
///
/// Unit: `parse()` / keyword-as-name handling
/// Precondition: Variables named `node`, `types`, `rows`, `match` and `key`
///               (including as a list comprehension variable), and map keys
///               `null`, `true`, `false`.
/// Expectation: Each query parses and prints back with the same names,
///              in backticks where they spell a keyword.
#[test]
fn test_keywords_as_names() {
    for (input, printed) in [
        ("RETURN node", "RETURN `node`;"),
        (
            "WITH 1 AS node RETURN node.x",
            "WITH 1 AS `node` RETURN `node`.x;",
        ),
        (
            "WITH 1 AS rows RETURN size(rows)",
            "WITH 1 AS `rows` RETURN size(`rows`);",
        ),
        (
            "WITH 1 AS match RETURN match",
            "WITH 1 AS `match` RETURN `match`;",
        ),
        (
            "WITH [1] AS k RETURN [key IN k | key]",
            "WITH [1] AS k RETURN [`key` IN k | `key`];",
        ),
        (
            "RETURN {null: 1, true: 2, false: 3} AS m",
            "RETURN {`null`: 1, `true`: 2, `false`: 3} AS m;",
        ),
    ] {
        check_roundtrip(input, printed);
    }
}

/// Pattern parameters, legacy relationship-type alternation, parenthesised
/// `SET` targets and keyword labels in label predicates (#65).
///
/// Unit: `parse()`
/// Precondition: `(n $param)`, `[r:FOO $param]`, `[:A|:B]`, `SET (n).name`,
///               `RETURN m:TYPE` and `RETURN (-3) - 2`.
/// Expectation: Each query parses; legacy `|:` prints in the modern form.
#[test]
fn test_misc_valid_forms() {
    for (input, printed) in [
        ("MATCH (n $param) RETURN n", "MATCH (n $param) RETURN n;"),
        (
            "MATCH ()-[r:FOO $param]->() RETURN r",
            "MATCH ()-[r:FOO $param]->() RETURN r;",
        ),
        (
            "MATCH (a)-[:A|:B]->(b) RETURN b",
            "MATCH (a)-[:A|B]->(b) RETURN b;",
        ),
        (
            "MATCH (n:A) SET (n).name = 'neo4j' RETURN n",
            "MATCH (n:A) SET (n).name = 'neo4j' RETURN n;",
        ),
        ("MATCH (n) RETURN n:TYPE", "MATCH (n) RETURN n:`TYPE`;"),
        ("RETURN (-3) - 2 AS b", "RETURN (-3) - 2 AS b;"),
    ] {
        check_roundtrip(input, printed);
    }
}

/// GQL / Neo4j 5 forms: `UNION DISTINCT` and `IS Label` label predicates in
/// expressions and patterns (#69). They print in the equivalent openCypher
/// form.
///
/// Unit: `parse()`
/// Precondition: `UNION DISTINCT` at top level and in a subquery; `IS` label
///               predicates in WHERE and RETURN, in node patterns and in
///               relationship details; existing `IS NULL` forms.
/// Expectation: Each parses and prints the equivalent openCypher query.
#[test]
fn test_gql_union_distinct_and_is_label() {
    for (input, printed) in [
        (
            "RETURN 1 UNION DISTINCT RETURN 2",
            "RETURN 1 UNION RETURN 2;",
        ),
        (
            "CALL { RETURN 1 AS a UNION DISTINCT RETURN 2 AS a } RETURN a",
            "CALL { RETURN 1 AS a UNION RETURN 2 AS a } RETURN a;",
        ),
        (
            "MATCH (n) WHERE n IS Person RETURN n",
            "MATCH (n) WHERE n:Person RETURN n;",
        ),
        (
            "MATCH (n) RETURN n IS Person AS p",
            "MATCH (n) RETURN n:Person AS p;",
        ),
        (
            "MATCH (n IS Person)-[r IS KNOWS]->(m) RETURN r",
            "MATCH (n:Person)-[r:KNOWS]->(m) RETURN r;",
        ),
        (
            "MATCH (n) WHERE n.x IS NOT NULL AND n:A IS NULL RETURN n",
            "MATCH (n) WHERE n.x IS NOT NULL AND n:A IS NULL RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS $($l) RETURN n",
            "MATCH (n) WHERE n:$($l) RETURN n;",
        ),
    ] {
        check_roundtrip(input, printed);
    }
}

/// GQL normalization and type predicates keep their meaning instead of being
/// rebuilt as `IS NULL` (#88).
///
/// Unit: `parse()` / `Expression::IsNormalized`, `Expression::IsTyped`
/// Precondition: `IS [NOT] [form] NORMALIZED`, `IS [NOT] :: <type>` and
///               `IS TYPED <type>` with parameterised, union, multi-word and
///               `NOT NULL` types, followed by `AND`, `AS` and clauses.
/// Expectation: Each prints the same predicate, with the type normalised.
#[test]
fn test_normalization_and_type_predicates() {
    for (input, printed) in [
        ("RETURN 'a' IS NORMALIZED", "RETURN 'a' IS NORMALIZED;"),
        (
            "RETURN 'a' IS NOT NFKC NORMALIZED",
            "RETURN 'a' IS NOT NFKC NORMALIZED;",
        ),
        (
            "RETURN 'a' IS nfd normalized AS x",
            "RETURN 'a' IS NFD NORMALIZED AS x;",
        ),
        ("RETURN 1 IS NOT :: INTEGER", "RETURN 1 IS NOT :: INTEGER;"),
        ("RETURN 1 IS TYPED INTEGER", "RETURN 1 IS :: INTEGER;"),
        (
            "RETURN [1] IS :: list < integer not null >",
            "RETURN [1] IS :: LIST<INTEGER NOT NULL>;",
        ),
        (
            "RETURN 1 IS :: INTEGER | FLOAT AS t",
            "RETURN 1 IS :: INTEGER | FLOAT AS t;",
        ),
        (
            "RETURN 1 IS :: TIME WITH TIME ZONE",
            "RETURN 1 IS :: TIME WITH TIME ZONE;",
        ),
        (
            "RETURN 1 IS :: UNSIGNED INTEGER32 | DOUBLE PRECISION AS t",
            "RETURN 1 IS :: UNSIGNED INTEGER32 | DOUBLE PRECISION AS t;",
        ),
        (
            "WITH 1 AS x WHERE x IS :: INTEGER AND x > 0 RETURN x",
            "WITH 1 AS x WHERE x IS :: INTEGER AND x > 0 RETURN x;",
        ),
        (
            "MATCH (n) WHERE n.v IS :: DATE WITH n RETURN n",
            "MATCH (n) WHERE n.v IS :: DATE WITH n RETURN n;",
        ),
    ] {
        check_roundtrip(input, printed);
    }
}

/// The GQL wildcard label `%` parses in patterns and label predicates, alone,
/// negated and in alternations (#91), without disturbing the modulo operator.
///
/// Unit: `parse()` / `LabelExpression::Wildcard`
/// Precondition: `%`, `!%`, `Person|%` in node patterns, `[r:%]`, `n:%`,
///               `n IS %`, and `n % 2`.
/// Expectation: Each query round-trips (`IS` printed as `:`).
#[test]
fn test_wildcard_label() {
    for (input, printed) in [
        ("MATCH (n:%) RETURN n", "MATCH (n:%) RETURN n;"),
        ("MATCH (n:!%) RETURN n", "MATCH (n:!%) RETURN n;"),
        (
            "MATCH (n:Person|%)-[r:%]->() RETURN r",
            "MATCH (n:Person|%)-[r:%]->() RETURN r;",
        ),
        (
            "MATCH (n) WHERE n:% RETURN n",
            "MATCH (n) WHERE n:% RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS % RETURN n",
            "MATCH (n) WHERE n:% RETURN n;",
        ),
        ("MATCH (n) RETURN n % 2", "MATCH (n) RETURN n % 2;"),
    ] {
        check_roundtrip(input, printed);
    }
}

/// The expression of the first item of `RETURN <expr>`.
fn returned_expression(query: &str) -> decypher::ast::expr::Expression {
    let parsed = parse(query).unwrap();
    let QueryBody::SingleQuery(sq) = &parsed.statements[0].body else {
        panic!("expected SingleQuery");
    };
    let decypher::ast::query::SingleQueryKind::SinglePart(spq) = &sq.kind else {
        panic!("expected SinglePart query");
    };
    let SinglePartBody::Return(ret) = &spq.body else {
        panic!("expected Return body");
    };
    ret.items[0].expression.clone()
}

/// A chain of relational operators is one `Comparison` with several
/// operators (`a < b AND b < c`); a parenthesized left side stays nested so
/// `(1 < x) < 3` remains distinguishable.
#[test]
fn chained_comparisons_are_one_comparison() {
    use decypher::ast::expr::{ComparisonOperator as Op, Expression};

    let Expression::Comparison { lhs, operators, .. } =
        returned_expression("RETURN 1 < 2 <= 3 = true")
    else {
        panic!("expected Comparison");
    };
    check!(!matches!(*lhs, Expression::Comparison { .. }));
    check!(operators.iter().map(|(op, _)| *op).collect::<Vec<_>>() == [Op::Lt, Op::Le, Op::Eq]);

    let Expression::Comparison { lhs, operators, .. } = returned_expression("RETURN (1 < 2) < 3")
    else {
        panic!("expected Comparison");
    };
    check!(matches!(*lhs, Expression::Parenthesized { .. }));
    check!(operators.len() == 1);

    // String predicates are not relational and do not chain.
    let Expression::Comparison { lhs, operators, .. } =
        returned_expression("RETURN 'a' STARTS WITH 'b' = false")
    else {
        panic!("expected Comparison");
    };
    check!(matches!(*lhs, Expression::Comparison { .. }));
    check!(operators.len() == 1);
}

/// openCypher precedence: `^` is left-associative, and `IN`, the string
/// predicates and `IS NULL` bind looser than arithmetic but tighter than
/// comparison.
#[test]
fn operator_precedence_follows_opencypher() {
    use decypher::ast::expr::{BinaryOperator, Expression};

    let Expression::BinaryOp {
        op: BinaryOperator::Power,
        lhs,
        ..
    } = returned_expression("RETURN 2 ^ 3 ^ 2")
    else {
        panic!("expected ^");
    };
    check!(
        matches!(
            *lhs,
            Expression::BinaryOp {
                op: BinaryOperator::Power,
                ..
            }
        ),
        "(2 ^ 3) ^ 2"
    );

    let Expression::In { lhs, rhs, .. } = returned_expression("RETURN [1] + 2 IN [3] + 4") else {
        panic!("expected IN at the top");
    };
    check!(matches!(
        *lhs,
        Expression::BinaryOp {
            op: BinaryOperator::Add,
            ..
        }
    ));
    check!(matches!(
        *rhs,
        Expression::BinaryOp {
            op: BinaryOperator::Add,
            ..
        }
    ));

    let Expression::Comparison { operators, .. } =
        returned_expression("RETURN 'ab' STARTS WITH 'a' + 'b'")
    else {
        panic!("expected STARTS WITH");
    };
    check!(matches!(
        *operators[0].1,
        Expression::BinaryOp {
            op: BinaryOperator::Add,
            ..
        }
    ));

    let Expression::IsNull { operand, .. } = returned_expression("RETURN 1 + 1 IS NULL") else {
        panic!("expected IS NULL at the top");
    };
    check!(matches!(
        *operand,
        Expression::BinaryOp {
            op: BinaryOperator::Add,
            ..
        }
    ));

    let Expression::Comparison { operators, .. } = returned_expression("RETURN 1 = 2 IS NULL")
    else {
        panic!("expected = at the top");
    };
    check!(matches!(*operators[0].1, Expression::IsNull { .. }));
}

/// Collects the quantifiers and the juxtaposed sequences of a query.
#[derive(Default)]
struct PatternCollector {
    /// The `(start, end)` bounds of every quantifier, in source order.
    quantifiers: Vec<(Option<i64>, Option<i64>)>,
    /// The length of every `PatternElement::Sequence`, in source order.
    sequences: Vec<usize>,
}

impl<'ast> decypher::ast::visit::Visit<'ast> for PatternCollector {
    fn visit_quantifier(&mut self, node: &'ast decypher::ast::pattern::Quantifier) {
        self.quantifiers.push((node.start, node.end));
    }

    fn visit_pattern_element(&mut self, node: &'ast decypher::ast::pattern::PatternElement) {
        if let decypher::ast::pattern::PatternElement::Sequence(elements) = node {
            self.sequences.push(elements.len());
        }
        decypher::ast::visit::walk_pattern_element(self, node);
    }
}

/// Parses `query` and collects its quantifiers and sequences.
fn collect_patterns(query: &str) -> PatternCollector {
    use decypher::ast::visit::Visit;
    let parsed = parse(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
    let mut collector = PatternCollector::default();
    collector.visit_query(&parsed);
    collector
}

/// Every quantifier spelling gives the right bounds (#134); `{,m}` used to
/// give `{m,}`.
///
/// Unit: `parse()` / AST `Quantifier`
/// Precondition: One query per quantifier spelling.
/// Expectation: The bounds match the spelling.
#[test]
fn test_quantifier_bounds() {
    for (quantifier, bounds) in [
        ("{2}", (Some(2), Some(2))),
        ("{2,}", (Some(2), None)),
        ("{,3}", (None, Some(3))),
        ("{2,3}", (Some(2), Some(3))),
        ("+", (Some(1), None)),
        ("*", (Some(0), None)),
    ] {
        for query in [
            format!("MATCH (a) ((x)-->(y)){quantifier} (b) RETURN a"),
            format!("MATCH (a)-->{quantifier}(b) RETURN a"),
        ] {
            check!(
                collect_patterns(&query).quantifiers == [bounds],
                "query: {query}"
            );
        }
    }
}

/// Juxtaposed elements form one pattern part (#134).
///
/// Unit: `parse()` / AST `PatternElement::Sequence`
/// Precondition: A path of a node, a group and a node, and a comma-separated
///               pattern.
/// Expectation: The first is one sequence of three elements; the second has
///              no sequence.
#[test]
fn test_juxtaposed_elements_form_one_part() {
    check!(collect_patterns("MATCH (a) ((x)-->(y)){2} (c) RETURN c").sequences == [3]);
    check!(
        collect_patterns("MATCH (a), (b) RETURN a")
            .sequences
            .is_empty()
    );
}

/// The parameter names that the default [`Visit`] walk reaches in `query`.
///
/// [`Visit`]: decypher::ast::visit::Visit
fn visited_parameters(query: &str) -> Vec<String> {
    use decypher::ast::expr::Parameter;
    use decypher::ast::visit::Visit;

    /// Collects the name of each visited parameter.
    struct Params(Vec<String>);
    impl<'ast> Visit<'ast> for Params {
        fn visit_parameter(&mut self, node: &'ast Parameter) {
            self.0.push(node.name.name.clone());
        }
    }

    let query = parse(query).unwrap();
    let mut params = Params(Vec::new());
    params.visit_query(&query);
    params.0
}

/// The visitor walks a command name given as a parameter.
///
/// Unit: `Visit` / `walk_drop_index`, `walk_create_constraint`,
///       `walk_show_kind`
/// Precondition: `DROP INDEX $i`, `CREATE CONSTRAINT $c …` and
///               `SHOW DATABASE $db`.
/// Expectation: `visit_parameter` sees `i`, `c` and `db`.
#[test]
fn visit_command_name_parameter() {
    check!(visited_parameters("DROP INDEX $i") == ["i"]);
    check!(visited_parameters("CREATE CONSTRAINT $c FOR (n:A) REQUIRE n.x IS UNIQUE") == ["c"]);
    check!(visited_parameters("SHOW DATABASE $db") == ["db"]);
}
