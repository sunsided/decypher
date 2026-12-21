//! Integration tests for the HIR lowering pass (`decypher::analyze`).
//!
//! These tests call [`decypher::analyze`] on Cypher strings and verify the
//! shape of the resulting [`decypher::hir::HirQuery`].

use assert2::check;
use decypher::analyze;
use decypher::hir::{
    ExprKind, LowerConfig, RelationshipDirection,
    expr::{BinaryOp, Literal as HirLiteral},
    ops::ProjectOp,
    ops::{AggregateOp, MatchOp, Operation},
};

fn find_match_operation(operations: &[Operation]) -> &MatchOp {
    operations
        .iter()
        .find_map(|op| {
            if let Operation::Match(m) = op {
                Some(m)
            } else {
                None
            }
        })
        .expect("expected a Match operation")
}

fn find_first_project_expression(hir: &decypher::hir::HirQuery) -> &ExprKind {
    let part = hir.parts.first().expect("expected at least one query part");
    let project = part
        .operations
        .iter()
        .find_map(|op| match op {
            Operation::Project(project) => Some(project),
            _ => None,
        })
        .expect("expected a Project operation");
    let expression_id = project
        .items
        .first()
        .expect("expected at least one projection item")
        .expression;
    &hir.arenas.expressions.get(expression_id).kind
}

fn find_project_operation(operations: &[Operation]) -> &ProjectOp {
    operations
        .iter()
        .find_map(|op| {
            if let Operation::Project(project) = op {
                Some(project)
            } else {
                None
            }
        })
        .expect("expected a Project operation")
}

fn assert_integer_literal(
    hir: &decypher::hir::HirQuery,
    expr_id: decypher::hir::ExprId,
    value: i64,
) {
    let expr = hir.arenas.expressions.get(expr_id);
    check!(
        matches!(expr.kind, ExprKind::Literal(HirLiteral::Integer(v)) if v == value),
        "expected integer literal {value}, got {:?}",
        expr.kind
    );
}

/// A basic `MATCH … RETURN` query lowers to exactly one query part.
///
/// Unit: `analyze()`
/// Precondition: A single-part query with a MATCH and a RETURN clause.
/// Expectation: `hir.parts.len() == 1`.
#[test]
fn analyze_basic_query() {
    let hir = analyze("MATCH (p:Person)-[:KNOWS]->(f) WHERE p.age > 18 RETURN f.name").unwrap();
    check!(hir.parts.len() == 1);
}

/// A `WITH`-split query lowers to two query parts.
///
/// Unit: `analyze()`
/// Precondition: Query has a MATCH → WITH → RETURN structure (two parts).
/// Expectation: `hir.parts.len() == 2`.
#[test]
fn analyze_multi_part() {
    let hir = analyze("MATCH (p:Person) WITH p, count(*) AS cnt WHERE cnt > 3 RETURN p.name, cnt")
        .unwrap();
    check!(hir.parts.len() == 2);
}

/// Referencing an unbound variable (`x`) produces an error.
///
/// Unit: `analyze()`
/// Precondition: `x` is never bound in the query.
/// Expectation: `analyze` returns `Err`.
#[test]
fn analyze_unknown_variable() {
    let result = analyze("MATCH (p:Person) RETURN x.name");
    check!(result.is_err());
}

/// A `CREATE` query with no RETURN lowers to one query part.
///
/// Unit: `analyze()`
/// Precondition: Single CREATE clause with inline property map.
/// Expectation: `hir.parts.len() == 1`.
#[test]
fn analyze_create_query() {
    let hir = analyze("CREATE (p:Person {name: 'Alice'})").unwrap();
    check!(hir.parts.len() == 1);
}

/// An `OPTIONAL MATCH … RETURN` query lowers to one query part.
///
/// Unit: `analyze()`
/// Precondition: OPTIONAL MATCH with a single node pattern and RETURN.
/// Expectation: `hir.parts.len() == 1`.
#[test]
fn analyze_optional_match() {
    let hir = analyze("OPTIONAL MATCH (p:Person) RETURN p.name").unwrap();
    check!(hir.parts.len() == 1);
}

#[test]
fn analyze_from_preparsed_query() {
    let query =
        decypher::parse("MATCH (p:Person)-[:KNOWS]->(f) WHERE p.age > 18 RETURN f.name").unwrap();
    let hir = analyze(query).unwrap();
    check!(hir.parts.len() == 1);
}

#[test]
fn analyze_from_preparsed_query_multi_part() {
    let query = decypher::parse(
        "MATCH (p:Person) WITH p, count(*) AS cnt WHERE cnt > 3 RETURN p.name, cnt",
    )
    .unwrap();
    let hir = analyze(query).unwrap();
    check!(hir.parts.len() == 2);
}

#[test]
fn analyze_str_and_query_produce_same_result() {
    let input = "MATCH (p:Person)-[:KNOWS]->(f) RETURN f.name";
    let hir_from_str = analyze(input).unwrap();
    let query = decypher::parse(input).unwrap();
    let hir_from_query = analyze(query).unwrap();
    check!(hir_from_str.parts.len() == hir_from_query.parts.len());
}

#[test]
fn try_from_str_for_query() {
    use std::convert::TryFrom;
    let query = decypher::Query::try_from("MATCH (n) RETURN n").unwrap();
    check!(!query.statements.is_empty());
}

#[test]
fn try_from_str_for_query_invalid() {
    use std::convert::TryFrom;
    let result = decypher::Query::try_from("INVALID !!!");
    check!(result.is_err());
}

#[test]
fn analyze_left_directed_relationship_lowers_to_right_to_left() {
    let hir = analyze("MATCH (a)<-[:T]-(b) RETURN a").unwrap();
    check!(hir.parts.len() == 1);
    let m = find_match_operation(&hir.parts[0].operations);

    check!(m.pattern.relationships.len() == 1);
    check!(m.pattern.relationships[0].direction == RelationshipDirection::RightToLeft);
}

/// Relationships in a chained path must track the correct left (source) node.
///
/// Unit: `lower_pattern_element`
/// Precondition: Two-hop path `(a)-[:E]->(b)-[:F]->(c)`.
/// Expectation: `rel[0].left=0, rel[0].right=1`; `rel[1].left=1, rel[1].right=2`.
#[test]
fn chained_path_relationship_left_indices() {
    let hir = analyze("MATCH (a)-[:E]->(b)-[:F]->(c) RETURN a").unwrap();
    let part = &hir.parts[0];

    let m = find_match_operation(&part.operations);
    let rels = &m.pattern.relationships;
    check!(rels.len() == 2, "expected two relationships");
    check!(rels[0].left == 0, "rel[0].left should be 0");
    check!(rels[0].right == 1, "rel[0].right should be 1");
    check!(rels[1].left == 1, "rel[1].left should be 1, not 0");
    check!(rels[1].right == 2, "rel[1].right should be 2");
}

/// Relationships in later comma-separated pattern parts must index the nodes
/// of the whole pattern, not those of their own part.
#[test]
fn comma_separated_parts_relationship_indices() {
    let hir = analyze("MATCH (a)-[:E]->(b), (c)-[:F]->(d) RETURN a").unwrap();
    let m = find_match_operation(&hir.parts[0].operations);
    let rels = &m.pattern.relationships;
    check!(m.pattern.nodes.len() == 4);
    check!((rels[0].left, rels[0].right) == (0, 1));
    check!(
        (rels[1].left, rels[1].right) == (2, 3),
        "rel[1] should connect the second part's nodes"
    );
}

#[test]
fn analyze_function_call_list_literal_argument() {
    let hir = analyze("RETURN size([1, 2, 3]) AS len").unwrap();
    let project = find_project_operation(&hir.parts[0].operations);

    let call_expr = hir.arenas.expressions.get(project.items[0].expression);
    let list_arg = match &call_expr.kind {
        ExprKind::FunctionCall { args, .. } => {
            check!(args.len() == 1, "expected a single function argument");
            args[0]
        }
        other => panic!("expected function call expression, got {other:?}"),
    };

    let list_expr = hir.arenas.expressions.get(list_arg);
    match &list_expr.kind {
        ExprKind::List(elements) => {
            check!(elements.len() == 3);
            assert_integer_literal(&hir, elements[0], 1);
            assert_integer_literal(&hir, elements[1], 2);
            assert_integer_literal(&hir, elements[2], 3);
        }
        other => panic!("expected list literal argument, got {other:?}"),
    }
}

#[test]
fn analyze_function_call_head_list_literal_argument() {
    let hir = analyze("RETURN head([1, 2, 3]) AS h").unwrap();
    let project = find_project_operation(&hir.parts[0].operations);

    let call_expr = hir.arenas.expressions.get(project.items[0].expression);
    let list_arg = match &call_expr.kind {
        ExprKind::FunctionCall { args, .. } => {
            check!(args.len() == 1, "expected a single function argument");
            args[0]
        }
        other => panic!("expected function call expression, got {other:?}"),
    };

    let list_expr = hir.arenas.expressions.get(list_arg);
    match &list_expr.kind {
        ExprKind::List(elements) => {
            check!(elements.len() == 3);
            assert_integer_literal(&hir, elements[0], 1);
            assert_integer_literal(&hir, elements[1], 2);
            assert_integer_literal(&hir, elements[2], 3);
        }
        other => panic!("expected list literal argument, got {other:?}"),
    }
}

#[test]
fn analyze_function_call_tail_list_literal_argument() {
    let hir = analyze("RETURN tail([1, 2, 3]) AS t").unwrap();
    let project = find_project_operation(&hir.parts[0].operations);

    let call_expr = hir.arenas.expressions.get(project.items[0].expression);
    let list_arg = match &call_expr.kind {
        ExprKind::FunctionCall { args, .. } => {
            check!(args.len() == 1, "expected a single function argument");
            args[0]
        }
        other => panic!("expected function call expression, got {other:?}"),
    };

    let list_expr = hir.arenas.expressions.get(list_arg);
    match &list_expr.kind {
        ExprKind::List(elements) => {
            check!(elements.len() == 3);
            assert_integer_literal(&hir, elements[0], 1);
            assert_integer_literal(&hir, elements[1], 2);
            assert_integer_literal(&hir, elements[2], 3);
        }
        other => panic!("expected list literal argument, got {other:?}"),
    }
}

#[test]
fn analyze_function_call_map_literal_argument() {
    let hir = analyze("RETURN keys({a: 1, b: 2}) AS k").unwrap();
    let project = find_project_operation(&hir.parts[0].operations);

    let call_expr = hir.arenas.expressions.get(project.items[0].expression);
    let map_arg = match &call_expr.kind {
        ExprKind::FunctionCall { args, .. } => {
            check!(args.len() == 1, "expected a single function argument");
            args[0]
        }
        other => panic!("expected function call expression, got {other:?}"),
    };

    let map_expr = hir.arenas.expressions.get(map_arg);
    match &map_expr.kind {
        ExprKind::Map(entries) => {
            check!(entries.len() == 2);
            let key_a = hir.arenas.property_keys.name_of(entries[0].0);
            let key_b = hir.arenas.property_keys.name_of(entries[1].0);
            check!(key_a == Some("a"), "first key should be 'a'");
            check!(key_b == Some("b"), "second key should be 'b'");
            assert_integer_literal(&hir, entries[0].1, 1);
            assert_integer_literal(&hir, entries[1].1, 2);
        }
        other => panic!("expected map literal argument, got {other:?}"),
    }
}

#[test]
fn analyze_standalone_list_literal() {
    let hir = analyze("RETURN [1, 2, 3] AS lst").unwrap();
    let project = find_project_operation(&hir.parts[0].operations);

    let list_expr = hir.arenas.expressions.get(project.items[0].expression);
    match &list_expr.kind {
        ExprKind::List(elements) => {
            check!(elements.len() == 3);
            assert_integer_literal(&hir, elements[0], 1);
            assert_integer_literal(&hir, elements[1], 2);
            assert_integer_literal(&hir, elements[2], 3);
        }
        other => panic!("expected list literal expression, got {other:?}"),
    }
}

/// `RETURN apoc.text.distance(…)` preserves the full qualified name in the interned FunctionId.
///
/// Unit: `analyze()` → `lower_return` → `FunctionId` interning
/// Precondition: Qualified function call with dotted namespace in RETURN.
/// Expectation: `arenas.functions.name_of(id)` returns the full dotted name.
#[test]
fn analyze_return_preserves_qualified_function_name() {
    let hir = analyze("RETURN apoc.text.distance('hello', 'world') AS d").unwrap();
    let ops = &hir.parts[0].operations;

    let function_id = match &ops[0] {
        Operation::Project(op) => match &hir.arenas.expressions.get(op.items[0].expression).kind {
            ExprKind::FunctionCall { function, .. } => *function,
            _ => panic!("expected FunctionCall expression"),
        },
        _ => panic!("expected Project operation"),
    };

    assert_eq!(
        hir.arenas.functions.name_of(function_id),
        Some("apoc.text.distance"),
    );
}

/// `WITH apoc.coll.count(…) AS c` preserves the qualified name through the aggregate interning path.
///
/// Unit: `lower()` with custom registry → `lower_with` aggregate arm → `FunctionId` interning
/// Precondition: Qualified function registered as a custom aggregate via `LowerConfig`.
/// Expectation: `arenas.functions.name_of(aggregate.function)` returns the full dotted name.
#[test]
fn analyze_with_aggregate_preserves_qualified_function_name() {
    let mut config = LowerConfig::default();
    config.catalog.register_aggregate("apoc.coll.count");
    let query = decypher::parse("MATCH (n) WITH apoc.coll.count(n.name) AS c RETURN c").unwrap();
    let hir = decypher::hir::lower::lower(&query, &config).unwrap();

    let function_id = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| {
            if let Operation::Aggregate(AggregateOp { aggregates, .. }) = op {
                aggregates.first().map(|a| a.function)
            } else {
                None
            }
        })
        .expect("expected an Aggregate operation with at least one aggregate item");

    assert_eq!(
        hir.arenas.functions.name_of(function_id),
        Some("apoc.coll.count"),
    );
}

/// `RETURN apoc.coll.count(…) AS c` preserves the qualified name through the RETURN aggregate path.
///
/// Unit: `lower()` with custom registry → `lower_return` aggregate arm → `FunctionId` interning
/// Precondition: Qualified function registered as a custom aggregate via `LowerConfig`.
/// Expectation: `arenas.functions.name_of(aggregate.function)` returns the full dotted name.
#[test]
fn analyze_return_aggregate_preserves_qualified_function_name() {
    let mut config = LowerConfig::default();
    config.catalog.register_aggregate("apoc.coll.count");
    let query = decypher::parse("MATCH (n) RETURN apoc.coll.count(n.name) AS c").unwrap();
    let hir = decypher::hir::lower::lower(&query, &config).unwrap();

    let function_id = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| {
            if let Operation::Aggregate(AggregateOp { aggregates, .. }) = op {
                aggregates.first().map(|a| a.function)
            } else {
                None
            }
        })
        .expect("expected an Aggregate operation with at least one aggregate item");

    assert_eq!(
        hir.arenas.functions.name_of(function_id),
        Some("apoc.coll.count"),
    );
}

#[test]
fn function_call_single_binary_argument_lowers_as_single_arg() {
    let hir = analyze("RETURN round(1 + 2) AS r").unwrap();
    let expr_kind = find_first_project_expression(&hir);

    let args = match expr_kind {
        ExprKind::FunctionCall { args, .. } => args,
        other => panic!("expected FunctionCall, got {other:?}"),
    };

    assert_eq!(args.len(), 1, "expected exactly one function argument");
    let arg_expr = &hir.arenas.expressions.get(args[0]).kind;
    match arg_expr {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::Add),
        other => panic!("expected binary addition argument, got {other:?}"),
    }
}

#[test]
fn function_call_chained_binary_argument_lowers_as_single_arg() {
    let hir = analyze("RETURN round(3.0 * 4.0 / 5.0) AS r").unwrap();
    let expr_kind = find_first_project_expression(&hir);

    let args = match expr_kind {
        ExprKind::FunctionCall { args, .. } => args,
        other => panic!("expected FunctionCall, got {other:?}"),
    };

    assert_eq!(args.len(), 1, "expected exactly one function argument");
    let arg_expr = &hir.arenas.expressions.get(args[0]).kind;
    match arg_expr {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::Divide),
        other => panic!("expected binary division argument, got {other:?}"),
    }
}

#[test]
fn function_call_mixed_precedence_argument_lowers_as_single_arg() {
    // 1 + 2 * 3 must lower as Add(1, Mul(2, 3)), not a flat chain
    let hir = analyze("RETURN round(1 + 2 * 3) AS r").unwrap();
    let expr_kind = find_first_project_expression(&hir);

    let args = match expr_kind {
        ExprKind::FunctionCall { args, .. } => args,
        other => panic!("expected FunctionCall, got {other:?}"),
    };

    assert_eq!(args.len(), 1, "expected exactly one function argument");

    let (add_left, add_right) = match &hir.arenas.expressions.get(args[0]).kind {
        ExprKind::Binary { op, left, right } => {
            assert_eq!(*op, BinaryOp::Add);
            (*left, *right)
        }
        other => panic!("expected top-level Add, got {other:?}"),
    };

    match &hir.arenas.expressions.get(add_left).kind {
        ExprKind::Literal(_) => {}
        other => panic!("expected literal 1 as left operand of Add, got {other:?}"),
    }

    match &hir.arenas.expressions.get(add_right).kind {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::Multiply),
        other => panic!("expected Multiply as right operand of Add, got {other:?}"),
    }
}

#[test]
fn function_call_two_binary_arguments_each_lowers_as_one_arg() {
    let hir = analyze("RETURN round(3.0 * 4.0, 1 + 2) AS r").unwrap();
    let expr_kind = find_first_project_expression(&hir);

    let args = match expr_kind {
        ExprKind::FunctionCall { args, .. } => args,
        other => panic!("expected FunctionCall, got {other:?}"),
    };

    assert_eq!(args.len(), 2, "expected exactly two function arguments");

    match &hir.arenas.expressions.get(args[0]).kind {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::Multiply),
        other => panic!("expected binary multiply for arg 0, got {other:?}"),
    }
    match &hir.arenas.expressions.get(args[1]).kind {
        ExprKind::Binary { op, .. } => assert_eq!(*op, BinaryOp::Add),
        other => panic!("expected binary add for arg 1, got {other:?}"),
    }
}

// ── Query-time variable substitution ─────────────────────────────────────────

/// `CREATE (p:Person {name: $name}) RETURN p` lowers successfully.
///
/// Unit: `analyze()`
/// Precondition: CREATE uses a parameter as a map property value.
/// Expectation: `analyze` returns `Ok` with one query part.
#[test]
fn analyze_create_with_parameter_value() {
    let hir = analyze("CREATE (p:Person {name: $name}) RETURN p").unwrap();
    assert_eq!(hir.parts.len(), 1);
}

/// `MATCH (n) SET n.name = $name RETURN n` lowers successfully.
///
/// Unit: `analyze()`
/// Precondition: SET clause assigns a query parameter to a static property.
/// Expectation: `analyze` returns `Ok` with one query part containing a Set operation.
#[test]
fn analyze_set_property_parameter_value() {
    use decypher::hir::ops::Operation;
    let hir = analyze("MATCH (n) SET n.name = $name RETURN n").unwrap();
    assert_eq!(hir.parts.len(), 1);
    let has_set = hir.parts[0]
        .operations
        .iter()
        .any(|op| matches!(op, Operation::Set(_)));
    assert!(has_set, "expected a Set operation");
}

/// `Inf` and `NaN` lower to float literals, and `normalize(s, NFKD)` to a
/// call of `normalize` with the form as a string (#165).
///
/// Unit: `analyze()`
/// Precondition: `RETURN Inf`, `RETURN NaN`, `RETURN normalize('a', NFKD)`.
/// Expectation: Float literals; a two-argument `normalize` call ending in
///              the string `NFKD`.
#[test]
fn analyze_keyword_literals() {
    let float = |query: &str| match find_first_project_expression(&analyze(query).unwrap()) {
        ExprKind::Literal(HirLiteral::Float(f)) => *f,
        other => panic!("{query}: {other:?}"),
    };
    check!(float("RETURN Inf AS x") == f64::INFINITY);
    check!(float("RETURN NaN AS x").is_nan());

    let hir = analyze("RETURN normalize('a', NFKD) AS x").unwrap();
    let ExprKind::FunctionCall { function, args, .. } = find_first_project_expression(&hir) else {
        panic!("expected a function call");
    };
    check!(hir.arenas.functions.name_of(*function) == Some("normalize"));
    check!(args.len() == 2);
    check!(matches!(
        &hir.arenas.expressions.get(args[1]).kind,
        ExprKind::Literal(HirLiteral::String(s)) if s == "NFKD"
    ));
}

/// The updating clauses before `FINISH` lower like those of a query without
/// `RETURN`, followed by the `Finish` operation (#163).
///
/// Unit: `analyze()`
/// Precondition: `SET` before `FINISH`, in a single-part and a multi-part query.
/// Expectation: The last part has a `Set` operation and ends with `Finish`.
#[test]
fn analyze_updates_before_finish() {
    use decypher::hir::ops::Operation;
    for query in [
        "MATCH (n) SET n.x = 1 FINISH",
        "MATCH (n) WITH n SET n.x = 1 FINISH",
    ] {
        let hir = analyze(query).unwrap();
        let ops = &hir.parts.last().unwrap().operations;
        assert!(
            ops.iter().any(|op| matches!(op, Operation::Set(_))),
            "{query}: {ops:?}"
        );
        assert!(
            matches!(ops.last(), Some(Operation::Finish)),
            "{query}: {ops:?}"
        );
    }
}

/// `CALL (n) { … }` imports only the listed variables; `CALL () { … }` none,
/// `CALL (*) { … }` all of them (#167).
///
/// Unit: `analyze()`
/// Precondition: Two variables in scope; each scope form; a body using an
///               unlisted variable; an unknown variable in the scope.
/// Expectation: 1, 0 and 2 imported bindings; the other two fail with an
///              unknown variable.
#[test]
fn analyze_call_subquery_scope() {
    let imported = |query: &str| {
        let hir = analyze(query).unwrap();
        hir.parts[0]
            .operations
            .iter()
            .find_map(|op| match op {
                Operation::CallSubquery(c) => Some(c.imported_bindings.len()),
                _ => None,
            })
            .expect("a CALL subquery")
    };
    check!(imported("MATCH (n), (m) CALL (n) { RETURN 1 AS x } RETURN x") == 1);
    check!(imported("MATCH (n), (m) CALL () { RETURN 1 AS x } RETURN x") == 0);
    check!(imported("MATCH (n), (m) CALL (*) { RETURN 1 AS x } RETURN x") == 2);
    check!(analyze("MATCH (n), (m) CALL (n) { RETURN m.x AS x } RETURN x").is_err());
    check!(analyze("MATCH (n) CALL (q) { RETURN 1 AS x } RETURN x").is_err());
}

/// A simple `CASE` with an extended `WHEN` lowers as a searched one: the
/// extended operand tests the `CASE` operand, a plain one compares with `=`
/// (#166).
///
/// Unit: `analyze()`
/// Precondition: `CASE 7 WHEN 1 THEN … WHEN > 5 THEN …`, and a `CASE` whose
///               alternatives are all plain values.
/// Expectation: No scrutinee; both `WHEN`s are comparisons whose left operand
///              is the literal 7, with `=` and `>`. A plain simple `CASE`
///              keeps its scrutinee.
#[test]
fn analyze_extended_case() {
    use decypher::hir::expr::ComparisonOperator;
    let hir = analyze("RETURN CASE 7 WHEN 1 THEN 'a' WHEN > 5 THEN 'b' END AS x").unwrap();
    let ExprKind::Case(case) = find_first_project_expression(&hir) else {
        panic!("expected a CASE");
    };
    check!(case.scrutinee.is_none());
    let ops: Vec<_> = case
        .alternatives
        .iter()
        .map(|alt| match &hir.arenas.expressions.get(alt.when).kind {
            ExprKind::Comparison { left, operators } => {
                check!(matches!(
                    hir.arenas.expressions.get(*left).kind,
                    ExprKind::Literal(HirLiteral::Integer(7))
                ));
                operators[0].0
            }
            other => panic!("expected a comparison, got {other:?}"),
        })
        .collect();
    check!(ops == vec![ComparisonOperator::Eq, ComparisonOperator::Gt]);

    let hir = analyze("RETURN CASE 7 WHEN 1 THEN 'a' END AS x").unwrap();
    let ExprKind::Case(case) = find_first_project_expression(&hir) else {
        panic!("expected a CASE");
    };
    check!(case.scrutinee.is_some());
}

/// A `CaseOperand` outside a simple `CASE`, which only a hand-built AST can
/// hold, is a lowering error, not a panic (#166).
///
/// Unit: `hir::lower::lower()`
/// Precondition: `RETURN 1 AS x` with the literal replaced by a `CaseOperand`.
/// Expectation: `Err`.
#[test]
fn lower_stray_case_operand_is_an_error() {
    use decypher::ast::Expression;
    use decypher::ast::visit::VisitMut;

    struct Replace;
    impl VisitMut for Replace {
        fn visit_expression(&mut self, node: &mut Expression) {
            *node = Expression::CaseOperand {
                span: decypher::Span::new(7, 8),
            };
        }
    }
    let mut query = decypher::parse("RETURN 1 AS x").unwrap();
    Replace.visit_query(&mut query);
    check!(decypher::hir::lower::lower(&query, &LowerConfig::default()).is_err());
}

/// A query that ends in a unit subquery lowers like one that ends in
/// updates: the call, then `Finish` (#168).
///
/// Unit: `analyze()`
/// Precondition: `UNWIND [1] AS x CALL { WITH x CREATE (:A {x: x}) }`.
/// Expectation: The part holds a `CallSubquery` and ends with `Finish`.
#[test]
fn analyze_unit_subquery_at_end() {
    let hir = analyze("UNWIND [1] AS x CALL { WITH x CREATE (:A {x: x}) }").unwrap();
    let ops = &hir.parts.last().unwrap().operations;
    check!(
        ops.iter()
            .any(|op| matches!(op, Operation::CallSubquery(_)))
    );
    check!(matches!(ops.last(), Some(Operation::Finish)));
}

/// `IN TRANSACTIONS` keeps its batch expression, concurrency, retry and the
/// `REPORT STATUS` variable, which the outer query can return (#169).
///
/// Unit: `analyze()`
/// Precondition: `… IN 3 CONCURRENT TRANSACTIONS OF $b ROWS ON ERROR RETRY FOR
///               2 SECONDS THEN BREAK REPORT STATUS AS s RETURN s`.
/// Expectation: Each parameter is set; returning `s` resolves.
#[test]
fn analyze_in_transactions_options() {
    use decypher::hir::ops::OnErrorBehavior;
    let hir = analyze(
        "UNWIND [1] AS x CALL { WITH x CREATE (:A {x: x}) } IN 3 CONCURRENT TRANSACTIONS \
         OF $b ROWS ON ERROR RETRY FOR 2 SECONDS THEN BREAK REPORT STATUS AS s RETURN s",
    )
    .unwrap();
    let it = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| match op {
            Operation::CallSubquery(c) => c.in_transactions.as_ref(),
            _ => None,
        })
        .expect("IN TRANSACTIONS");
    check!(matches!(it.concurrency, Some(Some(_))));
    check!(it.of_rows.is_some());
    check!(matches!(it.retry, Some(Some(_))));
    check!(it.on_error == OnErrorBehavior::Break);
    check!(it.report_status.is_some());
}

/// `OPTIONAL CALL` marks the procedure call or subquery as optional in the
/// HIR; a plain `CALL` does not (#170).
///
/// Unit: `analyze()`
/// Precondition: An optional and a plain procedure call and subquery.
/// Expectation: `optional` is set exactly for the `OPTIONAL` ones.
#[test]
fn analyze_optional_call() {
    let optional = |query: &str| {
        let hir = analyze(query).unwrap();
        hir.parts[0]
            .operations
            .iter()
            .find_map(|op| match op {
                Operation::CallProcedure(c) => Some(c.optional),
                Operation::CallSubquery(c) => Some(c.optional),
                _ => None,
            })
            .expect("a call")
    };
    check!(optional(
        "MATCH (n) OPTIONAL CALL db.labels() YIELD label RETURN label"
    ));
    check!(!optional(
        "MATCH (n) CALL db.labels() YIELD label RETURN label"
    ));
    check!(optional(
        "MATCH (n) OPTIONAL CALL { WITH n RETURN n.x AS x } RETURN x"
    ));
    check!(!optional(
        "MATCH (n) CALL { WITH n RETURN n.x AS x } RETURN x"
    ));
}

/// The `WHERE` of a quantified group holds per repetition, in the group's
/// inner pattern; the `WHERE` of a plain parenthesized path joins the
/// match's predicates (#171).
///
/// Unit: `analyze()`
/// Precondition: A `WHERE` inside `((a)-[:R]->(b) …)+`, and inside
///               `((a)-->(b) …)` without a quantifier.
/// Expectation: One predicate in the group's inner pattern and none on the
///              match; then one on the match.
#[test]
fn analyze_parenthesized_path_where() {
    let matched = |query: &str| {
        let hir = analyze(query).unwrap();
        hir.parts[0]
            .operations
            .iter()
            .find_map(|op| match op {
                Operation::Match(m) => Some(m.clone()),
                _ => None,
            })
            .expect("a MATCH")
    };
    let m = matched("MATCH (x) ((a)-[:R]->(b) WHERE a.v < b.v)+ (y) RETURN x");
    check!(m.predicates.is_empty());
    check!(m.pattern.quantified[0].inner.predicates.len() == 1);
    let m = matched("MATCH ((a)-->(b) WHERE a.x > 1) RETURN a");
    check!(m.predicates.len() == 1);
    check!(m.pattern.predicates.is_empty());
}

/// A planner hint does not change the lowered query, but the variables it
/// names must exist (#172).
///
/// Unit: `analyze()`
/// Precondition: A hinted and an unhinted `MATCH`; a hint on an unknown
///               variable.
/// Expectation: The same operations; an error for the unknown variable.
#[test]
fn analyze_query_hints() {
    let ops = |query: &str| analyze(query).unwrap().parts[0].operations.len();
    check!(
        ops("MATCH (n:A) USING INDEX n:A(x) WHERE n.x = 1 RETURN n")
            == ops("MATCH (n:A) WHERE n.x = 1 RETURN n")
    );
    check!(analyze("MATCH (n:A) USING SCAN q:A RETURN n").is_err());
}

/// The HIR keeps the match mode, the path mode and a parameter path count
/// (#175).
///
/// Unit: `analyze()`
/// Precondition: `MATCH REPEATABLE ELEMENTS p = SHORTEST $k WALK …`, and a
///               plain `MATCH`.
/// Expectation: `RepeatableElements`, `Walk`, `Shortest(Parameter(_))`;
///              the plain one has the default mode and no path mode.
#[test]
fn analyze_match_and_path_modes() {
    use decypher::hir::PathSelector;
    use decypher::hir::ops::MatchMode;
    use decypher::hir::pattern::{PathCount, PathMode};
    let matched = |query: &str| {
        let hir = analyze(query).unwrap();
        hir.parts[0]
            .operations
            .iter()
            .find_map(|op| match op {
                Operation::Match(m) => Some(m.clone()),
                _ => None,
            })
            .expect("a MATCH")
    };
    let m = matched("MATCH REPEATABLE ELEMENTS p = SHORTEST $k WALK (a)-->(b) RETURN p");
    check!(m.mode == MatchMode::RepeatableElements);
    let path = &m.pattern.paths[0];
    check!(path.mode == Some(PathMode::Walk));
    check!(matches!(
        path.selector,
        PathSelector::Shortest(PathCount::Parameter(_))
    ));
    let m = matched("MATCH p = (a)-->(b) RETURN p");
    check!(m.mode == MatchMode::DifferentRelationships);
    check!(m.pattern.paths[0].mode.is_none());
}

/// `$any(…)` lowers to `LabelExpr::DynamicAny`; `$all(…)` and `$(…)` to
/// `LabelExpr::Dynamic` (#176).
///
/// Unit: `analyze()`
/// Precondition: A node pattern with each form.
/// Expectation: The node's label expression is the matching variant.
#[test]
fn analyze_dynamic_any_all() {
    use decypher::hir::LabelExpr;
    let label = |query: &str| {
        let hir = analyze(query).unwrap();
        let m = find_match_operation(&hir.parts[0].operations);
        m.pattern.nodes[0]
            .label_expression
            .clone()
            .expect("a label expression")
    };
    check!(matches!(
        label("MATCH (a:$any(['A'])) RETURN a"),
        LabelExpr::DynamicAny(_)
    ));
    check!(matches!(
        label("MATCH (a:$all(['A'])) RETURN a"),
        LabelExpr::Dynamic(_)
    ));
    check!(matches!(
        label("MATCH (a:$(['A'])) RETURN a"),
        LabelExpr::Dynamic(_)
    ));
    // Relationship types lower the same way.
    let hir = analyze("MATCH ()-[r:$any(['R', 'S'])]->() RETURN r").unwrap();
    let m = find_match_operation(&hir.parts[0].operations);
    check!(matches!(
        m.pattern.relationships[0].type_expression,
        Some(LabelExpr::DynamicAny(_))
    ));
    // `SET` and `REMOVE` keep only `$(…)`, as in Neo4j's grammar.
    for query in [
        "MATCH (n) SET n:$any(['A'])",
        "MATCH (n) REMOVE n:$all(['A'])",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// `INSERT` lowers to a `Create` operation and `NODETACH DELETE` to a
/// non-detaching `Delete` (#181).
///
/// Unit: `analyze()`
/// Precondition: `INSERT (a:A)` and `MATCH (n) NODETACH DELETE n`.
/// Expectation: A `Create`; a `Delete` with `detach == false`.
#[test]
fn analyze_insert_and_nodetach() {
    let hir = analyze("INSERT (a:A)").unwrap();
    check!(
        hir.parts[0]
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Create(_)))
    );
    let hir = analyze("MATCH (n) NODETACH DELETE n").unwrap();
    check!(
        hir.parts[0]
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Delete(d) if !d.detach))
    );
}

/// The catalog follows the Neo4j 5 and Cypher 25 function lists (#182).
///
/// Unit: `analyze_with_config()` with a strict catalog
/// Precondition: Cypher 25's aggregate aliases and new functions; the
///               removed `distance`, `var`, `length(string)`; a one-argument
///               `date.truncate`; the keyword arguments of the vector
///               functions and `property_exists`.
/// Expectation: Known functions analyze, aliases nest like their originals,
///              removed ones are reported.
#[test]
fn analyze_function_catalog() {
    use decypher::sema::Catalog;
    let mut catalog = Catalog::default();
    catalog.set_strict(true);
    let config = decypher::hir::LowerConfig { catalog };
    let ok = |q: &str| decypher::analyze_with_config(q, &config).is_ok();
    for query in [
        "MATCH (n) RETURN percentile_cont(n.x, 0.5) AS x, n.y AS y",
        "MATCH (n) RETURN collect_list(n.x) AS l, stdev_samp(n.x) AS s",
        "RETURN date.truncate('day') AS d",
        "RETURN coll.sort([3, 1]) AS s, ln(1) AS l, ceiling(1.2) AS c",
        "RETURN string.join(['a'], ',') AS j, uuid() AS u, format(date()) AS f",
        "RETURN zoned_datetime() AS z, duration_between(date(), date()) AS d",
        "MATCH p = ()-->() RETURN path_length(p) AS pl, cardinality([1]) AS c",
        "RETURN vector([1, 2, 3], 3, INT8) AS v, vector_norm([1], MANHATTAN) AS n",
        "RETURN vector_distance([1], [2], EUCLIDEAN) AS d",
        "MATCH (n) RETURN property_exists(n, name) AS e",
        "MATCH (n) RETURN property_exists(n, `my key`) AS e, property_exists(n, row) AS r",
    ] {
        check!(ok(query), "query: {query}");
    }
    for query in [
        "MATCH (n) RETURN collect_list(collect_list(n.x)) AS x",
        "RETURN length('abc') AS x",
        "RETURN distance(point({x: 1, y: 1}), point({x: 2, y: 2})) AS d",
        "MATCH (n) RETURN var(n.x) AS x",
    ] {
        check!(!ok(query), "query: {query}");
    }
}

/// `GROUP BY` (Cypher 25) whose keys are the non-aggregating items means
/// the same as implicit grouping; without an aggregate it is `DISTINCT`
/// (#183).
///
/// Unit: `analyze()`
/// Precondition: Keys by alias and by expression, `GROUP BY ALL` and `()`,
///               a non-aggregating item missing from the keys, and a key
///               that is not projected.
/// Expectation: Matching keys analyze; a missing item is an invalid
///              aggregation; an unprojected key is unsupported; a `GROUP BY`
///              without aggregate returns distinct rows.
#[test]
fn analyze_group_by() {
    for query in [
        "MATCH (n) RETURN n.a AS a, count(*) AS c GROUP BY a",
        "MATCH (n) RETURN n.a AS a, count(*) AS c GROUP BY n.a",
        "MATCH (n) RETURN count(*) AS c GROUP BY ()",
        "MATCH (n) WITH n.a AS a, count(*) AS c GROUP BY ALL RETURN a",
    ] {
        check!(analyze(query).is_ok(), "query: {query}");
    }
    let missing = analyze("MATCH (n) RETURN n.a AS a, count(*) AS c GROUP BY ()").unwrap_err();
    check!(missing.to_string().contains("non-grouping"));
    let derived = analyze("MATCH (n) RETURN n.a + 1 AS s, count(*) AS c GROUP BY n.a").unwrap_err();
    check!(derived.to_string().contains("computed from the keys"));
    let unprojected = analyze("MATCH (n) RETURN count(*) AS c GROUP BY n.b").unwrap_err();
    check!(unprojected.to_string().contains("GROUP BY"));
    let hir = analyze("MATCH (n) RETURN n.a AS a, n.b AS b GROUP BY a, b").unwrap();
    check!(hir.parts[0].operations.iter().any(|op| matches!(
        op,
        Operation::Return(decypher::hir::ops::ReturnOp { distinct: true, .. })
    )));
}

/// `allReduce` (Cypher 25) lowers to a `Reduce` with a predicate that
/// sees the accumulator and the element (#183).
///
/// Unit: `analyze()`
/// Precondition: `allReduce(acc = 0, x IN [1, 2] | acc + x, acc < x + 10)`
///               and one whose predicate names an unknown variable.
/// Expectation: The first lowers with `predicate: Some(_)`; the second is
///              an unresolved variable.
#[test]
fn analyze_all_reduce() {
    let hir =
        analyze("RETURN allReduce(acc = 0, x IN [1, 2] | acc + x, acc < x + 10) AS a").unwrap();
    check!(hir.arenas.expressions.iter().any(|(_, e)| matches!(
        e.kind,
        ExprKind::Reduce {
            predicate: Some(_),
            ..
        }
    )));
    let err = analyze("RETURN allReduce(acc = 0, x IN [1] | acc + x, nope) AS a").unwrap_err();
    check!(err.to_string().contains("unresolved variable `nope`"));
}

/// `SEARCH` (Cypher 25) has no HIR operation, so analysis reports it
/// instead of dropping the restriction it puts on the variable (#183).
///
/// Unit: `analyze()`
/// Precondition: `MATCH (m) SEARCH m IN (VECTOR INDEX i FOR $v LIMIT 5)
///               RETURN m`.
/// Expectation: An unsupported-feature error naming `SEARCH`.
#[test]
fn analyze_search_is_unsupported() {
    let err =
        analyze("MATCH (m) SEARCH m IN (VECTOR INDEX i FOR $v LIMIT 5) RETURN m").unwrap_err();
    check!(err.to_string().contains("SEARCH"));
}

/// Map comprehensions lower to `ExprKind::MapComprehension`, bind their
/// variables only inside, and reject aggregates (#183).
///
/// Unit: `analyze()`
/// Precondition: Both forms with a `WHERE` filter; a projection next to a
///               comprehension that names its variable; an aggregate in the
///               comprehension body.
/// Expectation: The map form binds a key variable and the list form does
///              not; the outer `x` is unresolved; the aggregate is rejected.
#[test]
fn analyze_map_comprehension() {
    use decypher::ErrorKind;

    let hir = analyze("RETURN {k: v IN {a: 1} WHERE v > 0 | k: v + 1} AS m").unwrap();
    let expr = find_first_project_expression(&hir);
    let ExprKind::MapComprehension {
        key_variable: Some(key_variable),
        variable,
        filter: Some(_),
        ..
    } = expr
    else {
        panic!("expected map-form MapComprehension, got {expr:?}");
    };
    check!(key_variable != variable);

    let hir = analyze("WITH [1, 2] AS l RETURN {x IN l | toString(x): x * 2} AS m").unwrap();
    let project = find_project_operation(&hir.parts.last().unwrap().operations);
    let expr = &hir.arenas.expressions.get(project.items[0].expression).kind;
    let ExprKind::MapComprehension {
        key_variable: None,
        variable,
        source,
        ..
    } = expr
    else {
        panic!("expected list-form MapComprehension, got {expr:?}");
    };
    let source = &hir.arenas.expressions.get(*source).kind;
    check!(!matches!(source, ExprKind::Binding(b) if b == variable));

    let err = analyze("RETURN {x IN [1] | x: x} AS m, x").unwrap_err();
    check!(err.to_string().contains("unresolved variable `x`"));
    let err = analyze("RETURN {k: v IN {a: 1} | k: v} AS m, k").unwrap_err();
    check!(err.to_string().contains("unresolved variable `k`"));

    let err = analyze("MATCH (n) RETURN {x IN [1] | toString(x): count(*)} AS m").unwrap_err();
    check!(
        err.kind
            == ErrorKind::AggregateNotAllowed {
                function: "count".into()
            }
    );
}

/// An interpolated string lowers to its decoded text and expressions.
///
/// Unit: `analyze()`
/// Precondition: `s'a\{ {x} b'` with `x` bound by `UNWIND`, and one with an
///               unbound `y` inside the `{…}`; a map value inside the
///               `{…}`; `count(*)` inside the `{…}`.
/// Expectation: The first lowers to text `a{ `, the binding of `x`, and
///              text ` b`; the second fails with an unresolved `y`; the map
///              is rejected, as `toString()` does not take one; the
///              `count(*)` makes an aggregation.
#[test]
fn analyze_interpolated_strings() {
    use decypher::hir::expr::InterpolatedPart;
    let hir = analyze(r"UNWIND [1] AS x RETURN s'a\{ {x} b' AS t").unwrap();
    let ExprKind::InterpolatedString { parts } = find_first_project_expression(&hir) else {
        panic!("expected an interpolated string");
    };
    check!(parts.len() == 3);
    check!(matches!(&parts[0], InterpolatedPart::Text(t) if t == "a{ "));
    check!(matches!(
        &parts[1],
        InterpolatedPart::Expr(e) if matches!(hir.arenas.expressions.get(*e).kind, ExprKind::Binding(_))
    ));
    check!(matches!(&parts[2], InterpolatedPart::Text(t) if t == " b"));

    let err = analyze("UNWIND [1] AS x RETURN s'{y}' AS t").unwrap_err();
    check!(err.to_string().contains("unresolved variable `y`"));

    let err = analyze("RETURN s'{ {a: 1} }' AS t").unwrap_err();
    check!(err.to_string().contains("string interpolation"));

    let hir = analyze("MATCH (n) RETURN s'{count(*)}' AS c, n.x AS x").unwrap();
    check!(
        hir.parts[0]
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Aggregate(_)))
    );
}

/// Query composition lowers like the queries it joins (#183).
///
/// Unit: `analyze()`
/// Precondition: `NEXT` using the previous columns, and using a variable
///               they lack; braced queries, alone and in a `UNION`; `NEXT` in
///               a `CALL` body; `WHEN` queries.
/// Expectation: The first `RETURN` feeds the next part like a `WITH`; the
///              missing variable is unresolved; a block lowers like its
///              query; `WHEN` is reported as unsupported, after checking that
///              its branches return the same columns.
#[test]
fn analyze_query_composition() {
    use decypher::ErrorKind;
    let returns = |part: &decypher::hir::QueryPart| {
        part.operations
            .iter()
            .filter(|op| matches!(op, Operation::Return(_)))
            .count()
    };
    let hir = analyze("MATCH (n) RETURN n.x AS x NEXT RETURN x + 1 AS y").unwrap();
    check!(hir.parts.len() == 2);
    check!(returns(&hir.parts[0]) == 0);
    check!(returns(&hir.parts[1]) == 1);
    let input = hir.arenas.scopes.get(hir.parts[1].input_scope);
    check!(input.parent == Some(hir.parts[0].output_scope));

    for query in [
        "CALL () { WITH 1 AS a RETURN a NEXT RETURN a + 1 AS b } RETURN b",
        "{ MATCH (n) RETURN n } UNION { MATCH (m) RETURN m AS n } NEXT RETURN n",
        "USE g { MATCH (n) RETURN n }",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
    let ops = |query: &str| analyze(query).unwrap().parts[0].operations.len();
    check!(ops("{ MATCH (n) RETURN n }") == ops("MATCH (n) RETURN n"));

    let unresolved = |name: &str| ErrorKind::UnresolvedVariable { name: name.into() };
    for (query, expected) in [
        ("MATCH (n) RETURN n.x AS x NEXT RETURN n", unresolved("n")),
        ("CREATE (n) FINISH NEXT RETURN n", unresolved("n")),
        (
            "{ RETURN 1 AS x } UNION { RETURN 2 AS y }",
            ErrorKind::UnionColumnMismatch,
        ),
        (
            "WHEN true THEN RETURN 1 AS x ELSE RETURN 2 AS y",
            ErrorKind::UnionColumnMismatch,
        ),
    ] {
        let error = analyze(query).unwrap_err();
        check!(error.kind == expected, "query: {query}");
        check!(decypher::sema::analyze(&decypher::parse(query).unwrap()).is_err());
    }

    // `WHEN` has no HIR form; the columns its branches return still resolve.
    let query = "WHEN $p > 0 THEN RETURN 1 AS x ELSE RETURN 0 AS x NEXT RETURN x";
    let error = analyze(query).unwrap_err();
    check!(
        matches!(&error.kind, ErrorKind::Unsupported { production } if production.contains("WHEN"))
    );
    check!(decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok());
}

/// Local definitions (`DEFINE FUNCTION`, `DEFINE PROCEDURE`) have no HIR
/// form and are reported, while their names resolve in analysis (#183).
///
/// Unit: `analyze()`, `hir::lower::lower()`, `sema::analyze_with()`
/// Precondition: Each example definition, including one in `CALL { … }`;
///               a parameter used after its definition; an unknown variable
///               in an expression and in a query body; a default reading an
///               outer variable in a subquery, and an unknown one at the top
///               level; a strict catalog, with a call of an
///               undefined function and of a definition out of its scope.
/// Expectation: `analyze` reports `Unsupported` naming `DEFINE`; analysis
///              passes with a strict catalog, so local names are known and
///              earlier definitions are visible to later ones; the leaked
///              parameter and the unknown variables are unresolved, both in
///              analysis and in the full HIR diagnostics.
#[test]
fn analyze_local_definitions() {
    use decypher::ErrorKind;

    let mut strict = decypher::sema::Catalog::default();
    strict.set_strict(true);
    let lower_errors = |query: &str| {
        let ast = decypher::parse(query).unwrap();
        decypher::hir::lower::lower(&ast, &LowerConfig::default())
            .unwrap_err()
            .errors
            .into_iter()
            .map(|e| e.kind)
            .collect::<Vec<_>>()
    };
    let unsupported = |kind: &ErrorKind, word: &str| {
        matches!(kind, ErrorKind::Unsupported { production }
            if production.contains("DEFINE") && production.contains(word))
    };

    for (query, word) in [
        (
            "DEFINE FUNCTION double(x :: INTEGER) :: INTEGER = x * 2 RETURN double(21) AS r",
            "FUNCTION",
        ),
        (
            "DEFINE FUNCTION greet(name = 'world') = 'hi ' + name RETURN greet() AS g",
            "FUNCTION",
        ),
        (
            "DEFINE FUNCTION my.ns.f(a, b) { RETURN a + b AS s } RETURN my.ns.f(1, 2) AS s",
            "FUNCTION",
        ),
        (
            "DEFINE PROCEDURE p(n :: INTEGER) :: (m :: INTEGER) { RETURN n + 1 AS m } \
             CALL p(1) YIELD m RETURN m",
            "PROCEDURE",
        ),
        (
            "DEFINE FUNCTION f() = 1 DEFINE FUNCTION g() = f() + 1 RETURN g() AS x",
            "FUNCTION",
        ),
        (
            "CALL { DEFINE FUNCTION f() = 1 RETURN f() AS x } RETURN x",
            "FUNCTION",
        ),
        (
            "WITH 1 AS k CALL (k) { DEFINE FUNCTION f(x = k) = x RETURN f() AS y } RETURN y",
            "FUNCTION",
        ),
    ] {
        let error = analyze(query).unwrap_err();
        check!(
            unsupported(&error.kind, word),
            "query: {query}, got: {error}"
        );
        check!(
            lower_errors(query).iter().all(|k| unsupported(k, word)),
            "query: {query}"
        );
        let ast = decypher::parse(query).unwrap();
        decypher::sema::analyze_with(&ast, &strict)
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }

    let unresolved = |name: &str| ErrorKind::UnresolvedVariable { name: name.into() };
    for (query, name) in [
        // A parameter does not leak out of its definition.
        ("DEFINE FUNCTION f(x) = x RETURN x AS y", "x"),
        // The body sees its parameters only.
        ("DEFINE FUNCTION f(x) = y RETURN f(1) AS z", "y"),
        (
            "DEFINE FUNCTION f(x) { RETURN x + y AS r } RETURN f(1) AS z",
            "y",
        ),
        (
            "DEFINE PROCEDURE p() { RETURN q AS r } CALL p() YIELD r RETURN r",
            "q",
        ),
        // A top-level default is resolved where the definition stands.
        ("DEFINE FUNCTION f(x = y) = x RETURN f() AS z", "y"),
    ] {
        check!(
            lower_errors(query).contains(&unresolved(name)),
            "query: {query}"
        );
        let ast = decypher::parse(query).unwrap();
        let errors = decypher::sema::analyze(&ast).unwrap_err().errors;
        check!(
            errors.iter().any(|e| e.kind == unresolved(name)),
            "query: {query}"
        );
    }

    // A strict catalog still reports undefined functions, and a definition
    // is unknown outside the query it precedes.
    for (query, name) in [
        ("RETURN nope() AS z", "nope"),
        (
            "CALL { DEFINE FUNCTION f() = 1 RETURN f() AS x } RETURN f() AS y",
            "f",
        ),
    ] {
        let ast = decypher::parse(query).unwrap();
        let errors = decypher::sema::analyze_with(&ast, &strict)
            .unwrap_err()
            .errors;
        check!(
            errors
                .iter()
                .any(|e| matches!(&e.kind, ErrorKind::UnknownFunction { name: n } if n == name)),
            "query: {query}"
        );
    }
    // An aggregate in a default or an expression body has no projection to
    // aggregate in.
    for query in [
        "DEFINE FUNCTION f(x = count(*)) = x RETURN f() AS r",
        "DEFINE FUNCTION f(x) = count(*) + x RETURN f(1) AS r",
    ] {
        let err = analyze(query).unwrap_err().to_string();
        check!(err.contains("count"), "query: {query}, error: {err}");
    }
}

/// `WHEN` branches either all return the same columns or none returns;
/// Neo4j requires "the number and names of the columns" to be identical in
/// all parts of a `WHEN`/`ELSE` construct (#222).
///
/// Unit: `analyze()`, `sema::analyze()`
/// Precondition: A branch that returns next to one that does not, in either
///               order, after `ELSE` or without it, followed by `NEXT`, and
///               nested in `CALL () { … }`, `EXISTS { … }` and a `NEXT` chain;
///               branches that all return `x`; branches that return nothing.
/// Expectation: Mixed branches are a `UnionColumnMismatch` in both entry
///              points; the other queries have no such error.
#[test]
fn analyze_when_branch_returns() {
    use decypher::ErrorKind;
    let sema_kinds = |query: &str| -> Vec<ErrorKind> {
        match decypher::sema::analyze(&decypher::parse(query).unwrap()) {
            Ok(()) => Vec::new(),
            Err(d) => d.errors.into_iter().map(|e| e.kind).collect(),
        }
    };
    for query in [
        "WHEN $p THEN RETURN 1 AS x ELSE CREATE ()",
        "WHEN $p THEN CREATE () ELSE RETURN 1 AS x",
        "WHEN $p THEN RETURN 1 AS x WHEN $q THEN CREATE ()",
        "WHEN $p THEN RETURN * ELSE CREATE ()",
        "WHEN $p THEN RETURN 1 AS x ELSE CREATE () NEXT RETURN x",
        "CALL () { WHEN $p THEN RETURN 1 AS x ELSE CREATE () } RETURN x",
        "MATCH (n) WHERE EXISTS { WHEN $p THEN MATCH (n)-->(m) RETURN m ELSE MATCH (n) } RETURN n",
        "RETURN 1 AS y NEXT WHEN $p THEN RETURN y AS x ELSE CREATE ()",
    ] {
        let error = analyze(query).unwrap_err();
        check!(
            error.kind == ErrorKind::UnionColumnMismatch,
            "query: {query}"
        );
        check!(
            sema_kinds(query).contains(&ErrorKind::UnionColumnMismatch),
            "query: {query}"
        );
    }

    for query in [
        "WHEN $p THEN RETURN 1 AS x ELSE RETURN 2 AS x",
        "WHEN $p THEN RETURN 1 AS x WHEN $q THEN RETURN 2 AS x",
        "WHEN $p THEN CREATE () ELSE CREATE ()",
        "WHEN $p THEN CREATE () WHEN $q THEN MERGE ()",
        "CALL () { WHEN $p THEN RETURN 1 AS x ELSE RETURN 2 AS x } RETURN x",
    ] {
        check!(sema_kinds(query).is_empty(), "query: {query}");
        // `WHEN` has no HIR form yet; it must fail for that reason alone.
        let error = analyze(query).unwrap_err();
        check!(
            matches!(&error.kind, ErrorKind::Unsupported { production } if production.contains("WHEN")),
            "query: {query}, got: {:?}",
            error.kind
        );
    }
}

/// A local definition name may be defined once per query, whatever its
/// scope and kind, as in Neo4j (GQL 42I77); a built-in may be shadowed (#224).
///
/// Unit: `sema::analyze()`, `hir::lower::lower()`
/// Precondition: Two functions or two procedures of one name; a function
///               and a procedure of one name; one name in an outer query and
///               a `CALL { … }` body, in two sibling `CALL { … }` bodies, and
///               in a function body; names differing in case; a definition
///               named like the built-in `abs`.
/// Expectation: Each duplicate reports `DuplicateLocalDefinition` naming it,
///              at the second definition, in analysis and in the HIR
///              diagnostics; distinct names and the built-in name do not.
#[test]
fn analyze_duplicate_local_definitions() {
    use decypher::ErrorKind;

    let duplicate = |query: &str| {
        let ast = decypher::parse(query).unwrap();
        let sema = decypher::sema::analyze(&ast)
            .err()
            .map(|d| d.errors)
            .unwrap_or_default();
        let hir = decypher::hir::lower::lower(&ast, &LowerConfig::default())
            .err()
            .map(|d| d.errors)
            .unwrap_or_default();
        let find = |errors: &[decypher::CypherError]| {
            errors.iter().find_map(|e| match &e.kind {
                ErrorKind::DuplicateLocalDefinition { name, first_span } => {
                    Some((name.clone(), *first_span, e.span))
                }
                _ => None,
            })
        };
        let found = find(&sema);
        check!(found == find(&hir), "query: {query}");
        found
    };

    for (query, name) in [
        (
            "DEFINE FUNCTION f() = 1 DEFINE FUNCTION f() = 2 RETURN f() AS x",
            "f",
        ),
        (
            "DEFINE PROCEDURE p() { RETURN 1 AS a } \
             DEFINE PROCEDURE p() { RETURN 2 AS a } CALL p() YIELD a RETURN a",
            "p",
        ),
        (
            "DEFINE PROCEDURE f() { RETURN 1 AS a } DEFINE FUNCTION f() = 2 RETURN f() AS x",
            "f",
        ),
        (
            "DEFINE FUNCTION my.f() = 1 DEFINE FUNCTION my.f(x) = x RETURN my.f() AS x",
            "my.f",
        ),
        (
            "DEFINE FUNCTION f() = 1 CALL { DEFINE FUNCTION f() = 2 RETURN f() AS y } RETURN y",
            "f",
        ),
        (
            "CALL { DEFINE FUNCTION f() = 1 RETURN f() AS x } \
             CALL { DEFINE FUNCTION f() = 2 RETURN f() AS y } RETURN x, y",
            "f",
        ),
        (
            "DEFINE FUNCTION f() { DEFINE FUNCTION f() = 1 RETURN f() AS r } RETURN f() AS x",
            "f",
        ),
    ] {
        let Some((found, first_span, span)) = duplicate(query) else {
            panic!("query: {query}: no DuplicateLocalDefinition");
        };
        check!(found == name, "query: {query}");
        // The second definition is reported, pointing back at the first.
        check!(first_span.start < span.start, "query: {query}");
        check!(query[span.start..].starts_with("DEFINE"), "query: {query}");
    }

    for query in [
        "DEFINE FUNCTION f() = 1 DEFINE FUNCTION g() = 2 RETURN f() + g() AS x",
        // Local names are case-sensitive.
        "DEFINE FUNCTION f() = 1 DEFINE FUNCTION F() = 2 RETURN f() + F() AS x",
        // A local definition may shadow a built-in.
        "DEFINE FUNCTION abs(x) = x RETURN abs(-1) AS x",
        // Separate statements are separate queries.
        "DEFINE FUNCTION f() = 1 RETURN f() AS x; DEFINE FUNCTION f() = 2 RETURN f() AS x",
    ] {
        check!(duplicate(query).is_none(), "query: {query}");
    }
}

/// Calls to local functions and procedures are checked against their
/// definitions like calls to built-ins (#223).
///
/// Unit: `sema::analyze()`, `hir::lower::lower()`
/// Precondition: Calls with too few and too many arguments, with and
///               without defaults; an argument of a type its parameter does
///               not declare; a declared result type used where it does not
///               fit; a `YIELD` of a field a procedure does not declare or
///               return; calls to an outer definition from a `CALL { … }`
///               body and from a function body; matching calls.
/// Expectation: Each bad call reports `InvalidNumberOfArguments`,
///              `InvalidArgumentType` or `UnknownProcedureField`, in analysis
///              and in the HIR diagnostics; the matching calls report none
///              of them.
#[test]
fn analyze_local_calls() {
    use decypher::{ErrorKind, ValueTypes};

    let call_errors = |query: &str| {
        let ast = decypher::parse(query).unwrap();
        let checked = |errors: Vec<decypher::CypherError>| {
            errors
                .into_iter()
                .map(|e| e.kind)
                .filter(|kind| {
                    matches!(
                        kind,
                        ErrorKind::InvalidNumberOfArguments { .. }
                            | ErrorKind::InvalidArgumentType { .. }
                            | ErrorKind::UnknownProcedureField { .. }
                    )
                })
                .collect::<Vec<_>>()
        };
        let sema = decypher::sema::analyze(&ast).err().map(|d| d.errors);
        let hir = decypher::hir::lower::lower(&ast, &LowerConfig::default())
            .err()
            .map(|d| d.errors);
        let sema = checked(sema.unwrap_or_default());
        check!(sema == checked(hir.unwrap_or_default()), "query: {query}");
        sema
    };
    let arity = |name: &str, min: u16, max: u16, found: u16| ErrorKind::InvalidNumberOfArguments {
        name: name.into(),
        min,
        max: Some(max),
        found,
    };
    let unknown_field = |field: &str| ErrorKind::UnknownProcedureField {
        field: field.into(),
    };

    for (query, expected) in [
        (
            "DEFINE FUNCTION f(a, b) = a + b RETURN f(1) AS r",
            arity("f()", 2, 2, 1),
        ),
        (
            "DEFINE FUNCTION f(a, b) = a + b RETURN f(1, 2, 3) AS r",
            arity("f()", 2, 2, 3),
        ),
        (
            "DEFINE FUNCTION f(a, b = 1) = a + b RETURN f() AS r",
            arity("f()", 1, 2, 0),
        ),
        (
            "DEFINE FUNCTION f(a, b = 1) = a + b RETURN f(1, 2, 3) AS r",
            arity("f()", 1, 2, 3),
        ),
        (
            "DEFINE PROCEDURE p(n) :: (m) { RETURN n AS m } CALL p(1, 2) YIELD m RETURN m",
            arity("p", 1, 1, 2),
        ),
        (
            "DEFINE PROCEDURE p(n) :: (m) { RETURN n AS m } CALL p(1) YIELD nope RETURN nope",
            unknown_field("nope"),
        ),
        // Without declared outputs, the body's columns are the fields.
        (
            "DEFINE PROCEDURE p() { RETURN 1 AS a } CALL p() YIELD b RETURN b",
            unknown_field("b"),
        ),
        // A call in a `CALL { … }` body or a function body reaches the
        // outer definition.
        (
            "DEFINE FUNCTION f(a) = a CALL { RETURN f() AS x } RETURN x",
            arity("f()", 1, 1, 0),
        ),
        (
            "DEFINE FUNCTION f(a) = a DEFINE FUNCTION g() = f(1, 2) RETURN g() AS x",
            arity("f()", 1, 1, 2),
        ),
    ] {
        check!(call_errors(query) == vec![expected], "query: {query}");
    }

    // Declared types are checked, and give a call its result type.
    for (query, found) in [
        (
            "DEFINE FUNCTION f(x :: INTEGER) = x RETURN f('a') AS r",
            ValueTypes::STRING,
        ),
        (
            "DEFINE FUNCTION f() :: STRING = 'a' RETURN NOT f() AS r",
            ValueTypes::STRING,
        ),
        (
            "DEFINE PROCEDURE p(n :: LIST<INTEGER>) { RETURN n AS m } \
             CALL p(true) YIELD m RETURN m",
            ValueTypes::BOOLEAN,
        ),
    ] {
        let errors = call_errors(query);
        check!(
            matches!(errors.as_slice(), [ErrorKind::InvalidArgumentType { found: f, .. }] if *f == found),
            "query: {query}, got: {errors:?}"
        );
    }

    for query in [
        "DEFINE FUNCTION f(x :: INTEGER, y :: STRING = 'a') :: INTEGER = x \
         RETURN f(1) + f(2, 'b') AS r",
        // An integer is a valid float argument.
        "DEFINE FUNCTION f(x :: FLOAT) = x RETURN f(1) AS r",
        "DEFINE FUNCTION f(x :: INTEGER | STRING) = x RETURN f('a') AS r",
        "DEFINE PROCEDURE p(n :: INTEGER) :: (m :: INTEGER) { RETURN n + 1 AS m } \
         CALL p(1) YIELD m AS k RETURN k",
        "DEFINE PROCEDURE p() { RETURN 1 AS a } CALL p() YIELD a RETURN a",
        // Columns that are not known are not checked.
        "DEFINE PROCEDURE p() { MATCH (n) RETURN * } CALL p() YIELD n RETURN n",
        "DEFINE PROCEDURE p() { MATCH (n) SET n.x = 1 } CALL p() YIELD x RETURN x",
        // A local function hides a built-in, here one of a different arity.
        "DEFINE FUNCTION abs(x, y) = x RETURN abs(1, 2) AS r",
        "DEFINE FUNCTION f(a) = a CALL { RETURN f(1) AS x } RETURN x",
    ] {
        let errors = call_errors(query);
        check!(errors.is_empty(), "query: {query}, got: {errors:?}");
    }
    // Only trailing parameters may have a default.
    let ast = decypher::parse("DEFINE FUNCTION f(a = 1, b) = a + b RETURN f(1, 2) AS r").unwrap();
    let err = decypher::sema::analyze(&ast).unwrap_err().to_string();
    check!(err.contains("parameter `b` has no default"), "error: {err}");
    let ast = decypher::parse("DEFINE FUNCTION f(a, b = 1) = a + b RETURN f(1) AS r").unwrap();
    check!(decypher::sema::analyze(&ast).is_ok());
}

/// Query options do not change what a statement lowers to.
///
/// Unit: `analyze()`
/// Precondition: `MATCH (n) DETACH DELETE n` with `EXPLAIN`, `PROFILE` and
/// `CYPHER runtime=pipelined` before it.
/// Expectation: Each analyzes to the operations of the bare statement,
/// a delete included: `EXPLAIN` does not turn the HIR into a read.
#[test]
fn query_options_lower_like_the_bare_statement() {
    let kinds = |query: &str| -> Vec<String> {
        analyze(query)
            .unwrap_or_else(|e| panic!("{query}: {e}"))
            .parts
            .iter()
            .flat_map(|part| &part.operations)
            .map(|op| {
                format!("{op:?}")
                    .split(['(', ' '])
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    };
    let bare = kinds("MATCH (n) DETACH DELETE n");
    check!(bare.iter().any(|kind| kind == "Delete"));
    for prefix in ["EXPLAIN", "PROFILE", "CYPHER runtime=pipelined"] {
        check!(kinds(&format!("{prefix} MATCH (n) DETACH DELETE n")) == bare);
    }
}

/// Operations follow the source order of reading and updating clauses.
///
/// Unit: `analyze()` / clause lowering order
/// Precondition: Write clauses before later read clauses, in a single part
///               and in the final part of a multi-part query.
/// Expectation: The operations come in source order, not reads first.
#[test]
fn analyze_keeps_clause_order() {
    let names = |query: &str| -> Vec<&'static str> {
        analyze(query)
            .unwrap()
            .parts
            .iter()
            .flat_map(|part| &part.operations)
            .map(|op| match op {
                Operation::Match(_) => "Match",
                Operation::Create(_) => "Create",
                Operation::Set(_) => "Set",
                Operation::CallSubquery(_) => "Call",
                Operation::Project(_) => "Project",
                Operation::Return(_) => "Return",
                _ => "Other",
            })
            .collect()
    };
    check!(names("CREATE (a:A) MATCH (b) RETURN b") == ["Create", "Match", "Project", "Return"]);
    check!(
        names("MATCH (b) SET b.x = 1 MATCH (c) RETURN c")
            == ["Match", "Set", "Match", "Project", "Return"]
    );
    check!(
        names("MATCH (b) SET b.x = 1 CALL { MATCH (z) RETURN z } RETURN z")
            == ["Match", "Set", "Call", "Project", "Return"]
    );
    check!(
        names("MATCH (b) WITH b SET b.x = 1 MATCH (c) RETURN c")
            == ["Match", "Project", "Set", "Match", "Project", "Return"]
    );
}

/// `CALL { … }` without a scope clause imports only what its importing
/// `WITH` names: "Variables from the outer scope must be explicitly imported
/// into the inner scope of the CALL subquery" (Cypher 25 manual).
///
/// Unit: `analyze()` and `sema::analyze()` / `CALL { … }` imports
/// Precondition: Scope-less subqueries with and without an importing `WITH`,
///               per `UNION` branch, with a scope clause, and with `EXISTS`.
/// Expectation: Only imported variables are visible; an inner `MATCH (a)`
///              binds a fresh `a`; `EXISTS { … }` still sees outer variables.
#[test]
fn analyze_call_subquery_imports_explicitly() {
    use decypher::ErrorKind;
    let imported = |query: &str| -> usize {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let ast = decypher::parse(query).unwrap();
        check!(decypher::sema::analyze(&ast).is_ok(), "query: {query}");
        hir.parts
            .iter()
            .flat_map(|part| &part.operations)
            .find_map(|op| match op {
                Operation::CallSubquery(call) => Some(call.imported_bindings.len()),
                _ => None,
            })
            .unwrap()
    };
    check!(imported("MATCH (a) CALL { MATCH (a)-->(b) RETURN b } RETURN b") == 0);
    check!(imported("MATCH (a), (c) CALL { WITH a MATCH (a)-->(b) RETURN b } RETURN b") == 1);
    check!(imported("MATCH (a), (c) CALL { WITH a, c RETURN 1 AS x } RETURN x") == 2);
    check!(imported("MATCH (a) CALL { WITH 1 AS y RETURN y } RETURN y") == 0);
    check!(imported("MATCH (a) CALL { WITH * RETURN 1 AS y } RETURN y") == 1);
    check!(imported("MATCH (a), (c) CALL (*) { RETURN a.x AS y } RETURN y") == 2);
    check!(imported("MATCH (a) CALL (a) { WITH a WHERE a.x > 1 RETURN a.x AS y } RETURN y") == 1);
    check!(
        imported(
            "MATCH (a) CALL { WITH a MATCH (m) WHERE EXISTS { MATCH (a)-->(m) } RETURN m } RETURN m"
        ) == 1
    );
    check!(
        imported("MATCH (a) CALL { WITH a RETURN a.x AS y UNION WITH a RETURN a.z AS y } RETURN y")
            == 1
    );

    let unresolved = |query: &str| {
        let error = analyze(query).unwrap_err();
        check!(
            matches!(&error.kind, ErrorKind::UnresolvedVariable { name } if name == "a"),
            "query: {query}, got: {error}"
        );
        let ast = decypher::parse(query).unwrap();
        let errors = decypher::sema::analyze(&ast).unwrap_err().errors;
        check!(
            matches!(&errors[0].kind, ErrorKind::UnresolvedVariable { name } if name == "a"),
            "query: {query}, got: {errors:?}"
        );
    };
    unresolved("MATCH (a) CALL { RETURN a.x AS z } RETURN z");
    // Each `UNION` branch imports on its own.
    unresolved("MATCH (a) CALL { WITH a RETURN a.x AS y UNION RETURN a.z AS y } RETURN y");
    // A `WITH` after the first clause does not import.
    unresolved("MATCH (a) CALL { UNWIND [1] AS x WITH a RETURN a.x AS y } RETURN y");
}

/// An importing `WITH` "can consist only of direct references to outside
/// variables", and "It is not possible to follow an importing WITH clause
/// with any of the following clauses: DISTINCT, ORDER BY, WHERE, SKIP, and
/// LIMIT" (Cypher 25 manual).
///
/// Unit: `analyze()` and `sema::analyze()` / importing `WITH`
/// Precondition: Importing `WITH`s (also `WITH *`) that mix in expressions or
///               aliases, or have `WHERE`, `ORDER BY`, `SKIP`, `LIMIT` or
///               `DISTINCT`.
/// Expectation: `InvalidClauseComposition` at the `WITH`, from both passes.
#[test]
fn analyze_rejects_invalid_importing_with() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (n) CALL { WITH n, 1 AS x RETURN x } RETURN x",
        "MATCH (n) CALL { WITH n, n.x AS x RETURN x } RETURN x",
        "MATCH (n) CALL { WITH *, n AS m RETURN m.x AS x } RETURN x",
        "MATCH (n) CALL { WITH * WHERE n.x > 1 RETURN n.x AS x } RETURN x",
        "MATCH (n) CALL { WITH DISTINCT * RETURN n.x AS x } RETURN x",
        "MATCH (n) CALL { WITH n WHERE n.x > 1 RETURN n.x AS x } RETURN x",
        "MATCH (n) CALL { WITH n ORDER BY n.x RETURN n.x AS x } RETURN x",
        "MATCH (n) CALL { WITH n SKIP 1 RETURN n.x AS x } RETURN x",
        "MATCH (n) CALL { WITH n LIMIT 1 RETURN n.x AS x } RETURN x",
        "MATCH (n) CALL { WITH DISTINCT n RETURN n.x AS x } RETURN x",
        "MATCH (n) CALL { RETURN 1 AS x UNION WITH n WHERE n.x > 1 RETURN 2 AS x } RETURN x",
    ] {
        let at = query.find("WITH").unwrap();
        let error = analyze(query).unwrap_err();
        check!(
            matches!(error.kind, ErrorKind::InvalidClauseComposition { .. }),
            "query: {query}, got: {error}"
        );
        check!(error.span.start == at, "query: {query}");
        let ast = decypher::parse(query).unwrap();
        let errors = decypher::sema::analyze(&ast).unwrap_err().errors;
        check!(
            errors.iter().any(
                |e| matches!(e.kind, ErrorKind::InvalidClauseComposition { .. })
                    && e.span.start == at
            ),
            "query: {query}, got: {errors:?}"
        );
    }
}

/// An importing `WITH *` imports every outer variable; Neo4j 5.26 and 2026.x
/// accept it alone, followed by direct references, and per `UNION` branch.
///
/// Unit: `analyze()` and `sema::analyze()` / importing `WITH *`
/// Precondition: `CALL { WITH * … }`, `CALL { WITH *, n … }`, `n AS n`, and
///               a repeated column `CALL { WITH n, n … }`.
/// Expectation: Both passes accept the first, importing every outer variable,
///              and both reject `WITH n, n` as a redeclaration.
#[test]
fn analyze_call_subquery_imports_star() {
    let imported = |query: &str| -> usize {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let ast = decypher::parse(query).unwrap();
        let sema = decypher::sema::analyze(&ast);
        check!(sema.is_ok(), "query: {query}, got: {:?}", sema.err());
        hir.parts
            .iter()
            .flat_map(|part| &part.operations)
            .find_map(|op| match op {
                Operation::CallSubquery(call) => Some(call.imported_bindings.len()),
                _ => None,
            })
            .unwrap()
    };
    check!(imported("MATCH (n) CALL { WITH * RETURN n.x AS x } RETURN x") == 1);
    check!(imported("MATCH (n) CALL { WITH *, n RETURN n.x AS x } RETURN x") == 1);
    check!(imported("MATCH (n), (m) CALL { WITH *, m RETURN m.x AS x } RETURN x") == 2);
    check!(imported("MATCH (n) CALL { WITH n AS n RETURN n.x AS x } RETURN x") == 1);
    check!(imported("CALL { WITH * RETURN 1 AS x } RETURN x") == 0);
    check!(
        imported(
            "MATCH (n), (m) CALL { WITH * RETURN n.x AS x UNION WITH m RETURN m.y AS x } RETURN x"
        ) == 2
    );

    let query = "MATCH (n) CALL { WITH n, n RETURN n.x AS x } RETURN x";
    check!(analyze(query).is_err(), "query: {query}");
    let ast = decypher::parse(query).unwrap();
    check!(decypher::sema::analyze(&ast).is_err(), "query: {query}");
}

/// A nested `FOREACH` stays inside the `FOREACH` around it.
///
/// Unit: `analyze()`
/// Precondition: `FOREACH (a IN [1] | FOREACH (b IN [2] | SET n.v = b))`.
/// Expectation: The part has one top-level Foreach, whose only operation is
///              the inner Foreach, which holds the Set.
#[test]
fn analyze_nested_foreach_stays_inside() {
    let hir = analyze("MATCH (n) FOREACH (a IN [1] | FOREACH (b IN [2] | SET n.v = b))").unwrap();
    let foreaches: Vec<_> = hir.parts[0]
        .operations
        .iter()
        .filter_map(|op| match op {
            Operation::Foreach(f) => Some(f),
            _ => None,
        })
        .collect();
    check!(foreaches.len() == 1);
    let [Operation::Foreach(inner)] = foreaches[0].operations.as_slice() else {
        panic!(
            "expected one nested Foreach, got {:?}",
            foreaches[0].operations
        );
    };
    check!(matches!(inner.operations.as_slice(), [Operation::Set(_)]));
}

/// A `MERGE` inside `FOREACH` keeps its `ON CREATE` and `ON MATCH` actions.
///
/// Unit: `analyze()`
/// Precondition: `FOREACH (… | MERGE … ON CREATE SET … ON MATCH SET …)`.
/// Expectation: The Merge in the Foreach has one item in `on_create` and one
///              in `on_match`.
#[test]
fn analyze_foreach_merge_keeps_actions() {
    let hir = analyze(
        "MATCH (n) FOREACH (a IN [1] | MERGE (m:M {k: a}) ON CREATE SET m.c = 1 ON MATCH SET m.d = 2)",
    )
    .unwrap();
    let foreach = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| match op {
            Operation::Foreach(f) => Some(f),
            _ => None,
        })
        .expect("expected a Foreach operation");
    let [Operation::Merge(merge)] = foreach.operations.as_slice() else {
        panic!("expected one Merge, got {:?}", foreach.operations);
    };
    check!(merge.on_create.len() == 1);
    check!(merge.on_match.len() == 1);
}

/// The variable of a `FOREACH`, and what its updates bind, are not visible
/// after it.
///
/// Unit: `analyze()`
/// Precondition: `RETURN` of the `FOREACH` variable, and of a node its
///               `CREATE` binds.
/// Expectation: Both are errors.
#[test]
fn analyze_foreach_variables_do_not_leak() {
    for query in [
        "MATCH (n) FOREACH (x IN [1] | SET n.v = x) RETURN x",
        "MATCH (n) FOREACH (a IN [1] | CREATE (m:M)) RETURN m",
    ] {
        check!(analyze(query).is_err(), "query: {query}");
    }
}

/// An aggregating item built from a grouping key reads the key's column,
/// not the variable that aggregation removes.
///
/// Unit: `analyze()`
/// Precondition: `RETURN n.a, n.a + count(*)`, `RETURN n.a AS k, n.a +
///               count(*) AS c` and `RETURN n, n.a + count(*)`.
/// Expectation: In the Project after the Aggregate, the computed item reads
///              the first key's binding, never the matched `n`.
#[test]
fn analyze_computed_aggregate_reads_key_column() {
    for query in [
        "MATCH (n) RETURN n.a, n.a + count(*)",
        "MATCH (n) RETURN n.a AS k, n.a + count(*) AS c",
        "MATCH (n) RETURN n, n.a + count(*)",
    ] {
        let hir = analyze(query).unwrap();
        let ops = &hir.parts[0].operations;
        let n = find_match_operation(ops).pattern.nodes[0].binding.unwrap();
        let key = ops
            .iter()
            .find_map(|op| match op {
                Operation::Aggregate(a) => Some(a.grouping_keys[0].alias),
                _ => None,
            })
            .expect("expected an Aggregate operation");
        check!(key != n);
        let project = ops
            .iter()
            .find_map(|op| match op {
                Operation::Project(p) => Some(p),
                _ => None,
            })
            .expect("expected a Project operation");
        let kind = |id| &hir.arenas.expressions.get(id).kind;
        let ExprKind::Binary { left, .. } = kind(project.items[1].expression) else {
            panic!("query: {query}: expected a Binary computed item");
        };
        // `n.a` is the key itself, or a property of the key `n`.
        let read = match kind(*left) {
            ExprKind::Property { base, .. } => kind(*base),
            other => other,
        };
        check!(
            matches!(read, ExprKind::Binding(b) if *b == key),
            "query: {query}"
        );
    }
}

/// A standalone `CALL … YIELD … WHERE …` keeps its yields and its filter.
///
/// Unit: `analyze()`
/// Precondition: `CALL db.labels() YIELD label AS l WHERE l STARTS WITH 'A'`,
///               and a `WHERE` that names an unknown variable.
/// Expectation: A CallProcedure yielding `label` as one binding, then a
///              Filter; the unknown variable is an error.
#[test]
fn analyze_standalone_call_yield_where() {
    let hir = analyze("CALL db.labels() YIELD label AS l WHERE l STARTS WITH 'A'").unwrap();
    let [Operation::CallProcedure(call), Operation::Filter(_)] = hir.parts[0].operations.as_slice()
    else {
        panic!(
            "expected CallProcedure then Filter, got {:?}",
            hir.parts[0].operations
        );
    };
    check!(call.yields.len() == 1);
    check!(call.yields[0].field == "label");
    check!(analyze("CALL db.labels() YIELD label WHERE nope STARTS WITH 'A'").is_err());
}

/// The `sema` checks bind the row variable of `LOAD CSV`.
///
/// Unit: `sema::analyze()`
/// Precondition: `LOAD CSV WITH HEADERS FROM 'f' AS row RETURN row.name`,
///               and a source that reads its own row variable.
/// Expectation: The first is accepted; the second reports `row` unresolved.
#[test]
fn sema_load_csv_binds_row() {
    let ok = "LOAD CSV WITH HEADERS FROM 'f' AS row RETURN row.name";
    check!(decypher::sema::analyze(&decypher::parse(ok).unwrap()).is_ok());
    let self_ref = "LOAD CSV FROM row AS row RETURN row";
    check!(decypher::sema::analyze(&decypher::parse(self_ref).unwrap()).is_err());
}

/// The variables of a quantified path pattern are lists outside the group
/// and single entities inside it.
///
/// Unit: `analyze()` and `sema::analyze()`
/// Precondition: Group variables used as entities after the pattern, and
///               used as entities and as lists where each is valid.
/// Expectation: The misuses are errors; the valid uses are accepted.
#[test]
fn analyze_quantified_group_variables_are_lists() {
    for query in [
        "MATCH (a)((x)-[r]->(y))+(b) RETURN x.name",
        "MATCH (a)((x)-[r]->(y))+(b) WHERE x.name = 'a' RETURN 1",
        "MATCH (a)((x)-[r]->(y))+(b) MATCH (x) RETURN x",
        "MATCH (a)((x)-[r]->(y))+(b) RETURN r.w",
    ] {
        check!(analyze(query).is_err(), "query: {query}");
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_err(),
            "query: {query}"
        );
    }
    for query in [
        "MATCH (a)((x)-[r]->(y) WHERE x.p = y.p AND r.w > 1)+(b) RETURN size(x), x[0].name, [n IN x | n.name], [e IN r | e.w]",
        "MATCH (a)((x WHERE x.p > 1)-[r]->(y))+(b) RETURN a",
    ] {
        check!(analyze(query).is_ok(), "query: {query}");
    }
    // A conflict inside the group is reported once.
    let conflict = "MATCH (a)((x)-[x]->(y))+(b) RETURN a";
    let errors = decypher::sema::analyze(&decypher::parse(conflict).unwrap()).unwrap_err();
    check!(errors.to_string().lines().count() == 1, "errors: {errors}");
}

/// A `MATCH` pattern may use one relationship variable twice, as Neo4j
/// accepts (it matches nothing); `CREATE` and `MERGE` may not re-bind one.
///
/// Unit: `analyze()` and `sema::analyze()`
/// Precondition: `r` twice in one `MATCH` pattern, in one and in two parts,
///               and twice in a `CREATE` and a `MERGE`.
/// Expectation: Both analyzers accept the `MATCH` queries and reject the
///              updating ones.
#[test]
fn analyze_accepts_relationship_twice_in_match() {
    for query in [
        "MATCH (a)-[r]->()-[r]->(a) RETURN r",
        "MATCH (a)-[r]->(), ()-[r]->(a) RETURN r",
    ] {
        check!(analyze(query).is_ok(), "query: {query}");
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok(),
            "query: {query}"
        );
    }
    for query in [
        "CREATE (a)-[r:T]->(b)-[r:T]->(c)",
        "MERGE (a)-[r:T]->(b)-[r:T]->(c)",
    ] {
        check!(analyze(query).is_err(), "query: {query}");
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_err(),
            "query: {query}"
        );
    }
}

/// A dynamic relationship type `$(…)` or `$all(…)` is exactly one type for
/// `CREATE` and `MERGE`; `$any(…)`, `A|B` and no type are not.
///
/// Unit: `analyze()` and `sema::analyze()`
/// Precondition: `CREATE` and `MERGE` with dynamic, alternative and missing
///               relationship types.
/// Expectation: The dynamic `$(…)` / `$all(…)` types are accepted; the others
///              are `InvalidRelationshipPattern` errors.
#[test]
fn analyze_accepts_dynamic_type_in_create_and_merge() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (a {id: $from}), (b {id: $to}) CREATE (a)-[r:$( $type )]->(b) RETURN r",
        "MATCH (a), (b) MERGE (a)-[r:$($type)]->(b) RETURN r",
        "MATCH (a), (b) CREATE (a)-[r:$all($type)]->(b) RETURN r",
    ] {
        check!(analyze(query).is_ok(), "query: {query}");
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok(),
            "query: {query}"
        );
    }
    for query in [
        "MATCH (a), (b) CREATE (a)-[r:$any($type)]->(b)",
        "MATCH (a), (b) MERGE (a)-[r:$any($type)]->(b)",
        "CREATE (a)-[r:A|B]->(b)",
        "MERGE (a)-[r]->(b)",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidRelationshipPattern { .. }),
            "query: {query}, got: {err}"
        );
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_err(),
            "query: {query}"
        );
    }
}

/// In an aggregating `RETURN`, `ORDER BY` may combine a projected
/// non-aggregate expression with an aggregate; the expression reads the
/// item's column.
///
/// Unit: `analyze()` and `sema::analyze()`
/// Precondition: TCK `ReturnOrderBy6 [5]`, which Neo4j accepts.
/// Expectation: Both analyzers accept it, and the sort key adds the first
///              item's column to the count's.
#[test]
fn analyze_order_by_projected_expression_with_aggregate() {
    let query = "MATCH (me: Person)--(you: Person) RETURN me.age + you.age, count(*) AS cnt \
                 ORDER BY me.age + you.age + count(*)";
    check!(decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok());
    let hir = analyze(query).unwrap();
    let ops = &hir.parts[0].operations;
    let aggregate = ops
        .iter()
        .find_map(|op| match op {
            Operation::Aggregate(a) => Some(a),
            _ => None,
        })
        .expect("expected an Aggregate operation");
    let sort = ops
        .iter()
        .find_map(|op| match op {
            Operation::Sort(s) => Some(s),
            _ => None,
        })
        .expect("expected a Sort operation");
    let ExprKind::Binary { left, right, .. } =
        hir.arenas.expressions.get(sort.items[0].expression).kind
    else {
        panic!("expected a binary sort key");
    };
    let key = aggregate.grouping_keys[0].alias;
    let count = aggregate.aggregates[0].alias;
    check!(matches!(hir.arenas.expressions.get(left).kind, ExprKind::Binding(b) if b == key));
    check!(matches!(hir.arenas.expressions.get(right).kind, ExprKind::Binding(b) if b == count));
}

/// The aggregate calls in the `ORDER BY` of an aggregating `WITH` see the
/// variables the `WITH` read, as Neo4j 2026.x accepts; other sort keys
/// still see only the columns.
///
/// Unit: `analyze()` and `sema::analyze()`
/// Precondition: TCK `WithOrderBy4 [13]` / `[14]` queries, sorting by an
///               aggregate that is no item, and one sorting by `a.num`.
/// Expectation: Both analyzers accept the first two, and the `Aggregate`
///              operation computes the sort aggregate into a hidden binding
///              that the sort reads; the third is an error.
#[test]
fn analyze_order_by_aggregate_sees_incoming_variables() {
    for query in [
        "MATCH (a:A) WITH a.num2 % 3 AS mod, min(a.num + a.num2) AS min \
         ORDER BY sum(a.num + a.num2) LIMIT 2 RETURN mod, min",
        "MATCH (a:A) WITH a, a.num + a.num2 AS sum WITH a.num2 % 3 AS mod, min(sum) AS min \
         ORDER BY sum(sum) LIMIT 2 RETURN mod, min",
    ] {
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok(),
            "query: {query}"
        );
        let hir = analyze(query).unwrap();
        let ops = &hir.parts[hir.parts.len() - 2].operations;
        let aggregate = ops
            .iter()
            .find_map(|op| match op {
                Operation::Aggregate(a) => Some(a),
                _ => None,
            })
            .expect("expected an Aggregate operation");
        check!(aggregate.aggregates.len() == 2, "query: {query}");
        let sort = ops
            .iter()
            .find_map(|op| match op {
                Operation::Sort(s) => Some(s),
                _ => None,
            })
            .expect("expected a Sort operation");
        let hidden = aggregate.aggregates[1].alias;
        check!(
            matches!(
                hir.arenas.expressions.get(sort.items[0].expression).kind,
                ExprKind::Binding(b) if b == hidden
            ),
            "query: {query}"
        );
    }
    let query = "MATCH (a:A) WITH a.num2 % 3 AS mod, min(a.num) AS min ORDER BY a.num RETURN mod";
    check!(analyze(query).is_err());
    check!(decypher::sema::analyze(&decypher::parse(query).unwrap()).is_err());
}

/// A hidden `ORDER BY` aggregate survives the `Project` that computes the
/// items around aggregates, so the `Sort` after it can read it.
///
/// Unit: `analyze()`
/// Precondition: An aggregating `RETURN` with a computed item
///               (`count(*) + 1`) sorted by an aggregate that is no item.
/// Expectation: The `Project` carries the hidden aggregate binding, and the
///              `Sort` reads it.
#[test]
fn analyze_order_by_aggregate_passes_project() {
    let hir = analyze("MATCH (a:A) RETURN a.x AS x, count(*) + 1 AS c ORDER BY sum(a.y)").unwrap();
    let ops = &hir.parts[0].operations;
    let hidden = ops
        .iter()
        .find_map(|op| match op {
            Operation::Aggregate(a) => a.aggregates.last().map(|item| item.alias),
            _ => None,
        })
        .expect("expected an Aggregate operation");
    let project = find_project_operation(ops);
    check!(project.items.iter().any(|item| item.alias == hidden));
    let sort = ops
        .iter()
        .find_map(|op| match op {
            Operation::Sort(s) => Some(s),
            _ => None,
        })
        .expect("expected a Sort operation");
    check!(matches!(
        hir.arenas.expressions.get(sort.items[0].expression).kind,
        ExprKind::Binding(b) if b == hidden
    ));
}

/// `MATCH (n) SET n[$key] = $value RETURN n` lowers to a SetDynamicProperty item.
///
/// Unit: `analyze()`
/// Precondition: SET clause uses a parameter as a dynamic property key.
/// Expectation: `analyze` returns `Ok` and the Set operation contains a
///              `SetDynamicProperty` item.
#[test]
fn analyze_set_dynamic_property_key() {
    use decypher::hir::ops::{Operation, SetItem};
    let hir = analyze("MATCH (n) SET n[$key] = $value RETURN n").unwrap();
    assert_eq!(hir.parts.len(), 1);
    let set_op = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| {
            if let Operation::Set(s) = op {
                Some(s)
            } else {
                None
            }
        })
        .expect("expected a Set operation");
    assert_eq!(set_op.items.len(), 1);
    assert!(
        matches!(set_op.items[0], SetItem::SetDynamicProperty { .. }),
        "expected SetDynamicProperty item, got {:?}",
        set_op.items[0]
    );
}

/// `MERGE … ON CREATE SET p.name = $name ON MATCH SET p.lastSeenAt = datetime()` lowers successfully.
///
/// Unit: `analyze()`
/// Precondition: MERGE with ON CREATE and ON MATCH SET actions using parameters.
/// Expectation: `analyze` returns `Ok` with one query part containing a Merge operation.
#[test]
fn analyze_merge_with_parameter_values() {
    use decypher::hir::ops::Operation;
    let hir = analyze(
        "MERGE (p:Person {externalId: $externalId}) \
         ON CREATE SET p.name = $name \
         ON MATCH SET p.lastSeenAt = datetime() \
         RETURN p",
    )
    .unwrap();
    assert_eq!(hir.parts.len(), 1);
    let has_merge = hir.parts[0]
        .operations
        .iter()
        .any(|op| matches!(op, Operation::Merge(_)));
    assert!(has_merge, "expected a Merge operation");
}

/// `MATCH (n) SET n.props[$key] = $value RETURN n` lowers to a SetDynamicProperty item.
///
/// Unit: `analyze()`
/// Precondition: SET clause chains a static property lookup with a dynamic key.
/// Expectation: `analyze` returns `Ok` and the Set operation contains a
///              `SetDynamicProperty` item.
#[test]
fn analyze_set_dynamic_property_key_after_lookup() {
    use decypher::hir::ops::{Operation, SetItem};
    let hir = analyze("MATCH (n) SET n.props[$key] = $value RETURN n").unwrap();
    assert_eq!(hir.parts.len(), 1);
    let set_op = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| {
            if let Operation::Set(s) = op {
                Some(s)
            } else {
                None
            }
        })
        .expect("expected a Set operation");
    assert_eq!(set_op.items.len(), 1);
    assert!(
        matches!(set_op.items[0], SetItem::SetDynamicProperty { .. }),
        "expected SetDynamicProperty item, got {:?}",
        set_op.items[0]
    );
}

/// `MATCH (n) SET n[$k1] = $v1, n[$k2] = $v2 RETURN n` lowers to two SetDynamicProperty items.
///
/// Unit: `analyze()`
/// Precondition: SET clause contains two dynamic-key assignments.
/// Expectation: `analyze` returns `Ok` and the Set operation contains two
///              `SetDynamicProperty` items.
#[test]
fn analyze_set_multiple_dynamic_property_keys() {
    use decypher::hir::ops::{Operation, SetItem};
    let hir = analyze("MATCH (n) SET n[$k1] = $v1, n[$k2] = $v2 RETURN n").unwrap();
    assert_eq!(hir.parts.len(), 1);
    let set_op = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| {
            if let Operation::Set(s) = op {
                Some(s)
            } else {
                None
            }
        })
        .expect("expected a Set operation");
    assert_eq!(set_op.items.len(), 2, "expected two Set items");
    for item in &set_op.items {
        assert!(
            matches!(item, SetItem::SetDynamicProperty { .. }),
            "expected SetDynamicProperty item, got {:?}",
            item
        );
    }
}

/// `MATCH (n) SET n["propName"] = $v RETURN n` lowers to a SetDynamicProperty item.
///
/// Unit: `analyze()`
/// Precondition: SET clause uses a string literal (not a parameter) as the property key.
/// Expectation: `analyze` returns `Ok` and the Set operation contains a
///              `SetDynamicProperty` item.
#[test]
fn analyze_set_dynamic_property_literal_key() {
    use decypher::hir::ops::{Operation, SetItem};
    let hir = analyze("MATCH (n) SET n[\"propName\"] = $v RETURN n").unwrap();
    assert_eq!(hir.parts.len(), 1);
    let set_op = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| {
            if let Operation::Set(s) = op {
                Some(s)
            } else {
                None
            }
        })
        .expect("expected a Set operation");
    assert_eq!(set_op.items.len(), 1);
    assert!(
        matches!(set_op.items[0], SetItem::SetDynamicProperty { .. }),
        "expected SetDynamicProperty item, got {:?}",
        set_op.items[0]
    );
}

/// `reduce` lowers to `ExprKind::Reduce` with the accumulator and element
/// variable bound for the reduction expression (#45).
///
/// Unit: `analyze()`
/// Precondition: `RETURN reduce(acc = 0, x IN [1, 2, 3] | acc + x) AS total`.
/// Expectation: The projection is `ExprKind::Reduce` and lowering succeeds.
#[test]
fn analyze_reduce_binds_accumulator_and_variable() {
    let hir = analyze("RETURN reduce(acc = 0, x IN [1, 2, 3] | acc + x) AS total").unwrap();
    let expr = find_first_project_expression(&hir);
    let ExprKind::Reduce {
        accumulator,
        variable,
        init,
        ..
    } = expr
    else {
        panic!("expected Reduce, got {expr:?}");
    };
    check!(accumulator != variable);
    assert_integer_literal(&hir, *init, 0);
}

/// The `reduce` accumulator and element variable are not visible outside the
/// call (#45).
///
/// Unit: `analyze()`
/// Precondition: A projection references `x` next to a `reduce` binding `x`.
/// Expectation: `analyze` fails with an unresolved variable.
#[test]
fn analyze_reduce_variables_do_not_leak() {
    let err = analyze("RETURN reduce(s = 0, x IN [1] | s + x) AS t, x").unwrap_err();
    check!(err.to_string().contains("unresolved variable `x`"));
}

/// Collections of comprehensions and quantifiers are resolved in the
/// enclosing scope, so `x IN x` refers to the outer `x` (#41).
///
/// Unit: `analyze()`
/// Precondition: Comprehension and `any` whose variable shadows the
///               collection's variable name.
/// Expectation: `analyze` succeeds and the list comprehension's collection
///              is the outer binding, not the element variable.
#[test]
fn analyze_comprehension_collection_uses_enclosing_scope() {
    let hir = analyze("WITH [1, 2] AS x RETURN [x IN x WHERE x > 1] AS r").unwrap();
    let project = find_project_operation(&hir.parts.last().unwrap().operations);
    let expr = &hir.arenas.expressions.get(project.items[0].expression).kind;
    let ExprKind::ListComprehension(lc) = expr else {
        panic!("expected ListComprehension, got {expr:?}");
    };
    let collection = &hir.arenas.expressions.get(lc.collection).kind;
    check!(
        !matches!(collection, ExprKind::Binding(b) if *b == lc.variable),
        "collection must not be the element variable: {collection:?}"
    );

    analyze("WITH [1, 2] AS x RETURN any(x IN x WHERE x > 1) AS r").unwrap();
}

/// A variable bound by `UNWIND` after `WITH` is visible to later clauses
/// (#59).
///
/// Unit: `analyze()`
/// Precondition: `WITH collect(...) AS things UNWIND things AS arr WITH arr[0] …`.
/// Expectation: `analyze` succeeds.
#[test]
fn analyze_unwind_after_with_binds_alias() {
    analyze("UNWIND [[1]] AS l WITH l UNWIND l AS x RETURN x").unwrap();
    analyze("WITH collect([0, 1]) AS things UNWIND things AS arr WITH arr[0] AS e RETURN e")
        .unwrap();
}

/// `YIELD` items of an in-query call are bound for later clauses, and
/// `YIELD … WHERE` becomes a filter (#57).
///
/// Unit: `analyze()`
/// Precondition: In-query calls with plain and aliased yield items.
/// Expectation: Lowering succeeds, the call records its yields, and a
///              `Filter` follows the call when `WHERE` is present.
#[test]
fn analyze_in_query_call_binds_yields() {
    use decypher::hir::ops::{Operation, ProcedureYield};
    let hir = analyze("MATCH (n) CALL foo(n) YIELD x, y AS z WHERE x > 1 RETURN x, z").unwrap();
    let ops = &hir.parts[0].operations;
    let call = ops
        .iter()
        .find_map(|op| match op {
            Operation::CallProcedure(c) => Some(c),
            _ => None,
        })
        .expect("expected a CallProcedure operation");
    check!(call.args.len() == 1);
    let fields: Vec<_> = call
        .yields
        .iter()
        .map(|y: &ProcedureYield| y.field.as_str())
        .collect();
    check!(fields == ["x", "y"]);
    check!(ops.iter().any(|op| matches!(op, Operation::Filter(_))));
}

/// Variables introduced by a pattern comprehension's pattern are visible in
/// its `WHERE` and map expression (#61).
///
/// Unit: `analyze()`
/// Precondition: Pattern comprehensions that use pattern-bound `b` and `r`.
/// Expectation: `analyze` succeeds.
#[test]
fn analyze_pattern_comprehension_binds_pattern_variables() {
    analyze("MATCH (n) RETURN [(n)-[:T]->(b) | b.name] AS list").unwrap();
    analyze("MATCH (n) RETURN [(n)-[r:T]->() WHERE r.x > 1 | r.name] AS list").unwrap();
}

/// Variables introduced by a pattern comprehension do not leak into the
/// enclosing query (#61).
///
/// Unit: `analyze()`
/// Precondition: Projections referencing `b`/`p` next to a pattern
///               comprehension that binds them.
/// Expectation: `analyze` fails with an unresolved variable.
#[test]
fn analyze_pattern_comprehension_variables_do_not_leak() {
    for (query, var) in [
        ("MATCH (n) RETURN [(n)-->(b) | b] AS l, b", "b"),
        ("MATCH (n) WITH [(n)-->(b) | b] AS l RETURN b", "b"),
        ("MATCH (n) RETURN [p = (n)-->() | p] AS l, p", "p"),
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string()
                .contains(&format!("unresolved variable `{var}`")),
            "query: {query}, got: {err}"
        );
    }
}

/// Update and projection targets must already be bound (#77).
///
/// Unit: `analyze()`
/// Precondition: `SET`/`REMOVE` label items, `SET x = …` and a map
///               projection on a variable that was never bound.
/// Expectation: `analyze` fails with an unresolved variable.
#[test]
fn analyze_unbound_update_targets_are_reported() {
    for query in [
        "MATCH (n) SET zz:Foo RETURN n",
        "MATCH (n) REMOVE zz:Foo RETURN n",
        "MATCH (n) SET zz = {a: 1} RETURN n",
        "MATCH (n) RETURN zz {.a} AS m",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string().contains("unresolved variable `zz`"),
            "query: {query}, got: {err}"
        );
    }
    analyze("MATCH (n) SET n:Foo, n = {a: 1} RETURN n {.a}").unwrap();
}

/// A pattern variable that is already bound refers to the same entity, so
/// HIR reuses its binding instead of allocating a new one (#79).
///
/// Unit: `analyze()`
/// Precondition: `n` bound by one MATCH and used again in a second MATCH;
///               `a` bound by MATCH and used again in CREATE.
/// Expectation: Exactly one pattern binding exists for each variable.
#[test]
fn analyze_reuses_bindings_for_repeated_pattern_variables() {
    use decypher::hir::binding::BindingKind;
    for (query, var) in [
        ("MATCH (n) MATCH (n)-->(m) RETURN m", "n"),
        ("MATCH (a) CREATE (a)-[:R]->(b) RETURN b", "a"),
    ] {
        let hir = analyze(query).unwrap();
        let pattern_bindings = hir
            .arenas
            .bindings
            .iter()
            .filter(|(_, b)| b.name == var && b.kind == BindingKind::PatternBound)
            .count();
        check!(pattern_bindings == 1, "query: {query}");
    }
}

/// `MERGE p = …` binds the path variable like `MATCH p = …` (#67).
///
/// Unit: `analyze()`
/// Precondition: A path variable introduced by MERGE and returned.
/// Expectation: `analyze` succeeds.
#[test]
fn analyze_merge_binds_path_variable() {
    analyze("MERGE p = (a {num: 1}) RETURN p").unwrap();
    analyze("MERGE (a {num: 1}) MERGE (b {num: 2}) MERGE p = (a)-[:R]->(b) RETURN p").unwrap();
}

/// `CALL { … }` subqueries import outer variables through their leading
/// `WITH`, export their returned columns, and report errors in their body
/// instead of silently lowering to an empty query (#67).
///
/// Unit: `analyze()`
/// Precondition: Correlated and uncorrelated CALL subqueries, a UNION
///               subquery, and subqueries referencing unknown variables.
/// Expectation: Valid queries lower, with the exported columns recorded on
///              the `CallSubquery` operation; invalid ones fail.
#[test]
fn analyze_call_subquery_imports_and_exports() {
    use decypher::hir::ops::Operation;
    let hir = analyze(
        "MATCH (n) CALL { WITH n MATCH (n)-->(m) RETURN count(m) AS c, n AS same } RETURN n, c, same",
    )
    .unwrap();
    let call = hir.parts[0]
        .operations
        .iter()
        .find_map(|op| match op {
            Operation::CallSubquery(c) => Some(c),
            _ => None,
        })
        .expect("expected a CallSubquery operation");
    check!(call.exported_bindings.len() == 2);
    check!(!call.query.parts.is_empty());

    analyze("CALL { MATCH (n) RETURN n } RETURN n").unwrap();
    analyze("CALL { RETURN 1 AS a UNION RETURN 2 AS a } RETURN a").unwrap();

    for (query, var) in [
        ("CALL { RETURN zz AS a } RETURN a", "zz"),
        ("MATCH (n) CALL { WITH n CREATE (m) } RETURN n, m", "m"),
        (
            "MATCH (n) WHERE EXISTS { MATCH (m) WHERE m.v = zz } RETURN n",
            "zz",
        ),
        ("MATCH (n) WHERE EXISTS { (n)-->(m) } RETURN m", "m"),
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string()
                .contains(&format!("unresolved variable `{var}`")),
            "query: {query}, got: {err}"
        );
    }
}

/// Aggregates nested in larger expressions are computed by the `Aggregate`
/// operation, and a following `Project` builds the expression from them
/// instead of lowering it to an unknown function (#68).
///
/// Unit: `analyze()`
/// Precondition: Aggregates inside `abs(…)`, `… + 1` and `reduce(… collect(…) …)`,
///               next to a grouping key.
/// Expectation: `Aggregate` holds the inner aggregate calls; a `Project`
///              follows with one item per projected column.
#[test]
fn analyze_nested_aggregates_are_lowered_through_projection() {
    for (query, functions, columns) in [
        ("MATCH (n) RETURN abs(sum(n.x)) AS s", vec!["sum"], 1),
        ("MATCH (n) RETURN count(n) + 1 AS c, n.k", vec!["count"], 2),
        (
            "MATCH (n) RETURN reduce(s = 0, x IN collect(n.v) | s + x) AS t",
            vec!["collect"],
            1,
        ),
    ] {
        let hir = analyze(query).unwrap();
        let ops = &hir.parts[0].operations;
        let aggregate = ops
            .iter()
            .find_map(|op| match op {
                Operation::Aggregate(a) => Some(a),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected an Aggregate operation: {query}"));
        let names: Vec<_> = aggregate
            .aggregates
            .iter()
            .map(|a| hir.arenas.functions.name_of(a.function).unwrap_or_default())
            .collect();
        check!(names == functions, "query: {query}");
        let project = find_project_operation(ops);
        check!(project.items.len() == columns, "query: {query}");
    }
}

/// `DISTINCT` is kept when a projection aggregates.
///
/// Unit: `analyze()`
/// Precondition: `WITH DISTINCT n.k AS k, collect(n) AS ns`.
/// Expectation: The `Project` after the `Aggregate` is distinct.
#[test]
fn analyze_distinct_survives_aggregation() {
    let hir = analyze("MATCH (n) WITH DISTINCT n.k AS k, collect(n) AS ns RETURN k").unwrap();
    let ops = &hir.parts[0].operations;
    check!(ops.iter().any(|op| matches!(op, Operation::Aggregate(_))));
    check!(find_project_operation(ops).distinct);
}

/// A projection that produces the same column name twice is reported (#84).
///
/// Unit: `analyze()`
/// Precondition: Duplicate aliases in RETURN, WITH and a CALL subquery, and
///               two unaliased `count(*)` items.
/// Expectation: `analyze` fails with a redeclared variable; distinct
///              unaliased columns such as `a.name, b.name` are fine.
#[test]
fn analyze_reports_duplicate_projection_columns() {
    for query in [
        "RETURN 1 AS a, 2 AS a",
        "WITH 1 AS a, 2 AS a RETURN a",
        "CALL { RETURN 1 AS a, 2 AS a } RETURN a",
        "MATCH (n) RETURN count(*), count(*)",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string().contains("redeclared"),
            "query: {query}, got: {err}"
        );
    }
    analyze("MATCH (a), (b) RETURN a.name, b.name").unwrap();
    analyze("RETURN 1, 2").unwrap();
}

/// Aliases are not visible to other items of the same projection (#85
/// review): the later `a` is still the matched node, and referencing an
/// alias defined in the same `WITH` fails.
///
/// Unit: `analyze()`
/// Precondition: A RETURN alias shadowing a node variable used again in the
///               same RETURN, and `WITH 1 AS a, a + 1 AS b`.
/// Expectation: The first lowers; the second fails with an unresolved `a`.
#[test]
fn analyze_aliases_are_not_visible_within_their_projection() {
    analyze("MATCH (a) RETURN a.id IS NOT NULL AS a, a IS NOT NULL AS b").unwrap();
    let err = analyze("WITH 1 AS a, a + 1 AS b RETURN b").unwrap_err();
    check!(err.to_string().contains("unresolved variable `a`"));
}

/// Label expressions beyond plain static labels lower to `LabelExpr` instead
/// of an "unsupported" error (#89, #91); static conjunctions and alternations
/// keep the label/type lists.
///
/// Unit: `analyze()`
/// Precondition: Label predicates with `|`, `%` and dynamic labels; node
///               patterns with `:A&B`, `:%`, `:!%`; relationships with
///               `:A|B` and `:!A`.
/// Expectation: `LabelCheck` / `label_expression` / `type_expression` for the
///              rich forms, `NodeLabels` / `labels` / `types` for static ones.
#[test]
fn analyze_label_expressions() {
    use decypher::hir::LabelExpr;
    for query in [
        "MATCH (n) WHERE n:Person|Movie RETURN n",
        "MATCH (n) WHERE n IS % RETURN n",
        "MATCH (n) WHERE n:$('L') RETURN n",
    ] {
        let hir = analyze(query).unwrap();
        check!(
            hir.arenas
                .expressions
                .iter()
                .any(|(_, e)| matches!(e.kind, ExprKind::LabelCheck { .. })),
            "query: {query}"
        );
    }

    let first_match = |query: &str| {
        let hir = analyze(query).unwrap();
        find_match_operation(&hir.parts[0].operations)
            .pattern
            .clone()
    };
    let pattern = first_match("MATCH (n:A&B) RETURN n");
    check!(pattern.nodes[0].labels.len() == 2);
    check!(pattern.nodes[0].label_expression.is_none());

    let pattern = first_match("MATCH (n:!%) RETURN n");
    check!(pattern.nodes[0].labels.is_empty());
    check!(
        pattern.nodes[0].label_expression == Some(LabelExpr::Not(Box::new(LabelExpr::Wildcard)))
    );

    let pattern = first_match("MATCH ()-[r:A|B]->() RETURN r");
    check!(pattern.relationships[0].types.len() == 2);
    check!(pattern.relationships[0].type_expression.is_none());

    let pattern = first_match("MATCH ()-[r:!A]->() RETURN r");
    check!(pattern.relationships[0].types.is_empty());
    check!(matches!(
        pattern.relationships[0].type_expression,
        Some(LabelExpr::Not(_))
    ));
}

/// `WITH` replaces the visible variables by its columns (#96).
///
/// Unit: `analyze()`
/// Precondition: Variables used after a `WITH` that did not project them,
///               including an unaliased `WITH n.name` that does not bind
///               `name`, and `ORDER BY` after `DISTINCT` or aggregation.
/// Expectation: `analyze` fails with an unresolved variable.
#[test]
fn analyze_with_hides_unprojected_variables() {
    for (query, var) in [
        ("MATCH (p)-->(m) WITH p RETURN m", "m"),
        ("MATCH (a), (b) WITH a, b WITH a RETURN b", "b"),
        ("MATCH (n) WITH n MATCH (n)-->(m) WITH n RETURN m", "m"),
        ("MATCH (a), (c) WITH a WITH a ORDER BY c RETURN a", "c"),
        ("MATCH (a) RETURN DISTINCT a.name ORDER BY a.age", "a"),
        (
            "MATCH (me)--(you) WITH count(you.age) AS agg ORDER BY me.age RETURN *",
            "me",
        ),
        ("MATCH (n) WITH count(*) AS c WHERE n.x > 1 RETURN c", "n"),
        (
            "MATCH (n) WITH n.x AS x CALL { RETURN n AS m } RETURN m",
            "n",
        ),
        ("MATCH (n), (m) WITH n RETURN *, m", "m"),
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string()
                .contains(&format!("unresolved variable `{var}`")),
            "query: {query}, got: {err}"
        );
    }
}

/// What stays visible across a `WITH` (#96): its columns, everything for
/// `WITH *`, and for its own `WHERE` and `ORDER BY` also the variables it
/// read, as long as aggregation (or, for `ORDER BY`, `DISTINCT`) did not
/// collapse the rows. `ORDER BY` after a narrowing projection may repeat a
/// projected expression.
///
/// Unit: `analyze()`
/// Precondition: Queries the openCypher TCK accepts (`WithWhere7`,
///               `WithOrderBy*`, `ReturnOrderBy*`).
/// Expectation: `analyze` succeeds.
#[test]
fn analyze_with_keeps_projected_and_readable_variables() {
    for query in [
        "MATCH (p)-->(m) WITH p, m.x AS x RETURN p, x",
        "MATCH (p)-->(m) WITH * RETURN p, m",
        "MATCH (p)-->(m) WITH *, m.x AS x RETURN p, m, x",
        "MATCH (a) WITH a.name2 AS name WHERE a.name2 = 'B' RETURN name",
        "MATCH (a) WITH DISTINCT a.name2 AS name WHERE a.name2 = 'B' RETURN name",
        "MATCH (a) WITH a.name AS name ORDER BY a.age RETURN name",
        "MATCH (a) RETURN a.name AS name ORDER BY a.age",
        "MATCH (a) RETURN DISTINCT a.name ORDER BY a.name",
        "MATCH (n) WITH n.k AS k, count(*) AS c WHERE c > 1 RETURN k",
        "MATCH (n) RETURN n.k, count(*) ORDER BY n.k, count(*)",
        "MATCH (n) WITH n CALL { WITH n RETURN n.x AS x } RETURN n, x",
        "MATCH (n) WITH n MATCH (n)-->(m) RETURN n, m",
    ] {
        if let Err(err) = analyze(query) {
            panic!("query: {query}, got: {err}");
        }
    }
}

/// Lowering reports aggregating items that use references which are not
/// grouping keys (#98), deciding what is an aggregate with the registry.
///
/// Unit: `analyze()` / `analyze_with_config()`
/// Precondition: `n.x + count(n)` without and with `n.x` as a grouping key;
///               an ungrouped property next to a registered aggregate.
/// Expectation: `AggregationMix` naming `n.x` where `n.x` is not a grouping
///              key; success otherwise.
#[test]
fn analyze_reports_implicit_grouping_keys() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (n) RETURN n.x + count(n)",
        "MATCH (n) WITH n.x + count(n) AS y RETURN y",
        "CALL { MATCH (n) RETURN n.x + count(n) AS y } RETURN y",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.kind
                == ErrorKind::AggregationMix {
                    non_grouping: vec!["n.x".into()]
                },
            "query: {query}, got: {err}"
        );
    }
    analyze("MATCH (n) RETURN n.x, n.x + count(n) AS y").unwrap();
    analyze("MATCH (n) RETURN n, n.x + count(n) AS y").unwrap();
    analyze("MATCH (n) WITH toUpper(n.name) AS k, count(*) AS c RETURN k, c").unwrap();

    let query = "MATCH (n) RETURN n.x + apoc.agg.percentiles(n.score) AS p";
    analyze(query).unwrap();
    let mut config = LowerConfig::default();
    config.catalog.register_aggregate("apoc.agg.percentiles");
    let err = decypher::analyze_with_config(query, &config).unwrap_err();
    check!(matches!(err.kind, ErrorKind::AggregationMix { .. }));
}

/// Variables passed through by `WITH *` / `RETURN *` are grouping keys of an
/// aggregating projection: the `Aggregate` groups by them and a trailing
/// `Project` still outputs them, and expressions over them are not implicit
/// grouping keys (#102 review).
///
/// Unit: `analyze()`
/// Precondition: `*` next to `count(*)`, `count(*) + 1` and `n.x + count(*)`.
/// Expectation: Lowering succeeds; every `Aggregate` groups by `n`.
#[test]
fn analyze_star_variables_are_grouping_keys() {
    for query in [
        "MATCH (n) RETURN DISTINCT *, count(*) AS c",
        "MATCH (n) RETURN *, count(*) + 1 AS c",
        "MATCH (n) RETURN *, n.x + count(*) AS c",
        "MATCH (n) WITH *, n.x + count(*) AS c RETURN n, c",
        "MATCH (n) WITH *, count(*) AS c RETURN n, c",
    ] {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let ops = &hir.parts[0].operations;
        let aggregate = ops
            .iter()
            .find_map(|op| match op {
                Operation::Aggregate(a) => Some(a),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected an Aggregate operation: {query}"));
        let keys: Vec<_> = aggregate
            .grouping_keys
            .iter()
            .map(|key| hir.arenas.bindings.get(key.alias).name.as_str())
            .collect();
        check!(keys == ["n"], "query: {query}");
        if let Some(Operation::Project(project)) = ops
            .iter()
            .rev()
            .find(|op| matches!(op, Operation::Project(_)))
        {
            check!(
                project.items[0].alias == aggregate.grouping_keys[0].alias,
                "query: {query}"
            );
        }
    }
}

/// A clause that introduces a variable whose name is already visible
/// reports a redeclaration (#102 review).
///
/// Unit: `analyze()`
/// Precondition: `UNWIND`, `YIELD` and `CALL { … }` rebinding a
///               visible name.
/// Expectation: `analyze` fails with a redeclared variable; rebinding after a
///              `WITH` that dropped the name is fine.
#[test]
fn analyze_reports_redeclared_clause_variables() {
    for query in [
        "UNWIND [1] AS x UNWIND [2] AS x RETURN x",
        "MATCH (n) UNWIND [1] AS n RETURN n",
        "MATCH (label) CALL db.labels() YIELD label RETURN label",
        "MATCH (n) CALL { RETURN 1 AS n } RETURN n",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string().contains("redeclared"),
            "query: {query}, got: {err}"
        );
    }
    analyze("MATCH (n) WITH n.x AS x UNWIND [1] AS n RETURN n, x").unwrap();
}

/// A `LOAD CSV` row may replace a visible variable of its own query, as in
/// Neo4j 2026.x (#243), but not one a subquery takes from its enclosing
/// query.
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: `LOAD CSV … AS row` over a matched or projected `row`; and
///               over a `row` imported by `CALL (row)` (also in a `UNION`
///               branch) or `CALL (*)`, or seen by `COUNT { … }`.
/// Expectation: Both analyzers accept the first and report the second as
///              redeclared; `RETURN row` after the rebinding reads the
///              `LOAD CSV` row, not the matched node.
#[test]
fn analyze_load_csv_may_replace_visible_names() {
    for query in [
        "MATCH (row) LOAD CSV FROM 'f' AS row RETURN row",
        "WITH 1 AS row LOAD CSV FROM 'f' AS row RETURN row",
    ] {
        analyze(query).unwrap();
        let parsed = decypher::parse(query).unwrap();
        check!(
            decypher::sema::analyze(&parsed).is_ok(),
            "query: {query}: sema rejects it"
        );
    }
    for query in [
        "MATCH (row) CALL (row) { LOAD CSV FROM 'f' AS row RETURN row AS r } RETURN r",
        "MATCH (row) CALL (row) { LOAD CSV FROM 'f' AS row RETURN row AS r UNION RETURN 1 AS r } RETURN r",
        "MATCH (row) CALL (*) { LOAD CSV FROM 'f' AS row RETURN row AS r } RETURN r",
        "MATCH (row) RETURN COUNT { LOAD CSV FROM 'f' AS row RETURN row } AS c",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string().contains("redeclared"),
            "query: {query}, got: {err}"
        );
        let parsed = decypher::parse(query).unwrap();
        check!(
            decypher::sema::analyze(&parsed).is_err(),
            "query: {query}: sema accepts it"
        );
    }

    let hir = analyze("MATCH (row) LOAD CSV FROM 'f' AS row RETURN row").unwrap();
    let ops = &hir.parts[0].operations;
    let matched = find_match_operation(ops).pattern.nodes[0].binding.unwrap();
    let row = ops
        .iter()
        .find_map(|op| match op {
            Operation::LoadCsv(l) => Some(l.variable),
            _ => None,
        })
        .expect("expected a LoadCsv operation");
    check!(row != matched);
    check!(matches!(find_first_project_expression(&hir), ExprKind::Binding(id) if *id == row));
}

/// `LET` may only introduce new variables (#240): it means `WITH *, … AS x`,
/// but a visible `x` is a redeclaration, as in Neo4j 2026.x.
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: `LET` rebinding a matched, unwound or earlier `LET` variable.
/// Expectation: Both analyzers report a redeclared variable; `LET` of new
///              names, and `WITH *, … AS x` over a visible `x`, still pass.
#[test]
fn analyze_let_rejects_visible_names() {
    for query in [
        "MATCH (n) LET n = 1 RETURN n",
        "LET a = 1 LET a = 2 RETURN a",
        "UNWIND [1] AS x LET y = x, x = 2 RETURN y",
        "MATCH (n) WITH n.x AS x LET x = 1 RETURN x",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string().contains("redeclared"),
            "query: {query}, got: {err}"
        );
        let parsed = decypher::parse(query).unwrap();
        check!(
            decypher::sema::analyze(&parsed).is_err(),
            "query: {query}: sema accepts it"
        );
    }
    for query in [
        "MATCH (n) LET m = 1 RETURN n, m",
        "UNWIND [1] AS x LET y = x RETURN y",
        "MATCH (n) WITH n.x AS x LET n = 1 RETURN n, x",
        "MATCH (n) WITH *, 1 AS n RETURN n",
        "MATCH (n) RETURN *, 1 AS n",
    ] {
        if let Err(err) = analyze(query) {
            panic!("query: {query}, got: {err}");
        }
        let parsed = decypher::parse(query).unwrap();
        check!(decypher::sema::analyze(&parsed).is_ok(), "query: {query}");
    }
}

/// An item of `WITH *, …` or `RETURN *, …` named like a visible variable
/// replaces it (#240): Neo4j returns one column `n` holding the item.
///
/// Unit: `analyze()`
/// Precondition: `UNWIND [1] AS n UNWIND [2] AS m RETURN *, 3 AS n`, and the
///               same through `WITH *, 3 AS n`.
/// Expectation: The result has the columns `m` and `n`, and `n` is the
///              item's binding, not the unwound one.
#[test]
fn analyze_star_item_replaces_visible_variable() {
    for query in [
        "UNWIND [1] AS n UNWIND [2] AS m RETURN *, 3 AS n",
        "UNWIND [1] AS n UNWIND [2] AS m WITH *, 3 AS n RETURN *",
    ] {
        let hir = analyze(query).unwrap();
        let ops = &hir.parts.last().unwrap().operations;
        let Some(Operation::Return(ret)) = ops.last() else {
            panic!("query: {query}: no Return in {ops:?}");
        };
        let bindings = &hir.arenas.bindings;
        let names: Vec<&str> = ret
            .columns
            .iter()
            .map(|&id| bindings.get(id).name.as_str())
            .collect();
        check!(names == ["m", "n"], "query: {query}");
        let n = bindings.get(ret.columns[1]);
        check!(
            n.introduced_at.start > query.find("3 AS n").unwrap(),
            "query: {query}"
        );
    }
}

/// Aggregates are only allowed in projection items and in the `WHERE` and
/// `ORDER BY` of an aggregating projection (#103).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: Aggregates in `MATCH … WHERE`, in `ORDER BY` after a
///               projection without aggregates, in a list comprehension
///               body, in procedure arguments and nested in an aggregate.
/// Expectation: Both analyzers report `AggregateNotAllowed`; aggregates in
///              their allowed places still pass.
#[test]
fn analyze_reports_misplaced_aggregates() {
    use decypher::ErrorKind;
    for (query, function) in [
        ("MATCH (a) WHERE count(a) > 10 RETURN a", "count"),
        ("MATCH (n) RETURN n.num1 ORDER BY max(n.num2)", "max"),
        (
            "MATCH (n) WITH n.num1 AS foo ORDER BY count(n) RETURN foo",
            "count",
        ),
        ("MATCH (n) RETURN [x IN [1, 2] | count(*)]", "count"),
        (
            "MATCH (n) CALL test.labels(count(n)) YIELD label RETURN label",
            "count",
        ),
        ("MATCH (n) RETURN count(count(*))", "count"),
        ("MATCH (n) SET n.c = count(*)", "count"),
        // `LET` items may not aggregate (#240).
        ("MATCH (n) LET c = count(*) RETURN c", "count"),
        ("MATCH (n) LET c = 1 + sum(n.x) RETURN c", "sum"),
    ] {
        let expected = ErrorKind::AggregateNotAllowed {
            function: function.into(),
        };
        let err = analyze(query).unwrap_err();
        check!(err.kind == expected, "query: {query}, got: {err}");
        let parsed = decypher::parse(query).unwrap();
        let sema = decypher::sema::analyze(&parsed).unwrap_err();
        check!(
            sema.errors.iter().any(|e| e.kind == expected),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    for query in [
        "MATCH (n) RETURN n.k, count(*) AS c ORDER BY count(*) DESC",
        "MATCH (n) WITH n.k AS k, count(*) AS c WHERE c > 1 RETURN k",
        "MATCH (n) RETURN reduce(s = 0, x IN collect(n.v) | s + x) AS t",
        "MATCH (n) WHERE COUNT { MATCH (n)-->() } > 1 RETURN n",
        "MATCH (n) WHERE EXISTS { MATCH (n)-->(m) RETURN count(m) AS c } RETURN n",
        "MATCH (n) RETURN CASE WHEN count(*) > 1 THEN 'many' ELSE 'one' END AS c",
    ] {
        if let Err(err) = analyze(query) {
            panic!("query: {query}, got: {err}");
        }
    }
}

/// Aggregating `ORDER BY` items may not use implicit grouping keys either,
/// but may use a projected expression whole.
///
/// Unit: `analyze()`
/// Precondition: An `ORDER BY` using part of a projected expression next to
///               an aggregate, and valid ones using a whole projected
///               expression, a grouping key and a column.
/// Expectation: `AggregationMix` for the first; success for the others.
#[test]
fn analyze_reports_implicit_grouping_keys_in_order_by() {
    use decypher::ErrorKind;
    let query = "MATCH (me)--(you) RETURN me.age + you.age, count(*) AS cnt \
         ORDER BY me.age + count(*)";
    let err = analyze(query).unwrap_err();
    check!(
        matches!(err.kind, ErrorKind::AggregationMix { .. }),
        "query: {query}, got: {err}"
    );
    analyze("MATCH (me)--(you) WITH me.age + you.age AS s, count(*) AS cnt ORDER BY me.age + you.age + count(*) RETURN *").unwrap();
    analyze("MATCH (n) RETURN n.k AS k, count(*) AS c ORDER BY k, c + count(*)").unwrap();
}

/// A pattern predicate cannot introduce variables: every named node or
/// relationship must already be bound (#104, TCK `Pattern1 [10]`).
///
/// Unit: `analyze()`
/// Precondition: Pattern predicates naming unbound nodes and relationships,
///               and ones over bound variables only.
/// Expectation: The first report the unbound name; the others pass and do
///              not leak bindings.
#[test]
fn analyze_pattern_predicates_need_bound_variables() {
    for (query, var) in [
        ("MATCH (n) WHERE (n)-[r]->(a) RETURN n", "a"),
        ("MATCH (n) WHERE (a)-->(n) RETURN n", "a"),
        ("MATCH (n) WHERE ()-[r]-() RETURN n", "r"),
        (
            "MATCH (n) WHERE (n)-[:REL]->(:C)<-[s:REL]-(a {num: 5}) RETURN n",
            "a",
        ),
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.to_string()
                .contains(&format!("unresolved variable `{var}`")),
            "query: {query}, got: {err}"
        );
    }
    analyze("MATCH (n), (m) WHERE (n)-->(m) RETURN n").unwrap();
    analyze("MATCH (n)-[r]->(m) WHERE NOT (m)-[r]->(n) RETURN COUNT { (n)-->() } AS d").unwrap();
}

/// `COUNT { pattern }` lowers like `EXISTS { pattern }`: its new variables
/// are local, and it sees the enclosing ones (#107).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: `COUNT { (n)-->(m) WHERE m.x > 1 }` over a bound `n`, and a
///               query using `m` outside it.
/// Expectation: The first passes both analyzers; the second reports `m`.
#[test]
fn analyze_count_pattern_subquery() {
    let query = "MATCH (n) WHERE COUNT { (n)-->(m) WHERE m.x > 1 } > 2 RETURN n";
    analyze(query).unwrap();
    decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap();

    let err = analyze("MATCH (n) RETURN COUNT { (n)-->(m) } AS c, m").unwrap_err();
    check!(err.to_string().contains("unresolved variable `m`"), "{err}");
}

/// Path variables must be new and cannot name a node or relationship of
/// their own pattern; `CREATE` / `MERGE` cannot re-create a bound node or
/// relationship (#108, TCK `VariableAlreadyBound`).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: Redeclared path variables, bound nodes standing alone or
///               given labels/properties in `CREATE`/`MERGE`, and bound
///               relationship variables in `CREATE`/`MERGE`.
/// Expectation: Both analyzers report a redeclaration; connecting to bound
///              nodes stays valid.
#[test]
fn analyze_reports_redeclared_pattern_variables() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (p)-->() MATCH p = ()-->() RETURN p",
        "WITH 1 AS p MATCH p = ()-->() RETURN p",
        "MATCH ()-[p]-(), p = ()-->() RETURN p",
        "MATCH p = (p)-->() RETURN p",
        "MATCH p = ()-[p*]->() RETURN p",
        "MATCH (a) CREATE (a)",
        "MATCH (a) MERGE (a)",
        "MATCH (a) CREATE (a {name: 'foo'})",
        "CREATE (n:Foo)-[:T1]->(), (n:Bar)-[:T2]->()",
        "CREATE (a:Foo) MERGE (a)-[r:KNOWS]->(a:Bar)",
        "MATCH ()-[r]->() CREATE ()-[r:T]->()",
        "MATCH (a)-[r]->(b) MERGE (a)-[r:T]->(b)",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::RedeclaredVariable { .. }),
            "query: {query}, got: {err}"
        );
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors
                .iter()
                .any(|e| matches!(e.kind, ErrorKind::RedeclaredVariable { .. })),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    for query in [
        "MATCH (a), (b) CREATE (a)-[:R]->(b)",
        "MATCH (a) MERGE (a)-[:R]->(b:Foo) RETURN b",
        "CREATE (a:Foo)-[:R]->(b), (b)-[:S]->(a)",
        "MATCH p = (a)-->(b) RETURN p, a, b",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
}

/// In a `FOREACH` body, the loop variable shadows a visible name, and a
/// `CREATE` / `MERGE` may re-create any bound name but the loop variable,
/// as Neo4j 5.26 or 2026.x accept (#242); only 5.26 accepts the paths.
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: The queries of #242, re-created relationships and paths
///               (`CREATE` and `MERGE`) in `FOREACH` bodies, and re-created
///               loop variables.
/// Expectation: Both analyzers accept the first; both report a redeclared
///              loop variable and a path created twice in one body, and
///              `MATCH (a) CREATE (a)` and `MATCH p = (a) MERGE p = (a)`
///              stay errors.
#[test]
fn analyze_foreach_body_shadows_bound_names() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (n) FOREACH (n IN [1] | CREATE (:A))",
        "MATCH (n) FOREACH (n IN [1] | CREATE (:A {v: n}))",
        "FOREACH (x IN [1] | FOREACH (x IN [2] | CREATE (:A)))",
        "MATCH (a) FOREACH (x IN [1] | CREATE (a))",
        "MATCH (a) FOREACH (x IN [1] | CREATE (a:L))",
        "MATCH (a) FOREACH (x IN [1] | MERGE (a))",
        "MATCH (a) FOREACH (x IN [1] | CREATE (a {v: 1}))",
        "FOREACH (x IN [1] | FOREACH (y IN [1] | CREATE (x)))",
        "MATCH ()-[r]->() FOREACH (x IN [1] | CREATE ()-[r:R]->())",
        "MATCH ()-[r]->() FOREACH (x IN [1] | MERGE ()-[r:R]->())",
        "MATCH p = (a) FOREACH (x IN [1] | CREATE p = (:A))",
        "MATCH p = (a) FOREACH (x IN [1] | MERGE p = (:A))",
        "WITH 1 AS p FOREACH (x IN [1] | CREATE p = (:A) FOREACH (n IN nodes(p) | SET n.v = 1))",
        "MATCH (n) FOREACH (n IN [1] | CREATE (:A {v: n})) RETURN n.name",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
    for query in [
        "FOREACH (x IN [1] | CREATE (x))",
        "FOREACH (x IN [1] | MERGE (x))",
        "FOREACH (x IN [1] | CREATE ()-[x:R]->())",
        "MATCH (a) FOREACH (a IN [1] | CREATE (a))",
        "FOREACH (x IN [1] | CREATE p = (:A) CREATE p = (:B))",
        "FOREACH (x IN [1] | MERGE p = (:A) MERGE p = (:B))",
        "FOREACH (p IN [1] | MERGE p = (:A))",
        "MATCH (a) CREATE (a)",
        "MATCH p = (a) MERGE p = (a) RETURN p",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::RedeclaredVariable { .. }),
            "query: {query}, got: {err}"
        );
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors
                .iter()
                .any(|e| matches!(e.kind, ErrorKind::RedeclaredVariable { .. })),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
}

/// A `FOREACH` variable and a node created in its body get bindings of
/// their own; the outer binding is visible again after the `FOREACH` (#242).
///
/// Unit: `analyze()`
/// Precondition: `MATCH (a), (n) FOREACH (n IN [1] | CREATE (a:A)) RETURN n`.
/// Expectation: The `FOREACH` variable differs from the matched `n`, the
///              created node from the matched `a`, and `RETURN n` reads the
///              matched `n`.
#[test]
fn analyze_foreach_rebinding_is_fresh() {
    let hir = analyze("MATCH (a), (n) FOREACH (n IN [1] | CREATE (a:A)) RETURN n").unwrap();
    let ops = &hir.parts[0].operations;
    let pattern = &find_match_operation(ops).pattern;
    let (a, n) = (
        pattern.nodes[0].binding.unwrap(),
        pattern.nodes[1].binding.unwrap(),
    );
    let foreach = ops
        .iter()
        .find_map(|op| match op {
            Operation::Foreach(f) => Some(f),
            _ => None,
        })
        .expect("expected a Foreach operation");
    check!(foreach.variable != n);
    let [Operation::Create(create)] = foreach.operations.as_slice() else {
        panic!("expected one Create, got {:?}", foreach.operations);
    };
    check!(create.pattern.nodes[0].binding.unwrap() != a);
    check!(matches!(find_first_project_expression(&hir), ExprKind::Binding(b) if *b == n));
}

/// Structural rules (#109): UNION columns and kinds, read-only subqueries,
/// relationships created by `CREATE`/`MERGE`, relationships matched twice,
/// `DELETE` targets, `WITH` aliases and `RETURN *` without variables.
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: One query per rule, from the openCypher TCK; and valid
///               counterparts.
/// Expectation: Both analyzers report the rule's error kind; the valid
///              queries pass.
#[test]
fn analyze_reports_structural_errors() {
    use decypher::ErrorKind;
    for (query, expected) in [
        (
            "RETURN 1 AS a UNION RETURN 2 AS b",
            ErrorKind::UnionColumnMismatch,
        ),
        ("MATCH (n) DELETE n:Person", ErrorKind::InvalidDeleteTarget),
        (
            "MATCH (a) WITH a, count(*) RETURN a",
            ErrorKind::MissingAlias,
        ),
        ("MATCH () RETURN *", ErrorKind::NoVariablesInScope),
    ] {
        let err = analyze(query).unwrap_err();
        check!(err.kind == expected, "query: {query}, got: {err}");
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors.iter().any(|e| e.kind == expected),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    for query in [
        "RETURN 1 AS a UNION RETURN 2 AS a UNION ALL RETURN 3 AS a",
        "MATCH (n) WHERE EXISTS { MATCH (n)-->(m) SET m.prop = 'fail' } RETURN n",
        "MATCH (n) RETURN COUNT { MATCH (n)-->(m) DELETE m } AS c",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidClauseComposition { .. }),
            "query: {query}, got: {err}"
        );
    }
    for query in [
        "CREATE ()-[:FOO*2]->()",
        "CREATE ()-->()",
        "CREATE ()-[:A|:B]->()",
        "CREATE (a)-[:FOO]-(b)",
        "CREATE (a)<-[:FOO]->(b)",
        "MATCH (a), (b) MERGE (a)-[NO_COLON]->(b)",
        "MERGE (a)-[:FOO*2]->(b)",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidRelationshipPattern { .. }),
            "query: {query}, got: {err}"
        );
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors
                .iter()
                .any(|e| matches!(e.kind, ErrorKind::InvalidRelationshipPattern { .. })),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    for query in [
        "RETURN 1 AS a, 2 AS b UNION RETURN 3 AS b, 4 AS a",
        "RETURN 1 AS a UNION ALL RETURN 2 AS a UNION ALL RETURN 3 AS a",
        "MATCH (a), (b) MERGE (a)-[:R]-(b)",
        "MATCH (a), (b) CREATE (a)<-[:R]-(b)",
        "MATCH (a)-[r*]->(b) RETURN r",
        "MATCH p = (a)-->(b) DELETE p",
        "MATCH (a) WITH a, count(*) AS c RETURN a, c",
        "MATCH () CREATE () WITH * CREATE ()",
        "MATCH (n) WHERE EXISTS { MATCH (n)-->(m) } RETURN n",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
}

/// Catalog-free checks (#110): `SKIP`/`LIMIT` values, parameter maps in
/// `MATCH`/`MERGE` patterns, `rand()` inside an aggregate, and variables used
/// as two kinds of entity.
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: One query per rule, mostly from the openCypher TCK; and
///               valid counterparts, including scopes that rebind a name.
/// Expectation: Both analyzers report the rule's error kind; the valid
///              queries pass.
#[test]
fn analyze_reports_constant_and_variable_kind_errors() {
    use decypher::ErrorKind;
    let skip_limit = ErrorKind::InvalidSkipLimit { reason: "" };
    let conflict = ErrorKind::VariableTypeConflict {
        name: String::new(),
        bound_as: decypher::VariableKind::Node,
        used_as: decypher::VariableKind::Node,
    };
    let checks = [
        ("MATCH (n) RETURN n SKIP n.count", &skip_limit),
        ("MATCH (n) RETURN n LIMIT -1", &skip_limit),
        ("MATCH (n) WITH n SKIP 1.5 RETURN n", &skip_limit),
        ("MATCH (n $param) RETURN n", &ErrorKind::InvalidParameterUse),
        (
            "MERGE (a)-[r:FOO $param]->(b) RETURN r",
            &ErrorKind::InvalidParameterUse,
        ),
        (
            "RETURN count(rand())",
            &ErrorKind::NonDeterministicAggregate,
        ),
        ("MATCH (r)-[]-() MATCH ()-[r]-() RETURN r", &conflict),
        ("MATCH r = ()-[*]-() MATCH (r) RETURN r", &conflict),
        ("MATCH ()-[]-(r)-[r*]-() RETURN r", &conflict),
        ("WITH 123 AS r MATCH ()-[r]-() RETURN r", &conflict),
        (
            "MATCH (n) WITH [n] AS users MATCH (users)-->(m) RETURN m",
            &conflict,
        ),
        ("MATCH (r) WITH r AS x MATCH ()-[x]-() RETURN x", &conflict),
        (
            "MATCH (x) CALL { RETURN 1 AS y UNION RETURN 2 AS y } MATCH ()-[x]-() RETURN x",
            &conflict,
        ),
    ];
    let same =
        |a: &ErrorKind, b: &ErrorKind| std::mem::discriminant(a) == std::mem::discriminant(b);
    for (query, expected) in checks {
        let err = analyze(query).unwrap_err();
        check!(same(&err.kind, expected), "query: {query}, got: {err}");
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors.iter().any(|e| same(&e.kind, expected)),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    for query in [
        "MATCH (n) RETURN n SKIP $s LIMIT 2 + 3",
        "CREATE (n $param) RETURN n",
        "MATCH (n) SET n = $param",
        "RETURN rand() AS r, count(*) AS c",
        "MATCH ()-[r1]->()-[r2]->() WITH [r1, r2] AS rs MATCH ()-[rs*]->() RETURN rs",
        "MATCH (r) WITH 1 AS x MATCH ()-[r]-() RETURN r",
        "MATCH (r) RETURN r UNION MATCH ()-[r]-() RETURN r",
        "MATCH (r) CALL { MATCH ()-[r]-() RETURN r AS x } RETURN x",
        "MATCH (n) RETURN [n IN [1, 2] | n] AS l",
        "MATCH (n) RETURN n; MATCH ()-[n]-() RETURN n",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
}

/// Pattern expressions are predicates (#111): Neo4j 5 and the openCypher
/// TCK reject them as values, where `COUNT { … }` or a pattern
/// comprehension takes their place.
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: Pattern expressions as values (TCK `List6`, `Return2`) and
///               as predicates.
/// Expectation: Both analyzers reject the values and accept the predicates.
#[test]
fn analyze_pattern_expressions_are_predicates() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (a) RETURN size((a)-->())",
        "MATCH (n) RETURN (n)-[]->()",
        "MATCH (n) WITH (n)-[]->() AS x RETURN x",
        "MATCH (n) SET n.prop = head(nodes(head((n)-[:REL]->()))).foo",
        "MATCH (n) WHERE (n)-->() = true RETURN n",
        "MATCH (n) RETURN CASE 1 WHEN (n)-->() THEN 2 ELSE 3 END AS c",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            err.kind == ErrorKind::PatternExpressionOutsidePredicate,
            "query: {query}, got: {err}"
        );
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors
                .iter()
                .any(|e| e.kind == ErrorKind::PatternExpressionOutsidePredicate),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    for query in [
        "MATCH (n) WHERE (n)-->() RETURN n",
        "MATCH (n) WHERE NOT ((n)-->() AND (n)<--()) OR (n)--() XOR true RETURN n",
        "MATCH (n) WITH n WHERE (n)-->() RETURN n",
        "MATCH (n) RETURN exists((n)-->()) AS e",
        "MATCH (n) RETURN CASE WHEN (n)-->() THEN 1 ELSE 0 END AS c",
        "MATCH (n) RETURN [m IN [n] WHERE (m)-->() | m] AS l",
        "MATCH (n) RETURN any(m IN [n] WHERE (m)-->()) AS a",
        "MATCH (n) RETURN [(n)-->(m) WHERE (m)-->() | m] AS l",
        "MATCH (n) WHERE EXISTS { (n)-->(m) WHERE (m)-->() } RETURN n",
        "MATCH (n) RETURN COUNT { (n)-->() } AS c",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
}

/// Static types and catalog signatures (#115): operands, `WHERE` predicates,
/// `DELETE` targets and function arguments whose type is known statically
/// must fit, and calls must pass as many arguments as their signature takes.
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: Queries from the openCypher TCK with literal operands,
///               pattern variables and list elements of a known type; and
///               valid counterparts whose types are not known statically.
/// Expectation: Both analyzers report the rule's error kind; the valid
///              queries pass.
#[test]
fn analyze_checks_static_types_and_signatures() {
    use decypher::{ErrorKind, ValueTypes};
    let wrong_type = ErrorKind::InvalidArgumentType {
        context: "".into(),
        expected: ValueTypes::ANY,
        found: ValueTypes::ANY,
    };
    let wrong_count = ErrorKind::InvalidNumberOfArguments {
        name: String::new(),
        min: 0,
        max: None,
        found: 0,
    };
    let conflict = ErrorKind::VariableTypeConflict {
        name: String::new(),
        bound_as: decypher::VariableKind::Node,
        used_as: decypher::VariableKind::Node,
    };
    let same =
        |a: &ErrorKind, b: &ErrorKind| std::mem::discriminant(a) == std::mem::discriminant(b);
    for (query, expected) in [
        ("RETURN NOT 'foo'", &wrong_type),
        ("RETURN 123.4 AND null", &wrong_type),
        ("RETURN 1 IN 123", &wrong_type),
        ("MATCH () DELETE 1 + 1", &wrong_type),
        ("MATCH (n) WHERE (n) RETURN n", &wrong_type),
        ("WITH 'string' AS nonMap RETURN nonMap.num", &wrong_type),
        (
            "MATCH r = (n)-[*]->() WHERE r.name = 'apa' RETURN r",
            &wrong_type,
        ),
        (
            "RETURN any(x IN [false, true] WHERE x % 2 = 0) AS r",
            &wrong_type,
        ),
        ("MATCH ()-[r]->() RETURN length(r)", &wrong_type),
        ("MATCH p = (a) RETURN labels(p) AS l", &wrong_type),
        ("MATCH (r) RETURN type(r)", &wrong_type),
        ("RETURN properties([true, false])", &wrong_type),
        (
            "MATCH p = ()-->() RETURN head(nodes(p)).x + type(head(nodes(p)))",
            &wrong_type,
        ),
        ("RETURN 1 + true", &wrong_type),
        ("RETURN 1 || 'a'", &wrong_type),
        ("RETURN 'a' || true", &wrong_type),
        ("RETURN (['a'] || ['b'])[0] AND true", &wrong_type),
        ("MATCH (n) RETURN n + 1", &wrong_type),
        (
            "WITH 'a' AS n WHERE size(labels(n)) > 0 RETURN n",
            &wrong_type,
        ),
        ("RETURN left('abc')", &wrong_count),
        ("RETURN toUpper('a', 'b')", &wrong_count),
        ("UNWIND [1, 2] AS x MATCH (x) RETURN x", &conflict),
    ] {
        let err = analyze(query).unwrap_err();
        check!(same(&err.kind, expected), "query: {query}, got: {err}");
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors.iter().any(|e| same(&e.kind, expected)),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    for query in [
        "RETURN null AND true, NOT null, 1 IN null",
        "MATCH (n) WHERE n.flag AND $p RETURN NOT n.done",
        "MATCH (n) RETURN size(n.name), labels(n), keys(n), properties(n)",
        "MATCH p = ()-[r]->() RETURN length(p), type(r), nodes(p)[0].name",
        "MATCH (n) DETACH DELETE n",
        "MATCH p = ()-->() DELETE p",
        "MATCH (n) WITH collect(n) AS ns FOREACH (x IN ns | DELETE x)",
        "RETURN date().year, duration('P1D').days, point({x: 1, y: 2}).x",
        "RETURN round(1.5), round(1.55, 1), round(1.55, 1, 'UP'), coalesce(null, 1, 2)",
        "RETURN substring('abc', 1), substring('abc', 1, 1), range(1, 10, 2)",
        "MATCH (n) RETURN n.num AS n ORDER BY n + 2",
        "MATCH (n) WITH n.num AS n WHERE n + 1 > 2 RETURN n",
        "MATCH (n) RETURN 'a' + 1, [1] + true, true + [1], 'a' + [1], n.x + true, date() + duration('P1D')",
        "RETURN [x IN ['a', 'b'] WHERE x STARTS WITH 'a' | toUpper(x)] AS l",
        "MATCH (a) RETURN foo(a), apoc.text.join(['a'], ',') AS j",
        "CALL db.labels() YIELD label RETURN label",
        "MATCH (n) RETURN 'a' || n.name, [1] || [2], 'a' || null, n.x || n.y",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
}

/// A strict catalog reports unknown functions and procedures, and calls of
/// registered procedures are checked against their signatures (#115).
///
/// Unit: `sema::analyze_with()` / `analyze_with_config()`
/// Precondition: A strict catalog with one registered function and one
///               registered procedure.
/// Expectation: Unknown names and mismatched calls are reported by both
///              analyzers; registered and built-in ones pass.
#[test]
fn strict_catalog_reports_unknown_functions_and_procedures() {
    use decypher::sema::{Catalog, Signature};
    use decypher::{ErrorKind, ValueTypes};
    let mut catalog = Catalog::default();
    catalog
        .set_strict(true)
        .register_function(
            "apoc.text.join",
            Signature::new(&[ValueTypes::LIST, ValueTypes::STRING]).returns(ValueTypes::STRING),
        )
        .register_procedure("test.my.proc", Signature::new(&[ValueTypes::STRING]));
    let config = decypher::hir::LowerConfig {
        catalog: catalog.clone(),
    };
    let first_error = |query: &str| {
        let hir = decypher::analyze_with_config(query, &config)
            .err()
            .map(|e| e.kind);
        let sema = decypher::sema::analyze_with(&decypher::parse(query).unwrap(), &catalog)
            .err()
            .map(|d| d.errors[0].kind.clone());
        check!(hir == sema, "query: {query}");
        hir
    };
    check!(
        first_error("MATCH (a) RETURN foo(a)")
            == Some(ErrorKind::UnknownFunction { name: "foo".into() })
    );
    check!(
        first_error("CALL test.other.proc()")
            == Some(ErrorKind::ProcedureNotFound {
                name: "test.other.proc".into()
            })
    );
    check!(
        first_error("CALL test.my.proc('a', 'b')")
            == Some(ErrorKind::InvalidNumberOfArguments {
                name: "test.my.proc".into(),
                min: 1,
                max: Some(1),
                found: 2,
            })
    );
    check!(matches!(
        first_error("CALL test.my.proc(true)"),
        Some(ErrorKind::InvalidArgumentType { .. })
    ));
    for query in [
        "CALL test.my.proc('Dobby')",
        "CALL test.my.proc",
        "RETURN apoc.text.join(['a'], ',') AS j, toUpper('a') AS u",
        // Cypher 25 hyperbolic functions (#138).
        "RETURN cosh(1.0), coth(1.0), sinh(1), tanh(1.0)",
        // The TCK reports wrongly typed `range()` arguments at runtime (#139).
        "RETURN range(true, 1, 1), range(0, 1, 1.1), range(0, 'xyz', 1)",
    ] {
        check!(first_error(query).is_none(), "query: {query}");
    }
    check!(
        first_error("RETURN range(1)")
            == Some(ErrorKind::InvalidNumberOfArguments {
                name: "range()".into(),
                min: 2,
                max: Some(3),
                found: 1,
            })
    );
}

/// `UNION` lowers to one `Union` operation holding every branch as its own
/// query, with `distinct` telling `UNION` from `UNION ALL`.
#[test]
fn union_lowers_to_a_union_operation() {
    for (query, branches, distinct) in [
        ("RETURN 1 AS x UNION ALL RETURN 2 AS x", 2, false),
        (
            "MATCH (n) RETURN n.a AS x UNION MATCH (m) RETURN m.b AS x UNION RETURN 3 AS x",
            3,
            true,
        ),
    ] {
        let hir = analyze(query).unwrap();
        check!(hir.parts.len() == 1);
        let [Operation::Union(union)] = hir.parts[0].operations.as_slice() else {
            panic!("expected a single Union operation for {query}");
        };
        check!(union.branches.len() == branches);
        check!(union.distinct == distinct);
        // Each branch resolves its own variables in its own arenas.
        for branch in &union.branches {
            check!(
                branch
                    .parts
                    .iter()
                    .any(|p| matches!(p.operations.last(), Some(Operation::Return(_))))
            );
        }
    }
    let hir = analyze("MATCH (n) RETURN n.a AS x UNION MATCH (m) RETURN m.b AS x").unwrap();
    let Operation::Union(union) = &hir.parts[0].operations[0] else {
        unreachable!()
    };
    let names: Vec<_> = union
        .branches
        .iter()
        .map(|b| {
            b.arenas
                .bindings
                .iter()
                .map(|(_, b)| b.name.clone())
                .collect::<Vec<_>>()
        })
        .collect();
    check!(names[0].contains(&"n".to_string()) && !names[0].contains(&"m".to_string()));
    check!(names[1].contains(&"m".to_string()) && !names[1].contains(&"n".to_string()));
}

/// An unaliased `RETURN` item names its column by the expression as written,
/// as openCypher does (`n.name`, `coUnt( dIstInct n )`), and the binding's
/// span covers that text.
#[test]
fn unaliased_columns_are_named_by_their_text() {
    let source = "MATCH (n) RETURN n.name, coUnt( dIstInct n ), n";
    let hir = analyze(source).unwrap();
    let columns: Vec<_> = hir
        .arenas
        .bindings
        .iter()
        .filter(|(_, b)| b.kind == decypher::hir::BindingKind::ReturnAlias)
        .map(|(_, b)| {
            (
                b.name.as_str(),
                &source[b.introduced_at.start..b.introduced_at.end],
            )
        })
        .collect();
    check!(
        columns
            == [
                ("n.name", "n.name"),
                ("coUnt( dIstInct n )", "coUnt( dIstInct n )"),
                ("n", "n")
            ]
    );
}

/// The pattern forms of `EXISTS { … }` and `COUNT { … }` lower into a nested
/// query whose binding IDs resolve in that query's own arenas, like the full
/// `EXISTS { MATCH … }` form, with outer variables imported.
#[test]
fn pattern_subquery_bindings_resolve_in_own_arenas() {
    let hir =
        analyze("MATCH (m) WHERE EXISTS { (m)-->(x) } RETURN COUNT { (m)<--(y) } AS n").unwrap();
    let nested: Vec<_> = hir
        .arenas
        .expressions
        .iter()
        .filter_map(|(_, expr)| match &expr.kind {
            ExprKind::ExistsSubquery(sub) => Some((&sub.query, &sub.imported_bindings)),
            ExprKind::CountSubquery(sub) => Some((&sub.query, &sub.imported_bindings)),
            _ => None,
        })
        .collect();
    check!(nested.len() == 2);
    for (query, imported) in nested {
        check!(imported.len() == 1, "`m` is imported");
        let m = find_match_operation(&query.parts[0].operations);
        let names: Vec<_> = m
            .pattern
            .nodes
            .iter()
            .map(|node| {
                query
                    .arenas
                    .bindings
                    .get(node.binding.unwrap())
                    .name
                    .as_str()
            })
            .collect();
        check!(names[0] == "m");
        check!(names[1] == "x" || names[1] == "y");
    }
}

/// Inline `WHERE` in node and relationship patterns (#132) reaches the HIR.
///
/// Unit: `analyze()`
/// Precondition: A `MATCH` with an inline predicate on a node and on a
///               relationship.
/// Expectation: The HIR node and relationship carry the predicate, and the
///              clause has no `WHERE` of its own.
#[test]
fn analyze_keeps_inline_pattern_predicates() {
    let hir =
        analyze("MATCH (n:Person WHERE n.age > 25)-[r:KNOWS WHERE r.since > 2020]->(m) RETURN m")
            .expect("query is valid");
    let m = find_match_operation(&hir.parts[0].operations);

    check!(m.pattern.nodes[0].predicate.is_some());
    check!(m.pattern.nodes[1].predicate.is_none());
    check!(m.pattern.relationships[0].predicate.is_some());
    check!(m.predicates.is_empty());

    let predicate = m.pattern.nodes[0].predicate.expect("checked above");
    check!(matches!(
        hir.arenas.expressions.get(predicate).kind,
        ExprKind::Comparison { .. }
    ));
}

/// Inline predicates in pattern expressions and comprehensions (#132).
///
/// Unit: `analyze()`
/// Precondition: A pattern comprehension whose node has an inline predicate.
/// Expectation: The comprehension's pattern carries the predicate.
#[test]
fn analyze_keeps_inline_predicates_in_pattern_comprehensions() {
    let hir =
        analyze("MATCH (a) RETURN [(a)-->(b WHERE b.x = 1) | b] AS bs").expect("query is valid");
    let found = hir.arenas.expressions.iter().any(|(_, e)| {
        matches!(&e.kind, ExprKind::PatternComprehension(pc)
            if pc.pattern.nodes[1].predicate.is_some())
    });
    check!(found);
}

/// An inline predicate can use every variable of its pattern, and the usual
/// rules for `WHERE` apply to it (#132).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: Valid and invalid inline predicates.
/// Expectation: A reference to a later variable of the same pattern is
///              valid; an unknown variable, an aggregate, a non-boolean
///              predicate and a predicate in `CREATE`/`MERGE` are errors.
#[test]
fn analyze_checks_inline_pattern_predicates() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (a WHERE a.x = b.x)-->(b) RETURN a",
        "MATCH (a)-[r WHERE r.w > a.w]->(b) RETURN b",
        "MATCH (a WHERE (a)-->()) RETURN a",
    ] {
        analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
    }
    for (query, expected) in [
        (
            "MATCH (a WHERE a.x = nope) RETURN a",
            ErrorKind::UnresolvedVariable {
                name: "nope".into(),
            },
        ),
        (
            "MATCH (a) RETURN [(a)-->(b WHERE b.x = nope) | b] AS bs",
            ErrorKind::UnresolvedVariable {
                name: "nope".into(),
            },
        ),
        (
            "MATCH (a) WHERE EXISTS { (a)-->(b WHERE b.x = nope) } RETURN a",
            ErrorKind::UnresolvedVariable {
                name: "nope".into(),
            },
        ),
        (
            "MATCH (a WHERE count(a) > 1) RETURN a",
            ErrorKind::AggregateNotAllowed {
                function: "count".into(),
            },
        ),
        (
            "CREATE (a WHERE a.x = 1)",
            ErrorKind::InvalidPattern {
                reason: "CREATE and MERGE patterns cannot contain WHERE",
            },
        ),
        (
            "MERGE (a)-[:R WHERE true]->(b)",
            ErrorKind::InvalidPattern {
                reason: "CREATE and MERGE patterns cannot contain WHERE",
            },
        ),
    ] {
        let err = analyze(query).unwrap_err();
        check!(err.kind == expected, "query: {query}, got: {err}");
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors.iter().any(|e| e.kind == expected),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
    let err = analyze("MATCH (a WHERE 1) RETURN a").unwrap_err();
    check!(
        matches!(err.kind, ErrorKind::InvalidArgumentType { .. }),
        "got: {err}"
    );
}

/// Path selectors reach the HIR (#133): every spelling lowers to its meaning.
///
/// Unit: `analyze()`
/// Precondition: One `MATCH` per selector spelling.
/// Expectation: The pattern part carries the normalised selector, and a part
///              without a selector selects all paths.
#[test]
fn analyze_lowers_path_selectors() {
    use decypher::hir::PathSelector;
    use decypher::hir::pattern::PathCount;
    use std::num::NonZeroU64;

    let k = |n: u64| PathCount::Fixed(NonZeroU64::new(n).expect("test counts are positive"));
    for (query, expected) in [
        ("MATCH p = (a)-[*]-(c) RETURN p", PathSelector::All),
        ("MATCH p = ALL (a)-[*]-(c) RETURN p", PathSelector::All),
        (
            "MATCH p = ANY (a)-[*]-(c) RETURN p",
            PathSelector::Any(k(1)),
        ),
        (
            "MATCH p = ANY 3 PATHS (a)-[*]-(c) RETURN p",
            PathSelector::Any(k(3)),
        ),
        (
            "MATCH p = shortestPath((a)-[*]-(c)) RETURN p",
            PathSelector::Shortest(k(1)),
        ),
        (
            "MATCH p = ANY SHORTEST (a)-[*]-(c) RETURN p",
            PathSelector::Shortest(k(1)),
        ),
        (
            "MATCH p = SHORTEST 2 (a)-[*]-(c) RETURN p",
            PathSelector::Shortest(k(2)),
        ),
        (
            "MATCH p = allShortestPaths((a)-[*]-(c)) RETURN p",
            PathSelector::ShortestGroups(k(1)),
        ),
        (
            "MATCH p = ALL SHORTEST (a)-[*]-(c) RETURN p",
            PathSelector::ShortestGroups(k(1)),
        ),
        (
            "MATCH p = SHORTEST 4 GROUPS (a)-[*]-(c) RETURN p",
            PathSelector::ShortestGroups(k(4)),
        ),
        (
            "MATCH SHORTEST GROUPS (a)-[*]-(c) RETURN a",
            PathSelector::ShortestGroups(k(1)),
        ),
    ] {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let m = find_match_operation(&hir.parts[0].operations);
        check!(m.pattern.paths.len() == 1, "query: {query}");
        check!(m.pattern.paths[0].selector == expected, "query: {query}");
    }
}

/// Each pattern part is one HIR path, with or without a path variable (#133).
///
/// Unit: `analyze()`
/// Precondition: A pattern with a named and an unnamed part.
/// Expectation: Two paths, each with its own nodes and relationships; only
///              the first has a binding.
#[test]
fn analyze_lowers_every_pattern_part_to_a_path() {
    let hir = analyze("MATCH p = shortestPath((a)-[*]-(b)), (b)-->(c) RETURN p, c")
        .expect("query is valid");
    let m = find_match_operation(&hir.parts[0].operations);
    let [first, second] = m.pattern.paths.as_slice() else {
        panic!("expected two paths, got {:?}", m.pattern.paths);
    };

    check!(first.binding.is_some());
    check!(first.nodes == [0, 1]);
    check!(first.relationships == [0]);
    check!(second.binding.is_none());
    check!(second.nodes == [2, 3]);
    check!(second.relationships == [1]);
    check!(second.selector == decypher::hir::PathSelector::All);
}

/// Invalid path selectors are reported (#133).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: A zero path count, and selectors in `CREATE`
///               and `MERGE`.
/// Expectation: Each query fails with `InvalidPattern`.
#[test]
fn analyze_rejects_invalid_path_selectors() {
    use decypher::ErrorKind;
    for query in [
        "MATCH p = SHORTEST 0 (a)-[*]-(c) RETURN p",
        "MATCH p = ANY 0 (a)-[*]-(c) RETURN p",
        "MATCH p = SHORTEST 0 GROUPS (a)-[*]-(c) RETURN p",
        "CREATE p = shortestPath((a)-[:R]->(b))",
        "MERGE ANY SHORTEST (a)-[:R]->(b)",
        "MATCH p = shortestPath((a)-->(m)-->(b)) RETURN p",
        "MATCH p = allShortestPaths((a)-[*2..]->(b)) RETURN p",
        "MATCH p = shortestPath((a)-[*3]->(b)) RETURN p",
        "MATCH p = shortestPath((a)-->+(b)) RETURN p",
        "MATCH p = shortestPath(((a)-->(b))+) RETURN p",
        "MATCH p = SHORTEST 1 (a)-[*]->(b), (c) RETURN p",
        "OPTIONAL MATCH (c), p = ANY (a)-->+(b) RETURN p",
        "MATCH p = WALK (a)-[*1..4]->(b) RETURN p",
        "MATCH p = ANY SHORTEST TRAIL (a)-[*]->(b) RETURN p",
        "MATCH REPEATABLE ELEMENTS (a)-[*]->(b) RETURN a",
        "MATCH REPEATABLE ELEMENTS (a)-[*2..]->(b) RETURN a",
        "MATCH REPEATABLE ELEMENTS p = SHORTEST 2 (a)-->+(b) RETURN p",
        "MATCH REPEATABLE ELEMENTS (a) ((x)-->(y))* (b) RETURN a",
        "MATCH REPEATABLE ELEMENTS p = TRAIL (a)-->(b)-->(c) RETURN p",
        "MATCH REPEATABLE ELEMENTS p = WALK (a)-->(b), ACYCLIC (b)-->(c) RETURN p",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidPattern { .. }),
            "query: {query}, got: {err}"
        );
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors
                .iter()
                .any(|e| matches!(e.kind, ErrorKind::InvalidPattern { .. })),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
}

/// Quantifier bounds, variable-length bounds and path counts take the whole
/// `i64` range, as in Neo4j (#246).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: Each bound and count at `u32::MAX + 1` and at `i64::MAX`.
/// Expectation: Both analyzers accept the queries, and the HIR keeps the
///              written values.
#[test]
fn analyze_accepts_bounds_up_to_i64_max() {
    use decypher::hir::PathSelector;
    use decypher::hir::pattern::{PathCount, RelationshipLength};
    use std::num::NonZeroU64;

    let max = i64::MAX.unsigned_abs();
    let accepted = |query: &str| {
        decypher::sema::analyze(&decypher::parse(query).unwrap())
            .unwrap_or_else(|e| panic!("query: {query}, sema got: {:?}", e.errors));
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        find_match_operation(&hir.parts[0].operations)
            .pattern
            .clone()
    };

    for (query, lower, upper) in [
        (
            "MATCH (a) ((x)-->(y)){4294967296} (b) RETURN a",
            1 << 32,
            Some(1 << 32),
        ),
        (
            "MATCH (a) ((x)-->(y)){9223372036854775807} (b) RETURN a",
            max,
            Some(max),
        ),
        (
            "MATCH (a) ((x)-->(y)){,9223372036854775807} (b) RETURN a",
            0,
            Some(max),
        ),
        (
            "MATCH (a) ((x)-->(y)){9223372036854775807,} (b) RETURN a",
            max,
            None,
        ),
    ] {
        let pattern = accepted(query);
        check!(pattern.quantified[0].min == lower, "query: {query}");
        check!(pattern.quantified[0].max == upper, "query: {query}");
    }

    for (query, lower, upper) in [
        (
            "MATCH (a)-[*1..4294967296]->(b) RETURN a",
            Some(1),
            Some(1 << 32),
        ),
        (
            "MATCH (a)-[*..9223372036854775807]->(b) RETURN a",
            None,
            Some(max),
        ),
        (
            "MATCH (a)-[*9223372036854775807]->(b) RETURN a",
            Some(max),
            Some(max),
        ),
    ] {
        let pattern = accepted(query);
        check!(
            pattern.relationships[0].length
                == RelationshipLength::Variable {
                    min: lower,
                    max: upper
                },
            "query: {query}"
        );
    }

    let k = |n: u64| PathCount::Fixed(NonZeroU64::new(n).expect("test counts are positive"));
    for (query, expected) in [
        (
            "MATCH p = ANY 4294967296 (a)-[*]-(c) RETURN p",
            PathSelector::Any(k(1 << 32)),
        ),
        (
            "MATCH p = ANY 9223372036854775807 (a)-[*]-(c) RETURN p",
            PathSelector::Any(k(max)),
        ),
        (
            "MATCH p = SHORTEST 9223372036854775807 (a)-[*]-(c) RETURN p",
            PathSelector::Shortest(k(max)),
        ),
        (
            "MATCH p = SHORTEST 9223372036854775807 GROUPS (a)-[*]-(c) RETURN p",
            PathSelector::ShortestGroups(k(max)),
        ),
    ] {
        check!(
            accepted(query).paths[0].selector == expected,
            "query: {query}"
        );
    }
}

/// A bound or path count above `i64::MAX` is rejected, as Neo4j reports
/// `integer is too large` (#246).
///
/// Unit: `analyze()` / `parse()`, the input of `sema::analyze()`
/// Precondition: Each bound and count at `i64::MAX + 1`.
/// Expectation: Parsing fails, so neither analyzer accepts the query.
#[test]
fn analyze_rejects_bounds_above_i64_max() {
    for query in [
        "MATCH (a) ((x)-->(y)){9223372036854775808} (b) RETURN a",
        "MATCH (a) ((x)-->(y)){,9223372036854775808} (b) RETURN a",
        "MATCH (a)-[*..9223372036854775808]->(b) RETURN a",
        "MATCH (a)-[*9223372036854775808]->(b) RETURN a",
        "MATCH (a)-[*9223372036854775808..]->(b) RETURN a",
        "MATCH p = ANY 9223372036854775808 (a)-[*]-(c) RETURN p",
        "MATCH p = SHORTEST 9223372036854775808 GROUPS (a)-[*]-(c) RETURN p",
    ] {
        check!(analyze(query).is_err(), "query: {query}");
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// A negative bound, which only a hand-built AST can hold, is reported
/// instead of lowered (#246).
///
/// Unit: `hir::lower::lower()` / `sema::analyze()`
/// Precondition: A parsed query whose quantifier or range bound is then set
///               to -1.
/// Expectation: Both report `InvalidPattern`; lowering does not panic.
#[test]
fn lower_rejects_negative_bounds_of_a_hand_built_ast() {
    use decypher::ErrorKind;
    use decypher::ast::pattern::{Quantifier, RangeLiteral};
    use decypher::ast::visit::{VisitMut, walk_query_mut};

    /// Sets every quantifier and range bound to -1.
    struct Negate;
    impl VisitMut for Negate {
        fn visit_range_literal(&mut self, node: &mut RangeLiteral) {
            node.start = Some(-1);
        }
        fn visit_quantifier(&mut self, node: &mut Quantifier) {
            node.end = Some(-1);
        }
    }

    for (query, reason) in [
        (
            "MATCH (a)-[*1..2]->(b) RETURN a",
            "a variable-length bound cannot be negative",
        ),
        (
            "MATCH (a) ((x)-->(y)){1,2} (b) RETURN a",
            "a quantifier bound cannot be negative",
        ),
    ] {
        let mut ast = decypher::parse(query).unwrap();
        walk_query_mut(&mut Negate, &mut ast);
        let expected = ErrorKind::InvalidPattern { reason };
        let lowered = decypher::hir::lower::lower(&ast, &decypher::hir::LowerConfig::default())
            .expect_err("a negative bound is invalid");
        check!(
            lowered.errors.iter().any(|e| e.kind == expected),
            "query: {query}, got: {:?}",
            lowered.errors
        );
        let sema = decypher::sema::analyze(&ast).unwrap_err();
        check!(
            sema.errors.iter().any(|e| e.kind == expected),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
}

/// Returns the pattern of the first `MATCH` of a query that must be valid.
fn first_match_pattern(query: &str) -> decypher::hir::GraphPattern {
    let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
    find_match_operation(&hir.parts[0].operations)
        .pattern
        .clone()
}

/// A quantified path pattern keeps its quantifier and stays connected to
/// its neighbours (#134).
///
/// Unit: `analyze()`
/// Precondition: The reproduction of #134.
/// Expectation: One path through `a` and `c`, joined by one group that
///              repeats `(x)-[:KNOWS]->(y)` one or two times. `x` and `y`
///              are group variables.
#[test]
fn analyze_keeps_quantified_path_patterns() {
    let hir =
        analyze("MATCH (a) ((x)-[:KNOWS]->(y)){1,2} (c) RETURN c, x").expect("query is valid");
    let pattern = &find_match_operation(&hir.parts[0].operations).pattern;

    check!(pattern.nodes.len() == 2);
    check!(pattern.relationships.is_empty());
    let [path] = pattern.paths.as_slice() else {
        panic!("expected one path, got {:?}", pattern.paths);
    };
    check!(path.nodes == [0, 1]);
    check!(path.quantified == [0]);

    let group = &pattern.quantified[0];
    check!(group.min == 1);
    check!(group.max == Some(2));
    check!((group.left, group.right) == (0, 1));
    check!(group.inner.nodes.len() == 2);
    check!(group.inner.relationships.len() == 1);
    check!(group.inner.paths.len() == 1);

    let names: Vec<_> = group
        .group_variables
        .iter()
        .map(|g| {
            check!(g.singleton != g.list);
            hir.arenas.bindings.get(g.list).name.clone()
        })
        .collect();
    check!(names == ["x", "y"]);
}

/// Quantifier spellings and quantified relationships lower to groups (#134).
///
/// Unit: `analyze()`
/// Precondition: `+`, `*`, `{n}`, `{,m}` and quantified relationships.
/// Expectation: The group bounds follow the quantifier, and a quantified
///              relationship is a group of one relationship between two
///              anonymous nodes.
#[test]
fn analyze_lowers_quantifiers_and_quantified_relationships() {
    for (query, min, max) in [
        ("MATCH (a) ((x)-->(y))+ (b) RETURN b", 1, None),
        ("MATCH (a) ((x)-->(y))* (b) RETURN b", 0, None),
        ("MATCH (a) ((x)-->(y)){3} (b) RETURN b", 3, Some(3)),
        ("MATCH (a) ((x)-->(y)){,3} (b) RETURN b", 0, Some(3)),
        ("MATCH (a) ((x)-->(y)){2,} (b) RETURN b", 2, None),
        ("MATCH (a)-[:R]->{1,3}(b) RETURN b", 1, Some(3)),
        ("MATCH (a)-[:R]->+(b) RETURN b", 1, None),
        ("MATCH (a)-[:R]->*(b) RETURN b", 0, None),
    ] {
        let pattern = first_match_pattern(query);
        check!(pattern.relationships.is_empty(), "query: {query}");
        let [group] = pattern.quantified.as_slice() else {
            panic!(
                "query: {query}, expected one group, got {:?}",
                pattern.quantified
            );
        };
        check!((group.min, group.max) == (min, max), "query: {query}");
        check!((group.left, group.right) == (0, 1), "query: {query}");
    }

    let pattern = first_match_pattern("MATCH (a)-[r:R WHERE r.w > 1]->{1,3}(b) RETURN r");
    let inner = &pattern.quantified[0].inner;
    check!(inner.nodes.iter().all(|n| n.binding.is_none()));
    check!(inner.relationships[0].predicate.is_some());
    check!(pattern.quantified[0].group_variables.len() == 1);
}

/// Groups at the ends of a path and next to each other get anonymous
/// boundary nodes (#134).
///
/// Unit: `analyze()`
/// Precondition: A path that starts with a group, and two neighbouring
///               groups.
/// Expectation: Each group joins two distinct outer nodes, and neighbouring
///              groups share the node between them.
#[test]
fn analyze_joins_neighbouring_quantified_groups() {
    let pattern = first_match_pattern("MATCH ((x)-->(y)){2} RETURN x");
    check!(pattern.nodes.len() == 2);
    check!((pattern.quantified[0].left, pattern.quantified[0].right) == (0, 1));

    let pattern = first_match_pattern("MATCH (a) ((x)-->(y)){2} ((u)-->(v))+ (b) RETURN u");
    check!(pattern.nodes.len() == 3);
    check!(pattern.paths[0].nodes == [0, 1, 2]);
    check!(pattern.paths[0].quantified == [0, 1]);
    check!((pattern.quantified[0].left, pattern.quantified[0].right) == (0, 1));
    check!((pattern.quantified[1].left, pattern.quantified[1].right) == (1, 2));
}

/// Inline predicates inside a group stay in the group (#134).
///
/// Unit: `analyze()`
/// Precondition: A group with an inline predicate on its first node.
/// Expectation: The inner node has the predicate, the outer nodes have none.
#[test]
fn analyze_keeps_inline_predicates_in_quantified_groups() {
    let pattern = first_match_pattern("MATCH (a) ((x WHERE x.v > a.v)-->(y))+ (b) RETURN b");
    check!(pattern.nodes.iter().all(|n| n.predicate.is_none()));
    check!(pattern.quantified[0].inner.nodes[0].predicate.is_some());
}

/// Invalid quantified patterns are reported (#134).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: One query per rule.
/// Expectation: Both analyzers report the error kind.
#[test]
fn analyze_rejects_invalid_quantified_patterns() {
    use decypher::ErrorKind;
    let invalid = |query: &str| -> Vec<ErrorKind> {
        let err = analyze(query).unwrap_err();
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        vec![err.kind, sema.errors[0].kind.clone()]
    };
    for (query, reason) in [
        (
            "MATCH (a)-->(b) (c) RETURN a",
            "juxtaposed path patterns need a quantified path pattern between them",
        ),
        (
            "CREATE (a) ((x)-[:R]->(y)){2} (b)",
            "CREATE and MERGE patterns cannot have a quantified path pattern",
        ),
        (
            "MATCH ((x)){2} RETURN x",
            "a quantified path pattern needs at least one relationship",
        ),
        (
            "MATCH (a) ((x)-->(y)){3,1} (b) RETURN a",
            "a quantifier's lower bound cannot be above its upper bound",
        ),
        (
            "MATCH (a)-->{0}(b) RETURN a",
            "a quantifier's upper bound must be at least 1",
        ),
    ] {
        for kind in invalid(query) {
            check!(
                kind == ErrorKind::InvalidPattern { reason },
                "query: {query}"
            );
        }
    }
    // A group variable cannot refer to a variable bound before. For `r`,
    // `analyze` reports the type conflict first.
    let err = analyze("MATCH (x) MATCH (a) ((x)-->(y))+ (b) RETURN b").unwrap_err();
    check!(
        matches!(err.kind, ErrorKind::RedeclaredVariable { .. }),
        "got: {err}"
    );
    let query = "MATCH ()-[r]->() MATCH (a)-[r]->+(b) RETURN b";
    check!(analyze(query).is_err());
    let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
    check!(
        sema.errors
            .iter()
            .any(|e| matches!(e.kind, ErrorKind::RedeclaredVariable { .. })),
        "sema got: {:?}",
        sema.errors
    );
}

/// `ReturnOp::columns` lists the result columns in output order: the
/// `RETURN *` bindings sorted by name, then the items as written, also when
/// an aggregation splits them into grouping keys and aggregates (#140).
///
/// Unit: `analyze()`
/// Precondition: Queries ending in aggregating, star and plain `RETURN`s.
/// Expectation: The column names follow the written order.
#[test]
fn return_lists_its_columns_in_written_order() {
    for (query, expected) in [
        (
            "MATCH (a)-[:K]->(b) RETURN count(b) AS c, a.name AS name",
            &["c", "name"][..],
        ),
        ("MATCH (b)-->(a) RETURN *, a.x AS x", &["a", "b", "x"]),
        (
            "MATCH (b)-->(a) WITH * RETURN DISTINCT b AS z, a",
            &["z", "a"],
        ),
        ("MATCH (n) RETURN n.x + count(*) AS s, n", &["s", "n"]),
        ("UNWIND [1] AS x RETURN x, x + 1", &["x", "x + 1"]),
    ] {
        let hir = analyze(query).unwrap();
        let part = hir.parts.last().unwrap();
        let Some(Operation::Return(ret)) = part.operations.last() else {
            panic!("expected a final Return for {query}");
        };
        let names: Vec<&str> = ret
            .columns
            .iter()
            .map(|&id| hir.arenas.bindings.get(id).name.as_str())
            .collect();
        check!(names == expected, "query: {query}");
    }
}

/// `||` lowers to `BinaryOp::Concat`, with the precedence of `+` (#136).
///
/// Unit: `analyze()`
/// Precondition: `'a' || 'b' + 'c'`.
/// Expectation: A left-associative `Concat` over `'a'` and `'b'`, under an `Add`.
#[test]
fn concat_lowers_to_a_concat_binary_op() {
    let hir = analyze("RETURN 'a' || 'b' + 'c' AS s").unwrap();
    let ExprKind::Binary { op, left, .. } = find_first_project_expression(&hir) else {
        panic!("expected a binary op");
    };
    check!(*op == BinaryOp::Add);
    check!(matches!(
        hir.arenas.expressions.get(*left).kind,
        ExprKind::Binary {
            op: BinaryOp::Concat,
            ..
        }
    ));
}

/// `trim(… FROM …)` lowers to `btrim`, `ltrim` or `rtrim` with the source
/// first and the character, if any, second (#137).
///
/// Unit: `analyze()`
/// Precondition: Each trim spec, with and without a character.
/// Expectation: A call of the matching catalog function.
#[test]
fn trim_from_lowers_to_the_matching_trim_function() {
    for (query, function, args) in [
        ("RETURN trim(BOTH 'x' FROM 'xxaxx')", "btrim", 2),
        ("RETURN trim(LEADING 'x' FROM 'xxaxx')", "ltrim", 2),
        ("RETURN trim(TRAILING FROM '  a  ')", "rtrim", 1),
        ("RETURN trim('x' FROM 'xa')", "btrim", 2),
        ("RETURN trim(FROM '  a  ')", "btrim", 1),
        ("RETURN trim(BOTH null FROM 'a')", "btrim", 2),
        ("RETURN trim(LEADING null FROM 'xa')", "ltrim", 2),
    ] {
        let hir = analyze(query).unwrap();
        let ExprKind::FunctionCall {
            function: id,
            args: lowered,
            ..
        } = find_first_project_expression(&hir)
        else {
            panic!("expected a function call for {query}");
        };
        check!(
            hir.arenas.functions.name_of(*id) == Some(function),
            "query: {query}"
        );
        check!(lowered.len() == args, "query: {query}");
    }
    check!(analyze("RETURN trim(BOTH 1 FROM 'a')").is_err());
}

/// `SET` / `REMOVE` keep dynamic `$(expr)` labels next to static ones, and
/// `REMOVE n[key]` lowers to a dynamic-property remove item (#135).
///
/// Unit: `analyze()`
/// Precondition: `SET n:A:$($label)`, `REMOVE n:$($label)`, `REMOVE n[$key]`.
/// Expectation: Label items hold a `Name` and a `Dynamic` label in written
///              order; the key item holds the entity and key expressions.
#[test]
fn set_and_remove_lower_dynamic_labels_and_keys() {
    use decypher::hir::LabelExpr;
    use decypher::hir::ops::{RemoveItem, SetItem};
    let last_op = |query: &str| {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let op = hir
            .parts
            .iter()
            .flat_map(|part| &part.operations)
            .find(|op| matches!(op, Operation::Set(_) | Operation::Remove(_)))
            .unwrap_or_else(|| panic!("no Set or Remove for {query}"))
            .clone();
        (hir, op)
    };

    let (hir, op) = last_op("MATCH (n) SET n:A:$($label)");
    let Operation::Set(set) = op else {
        panic!("expected a Set");
    };
    let [SetItem::SetLabels { labels, .. }] = set.items.as_slice() else {
        panic!("expected one SetLabels item");
    };
    let [LabelExpr::Name(a), LabelExpr::Dynamic(dynamic)] = labels.as_slice() else {
        panic!("expected a static and a dynamic label, got {labels:?}");
    };
    check!(hir.arenas.labels.name_of(*a) == Some("A"));
    check!(matches!(
        hir.arenas.expressions.get(*dynamic).kind,
        ExprKind::Parameter(_)
    ));

    // The key applies to the whole base: `n.m[$key]` removes from `n.m`.
    let (hir, op) = last_op("MATCH (n) REMOVE n.m[$key]");
    let Operation::Remove(remove) = op else {
        panic!("expected a Remove");
    };
    let [RemoveItem::DynamicProperty { entity, .. }] = remove.items.as_slice() else {
        panic!("expected one DynamicProperty item");
    };
    check!(matches!(
        hir.arenas.expressions.get(*entity).kind,
        ExprKind::Property { .. }
    ));

    let (_, op) = last_op("MATCH (n) REMOVE n:$($label), n[$key]");
    let Operation::Remove(remove) = op else {
        panic!("expected a Remove");
    };
    check!(matches!(
        remove.items.as_slice(),
        [
            RemoveItem::Labels { labels, .. },
            RemoveItem::DynamicProperty { .. }
        ] if matches!(labels.as_slice(), [LabelExpr::Dynamic(_)])
    ));
}

/// The `WHERE` of a `WITH` filters what its `ORDER BY`, `SKIP` and `LIMIT`
/// leave: `WITH x ORDER BY x LIMIT 1 WHERE x > 1` keeps at most the first row.
///
/// Unit: `analyze()`
/// Precondition: A `WITH` with `WHERE` and each combination of the other
///               sub-clauses, plain, `DISTINCT` and aggregating.
/// Expectation: The part's `Filter` follows its `Sort`, `Skip` and `Limit`.
#[test]
fn with_where_filters_after_order_skip_and_limit() {
    let operations = |query: &str| -> Vec<&'static str> {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        hir.parts[0]
            .operations
            .iter()
            .filter_map(|op| match op {
                Operation::Sort(_) => Some("sort"),
                Operation::Skip(_) => Some("skip"),
                Operation::Limit(_) => Some("limit"),
                Operation::Filter(_) => Some("filter"),
                _ => None,
            })
            .collect()
    };
    for (query, expected) in [
        (
            "MATCH (n) WITH n.x AS x ORDER BY x SKIP 1 LIMIT 2 WHERE x > 1 RETURN x",
            vec!["sort", "skip", "limit", "filter"],
        ),
        (
            "MATCH (n) WITH DISTINCT n.x AS x LIMIT 1 WHERE x > 1 RETURN x",
            vec!["limit", "filter"],
        ),
        (
            "MATCH (n) WITH n.x AS x, count(*) AS c ORDER BY c SKIP 1 WHERE c > 1 RETURN x",
            vec!["sort", "skip", "filter"],
        ),
        (
            "MATCH (n) WITH n.x AS x WHERE x > 1 RETURN x",
            vec!["filter"],
        ),
    ] {
        assert_eq!(operations(query), expected, "{query}");
    }
}

/// After a narrowing projection, text that reads like a projected item stands
/// for its column, but not where it names a variable that a comprehension, a
/// quantifier or a reduction around it binds.
///
/// Unit: `analyze()`
/// Precondition: Each binding construct, in the `WHERE` or `ORDER BY` of an
///               aggregating or `DISTINCT` projection, with a body that reads
///               like a projected item.
/// Expectation: The body refers to the local variable; text that names no
///              local variable still refers to the column.
#[test]
fn text_of_a_projected_item_does_not_replace_a_local_variable() {
    use decypher::hir::{BindingId, ExprId, HirQuery};

    // The binding an expression starts from: itself, its base or its left side.
    fn root(hir: &HirQuery, id: ExprId) -> BindingId {
        match &hir.arenas.expressions.get(id).kind {
            ExprKind::Binding(binding) => *binding,
            ExprKind::Property { base, .. } => root(hir, *base),
            ExprKind::Binary { left, .. } => root(hir, *left),
            ExprKind::Comparison { left, .. } => root(hir, *left),
            other => panic!("no binding in {other:?}"),
        }
    }
    // The first binding construct: its variable and the root of its body.
    fn bound_and_read(query: &str) -> (HirQuery, BindingId, BindingId) {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let found = hir
            .arenas
            .expressions
            .iter()
            .find_map(|(_, e)| match &e.kind {
                ExprKind::ListComprehension(c) => Some((c.variable, c.map.or(c.filter)?)),
                ExprKind::CollectionFilter {
                    variable,
                    predicate,
                    ..
                } => Some((*variable, (*predicate)?)),
                ExprKind::Reduce {
                    accumulator,
                    expression,
                    ..
                } => Some((*accumulator, *expression)),
                ExprKind::PatternComprehension(c) => {
                    let last = c.pattern.nodes.last()?;
                    Some((last.binding?, c.map))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no binding construct: {query}"));
        let read = root(&hir, found.1);
        (hir, found.0, read)
    }

    for query in [
        "UNWIND [1, 2] AS x WITH x, count(*) AS c WHERE [x IN [7] | x][0] = 7 RETURN x, c",
        "UNWIND [1, 2] AS x RETURN DISTINCT x ORDER BY [x IN [0] | x][0]",
        "MATCH (a) RETURN a.name AS n, count(*) AS c ORDER BY [a IN [{name: 'z'}] | a.name]",
        "UNWIND [1, 2] AS x RETURN DISTINCT x ORDER BY any(x IN [0] WHERE x = 0)",
        "UNWIND [1, 2] AS x RETURN DISTINCT x ORDER BY none(x IN [0] WHERE x = 0)",
        "UNWIND [1, 2] AS x RETURN x + 1 AS y, count(*) ORDER BY reduce(x = 0, v IN [1] | x + 1)",
        "MATCH (b) RETURN b.name AS n, count(*) AS c ORDER BY size([(c2)-->(b) | b.name])",
    ] {
        let (_, bound, read) = bound_and_read(query);
        assert_eq!(read, bound, "{query}");
    }

    let query = "MATCH (a) RETURN a.name AS n, count(*) AS c ORDER BY [x IN [1] | a.name]";
    let (hir, bound, read) = bound_and_read(query);
    assert_ne!(read, bound, "{query}");
    assert_eq!(hir.arenas.bindings.get(read).name, "n", "{query}");
}

/// A name that a nested construct binds again is that construct's own: text
/// that only uses it that way still stands for the projected column, while a
/// use of the enclosing local, also in a nested collection, does not.
///
/// Unit: `analyze()`
/// Precondition: `ORDER BY [x IN [0] | item]` after `RETURN DISTINCT item AS
///               n`, with `item` binding `x` again, or reading the outer `x`.
/// Expectation: The former lowers to the column, the latter does not.
#[test]
fn a_nested_binding_that_shadows_a_local_does_not_use_it() {
    // What the outer comprehension in `ORDER BY` maps to: a column's name, or
    // `None` for an expression lowered as written.
    let mapped = |query: &str| -> Option<String> {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let sort = hir
            .parts
            .iter()
            .flat_map(|part| &part.operations)
            .find_map(|op| match op {
                Operation::Sort(sort) => Some(sort),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no Sort: {query}"));
        let ExprKind::ListComprehension(outer) =
            &hir.arenas.expressions.get(sort.items[0].expression).kind
        else {
            panic!("no comprehension: {query}");
        };
        match &hir.arenas.expressions.get(outer.map?).kind {
            ExprKind::Binding(binding) => Some(hir.arenas.bindings.get(*binding).name.clone()),
            _ => None,
        }
    };
    let query =
        |item: &str| format!("MATCH (a) RETURN DISTINCT {item} AS n ORDER BY [x IN [0] | {item}]");
    for item in [
        "[x IN [1] | a.name]",
        "[y IN [1] | [x IN [y] | x]]",
        "any(x IN [1] WHERE a.ok)",
        "reduce(x = 0, y IN [1] | x + a.v)",
        "reduce(y = 0, x IN [1] | y + x)",
        "[x = (a)-->() | x]",
    ] {
        assert_eq!(mapped(&query(item)).as_deref(), Some("n"), "{item}");
    }
    for item in [
        "[y IN [1] | x]",
        "[x IN [x] | 1]",
        "any(y IN [x] WHERE y > 0)",
        "reduce(y = x, x IN [1] | y)",
        "[p = (a)-->() | x]",
    ] {
        let query = format!(
            "UNWIND [1] AS x MATCH (a) RETURN DISTINCT {item} AS n ORDER BY [x IN [0] | {item}]"
        );
        assert_eq!(mapped(&query), None, "{item}");
    }
}

/// A generated expression over the variables `x`, `y` and `a`, with the
/// constructs that bind a variable of their own.
#[derive(Clone, Debug)]
enum Local {
    /// `x` or `y`.
    Variable(&'static str),
    /// `a.v`.
    Property,
    /// `coalesce(left, right)`.
    Coalesce(Box<Local>, Box<Local>),
    /// `[variable IN [collection] | map]`.
    Comprehension(&'static str, Box<Local>, Box<Local>),
    /// `any(variable IN [collection] WHERE predicate IS NOT NULL)`.
    Any(&'static str, Box<Local>, Box<Local>),
    /// `reduce(accumulator = init, other IN [collection] | body)`, where
    /// `other` is whichever of `x` and `y` the accumulator is not.
    Reduce(&'static str, Box<Local>, Box<Local>, Box<Local>),
}

impl Local {
    /// The other of the two variable names.
    fn other(name: &str) -> &'static str {
        if name == "x" { "y" } else { "x" }
    }

    fn render(&self) -> String {
        match self {
            Self::Variable(name) => (*name).to_owned(),
            Self::Property => "a.v".to_owned(),
            Self::Coalesce(left, right) => {
                format!("coalesce({}, {})", left.render(), right.render())
            }
            Self::Comprehension(variable, collection, map) => {
                format!(
                    "[{variable} IN [{}] | {}]",
                    collection.render(),
                    map.render()
                )
            }
            Self::Any(variable, collection, predicate) => format!(
                "any({variable} IN [{}] WHERE {} IS NOT NULL)",
                collection.render(),
                predicate.render()
            ),
            Self::Reduce(accumulator, init, collection, body) => format!(
                "reduce({accumulator} = {}, {} IN [{}] | {})",
                init.render(),
                Self::other(accumulator),
                collection.render(),
                body.render()
            ),
        }
    }

    /// The variables the expression uses without binding them itself.
    fn free(&self) -> std::collections::BTreeSet<&'static str> {
        match self {
            Self::Variable(name) => [*name].into(),
            Self::Property => ["a"].into(),
            Self::Coalesce(left, right) => &left.free() | &right.free(),
            Self::Comprehension(variable, collection, body)
            | Self::Any(variable, collection, body) => {
                let mut body = body.free();
                body.remove(variable);
                &collection.free() | &body
            }
            Self::Reduce(accumulator, init, collection, body) => {
                let mut body = body.free();
                body.remove(accumulator);
                body.remove(Self::other(accumulator));
                &(&init.free() | &collection.free()) | &body
            }
        }
    }
}

/// Generate a [`Local`] expression up to four constructs deep.
fn local_expression() -> impl proptest::strategy::Strategy<Value = Local> {
    use proptest::prelude::*;
    let name = || prop_oneof![Just("x"), Just("y")];
    prop_oneof![name().prop_map(Local::Variable), Just(Local::Property),].prop_recursive(
        4,
        24,
        3,
        move |inner| {
            let boxed = move || inner.clone().prop_map(Box::new);
            prop_oneof![
                (boxed(), boxed()).prop_map(|(l, r)| Local::Coalesce(l, r)),
                (name(), boxed(), boxed()).prop_map(|(v, c, m)| Local::Comprehension(v, c, m)),
                (name(), boxed(), boxed()).prop_map(|(v, c, p)| Local::Any(v, c, p)),
                (name(), boxed(), boxed(), boxed())
                    .prop_map(|(a, i, c, b)| Local::Reduce(a, i, c, b)),
            ]
        },
    )
}

proptest::proptest! {
    /// In the `ORDER BY` of a `DISTINCT` projection, `[x IN [0] | item]` maps
    /// to the column of `item` exactly when `item` does not use that `x`: a
    /// use of `x` that a construct inside `item` binds again is its own.
    ///
    /// Unit: `analyze()`
    /// Precondition: `x`, `y` and `a` are bound; `item` is generated by
    ///               `local_expression()`, and `RETURN DISTINCT item AS n`.
    /// Expectation: The comprehension's map is the column `n` if and only if
    ///              `x` is not free in `item`; where it is, any other free
    ///              variable is unresolved, as `DISTINCT` hides it.
    #[test]
    fn prop_projected_text_stands_for_its_column_unless_it_uses_a_local(
        item in local_expression(),
    ) {
        let text = item.render();
        let query = format!(
            "UNWIND [1] AS x UNWIND [1] AS y MATCH (a) \
             RETURN DISTINCT {text} AS n ORDER BY [x IN [0] | {text}]"
        );
        let free = item.free();
        // Lowered as written, the text sees only the comprehension's `x`:
        // `a` and `y` are not projected.
        if free.contains("x") && free.iter().any(|&name| name != "x") {
            let error = analyze(query.as_str()).expect_err(&query).to_string();
            proptest::prop_assert!(error.contains("unresolved variable"), "{}: {}", query, error);
            return Ok(());
        }
        let hir = analyze(query.as_str()).unwrap_or_else(|e| panic!("{query}: {e}"));
        let sort = hir
            .parts
            .iter()
            .flat_map(|part| &part.operations)
            .find_map(|op| match op {
                Operation::Sort(sort) => Some(sort),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no Sort: {query}"));
        let ExprKind::ListComprehension(outer) =
            &hir.arenas.expressions.get(sort.items[0].expression).kind
        else {
            panic!("no comprehension: {query}");
        };
        let map = outer.map.expect("a map");
        let column = match &hir.arenas.expressions.get(map).kind {
            ExprKind::Binding(binding) => hir.arenas.bindings.get(*binding).name == "n",
            _ => false,
        };
        proptest::prop_assert_eq!(column, !free.contains("x"), "{}", query);
    }
}

/// A subpath variable names the whole path it is written around (#257).
///
/// Unit: `analyze()`
/// Precondition: `q = SHORTEST 1 (p = (a)--+(b) WHERE length(p) > 1)`.
/// Expectation: One path with both bindings, `q` as the path variable and
///              `p` as the subpath variable, both distinct; the inner
///              `WHERE` resolves `p`.
#[test]
fn analyze_binds_subpath_variable() {
    let hir = analyze("MATCH q = SHORTEST 1 (p = (a)--+(b) WHERE length(p) > 1) RETURN p, q")
        .expect("query is valid");
    let m = find_match_operation(&hir.parts[0].operations);
    let [path] = m.pattern.paths.as_slice() else {
        panic!("expected one path, got {:?}", m.pattern.paths);
    };
    let (Some(q), Some(p)) = (path.binding, path.subpath_binding) else {
        panic!("expected both bindings, got {path:?}");
    };

    check!(hir.arenas.bindings.get(q).name == "q");
    check!(hir.arenas.bindings.get(p).name == "p");
    check!(path.selector != decypher::hir::PathSelector::All);
}

/// A subpath variable anywhere but around the whole path of a selector that
/// keeps some paths is reported, as in Neo4j (#257).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: No selector, `ALL`, a path mode only, a juxtaposed element,
///               a quantified group, `CREATE`, and plain parentheses
///               around the variable's group (#273).
/// Expectation: Each fails with `InvalidPattern` at the variable.
#[test]
fn analyze_rejects_unsupported_subpath_variables() {
    use decypher::ErrorKind;
    for query in [
        "MATCH (p = (a)-->(b)) RETURN p",
        "MATCH ALL (p = (a)--(b)) RETURN p",
        "MATCH TRAIL (p = (a)--+(b)) RETURN p",
        "MATCH (:A)-[:S]->(:B) (p = ((a)-[r]->(b))+) RETURN 1",
        "MATCH SHORTEST 1 (p = (a)-->(b))+ RETURN 1",
        "CREATE (p = (a)-[:R]->(b))",
        "MATCH SHORTEST 1 ((p = (a)--+(b))) RETURN p",
    ] {
        let err = analyze(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidPattern { .. }),
            "query: {query}, got: {err}"
        );
        check!(
            &query[err.span.start..err.span.end] == "p",
            "query: {query}"
        );
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors
                .iter()
                .any(|e| matches!(e.kind, ErrorKind::InvalidPattern { .. })),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
    }
}

/// A subpath variable must be new, also without the structure check, and a
/// later node of the same name is a type error, as in Neo4j (#257).
///
/// Unit: `sema::resolve_names()` / `sema::analyze()`
/// Precondition: A subpath variable in a quantified group that is bound
///               before or used as a node in the group, and a subpath
///               variable used as a node in a later pattern part.
/// Expectation: `resolve_names` reports the redeclarations, and `analyze`
///              reports the path used as a node.
#[test]
fn subpath_variable_conflicts_are_reported() {
    for query in [
        "MATCH (p) MATCH SHORTEST 1 ((p = (a)-->(b))+) RETURN p",
        "MATCH SHORTEST 1 ((p = (a)-->(p))+) RETURN p",
    ] {
        let errors = decypher::sema::resolve_names(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            errors
                .iter()
                .any(|e| e.to_string().contains("`p` redeclared")),
            "query: {query}, got: {errors:?}"
        );
    }

    let query = "MATCH SHORTEST 1 (p = (a)--+(b)), (p) RETURN p";
    let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
    check!(
        sema.to_string()
            .contains("is a path and cannot be used as a node"),
        "got: {sema}"
    );
}

/// A chronological comparison lowers to `ExprKind::Chronological` with its
/// operator, negation and both operands (#257).
///
/// Unit: `analyze()` / `hir::lower`
/// Precondition: `RETURN 1 IS NOT SAME INSTANT 2 AS x`.
/// Expectation: The projected expression is `Chronological` with
///              `SameInstant`, `negated` set, and the literals 1 and 2.
#[test]
fn analyze_chronological_comparison() {
    use decypher::ast::expr::ChronologicalOperator;

    let hir = analyze("RETURN 1 IS NOT SAME INSTANT 2 AS x").unwrap();
    let project = find_project_operation(&hir.parts[0].operations);
    let expr = hir.arenas.expressions.get(project.items[0].expression);
    match &expr.kind {
        ExprKind::Chronological {
            lhs,
            op,
            negated,
            rhs,
        } => {
            check!(*op == ChronologicalOperator::SameInstant);
            check!(*negated);
            assert_integer_literal(&hir, *lhs, 1);
            assert_integer_literal(&hir, *rhs, 2);
        }
        other => panic!("expected a chronological comparison, got {other:?}"),
    }
}

/// Juxtaposed elements inside parentheses form the one path the subpath
/// variable names (#273).
///
/// Unit: `analyze()`
/// Precondition: `SHORTEST 1 (p = (a) (()--())+ (b))`, which Neo4j accepts.
/// Expectation: One path with `p` as its subpath variable.
#[test]
fn analyze_lowers_juxtaposed_elements_in_parentheses() {
    let hir = analyze("MATCH SHORTEST 1 (p = (a) (()--())+ (b)) RETURN p").expect("query is valid");
    let m = find_match_operation(&hir.parts[0].operations);
    let [path] = m.pattern.paths.as_slice() else {
        panic!("expected one path, got {:?}", m.pattern.paths);
    };
    let Some(p) = path.subpath_binding else {
        panic!("expected a subpath binding, got {path:?}");
    };

    check!(hir.arenas.bindings.get(p).name == "p");
}

/// A path selector or path mode inside parentheses parses, as in Neo4j's
/// grammar, and is reported, as Neo4j does (#273).
///
/// Unit: `analyze()` / `sema::analyze()`
/// Precondition: `SHORTEST 1`, `ANY`, `ALL` and `ACYCLIC` inside the
///               parentheses of a path, also after a subpath variable,
///               under an outer selector and juxtaposed.
/// Expectation: Each fails with `InvalidPattern` at the inner selector.
#[test]
fn analyze_rejects_selectors_in_parenthesized_paths() {
    use decypher::ErrorKind;
    for (query, selector) in [
        ("MATCH (SHORTEST 1 (a)--+(b)) RETURN 1", "SHORTEST 1"),
        ("MATCH (ANY (a)--+(b)) RETURN 1", "ANY"),
        ("MATCH (ALL (a)--(b)) RETURN 1", "ALL"),
        ("MATCH (ACYCLIC (a)--+(b)) RETURN 1", "ACYCLIC"),
        ("MATCH (p = SHORTEST 1 (a)--+(b)) RETURN 1", "SHORTEST 1"),
        (
            "MATCH SHORTEST 1 (SHORTEST 1 (a)--+(b)) RETURN 1",
            "SHORTEST 1",
        ),
    ] {
        let sema = decypher::sema::analyze(&decypher::parse(query).unwrap()).unwrap_err();
        check!(
            sema.errors
                .iter()
                .any(|e| matches!(e.kind, ErrorKind::InvalidPattern { .. })
                    && query[e.span.start..e.span.end].trim_end() == selector
                    && e.span.start > query.find('(').unwrap_or_default()),
            "query: {query}, sema got: {:?}",
            sema.errors
        );
        check!(analyze(query).is_err(), "query: {query}");
    }
}

/// A `SHOW … YIELD` clause binds its yielded columns for the clauses after
/// it, and sorts, pages and filters its rows in the grammar's order (#272).
///
/// Unit: `analyze()` and `sema::analyze()`
/// Precondition: `SHOW FUNCTIONS YIELD name AS n ORDER BY n LIMIT 2 WHERE …
///               WITH n RETURN n`; a later clause that reads the field name
///               instead of its alias; a column bound twice; and the
///               standalone `SHOW … YIELD … WHERE`, `RETURN count(*)`, and
///               two statements yielding the same name.
/// Expectation: A Show yielding `name` as one binding, then Sort, Limit and
///              Filter; reading `name` or binding `name` twice is an error
///              in both passes; the standalone forms pass `sema::analyze`,
///              each statement with its own scope.
#[test]
fn analyze_show_clause_binds_yields() {
    let query =
        "SHOW FUNCTIONS YIELD name AS n ORDER BY n LIMIT 2 WHERE n STARTS WITH 'a' WITH n RETURN n";
    let hir = analyze(query).unwrap();
    let [
        Operation::Show(show),
        Operation::Sort(_),
        Operation::Limit(_),
        Operation::Filter(_),
        ..,
    ] = hir.parts[0].operations.as_slice()
    else {
        panic!(
            "expected Show, Sort, Limit, Filter, got {:?}",
            hir.parts[0].operations
        );
    };
    check!(show.yields.len() == 1);
    check!(show.yields[0].field == "name");

    for query in [
        "SHOW FUNCTIONS YIELD name AS n WITH n RETURN name",
        "MATCH (n) SHOW FUNCTIONS YIELD name RETURN signature",
        "WITH 1 AS name SHOW FUNCTIONS YIELD name RETURN name",
    ] {
        check!(analyze(query).is_err(), "query: {query}");
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_err(),
            "query: {query}"
        );
    }

    for query in [
        "SHOW FUNCTIONS YIELD name WHERE name = 'abs'",
        "SHOW FUNCTIONS YIELD name RETURN count(*) AS c",
        "SHOW INDEXES YIELD name; SHOW CONSTRAINTS YIELD name",
    ] {
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok(),
            "query: {query}"
        );
    }
}

/// A standalone `SHOW` is lowered like a `SHOW` clause, ending in its
/// `RETURN`, so `analyze` reports what `sema::analyze` does. Columns of
/// `YIELD *` or of a `SHOW` without `YIELD` are not modelled, so what reads
/// them is not checked.
#[test]
fn analyze_standalone_show() {
    let hir = analyze("SHOW FUNCTIONS YIELD name AS n WHERE n STARTS WITH 'a' RETURN n").unwrap();
    let [
        Operation::Show(show),
        Operation::Filter(_),
        Operation::Project(_),
        Operation::Return(_),
    ] = hir.parts[0].operations.as_slice()
    else {
        panic!(
            "expected Show, Filter, Project, Return, got {:?}",
            hir.parts[0].operations
        );
    };
    check!(show.yields.len() == 1);

    for query in [
        "SHOW FUNCTIONS YIELD name RETURN signature",
        "USE neo4j SHOW FUNCTIONS YIELD name RETURN signature",
        "CALL { SHOW FUNCTIONS YIELD name } RETURN signature",
        "WITH 1 AS name CALL { SHOW FUNCTIONS YIELD name } RETURN name",
    ] {
        check!(analyze(query).is_err(), "query: {query}");
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_err(),
            "query: {query}"
        );
    }

    for query in [
        "SHOW FUNCTIONS WHERE name = 'x'",
        "SHOW INDEXES YIELD * RETURN name",
        "SHOW FUNCTIONS YIELD name RETURN count(*) AS c",
        "USE neo4j SHOW FUNCTIONS",
        "CALL { SHOW FUNCTIONS WHERE name = 'x' } RETURN 1",
        "CALL { SHOW FUNCTIONS YIELD name } RETURN name",
        "CALL { SHOW FUNCTIONS YIELD * RETURN name } RETURN name",
        "RETURN COUNT { SHOW FUNCTIONS } AS c",
        "WITH 't' AS t TERMINATE TRANSACTIONS t YIELD message RETURN message",
    ] {
        check!(analyze(query).is_ok(), "query: {query}");
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok(),
            "query: {query}"
        );
    }
}

/// The forms of a shortest path that Neo4j accepts lower without errors,
/// and only the function forms set `shortest_function`.
///
/// Unit: `analyze()`
/// Precondition: `shortestPath(…)` and `allShortestPaths(…)` with one
///               relationship of minimum length 0 or 1, next to other
///               path patterns, and the GQL selectors.
/// Expectation: Each query lowers. `shortest_function` is `true` for the
///              function forms and `false` for the GQL selectors.
#[test]
fn lower_marks_shortest_path_functions() {
    for (query, function) in [
        ("MATCH (a), p = shortestPath((a)-[*]->(b)) RETURN p", true),
        ("MATCH p = allShortestPaths((a)-[*0..]->(b)) RETURN p", true),
        ("MATCH p = shortestPath((a)-[:R]->(b)), (c) RETURN p", true),
        ("MATCH p = shortestPath((a)-[*1..5]->(b)) RETURN p", true),
        ("MATCH p = SHORTEST 1 (a)-[*]->(b) RETURN p", false),
        ("MATCH p = ALL SHORTEST (a)-[*]->(b) RETURN p", false),
        ("MATCH p = ALL (a)-[*]->(b), (c) RETURN p", false),
    ] {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let Some(decypher::hir::ops::Operation::Match(m)) = hir.parts[0].operations.first() else {
            panic!("query: {query}, no MATCH");
        };
        let path = m
            .pattern
            .paths
            .iter()
            .find(|p| p.binding.is_some())
            .expect("the path variable p");
        check!(path.shortest_function == function, "query: {query}");
    }
}

/// Valid path modes and `REPEATABLE ELEMENTS` patterns lower.
///
/// Unit: `analyze()`
/// Precondition: Explicit path modes on quantified relationships, and
///               bounded quantifiers under `REPEATABLE ELEMENTS`.
/// Expectation: Each query lowers without an error.
#[test]
fn analyze_accepts_bounded_path_modes() {
    for query in [
        "MATCH p = WALK (a)-->{1,4}(b) RETURN p",
        "MATCH p = ACYCLIC (a)-->+(b) RETURN p",
        "MATCH p = SHORTEST 2 WALK (a)-->+(b) RETURN p",
        "MATCH REPEATABLE ELEMENTS (a)-[*1..4]->(b) RETURN a",
        "MATCH REPEATABLE ELEMENTS (a)-->{1,4}(b) RETURN a",
        "MATCH REPEATABLE ELEMENTS p = WALK (a)-->(b)-->(c) RETURN p",
        "MATCH REPEATABLE ELEMENTS p = SHORTEST 1 (a)-[*1..9]->(b) RETURN p",
    ] {
        check!(analyze(query).is_ok(), "query: {query}");
    }
}

/// Under a selective selector, the `WHERE` of a parenthesized path stays in
/// the pattern; otherwise the `MATCH` takes it.
///
/// Unit: `analyze()`
/// Precondition: `((a)-[rs*]->(b) WHERE …)` with `SHORTEST 1`, and without
///               a selector.
/// Expectation: With the selector, the pattern holds the predicate and the
///              `MATCH` holds only its own `WHERE`. Without, the `MATCH`
///              holds both.
#[test]
fn lower_keeps_group_predicates_under_selectors() {
    let counts = |query: &str| {
        let hir = analyze(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
        let Some(decypher::hir::ops::Operation::Match(m)) = hir.parts[0].operations.first() else {
            panic!("query: {query}, no MATCH");
        };
        (m.pattern.predicates.len(), m.predicates.len())
    };
    check!(
        counts("MATCH p = SHORTEST 1 ((a)-[rs*]->(b) WHERE size(rs) > 1) WHERE a.x = 1 RETURN p")
            == (1, 1)
    );
    check!(
        counts("MATCH p = ((a)-[rs*]->(b) WHERE size(rs) > 1) WHERE a.x = 1 RETURN p") == (0, 2)
    );
}
