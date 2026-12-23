//! Round-trip tests: verify that parsing → serialising → re-parsing produces
//! identical ASTs.
//!
//! Each test parses a Cypher fragment, serialises it back to a Cypher string
//! via [`ToCypher::to_cypher`], re-parses the result, and checks that the two
//! ASTs are equal.

use assert2::check;
use decypher::ast::ToCypher;
use decypher::parse;

/// Parse `input`, serialise with `to_cypher`, re-parse, and assert AST equality.
fn roundtrip(input: &str) {
    let parsed = parse(input).expect("parse should succeed");
    let emitted = parsed.to_cypher();
    let reparsed = parse(&emitted).expect("reparse should succeed");
    check!(
        parsed == reparsed,
        "round-trip failed.\noriginal:  {}\nemitted:   {}\nparsed ASTs differ",
        input,
        emitted
    );
}

/// Round-trip `rt match return`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_match_return() {
    roundtrip("MATCH (n) RETURN n;");
}

/// Round-trip `rt match where`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_match_where() {
    roundtrip("MATCH (n) WHERE n.name = 'Alice' RETURN n;");
}

/// Round-trip `rt match create`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_match_create() {
    roundtrip("MATCH (a) CREATE (a)-[:KNOWS]->(b);");
}

/// Round-trip `rt match merge`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_match_merge() {
    roundtrip("MATCH (a) MERGE (a)-[:KNOWS]->(b);");
}

/// Round-trip `rt match with return`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_match_with_return() {
    roundtrip("MATCH (n) WITH n.name AS name RETURN name;");
}

/// Round-trip `rt unwind`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_unwind() {
    roundtrip("UNWIND [1, 2, 3] AS x RETURN x;");
}

/// Round-trip `rt set`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_set() {
    roundtrip("MATCH (n) SET n.name = 'Bob';");
}

/// Round-trip `rt set add`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_set_add() {
    roundtrip("MATCH (n) SET n += {extra: 'data'};");
}

/// Round-trip `rt remove`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_remove() {
    roundtrip("MATCH (n) REMOVE n.name;");
}

/// Round-trip `rt delete`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_delete() {
    roundtrip("MATCH (n) DELETE n;");
}

/// Round-trip `rt detach delete`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_detach_delete() {
    roundtrip("MATCH (n) DETACH DELETE n;");
}

/// Round-trip `rt union`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_union() {
    roundtrip("MATCH (n:Person) RETURN n.name UNION MATCH (m:Movie) RETURN m.title;");
}

/// Round-trip `rt union all`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_union_all() {
    roundtrip("MATCH (n:Person) RETURN n.name UNION ALL MATCH (m:Movie) RETURN m.title;");
}

/// Round-trip `rt rich label expression`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_rich_label_expression() {
    roundtrip("MATCH (n:(Person|Company)&!Deleted) RETURN n;");
}

/// Round-trip `rt dynamic node label`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_dynamic_node_label() {
    roundtrip("MATCH (n:$(label)) RETURN n;");
}

/// Round-trip `rt quantified path pattern`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_quantified_path_pattern() {
    roundtrip("MATCH p = ((a:Station)-[:LINK]->(b:Station)){1,3} RETURN p;");
}

/// Round-trip `rt quantified relationship`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_quantified_relationship() {
    roundtrip("MATCH p = (:Station {name: 'A'})-[:LINK]->{1,3}(:Station {name: 'B'}) RETURN p;");
}

/// Round-trip `rt count subquery`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_count_subquery() {
    roundtrip("RETURN COUNT { MATCH (n:Person) RETURN n };");
}

/// Round-trip `rt collect subquery`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_collect_subquery() {
    roundtrip("RETURN COLLECT { MATCH (n:Person) RETURN n.name };");
}

/// Round-trip `rt postfix label expression`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_postfix_label_expression() {
    roundtrip("MATCH (n) WHERE n:Person|Company RETURN n;");
}

/// Round-trip `rt parameters`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_parameters() {
    roundtrip("MATCH (n) WHERE n.name = $name RETURN n;");
}

/// Round-trip `rt comparison chain`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_comparison_chain() {
    roundtrip("MATCH (n) WHERE n.age > 18 AND n.age < 65 RETURN n;");
}

/// Round-trip `rt list literal`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_list_literal() {
    roundtrip("RETURN [1, 2, 3];");
}

/// Round-trip `rt map literal`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_map_literal() {
    roundtrip("RETURN {key: 'value'};");
}

/// Round-trip `rt optional match`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_optional_match() {
    roundtrip("OPTIONAL MATCH (n) RETURN n;");
}

/// Round-trip `rt order skip limit`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_order_skip_limit() {
    roundtrip("MATCH (n) RETURN n ORDER BY n.name ASC SKIP 5 LIMIT 10;");
}

/// Round-trip `rt case expression`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_case_expression() {
    roundtrip("MATCH (n) RETURN CASE WHEN n.active THEN 'yes' ELSE 'no' END;");
}

/// Round-trip `rt count star`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_count_star() {
    roundtrip("MATCH (n) RETURN COUNT(*);");
}

/// Round-trip `rt in expression`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_in_expression() {
    roundtrip("MATCH (n) WHERE n.name IN ['Alice', 'Bob'] RETURN n;");
}

/// Round-trip `rt is null`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_is_null() {
    roundtrip("MATCH (n) WHERE n.name IS NULL RETURN n;");
}

/// Round-trip `rt is not null`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_is_not_null() {
    roundtrip("MATCH (n) WHERE n.name IS NOT NULL RETURN n;");
}

/// Round-trip `rt starts with`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_starts_with() {
    roundtrip("MATCH (n) WHERE n.name STARTS WITH 'A' RETURN n;");
}

/// Round-trip `rt ends with`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_ends_with() {
    roundtrip("MATCH (n) WHERE n.name ENDS WITH 'z' RETURN n;");
}

/// Round-trip `rt contains`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_contains() {
    roundtrip("MATCH (n) WHERE n.name CONTAINS 'li' RETURN n;");
}

/// Round-trip `rt string literal single quotes`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_string_literal_single_quotes() {
    roundtrip("MATCH (n) WHERE n.name = 'Alice' RETURN n;");
}

/// Round-trip `rt distinct`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_distinct() {
    roundtrip("MATCH (n) RETURN DISTINCT n.name;");
}

/// Round-trip `rt with pipeline`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_with_pipeline() {
    roundtrip("MATCH (n) WITH n.name AS name ORDER BY name RETURN name;");
}

/// Round-trip `rt multi part query`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_multi_part_query() {
    roundtrip("MATCH (a) WITH a MATCH (a)-[:KNOWS]->(b) RETURN b;");
}

/// Round-trip `rt function call`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_function_call() {
    roundtrip("RETURN toUpper('hello');");
}

/// Built-in functions whose names are also keywords are emitted without
/// backticks.
#[test]
fn function_name_keywords_are_not_quoted() {
    let parsed = parse("MATCH (m) RETURN count(m), collect(m), sum(m.x), exists(m.x);")
        .expect("parse should succeed");
    let emitted = parsed.to_cypher();

    assert_eq!(
        emitted,
        "MATCH (m) RETURN count(m), collect(m), sum(m.x), exists(m.x);"
    );
}

/// Every keyword-like name survives printing as a function or procedure name,
/// whichever position it is in: names the parser would read as something else
/// (`not(1)` as a negation, `null(1)` as a literal) must stay quoted, the rest
/// may be printed bare.
///
/// `roundtrip` can't be used here because dropping backticks shifts spans, so
/// this checks that the output re-parses and prints identically instead. A
/// name that changes meaning when bare (`not(1)` → `NOT (1)`) or stops parsing
/// fails that check.
#[test]
fn rt_keyword_function_and_procedure_names() {
    let names = [
        "match",
        "where",
        "return",
        "create",
        "delete",
        "set",
        "remove",
        "with",
        "order",
        "by",
        "asc",
        "desc",
        "skip",
        "limit",
        "union",
        "all",
        "distinct",
        "optional",
        "unwind",
        "merge",
        "on",
        "as",
        "in",
        "is",
        "null",
        "not",
        "and",
        "or",
        "xor",
        "true",
        "false",
        "case",
        "when",
        "then",
        "else",
        "end",
        "exists",
        "count",
        "yield",
        "detach",
        "start",
        "call",
        "filter",
        "reduce",
        "extract",
        "any",
        "none",
        "single",
        "foreach",
        "use",
        "finish",
        "load",
        "show",
        "starts",
        "ends",
        "contains",
        "collect",
        "shortestPath",
        "allShortestPaths",
    ];
    let templates = [
        "RETURN `{}`(1);",
        "RETURN a.`{}`(1);",
        "RETURN `{}`.f(1);",
        "CALL `{}`(1);",
        "CALL a.`{}`(1);",
        "CALL a.`{}`;",
    ];
    for template in templates {
        for name in names {
            let input = template.replace("{}", name);
            let emitted = parse(&input).expect("parse should succeed").to_cypher();
            let reparsed = parse(&emitted)
                .unwrap_or_else(|e| panic!("{input} printed as {emitted}, which fails: {e}"));
            check!(
                reparsed.to_cypher() == emitted,
                "{input} printed as {emitted}, which re-prints as {}",
                reparsed.to_cypher()
            );
        }
    }
}

/// Round-trip `rt function call qualified`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_function_call_qualified() {
    roundtrip("RETURN apoc.text.join(['a', 'b'], '-');");
}

/// Round-trip `rt boolean literals`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_boolean_literals() {
    roundtrip("RETURN true, false;");
}

/// Round-trip `rt null literal`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_null_literal() {
    roundtrip("RETURN NULL;");
}

/// Round-trip `rt arithmetic`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_arithmetic() {
    roundtrip("RETURN 1 + 2 * 3;");
}

/// Round-trip `rt property access`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_property_access() {
    roundtrip("MATCH (n) RETURN n.name.first;");
}

/// Round-trip `rt not operator`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_not_operator() {
    roundtrip("MATCH (n) WHERE NOT n.active RETURN n;");
}

/// Round-trip `rt arithmetic parens`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_arithmetic_parens() {
    roundtrip("RETURN (1 + 2) * 3;");
}

/// Round-trip `rt string with escape`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_string_with_escape() {
    roundtrip("MATCH (n) WHERE n.name = 'O\\'Brien' RETURN n;");
}

/// Round-trip `rt variable length path`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_variable_length_path() {
    roundtrip("MATCH (a)-[:KNOWS*1..5]->(b) RETURN a, b;");
}

/// Round-trip `rt unbounded variable length`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_unbounded_variable_length() {
    roundtrip("MATCH (a)-[:KNOWS*]->(b) RETURN a, b;");
}

/// Round-trip `rt node with labels and props`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_node_with_labels_and_props() {
    roundtrip("MATCH (n:Person {name: 'Alice'}) RETURN n;");
}

/// Round-trip `rt relationship with props`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_relationship_with_props() {
    roundtrip("MATCH (a)-[r:KNOWS {since: 2020}]->(b) RETURN r;");
}

/// Round-trip `rt return order by desc`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_return_order_by_desc() {
    roundtrip("MATCH (n) RETURN n ORDER BY n.age DESC;");
}

/// Round-trip `rt return order by default`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_return_order_by_default() {
    roundtrip("MATCH (n) RETURN n ORDER BY n.name;");
}

/// Round-trip `rt list index`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_list_index() {
    roundtrip("RETURN [1, 2, 3][0];");
}

/// Round-trip `rt list slice`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_list_slice() {
    roundtrip("RETURN [1, 2, 3][1..3];");
}

/// Round-trip `rt list slice open start`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_list_slice_open_start() {
    roundtrip("RETURN [1, 2, 3][..2];");
}

/// Round-trip `rt list slice open end`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_list_slice_open_end() {
    roundtrip("RETURN [1, 2, 3][1..];");
}

/// Round-trip `rt merge on match set`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_merge_on_match_set() {
    roundtrip("MERGE (n:Person {name: 'Alice'}) ON MATCH SET n.lastSeen = timestamp();");
}

/// Round-trip `rt merge on create set`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_merge_on_create_set() {
    roundtrip("MERGE (n:Person {name: 'Alice'}) ON CREATE SET n.created = timestamp();");
}

/// Round-trip `rt float literal`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_float_literal() {
    roundtrip("RETURN 3.14;");
}

/// Round-trip `rt integer literal`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_integer_literal() {
    roundtrip("RETURN 42;");
}

/// Round-trip `rt xor operator`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_xor_operator() {
    roundtrip("MATCH (n) WHERE n.a XOR n.b RETURN n;");
}

/// Round-trip `rt comparison ne`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_comparison_ne() {
    roundtrip("MATCH (n) WHERE n.name <> 'Alice' RETURN n;");
}

/// Round-trip `rt comparison le`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_comparison_le() {
    roundtrip("MATCH (n) WHERE n.age <= 30 RETURN n;");
}

/// Round-trip `rt comparison ge`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_comparison_ge() {
    roundtrip("MATCH (n) WHERE n.age >= 18 RETURN n;");
}

// ── Query-time variable substitution ─────────────────────────────────────────

/// Round-trip `SET n[$key] = $value`: dynamic property key survives re-serialisation.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: SET clause uses a parameter as a dynamic property key.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_set_dynamic_property_key() {
    roundtrip("MATCH (n) SET n[$key] = $value RETURN n;");
}

/// Round-trip `CREATE (p:Person {name: $name})`: parameter value survives re-serialisation.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: CREATE uses a parameter as a map property value.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_create_with_parameter_value() {
    roundtrip("CREATE (p:Person {name: $name}) RETURN p;");
}

/// Round-trip MERGE with ON CREATE / ON MATCH parameter values.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: MERGE with ON CREATE and ON MATCH SET actions using parameters.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_merge_with_parameter_values() {
    roundtrip(
        "MERGE (p:Person {externalId: $externalId}) \
         ON CREATE SET p.name = $name \
         ON MATCH SET p.lastSeenAt = datetime() \
         RETURN p;",
    );
}

/// Round-trip `SET n.props[$key] = $value`: chained property lookup with dynamic key.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: SET clause chains a static property lookup with a dynamic key.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_set_dynamic_property_key_after_lookup() {
    roundtrip("MATCH (n) SET n.props[$key] = $value RETURN n;");
}

/// Round-trip `SET n[$k1] = $v1, n[$k2] = $v2`: multiple dynamic property assignments.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: SET clause contains two dynamic-key items.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_set_multiple_dynamic_property_keys() {
    roundtrip("MATCH (n) SET n[$k1] = $v1, n[$k2] = $v2 RETURN n;");
}

/// Round-trip `SET n["propName"] = $v`: string literal as the dynamic key.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: SET clause uses a string literal as the property key expression.
/// Expectation: Re-parsed AST equals the original parsed AST.
#[test]
fn rt_set_dynamic_property_literal_key() {
    roundtrip("MATCH (n) SET n[\"propName\"] = $v RETURN n;");
}

/// Round-trip the pattern form of `COUNT { … }` (#107).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `COUNT { pattern }` with and without `WHERE`, next to the
///   subquery form.
/// Expectation: Re-parsed AST equals the original parsed AST, and the pattern
///   form prints as a pattern.
#[test]
fn rt_count_pattern_subquery() {
    roundtrip("MATCH (n) WHERE COUNT { (n)-[:R]->() } > 1 RETURN n;");
    roundtrip("MATCH (n) RETURN COUNT { (n)-[:KNOWS]->(m) WHERE m.age > 3 } AS c;");
    roundtrip("MATCH (n) RETURN COUNT { MATCH (n)-[:R]->(m) RETURN m } AS c;");
    let printed = parse("MATCH (n) RETURN COUNT { (n)-[:R]->(m) WHERE m.x = 1 } AS c")
        .unwrap()
        .to_cypher();
    check!(
        printed.contains("COUNT { (n)-[:R]->(m) WHERE m.x = 1 }"),
        "{printed}"
    );
}

/// Round-trip `UNION` chains inside subqueries: every branch survives, with
/// its `ALL` flag, in `CALL { … }` and in `EXISTS` / `COUNT` / `COLLECT`
/// bodies, which may end without `RETURN`.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Subqueries with two and three `UNION` branches.
/// Expectation: Re-parsed AST equals the original parsed AST, the text is
///              unchanged, and the AST holds every branch.
#[test]
fn rt_union_chains_in_subqueries() {
    for (query, unions) in [
        (
            "CALL { RETURN 1 AS a UNION RETURN 2 AS a UNION RETURN 3 AS a } RETURN a;",
            2,
        ),
        (
            "CALL { RETURN 1 AS a UNION ALL RETURN 2 AS a UNION ALL RETURN 3 AS a } RETURN a;",
            2,
        ),
        (
            "MATCH (n) RETURN COUNT { RETURN 1 AS a UNION RETURN 2 AS a UNION RETURN 3 AS a } AS c;",
            2,
        ),
        (
            "MATCH (n) WHERE EXISTS { MATCH (n)-[:R]->(m) UNION MATCH (n)<-[:R]-(m) } RETURN n;",
            1,
        ),
        (
            "RETURN COLLECT { RETURN 1 AS a UNION ALL RETURN 2 AS a } AS c;",
            1,
        ),
    ] {
        roundtrip(query);
        let printed = parse(query).unwrap().to_cypher();
        check!(printed == query);
        check!(printed.matches("UNION").count() == unions);
    }
}

/// Round-trip relationships without a detail block and with an empty one
/// (#113): `-->` and `-[]->` each print as written, in every direction.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Bare and empty-bracket relationships, including `<-->`,
///               quantified ones and ones inside `EXISTS` / `COUNT`.
/// Expectation: Re-parsed AST equals the original parsed AST, and the text is
///              unchanged.
#[test]
fn rt_bare_and_empty_relationships() {
    for query in [
        "MATCH (a)-->(b)<--(c)--(d)<-->(e) RETURN a;",
        "MATCH (a)-[]->(b)<-[]-(c)-[]-(d)<-[]->(e) RETURN a;",
        "MATCH (a)-->{1,3}(b) RETURN a;",
        "MATCH (n) WHERE EXISTS { (n)-->() } RETURN n;",
        "MATCH (n) RETURN COUNT { (n)<--() } AS c;",
    ] {
        roundtrip(query);
        check!(parse(query).unwrap().to_cypher() == query);
    }
}

/// Round-trip calls of functions whose names are also keywords: `point`
/// (`CREATE POINT INDEX`), `range` and `graph` (`USE graph.byName(…)`).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Calls of `point`, `point.distance`, `range` and `graph.names`.
/// Expectation: They parse as function calls and print unchanged.
#[test]
fn rt_keyword_named_functions() {
    for query in [
        "RETURN point({x: 1, y: 2}).x AS x;",
        "RETURN point.distance(point({x: 1, y: 2}), point({x: 2, y: 2})) AS d;",
        "RETURN range(1, 3) AS r, graph.names() AS g;",
    ] {
        roundtrip(query);
        check!(parse(query).unwrap().to_cypher() == query);
    }
}

/// Round-trip `USE` clauses (#117): a graph name, a composite database's
/// constituent, and a graph function, before a query, in each `UNION`
/// branch and inside `CALL { … }`; and `graph` as a variable name (#118).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Queries with `USE` in every position Neo4j 5 allows.
/// Expectation: Re-parsed AST equals the original and the text is unchanged,
///              so no `USE` is dropped.
#[test]
fn rt_use_clauses() {
    for query in [
        "USE db;",
        "USE db MATCH (n) RETURN n;",
        "USE composite.part MATCH (n) RETURN n;",
        "USE `my db` RETURN 1;",
        "USE graph.byName('g') MATCH (n) RETURN n;",
        "USE graph.byElementId($id) MATCH (n) RETURN n;",
        "USE a RETURN 1 AS x UNION USE b RETURN 2 AS x;",
        "CALL { USE graph.byName('g') MATCH (n) RETURN n } RETURN n;",
        "WITH 1 AS graph RETURN graph;",
        "SHOW INDEXES;",
    ] {
        roundtrip(query);
        check!(parse(query).unwrap().to_cypher() == query);
    }
}

/// `IF EXISTS` follows the name in `DROP INDEX` / `DROP CONSTRAINT`; printing
/// it before the name produced a statement that no longer parsed.
#[test]
fn drop_if_exists_prints_after_the_name() {
    for query in [
        "DROP INDEX person_name_index IF EXISTS;",
        "DROP CONSTRAINT person_id_unique IF EXISTS;",
    ] {
        let printed = parse(query).unwrap().to_cypher();
        assert_eq!(printed, query);
        assert_eq!(parse(printed.as_str()).unwrap().to_cypher(), query);
    }
}

/// `n:A` and `x IS A` build the same label check but bind differently, so
/// the printer picks the form that parses back to the same tree.
#[test]
fn label_checks_print_in_a_form_that_parses_back() {
    for (query, printed) in [
        ("RETURN n:A:B", "RETURN n:A:B;"),
        ("RETURN n IS A", "RETURN n:A;"),
        // `IS` binds looser than `-` and `+`; `-x:A` would mean `-(x:A)`.
        ("RETURN -x IS A", "RETURN -x IS A;"),
        ("RETURN a + b IS A", "RETURN a + b IS A;"),
        // A check on a check must not merge into one label list.
        ("RETURN (n:A) IS B", "RETURN (n:A):B;"),
        // A `:` chain on a postfix predicate needs parentheses.
        ("RETURN (x IS NOT NULL):A:B", "RETURN (x IS NOT NULL):A:B;"),
        ("RETURN (1 IS :: INT):a:b", "RETURN (1 IS :: INT):a:b;"),
    ] {
        // Without its source text, the item prints in the printer's form.
        let mut ast = parse(query).unwrap();
        for item in &mut first_return(&mut ast).items {
            item.expression_text.clear();
        }
        let first = ast.to_cypher();
        assert_eq!(first, printed, "printing {query}");
        let reparsed = parse(first.as_str()).unwrap();
        assert_eq!(reparsed.to_cypher(), printed, "reprinting {query}");
        // Same tree, not just the same text after a second print.
        assert_eq!(tree(query), tree(first.as_str()), "tree of {query}");
    }
    // `tree` sees nesting: a check on a check is not one check with two labels.
    assert_ne!(tree("RETURN (n IS A):B"), tree("RETURN n:A:B"));
}

/// The AST of `query` as `Debug` text without source positions and
/// projection source text, which printing changes legitimately.
fn tree(query: &str) -> String {
    let text = format!("{:?}", parse(query).unwrap());
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    loop {
        let span = rest.find("Span { start: ");
        let source = rest.find("expression_text: \"");
        let (at, is_span) = match (span, source) {
            (Some(a), Some(b)) if b < a => (b, false),
            (Some(a), _) => (a, true),
            (None, Some(b)) => (b, false),
            (None, None) => break,
        };
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if is_span {
            rest = &rest[rest.find('}').unwrap() + 1..];
        } else {
            // Skip the quoted string, honouring `\"` and `\\` escapes.
            let body = &rest["expression_text: \"".len()..];
            let mut chars = body.char_indices();
            let mut end = body.len();
            while let Some((i, c)) = chars.next() {
                match c {
                    '\\' => {
                        chars.next();
                    }
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    _ => {}
                }
            }
            rest = &body[end..];
        }
    }
    out.push_str(rest);
    out
}

/// Round-trip `rt inline pattern where`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST, and the
///              inline predicates survive (#132).
#[test]
fn rt_inline_pattern_where() {
    roundtrip(
        "MATCH (n:Person {x: 1} WHERE n.age > 25)-[r:KNOWS WHERE r.since > 2020]->(m) RETURN m;",
    );
}

/// Round-trip `rt path selectors`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST for every
///              selector spelling (#133).
#[test]
fn rt_path_selectors() {
    for query in [
        "MATCH p = shortestPath((a)-[*]-(c)) RETURN p;",
        "MATCH p = allShortestPaths((a)-[*]-(c)) RETURN p;",
        "MATCH p = ALL (a)-[*]-(c) RETURN p;",
        "MATCH p = ANY (a)-[*]-(c) RETURN p;",
        "MATCH p = ANY 2 (a)-[*]-(c) RETURN p;",
        "MATCH p = ANY SHORTEST (a)-[*]-(c) RETURN p;",
        "MATCH p = ALL SHORTEST (a)-[*]-(c) RETURN p;",
        "MATCH p = SHORTEST 3 (a)-[*]-(c) RETURN p;",
        "MATCH p = SHORTEST GROUPS (a)-[*]-(c) RETURN p;",
        "MATCH p = SHORTEST 2 GROUPS (a)-[*]-(c) RETURN p;",
    ] {
        roundtrip(query);
    }
}

/// Round-trip `rt juxtaposed quantified path patterns`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Input Cypher is syntactically valid.
/// Expectation: Re-parsed AST equals the original parsed AST; the
///              juxtaposed elements stay one path (#134).
#[test]
fn rt_juxtaposed_quantified_path_patterns() {
    roundtrip("MATCH p = (a) ((x WHERE x.v > 1)-[:KNOWS]->(y)){,3} ((u)-->(v)){2,} (c) RETURN p;");
    roundtrip("MATCH (a)-[r:R WHERE r.w > 1]->{1,3}(b) RETURN r;");
}

/// Round-trip `rt concat operator`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Queries using `||` next to `+` and single `|` forms.
/// Expectation: Re-parsed AST equals the original parsed AST; `||` binds
///              like `+`, and single `|` keeps its meaning (#136).
#[test]
fn rt_concat_operator() {
    roundtrip("RETURN 'a' || 'b' AS s;");
    roundtrip("RETURN [1, 2] || [3] AS l;");
    roundtrip("RETURN 'a' || 'b' + 'c', 1 + 2 || 3 * 4;");
    roundtrip("RETURN [x IN [1, 2] | x || 'a'] AS l;");
    roundtrip("RETURN reduce(acc = '', x IN ['a', 'b'] | acc || x) AS r;");
    roundtrip("MATCH (a)-[:A|B]->(b:C|D) RETURN a;");
    let query = decypher::parse("RETURN 'a' || 'b' + 'c' AS s").unwrap();
    check!(query.to_cypher().contains("'a' || 'b' + 'c'"));
}

/// Round-trip `rt trim from`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `trim` with and without `BOTH | LEADING | TRAILING`, a
///               character and `FROM`.
/// Expectation: Re-parsed AST equals the original parsed AST; the special
///              form prints back as written, the plain call stays a call (#137).
#[test]
fn rt_trim_from() {
    for (query, printed) in [
        (
            "RETURN trim(BOTH 'x' FROM 'xxaxx');",
            "trim(BOTH 'x' FROM 'xxaxx')",
        ),
        (
            "RETURN trim(LEADING 'x' FROM s);",
            "trim(LEADING 'x' FROM s)",
        ),
        (
            "RETURN trim(TRAILING FROM '  a  ');",
            "trim(TRAILING FROM '  a  ')",
        ),
        ("RETURN trim('x' FROM s);", "trim('x' FROM s)"),
        ("RETURN trim('  a ');", "trim('  a ')"),
        ("WITH 1 AS both RETURN trim(both);", "trim(both)"),
        // A character that is not a string, parameter or name still follows
        // the spec when the call has a `FROM`.
        (
            "RETURN trim(LEADING NULL FROM s);",
            "trim(LEADING NULL FROM s)",
        ),
        ("RETURN trim(BOTH 1 FROM s);", "trim(BOTH 1 FROM s)"),
        // Before `(` or `[` the word stays a call or an index, as in 0.4.1,
        // even with a `FROM` later in the call (`$from` included).
        (
            "WITH [1] AS both RETURN trim(both[0] + $from + 'x');",
            "trim(both[0] + $from + 'x')",
        ),
        ("RETURN trim(both(x, y) FROM s);", "trim(both(x, y) FROM s)"),
        (
            "RETURN trim(LEADING toLower('X') FROM s);",
            "trim(LEADING toLower('X') FROM s)",
        ),
        // Without one of those, the word is a variable.
        (
            "WITH {x: 'a'} AS both RETURN trim(both.x FROM s);",
            "trim(both.x FROM s)",
        ),
        (
            "WITH 1 AS both RETURN trim(both * 2 FROM s);",
            "trim(both * 2 FROM s)",
        ),
        (
            "WITH 'a' AS both RETURN trim(both || 'x' FROM s);",
            "trim(both || 'x' FROM s)",
        ),
        (
            "WITH 'a' AS leading RETURN trim(leading + 'x');",
            "trim(leading + 'x')",
        ),
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(
            emitted.contains(printed),
            "query: {query}, emitted: {emitted}"
        );
    }
    // `TRIM` is not a keyword, so any spelling of the name takes the form.
    let emitted = decypher::parse("RETURN TRIM(BOTH 'x' FROM 'xax') AS t")
        .unwrap()
        .to_cypher();
    check!(emitted.contains("trim(BOTH 'x' FROM 'xax')"));
    // Other calls don't take `FROM`.
    for query in ["RETURN foo(x FROM s)", "RETURN ns.trim('x' FROM s)"] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
    // The spec is case-insensitive and prints in upper case.
    let emitted = decypher::parse("RETURN trim(leading 'x' FROM s) AS t")
        .unwrap()
        .to_cypher();
    check!(emitted.contains("trim(LEADING 'x' FROM s)"));
}

/// Round-trip `rt trim operands`: every operand the `FROM` form allows.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: A spec followed by a character that is not a string, a
///               parameter or a name, `FROM` with neither spec nor character,
///               and a character or source named `from`, each written as the
///               printer writes it.
/// Expectation: Re-parsed AST equals the original parsed AST and the call
///              prints back as written.
#[test]
fn rt_trim_operands() {
    for call in [
        "trim(BOTH NULL FROM s)",
        "trim(LEADING CASE WHEN true THEN 'x' END FROM s)",
        "trim(BOTH toUpper('x') FROM s)",
        "trim(FROM '  a  ')",
        "trim(FROM s)",
        "trim(FROM ('a'))",
        "trim(FROM from)",
        "trim(from FROM 'xa')",
        "trim(BOTH from FROM 'xa')",
        "trim(both{.x} FROM s)",
        "trim(BOTH FROM from.name)",
        "trim(from FROM `IS`)",
    ] {
        let query = format!("RETURN {call} AS t;");
        roundtrip(&query);
        let emitted = decypher::parse(&query).unwrap().to_cypher();
        check!(emitted.contains(call), "query: {query}, emitted: {emitted}");
    }
}

/// Comments and other spellings of the `FROM` form read like the printed one.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: A comment after the spec, and lower-case or compact input.
/// Expectation: The call prints in its canonical form, which round-trips.
#[test]
fn rt_trim_spellings() {
    for (call, printed) in [
        ("trim(BOTH /* c */ 'x' FROM s)", "trim(BOTH 'x' FROM s)"),
        ("trim(LEADING // c\n FROM s)", "trim(LEADING FROM s)"),
        ("trim(from ('a'))", "trim(FROM ('a'))"),
    ] {
        let query = format!("RETURN {call} AS t;");
        let emitted = decypher::parse(&query)
            .unwrap_or_else(|e| panic!("query: {query}, got: {e}"))
            .to_cypher();
        check!(
            emitted.contains(printed),
            "query: {query}, emitted: {emitted}"
        );
        roundtrip(&emitted);
    }
}

/// `BOTH`, `LEADING`, `TRAILING` and `FROM` stay names where that reading fits,
/// before a bracket also with a `FROM` further on.
///
/// Unit: `parse`
/// Precondition: `trim` of a variable or function with one of these names,
///               alone or followed by an operator, a property, an index or
///               another argument.
/// Expectation: A plain call without `FROM`.
#[test]
fn trim_keywords_stay_names() {
    for argument in [
        "both",
        "leading + 'x'",
        "trailing.name",
        "both[0]",
        "leading(x)",
        "trailing(x.from)",
        "both[x.from]",
        "leading, 'x'",
        "from",
        "from + 'x'",
        "from.name",
        "from, 'x'",
        "from[0]",
        "from['name'], 'x'",
        "both(x) - from",
        "leading[0] + from",
        "x.from",
        "both[0] + $from + 'x'",
        "both[0] + CASE WHEN from THEN from.name END",
        "both[0] STARTS WITH from.name",
        "both(x) ENDS WITH from",
        "leading[0] AND NOT from.ok",
        "leading(x).contains",
        "trailing[0] IN from.list",
        "both(x) IS NULL",
        "both[0] FROM s",
        "leading(x) FROM s",
        "both(x, y) FROM s",
        "both() FROM s",
        "leading(DISTINCT x) FROM s",
        "trailing[1..2] FROM s",
        "both(x, y)[0] FROM s",
    ] {
        let query = format!("RETURN trim({argument}) AS t");
        let emitted = decypher::parse(&query)
            .unwrap_or_else(|e| panic!("query: {query}, got: {e}"))
            .to_cypher();
        check!(
            emitted.contains(&format!("trim({argument})")),
            "query: {query}, emitted: {emitted}"
        );
    }
    for query in [
        "RETURN trim(BOTH 'x')",
        "RETURN trim(FROM 'x', 'y')",
        "RETURN trim(BOTH ('x') FROM)",
        "RETURN trim(('x') FROM )",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Round-trip `rt dynamic labels and keys in set and remove`: parse → serialise → re-parse must yield equal ASTs.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `SET` / `REMOVE` with `$(expr)` labels, mixed with static
///               ones, and `REMOVE n[key]`.
/// Expectation: Re-parsed AST equals the original parsed AST (#135).
#[test]
fn rt_dynamic_labels_and_keys_in_set_and_remove() {
    for query in [
        "MATCH (n) SET n:$($label);",
        "MATCH (n) SET n:$('Q');",
        "MATCH (n) SET n:A:$($label):B;",
        "MATCH (n) REMOVE n:$($label);",
        "MATCH (n) REMOVE n:A:$(n.kind);",
        "MATCH (n) REMOVE n[$key];",
        "MATCH (n) REMOVE n[$key], n.x, n:A;",
        "MATCH (n) REMOVE n.m[$key];",
        "MATCH (n) FOREACH (x IN [1] | REMOVE n:$($label), n[$key]);",
        // A composed `$(…)` expression used to lose everything after its
        // first operand, in patterns too.
        "MATCH (n) MATCH (m:$(n.kind)) RETURN m;",
        "MATCH ()-[r:$('A' + 'B')]->() RETURN r;",
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "emitted: {emitted}");
    }
}

/// Round-trip `rt schema commands`: index and constraint commands keep their
/// pattern, properties, kind, `IF NOT EXISTS` and `OPTIONS` (#164).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Every index kind and constraint kind of Neo4j 5 / Cypher 25,
///               node and relationship patterns, composite properties.
/// Expectation: Each prints as written (or in its canonical spelling) and
///              round-trips.
#[test]
fn rt_schema_commands() {
    for (query, printed) in [
        (
            "CREATE INDEX idx FOR (n:A) ON (n.x);",
            "CREATE INDEX idx FOR (n:A) ON (n.x);",
        ),
        (
            "CREATE INDEX FOR (n:A) ON (n.x);",
            "CREATE INDEX FOR (n:A) ON (n.x);",
        ),
        (
            "CREATE RANGE INDEX r IF NOT EXISTS FOR (n:A) ON (n.x, n.y) OPTIONS {indexProvider: 'range-1.0'};",
            "CREATE RANGE INDEX r IF NOT EXISTS FOR (n:A) ON (n.x, n.y) OPTIONS {indexProvider: 'range-1.0'};",
        ),
        (
            "CREATE TEXT INDEX t FOR ()-[r:R]-() ON (r.name);",
            "CREATE TEXT INDEX t FOR ()-[r:R]-() ON (r.name);",
        ),
        (
            "CREATE POINT INDEX p FOR (n:Place) ON (n.loc) OPTIONS $opts;",
            "CREATE POINT INDEX p FOR (n:Place) ON (n.loc) OPTIONS $opts;",
        ),
        (
            "CREATE VECTOR INDEX v FOR (n:Doc) ON (n.embedding);",
            "CREATE VECTOR INDEX v FOR (n:Doc) ON (n.embedding);",
        ),
        (
            "CREATE LOOKUP INDEX l FOR (n) ON EACH labels(n);",
            "CREATE LOOKUP INDEX l FOR (n) ON EACH labels(n);",
        ),
        (
            "CREATE LOOKUP INDEX l FOR ()-[r]-() ON EACH type(r);",
            "CREATE LOOKUP INDEX l FOR ()-[r]-() ON EACH type(r);",
        ),
        // `lookupIndexRelPattern` makes `EACH` optional for relationships.
        (
            "CREATE LOOKUP INDEX l FOR ()-[r]-() ON type(r);",
            "CREATE LOOKUP INDEX l FOR ()-[r]-() ON EACH type(r);",
        ),
        (
            "CREATE INDEX i IF NOT EXISTS FOR (n:A) ON (n.x);",
            "CREATE INDEX i IF NOT EXISTS FOR (n:A) ON (n.x);",
        ),
        (
            "CREATE CONSTRAINT c IF NOT EXISTS FOR (n:A) REQUIRE n.x IS UNIQUE;",
            "CREATE CONSTRAINT c IF NOT EXISTS FOR (n:A) REQUIRE n.x IS UNIQUE;",
        ),
        (
            "CREATE CONSTRAINT IF NOT EXISTS FOR (n:A) REQUIRE n.x IS NOT NULL;",
            "CREATE CONSTRAINT IF NOT EXISTS FOR (n:A) REQUIRE n.x IS NOT NULL;",
        ),
        (
            "CREATE FULLTEXT INDEX f FOR ()-[r:R|S]->() ON EACH [r.a, r.b];",
            "CREATE FULLTEXT INDEX f FOR ()-[r:R|S]-() ON EACH [r.a, r.b];",
        ),
        (
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS UNIQUE;",
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS UNIQUE;",
        ),
        (
            "CREATE CONSTRAINT c IF NOT EXISTS FOR (n:A) REQUIRE (n.x, n.y) IS NODE KEY;",
            "CREATE CONSTRAINT c IF NOT EXISTS FOR (n:A) REQUIRE (n.x, n.y) IS NODE KEY;",
        ),
        (
            "CREATE CONSTRAINT FOR (n:A) REQUIRE n.x IS NOT NULL;",
            "CREATE CONSTRAINT FOR (n:A) REQUIRE n.x IS NOT NULL;",
        ),
        (
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x :: LIST<STRING NOT NULL>;",
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS :: LIST<STRING NOT NULL>;",
        ),
        (
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS TYPED INTEGER | FLOAT;",
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS :: INTEGER | FLOAT;",
        ),
        (
            "CREATE CONSTRAINT c FOR ()-[r:R]-() REQUIRE r.x IS REL UNIQUE;",
            "CREATE CONSTRAINT c FOR ()-[r:R]-() REQUIRE r.x IS RELATIONSHIP UNIQUE;",
        ),
        (
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS KEY OPTIONS {indexProvider: 'range-1.0'};",
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS KEY OPTIONS {indexProvider: 'range-1.0'};",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt keyword literals`: `Inf`, `Infinity` and `NaN` are float
/// literals, and the normal form of `normalize` is a keyword (#165).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: The keywords in any case, next to a call, a property lookup
///               and an escaped name of the same spelling.
/// Expectation: Literals and forms print in their canonical spelling; calls,
///              property lookups and escaped names keep their reading.
#[test]
fn rt_keyword_literals() {
    for (query, printed) in [
        (
            "RETURN Inf AS a, infinity AS b, -INF AS c;",
            "RETURN Infinity AS a, Infinity AS b, -Infinity AS c;",
        ),
        (
            "RETURN normalize('a', NFKD) AS a, normalize('b', nfc) AS b;",
            "RETURN normalize('a', NFKD) AS a, normalize('b', NFC) AS b;",
        ),
        ("RETURN nan(1) AS x;", "RETURN nan(1) AS x;"),
        (
            "WITH {x: 1} AS inf RETURN inf.x AS x;",
            "WITH {x: 1} AS `inf` RETURN `inf`.x AS x;",
        ),
        (
            "WITH 'NFC' AS `NFKD` RETURN normalize('a', `NFKD`) AS a;",
            "WITH 'NFC' AS `NFKD` RETURN normalize('a', `NFKD`) AS a;",
        ),
        // A map projection needs a variable; as a key, label or type the
        // words are names. Printed, they keep backticks everywhere.
        (
            "WITH {x: 1} AS inf RETURN inf{.x} AS m;",
            "WITH {x: 1} AS `inf` RETURN `inf`{.x} AS m;",
        ),
        (
            "MATCH (n:inf)-[:NaN]->(m) RETURN {inf: 1, nan: n.infinity} AS m;",
            "MATCH (n:inf)-[:NaN]->(m) RETURN {inf: 1, nan: n.infinity} AS m;",
        ),
        (
            "RETURN toUpper(normalize('s', NFKC)) AS x;",
            "RETURN toUpper(normalize('s', NFKC)) AS x;",
        ),
    ] {
        roundtrip(printed);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
    }
    // NaN is not equal to itself, so it is checked by its printed form.
    let emitted = decypher::parse("RETURN NaN AS n").unwrap().to_cypher();
    check!(emitted == "RETURN NaN AS n;");
    check!(decypher::parse(&emitted).unwrap().to_cypher() == emitted);
}

/// Round-trip `rt finish keeps updates`: the updating clauses before `FINISH`
/// stay in the AST and the printed query (#163).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `SET`, `CREATE`, `MERGE` and `DELETE` before `FINISH`, in a
///               single-part and a multi-part query.
/// Expectation: Each prints with its updates and round-trips.
#[test]
fn rt_finish_keeps_updates() {
    for query in [
        "MATCH (n) SET n.x = 1 FINISH;",
        "CREATE (n:A) FINISH;",
        "MERGE (n:A {x: 1}) ON CREATE SET n.y = 2 FINISH;",
        "MATCH (n) DETACH DELETE n FINISH;",
        "MATCH (n) WITH n SET n.x = 1 REMOVE n.y FINISH;",
        "MATCH (n) FINISH;",
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}, emitted: {emitted}");
    }
}

/// Round-trip `rt call subquery scope`: `CALL (a, b) { … }`, `CALL (*)` and
/// `CALL ()` keep their scope (#167).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Each scope form, at the top level and inside `EXISTS`.
/// Expectation: Each prints as written and round-trips.
#[test]
fn rt_call_subquery_scope() {
    for query in [
        "MATCH (n) CALL (n) { RETURN n.x AS x } RETURN x;",
        "MATCH (n), (m) CALL (n, m) { RETURN 1 AS x } RETURN x;",
        "MATCH (n) CALL () { RETURN 1 AS x } RETURN x;",
        "MATCH (n) CALL (*) { RETURN n.x AS x } RETURN x;",
        "MATCH (n) WHERE EXISTS { CALL (n) { MATCH (n)-->(m) RETURN m } RETURN m } RETURN n;",
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
    }
}

/// Round-trip `rt extended case`: a simple `CASE` takes comparison, `IS`,
/// string and type tests and comma-separated operands after `WHEN` (#166).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Neo4j's `extendedWhen` forms, Cypher 25's `WHEN IN`, and a
///               variable named `in`.
/// Expectation: Each prints in its canonical form and round-trips; a
///              comma list becomes one alternative per operand.
#[test]
fn rt_extended_case() {
    for (query, printed) in [
        (
            "RETURN CASE 1 WHEN > 0 THEN 'p' ELSE 'n' END AS x;",
            "RETURN CASE 1 WHEN > 0 THEN 'p' ELSE 'n' END AS x;",
        ),
        (
            "RETURN CASE 1 WHEN = 1 THEN 1 WHEN <> 2 THEN 2 WHEN =~ 'x' THEN 3 END AS x;",
            "RETURN CASE 1 WHEN = 1 THEN 1 WHEN <> 2 THEN 2 WHEN =~ 'x' THEN 3 END AS x;",
        ),
        (
            "RETURN CASE 1 WHEN 1 THEN 'a' WHEN >= 2, < -5 THEN 'b' END AS x;",
            "RETURN CASE 1 WHEN 1 THEN 'a' WHEN >= 2 THEN 'b' WHEN < -5 THEN 'b' END AS x;",
        ),
        (
            "WITH NULL AS v RETURN CASE v WHEN IS NULL THEN 'n' WHEN IS NOT NULL THEN 'v' END AS x;",
            "WITH NULL AS v RETURN CASE v WHEN IS NULL THEN 'n' WHEN IS NOT NULL THEN 'v' END AS x;",
        ),
        (
            "RETURN CASE 's' WHEN STARTS WITH 'a' THEN 1 WHEN ENDS WITH 's' THEN 2 WHEN CONTAINS 'x' THEN 3 END AS x;",
            "RETURN CASE 's' WHEN STARTS WITH 'a' THEN 1 WHEN ENDS WITH 's' THEN 2 WHEN CONTAINS 'x' THEN 3 END AS x;",
        ),
        (
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 WHEN IS TYPED FLOAT THEN 2 END AS x;",
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 WHEN :: FLOAT THEN 2 END AS x;",
        ),
        (
            "RETURN CASE 'a' WHEN IS NORMALIZED THEN 1 END AS x;",
            "RETURN CASE 'a' WHEN IS NORMALIZED THEN 1 END AS x;",
        ),
        (
            "RETURN CASE 1 WHEN IN [1] THEN 1 END AS x;",
            "RETURN CASE 1 WHEN IN [1] THEN 1 END AS x;",
        ),
        (
            "WITH 1 AS `in` RETURN CASE 1 WHEN `in` THEN 1 END AS x;",
            "WITH 1 AS `in` RETURN CASE 1 WHEN `in` THEN 1 END AS x;",
        ),
        (
            "RETURN CASE CASE 1 WHEN > 0 THEN 2 END WHEN > 1 THEN 'y' END AS x;",
            "RETURN CASE CASE 1 WHEN > 0 THEN 2 END WHEN > 1 THEN 'y' END AS x;",
        ),
        ("RETURN 1 :: INTEGER AS x;", "RETURN 1 IS :: INTEGER AS x;"),
        // Comments are trivia in the lookahead, but `::` is one token.
        (
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 END AS x;",
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 END AS x;",
        ),
        (
            "WITH 1 AS `in` RETURN CASE 1 WHEN in /* c */ THEN 1 END AS x;",
            "WITH 1 AS `in` RETURN CASE 1 WHEN `in` THEN 1 END AS x;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt unit subquery at end`: a query may end with a `CALL { … }`
/// that returns nothing, and a subquery body may end with `FINISH` (#168).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Single-part and multi-part queries ending in a unit
///               subquery, with and without `IN TRANSACTIONS`.
/// Expectation: Each prints as written and round-trips; a subquery that
///              returns rows still needs a `RETURN` after it.
#[test]
fn rt_unit_subquery_at_end() {
    for query in [
        "UNWIND [1] AS x CALL { WITH x CREATE (:A {x: x}) };",
        "LOAD CSV FROM 'f' AS row CALL { WITH row CREATE (:A) } IN TRANSACTIONS OF 10 ROWS;",
        "MATCH (n) WITH n CALL { WITH n SET n.x = 1 };",
        "MATCH (n) CALL { WITH n SET n.x = 1 FINISH };",
        "MATCH (n) CALL { WITH n FINISH } RETURN n;",
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
    }
    for query in [
        "MATCH (n) CALL { WITH n RETURN n.x AS x }",
        "MATCH (n) CALL { WITH n RETURN * }",
        "MATCH (n) CALL { WITH n RETURN n.name }",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Round-trip `rt in transactions options`: every parameter of Neo4j's
/// `subqueryInTransactionsParameters` (#169).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `OF` with an expression, `ROW`, `CONCURRENT`, `ON ERROR
///               RETRY`, `REPORT STATUS AS`, `DISJOINT BY`.
/// Expectation: Each prints in its canonical form and round-trips.
#[test]
fn rt_in_transactions_options() {
    let call = "UNWIND [1] AS x CALL { WITH x CREATE (:A {x: x}) }";
    for (tail, printed) in [
        (
            "IN TRANSACTIONS OF $b ROWS RETURN x;",
            "IN TRANSACTIONS OF $b ROWS RETURN x;",
        ),
        (
            "IN TRANSACTIONS OF 2 * 5 ROWS RETURN x;",
            "IN TRANSACTIONS OF 2 * 5 ROWS RETURN x;",
        ),
        (
            "IN TRANSACTIONS OF 1 ROW RETURN x;",
            "IN TRANSACTIONS OF 1 ROWS RETURN x;",
        ),
        (
            "IN TRANSACTIONS REPORT STATUS AS s RETURN s;",
            "IN TRANSACTIONS REPORT STATUS AS s RETURN s;",
        ),
        (
            "IN 3 CONCURRENT TRANSACTIONS RETURN x;",
            "IN 3 CONCURRENT TRANSACTIONS RETURN x;",
        ),
        (
            "IN CONCURRENT TRANSACTIONS OF 10 ROWS ON ERROR CONTINUE RETURN x;",
            "IN CONCURRENT TRANSACTIONS OF 10 ROWS ON ERROR CONTINUE RETURN x;",
        ),
        (
            "IN TRANSACTIONS ON ERROR RETRY FOR 3 SECONDS THEN CONTINUE REPORT STATUS AS s RETURN s;",
            "IN TRANSACTIONS ON ERROR RETRY FOR 3 SECONDS THEN CONTINUE REPORT STATUS AS s RETURN s;",
        ),
        (
            "IN TRANSACTIONS ON ERROR RETRY 2 SEC RETURN x;",
            "IN TRANSACTIONS ON ERROR RETRY FOR 2 SECONDS RETURN x;",
        ),
        (
            "IN TRANSACTIONS ON ERROR RETRY RETURN x;",
            "IN TRANSACTIONS ON ERROR RETRY RETURN x;",
        ),
        (
            "IN TRANSACTIONS ON ERROR RETRY THEN CONTINUE RETURN x;",
            "IN TRANSACTIONS ON ERROR RETRY THEN CONTINUE RETURN x;",
        ),
        (
            "IN CONCURRENT TRANSACTIONS DISJOINT BY (x, x + 1) RETURN x;",
            "IN CONCURRENT TRANSACTIONS DISJOINT BY (x, x + 1) RETURN x;",
        ),
        (
            "IN CONCURRENT TRANSACTIONS DISJOINT BY AUTO RETURN x;",
            "IN CONCURRENT TRANSACTIONS DISJOINT BY AUTO RETURN x;",
        ),
    ] {
        let query = format!("{call} {tail}");
        let printed = format!("{call} {printed}");
        let emitted = decypher::parse(query.as_str()).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(&printed);
    }
    // Neo4j's grammar has only `CONCURRENT`; `CONCURRENTLY` belongs to no
    // `IN TRANSACTIONS` form.
    check!(
        decypher::parse(format!("{call} IN CONCURRENTLY TRANSACTIONS RETURN x").as_str()).is_err()
    );
}

/// Round-trip `rt optional call`: `OPTIONAL CALL` for procedures and
/// subqueries (#170).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: A standalone, an in-query and a subquery `OPTIONAL CALL`,
///               and `OPTIONAL MATCH` next to them.
/// Expectation: Each prints as written and round-trips.
#[test]
fn rt_optional_call() {
    for query in [
        "OPTIONAL CALL db.labels() YIELD label RETURN label;",
        "MATCH (n) OPTIONAL CALL db.labels() YIELD label RETURN n, label;",
        "MATCH (n) OPTIONAL CALL { WITH n MATCH (n)-->(m) RETURN m } RETURN n, m;",
        "OPTIONAL CALL db.labels();",
        // `OPTIONAL CALL (` is a subquery scope; a procedure has a name.
        "MATCH (n) OPTIONAL CALL (n) { MATCH (n)-->(m) RETURN m } RETURN m;",
        "OPTIONAL CALL db.labels() YIELD label WHERE label <> 'A' RETURN label;",
        "MATCH (n) OPTIONAL MATCH (n)-->(m) RETURN m;",
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
    }
}

/// Round-trip `rt parenthesized path where`: a parenthesized path takes a
/// `WHERE`, with and without a quantifier (#171).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Neo4j's `parenthesizedPath` with `WHERE`, quantified and
///               not, and a `WHERE` around a quantified group.
/// Expectation: Each prints as written (quantifiers in `{m,n}` form) and
///              round-trips.
#[test]
fn rt_parenthesized_path_where() {
    for (query, printed) in [
        (
            "MATCH (x) ((a)-[:R]->(b) WHERE a.v < b.v)+ (y) RETURN x;",
            "MATCH (x) ((a)-[:R]->(b) WHERE a.v < b.v){1,} (y) RETURN x;",
        ),
        (
            "MATCH p = ((a)-[r]->(b) WHERE r.w > 0){1,3} RETURN p;",
            "MATCH p = ((a)-[r]->(b) WHERE r.w > 0){1,3} RETURN p;",
        ),
        (
            "MATCH ((a)-->(b) WHERE a.x > 1) RETURN a;",
            "MATCH ((a)-->(b) WHERE a.x > 1) RETURN a;",
        ),
        (
            "MATCH (((a)-->(b))+ WHERE size(a) > 1) RETURN 1 AS z;",
            "MATCH (((a)-->(b)){1,} WHERE size(a) > 1) RETURN 1 AS z;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt query hints`: `USING INDEX`, `SCAN` and `JOIN` after a
/// `MATCH` pattern (#172).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Each hint that Neo4j accepts, and two hints in a row.
/// Expectation: Each prints as written and round-trips.
#[test]
fn rt_query_hints() {
    for query in [
        "MATCH (n:A) USING INDEX n:A(x) WHERE n.x = 1 RETURN n;",
        "MATCH (n:A) USING TEXT INDEX SEEK n:A(name, age) RETURN n;",
        "MATCH (n:A)-->(m:B) USING JOIN ON n, m RETURN n;",
        "MATCH (n:A) USING SCAN n:A RETURN n;",
        "MATCH (n:A) USING INDEX n:A(x) USING SCAN n:A RETURN n;",
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
    }
    // Keywords in any case.
    let emitted = decypher::parse("MATCH (n:A) using index SeEk n:A(x) RETURN n")
        .unwrap()
        .to_cypher();
    check!(emitted == "MATCH (n:A) USING INDEX SEEK n:A(x) RETURN n;");
    let emitted = decypher::parse("MATCH (a:A)-[r]->(b) using join on a using scan a:A RETURN a")
        .unwrap()
        .to_cypher();
    check!(emitted == "MATCH (a:A)-[r]->(b) USING JOIN ON a USING SCAN a:A RETURN a;");
}

/// Round-trip `rt offset and order by clause`: `OFFSET` is `SKIP`, and
/// `ORDER BY` / `SKIP` / `LIMIT` make a clause of their own (#173).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `OFFSET` in a `RETURN` and as a clause; `ORDER BY`,
///               `SKIP` and `LIMIT` as clauses; a variable named `offset`.
/// Expectation: `OFFSET` prints as `SKIP`, a clause of its own as
///              `WITH * …`; each round-trips.
#[test]
fn rt_offset_and_order_by_clause() {
    for (query, printed) in [
        ("MATCH (n) RETURN n OFFSET 1;", "MATCH (n) RETURN n SKIP 1;"),
        (
            "MATCH (n) RETURN n ORDER BY n.x OFFSET 1 LIMIT 2;",
            "MATCH (n) RETURN n ORDER BY n.x SKIP 1 LIMIT 2;",
        ),
        (
            "MATCH (n) ORDER BY n.x LIMIT 5 RETURN n;",
            "MATCH (n) WITH * ORDER BY n.x LIMIT 5 RETURN n;",
        ),
        (
            "MATCH (n) LIMIT 3 RETURN n;",
            "MATCH (n) WITH * LIMIT 3 RETURN n;",
        ),
        (
            "MATCH (n) OFFSET 1 LIMIT 2 RETURN n;",
            "MATCH (n) WITH * SKIP 1 LIMIT 2 RETURN n;",
        ),
        (
            "WITH 1 AS offset RETURN offset;",
            "WITH 1 AS offset RETURN offset;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
    // The clause is `WITH *` with no items: `OFFSET` there is the keyword.
    use decypher::ast::{QueryBody, query::SingleQueryKind};
    let parsed = decypher::parse("MATCH (n) OFFSET 1 LIMIT 2 RETURN n").unwrap();
    let QueryBody::SingleQuery(single) = &parsed.statements[0].body else {
        panic!("expected a single query");
    };
    let SingleQueryKind::MultiPart(mp) = &single.kind else {
        panic!("expected a multi-part query");
    };
    let with = &mp.parts[0].with;
    check!(with.star && with.items.is_empty());
    check!(with.skip.is_some() && with.limit.is_some());
}

/// Round-trip `rt type syntax`: Cypher 25's `TIMESTAMP` types, `TIMEZONE`,
/// `UUID` and `VECTOR` (#174).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Each form of Neo4j's `typeName` that was rejected.
/// Expectation: Each prints as written, round-trips and analyzes.
#[test]
fn rt_type_syntax() {
    for ty in [
        "TIMESTAMP WITH TIMEZONE",
        "TIMESTAMP WITHOUT TIMEZONE",
        "TIMESTAMP WITH TIME ZONE",
        "TIME WITH TIMEZONE",
        "UUID",
        "VECTOR",
        "VECTOR(3)",
        "VECTOR<INT8>(3)",
        "VECTOR(3, INT8)",
        "VECTOR<FLOAT32 NOT NULL>(1024)",
    ] {
        let query = format!("RETURN 1 IS :: {ty} AS x;");
        let emitted = decypher::parse(query.as_str()).unwrap().to_cypher();
        check!(emitted == query, "type: {ty}");
        roundtrip(&query);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query.as_str()).is_ok(), "type: {ty}");
    }
}

/// Round-trip `rt match and path modes`: match modes, path modes, `PATH
/// GROUP` and parameter counts in path selectors (#175).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Neo4j's `matchMode` and `pathPatternPrefix` forms that were
///               rejected; variables named like the new words.
/// Expectation: Each prints in its canonical form (`PATH`/`PATHS` dropped,
///              `ELEMENT BINDINGS` as `ELEMENTS`) and round-trips.
#[test]
fn rt_match_and_path_modes() {
    for (query, printed) in [
        (
            "MATCH p = SHORTEST 1 PATH GROUP (a)-[:R]->(b) RETURN p;",
            "MATCH p = SHORTEST 1 GROUPS (a)-[:R]->(b) RETURN p;",
        ),
        (
            "MATCH REPEATABLE ELEMENTS (n)-->(m) RETURN n;",
            "MATCH REPEATABLE ELEMENTS (n)-->(m) RETURN n;",
        ),
        (
            "MATCH REPEATABLE ELEMENT BINDINGS (n)-->(m) RETURN n;",
            "MATCH REPEATABLE ELEMENTS (n)-->(m) RETURN n;",
        ),
        (
            "MATCH DIFFERENT RELATIONSHIPS (n)-->(m) RETURN n;",
            "MATCH DIFFERENT RELATIONSHIPS (n)-->(m) RETURN n;",
        ),
        (
            "MATCH p = ANY SHORTEST TRAIL PATHS (a)-[:R]->(b) RETURN p;",
            "MATCH p = ANY SHORTEST TRAIL (a)-[:R]->(b) RETURN p;",
        ),
        (
            "MATCH p = ACYCLIC PATH (a)-->(b) RETURN p;",
            "MATCH p = ACYCLIC (a)-->(b) RETURN p;",
        ),
        (
            "MATCH p = SHORTEST $k (a)-->(b) RETURN p;",
            "MATCH p = SHORTEST $k (a)-->(b) RETURN p;",
        ),
        (
            "MATCH p = SHORTEST 2 WALK GROUPS (a)-->(b) RETURN p;",
            "MATCH p = SHORTEST 2 WALK GROUPS (a)-->(b) RETURN p;",
        ),
        (
            "MATCH (n) WHERE EXISTS { MATCH REPEATABLE ELEMENTS (n)-->(m) } RETURN n;",
            "MATCH (n) WHERE EXISTS { MATCH REPEATABLE ELEMENTS (n)-->(m) } RETURN n;",
        ),
        (
            "MATCH trail = (a)-->(b) RETURN trail;",
            "MATCH trail = (a)-->(b) RETURN trail;",
        ),
        (
            "MATCH (repeatable) RETURN repeatable;",
            "MATCH (repeatable) RETURN repeatable;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt dynamic any all`: `$any(…)` and `$all(…)` labels and types
/// (#176).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Each form on nodes, relationships and in a label
///               predicate, next to `$(…)` and a variable named `any`.
/// Expectation: Each prints as written and round-trips.
#[test]
fn rt_dynamic_any_all() {
    for query in [
        "MATCH (a:$any(['A', 'B'])) RETURN a;",
        "MATCH (a:$all(['A', 'B'])) RETURN a;",
        "MATCH (a:$(['A'])) RETURN a;",
        "MATCH ()-[r:$any(['R', 'S'])]->() RETURN r;",
        "MATCH (a) WHERE a:$any(['A']) RETURN a;",
        "MATCH (a:$any(['A'])|B) RETURN a;",
        "WITH 'A' AS any MATCH (a:$(any)) RETURN a;",
    ] {
        roundtrip(query);
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
    }
}

/// Round-trip `rt set remove is`: `SET n IS A` and `REMOVE n IS A` mean
/// `SET n:A` and `REMOVE n:A` (#177).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Neo4j's `SetLabelsIs` / `RemoveLabelsIs`, with a static
///               and a dynamic label.
/// Expectation: Each prints with `:` and round-trips.
#[test]
fn rt_set_remove_is() {
    for (query, printed) in [
        ("MATCH (n) SET n IS A;", "MATCH (n) SET n:A;"),
        ("MATCH (n) SET n IS $('A');", "MATCH (n) SET n:$('A');"),
        ("MATCH (n) REMOVE n IS A;", "MATCH (n) REMOVE n:A;"),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
    // `SET n IS NULL` sets the label `NULL` (any keyword names a label
    // there, as in Neo4j's `nodeLabelsIs`).
    check!(
        decypher::parse("MATCH (n) SET n IS NULL")
            .unwrap()
            .to_cypher()
            == "MATCH (n) SET n:`NULL`;"
    );
    // Other `IS` predicates are no labels: each of these is a syntax error.
    for query in [
        "MATCH (n) SET n IS A IS B",
        "MATCH (n) SET n IS NOT NULL",
        "MATCH (n) SET n IS :: INTEGER",
        "MATCH (n) REMOVE n IS A IS B",
        "MATCH (n) REMOVE n IS",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Round-trip `rt use graph`: `USE GRAPH name` is `USE name` (#178).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `USE GRAPH` with a plain, qualified and escaped name, in a
///               query and a subquery, next to `graph.byName(…)` and a graph
///               named `graph`.
/// Expectation: `GRAPH` is dropped; the other forms print as written.
#[test]
fn rt_use_graph() {
    for (query, printed) in [
        (
            "USE GRAPH neo4j MATCH (n) RETURN n;",
            "USE neo4j MATCH (n) RETURN n;",
        ),
        (
            "USE GRAPH composite.part MATCH (n) RETURN n;",
            "USE composite.part MATCH (n) RETURN n;",
        ),
        (
            "USE GRAPH `my db` MATCH (n) RETURN n;",
            "USE `my db` MATCH (n) RETURN n;",
        ),
        (
            "MATCH (n) CALL { USE GRAPH other MATCH (m) RETURN m } RETURN n, m;",
            "MATCH (n) CALL { USE other MATCH (m) RETURN m } RETURN n, m;",
        ),
        (
            "USE graph.byName('x') MATCH (n) RETURN n;",
            "USE graph.byName('x') MATCH (n) RETURN n;",
        ),
        (
            "USE graph MATCH (n) RETURN n;",
            "USE graph MATCH (n) RETURN n;",
        ),
        // A keyword names a graph too, unless it starts the next clause.
        (
            "USE GRAPH index MATCH (n) RETURN n;",
            "USE index MATCH (n) RETURN n;",
        ),
        (
            "USE GRAPH graph MATCH (n) RETURN n;",
            "USE graph MATCH (n) RETURN n;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt digit separators`: `_` between digits in number literals
/// (#179).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Decimal, float, hexadecimal, octal and exponent forms; a
///               trailing or doubled `_`; names starting with `_`.
/// Expectation: The values print without separators; a `_` that separates
///              no two digits is no part of the number.
#[test]
fn rt_digit_separators() {
    let emitted = decypher::parse("RETURN 1_000 AS a, 1_000.5 AS b, 0xFF_FF AS c, 0o7_7 AS d;")
        .unwrap()
        .to_cypher();
    check!(emitted == "RETURN 1000 AS a, 1000.5 AS b, 65535 AS c, 63 AS d;");
    roundtrip(&emitted);
    for query in ["RETURN 1_ AS x", "RETURN 1__0 AS x"] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
    roundtrip("WITH 1 AS _x RETURN _x;");
}

/// Round-trip `rt keyword names`: keywords, `TRUE`, `FALSE` and `NULL`
/// included, as property keys, labels and relationship types (#180).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Such names after `.`, after `:` in patterns, label
///               predicates and `SET`/`REMOVE`.
/// Expectation: They parse as names and print escaped; `WHERE` after a
///              label still starts a predicate.
#[test]
fn rt_keyword_names() {
    for (query, printed) in [
        (
            "MATCH (n) RETURN n.true AS a, n.null AS b, n.where AS c;",
            "MATCH (n) RETURN n.`true` AS a, n.`null` AS b, n.`where` AS c;",
        ),
        ("MATCH (n:Null) RETURN n;", "MATCH (n:`Null`) RETURN n;"),
        ("MATCH (n:Where) RETURN n;", "MATCH (n:`Where`) RETURN n;"),
        (
            "MATCH (n:TRUE:FALSE) RETURN n;",
            "MATCH (n:`TRUE`:`FALSE`) RETURN n;",
        ),
        (
            "MATCH ()-[r:NULL]->() RETURN r;",
            "MATCH ()-[r:`NULL`]->() RETURN r;",
        ),
        (
            "MATCH (n) WHERE n:Null RETURN n;",
            "MATCH (n) WHERE n:`Null` RETURN n;",
        ),
        (
            "MATCH (n) SET n:Null RETURN n;",
            "MATCH (n) SET n:`Null` RETURN n;",
        ),
        (
            "MATCH (n:A WHERE n.x > 1) RETURN n;",
            "MATCH (n:A WHERE n.x > 1) RETURN n;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt insert and nodetach`: GQL's `INSERT` and `NODETACH
/// DELETE` (#181).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `INSERT` at the top level, after a clause and in a
///               subquery, with `&` labels; `NODETACH DELETE`; a variable
///               named `insert`.
/// Expectation: `INSERT` prints as written, `NODETACH DELETE` as `DELETE`;
///              each round-trips.
#[test]
fn rt_insert_and_nodetach() {
    for (query, printed) in [
        (
            "INSERT (a:A {x: 1})-[:R]->(b:B);",
            "INSERT (a:A {x: 1})-[:R]->(b:B);",
        ),
        ("INSERT (a:A&B);", "INSERT (a:A&B);"),
        (
            "UNWIND [1] AS x INSERT (:A {x: x}) RETURN x;",
            "UNWIND [1] AS x INSERT (:A {x: x}) RETURN x;",
        ),
        (
            "MATCH (n) CALL { WITH n INSERT (:A) } RETURN n;",
            "MATCH (n) CALL { WITH n INSERT (:A) } RETURN n;",
        ),
        ("MATCH (n) NODETACH DELETE n;", "MATCH (n) DELETE n;"),
        (
            "WITH 1 AS insert RETURN insert;",
            "WITH 1 AS insert RETURN insert;",
        ),
        // An alias named `insert` in front of a pattern stays an alias.
        (
            "MATCH (n) WITH n AS insert MATCH (insert)--(m) RETURN m;",
            "MATCH (n) WITH n AS insert MATCH (insert)--(m) RETURN m;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt administration commands`: commands without an AST are kept
/// as written instead of being misread or refused (#188).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `SHOW` kinds and filters, `TERMINATE`, database, user,
///               role, privilege and alias commands, next to a query.
/// Expectation: Each prints as written; the modelled commands keep their
///              AST; an unparsed tail after a schema command is an error.
#[test]
fn rt_administration_commands() {
    use decypher::ast::QueryBody;
    use decypher::ast::schema::SchemaCommand;
    for query in [
        "SHOW TRANSACTIONS;",
        "SHOW SETTINGS YIELD name;",
        "SHOW RANGE INDEXES;",
        "SHOW UNIQUE CONSTRAINTS;",
        "TERMINATE TRANSACTIONS 'neo4j-transaction-1';",
        "CREATE DATABASE foo IF NOT EXISTS;",
        "DROP DATABASE foo IF EXISTS;",
        "CREATE USER bob SET PASSWORD 'x';",
        "GRANT ROLE admin TO bob;",
        "ALTER DATABASE foo SET ACCESS READ ONLY;",
        "START DATABASE foo;",
        "STOP DATABASE foo;",
        "DRYRUN REALLOCATE DATABASES;",
        "CREATE ALIAS a FOR DATABASE foo;",
    ] {
        let parsed = decypher::parse(query).unwrap();
        check!(
            matches!(
                parsed.statements.as_slice(),
                [decypher::ast::Statement {
                    body: QueryBody::SchemaCommand(SchemaCommand::Administration(_)),
                    ..
                }]
            ),
            "query: {query}"
        );
        check!(parsed.to_cypher() == query, "query: {query}");
    }
    roundtrip("SHOW INDEXES;");
    roundtrip("DROP INDEX idx IF EXISTS;");
    check!(decypher::parse("DROP INDEX idx garbage").is_err());
    // `START`/`STOP` start a command only before `DATABASE`.
    check!(decypher::parse("START foo").is_err());
}

/// A list slice may omit both bounds (`l[..]`, the whole list), as
/// openCypher's `'[' Expression? '..' Expression? ']'` allows (#213).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `[..]`, `[1..]`, `[..2]`, `[0..1 + 1]` and an index; and an
///               empty index `l[]`.
/// Expectation: Each slice prints as written and round-trips; `l[]` is a
///              syntax error, not an internal one.
#[test]
fn rt_open_list_slice() {
    for query in [
        "RETURN [1, 2, 3][..] AS x;",
        "WITH [1, 2] AS l RETURN l[..] AS x;",
        "RETURN [1, 2, 3][1..] AS x;",
        "RETURN [1, 2, 3][..2] AS x;",
        "RETURN [1, 2, 3][0..1 + 1] AS x;",
        "RETURN [1, 2, 3][1] AS x;",
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
        roundtrip(query);
    }
    let err = decypher::parse("WITH [1] AS l RETURN l[] AS x").unwrap_err();
    check!(matches!(
        err.kind,
        decypher::ErrorKind::UnexpectedToken { .. }
    ));
}

/// `RETURN *` after `SHOW … YIELD` keeps its star, alone and before items
/// (#204).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `SHOW INDEXES … YIELD … RETURN *`, `SHOW CONSTRAINTS …`,
///               `RETURN *, name AS n` and `RETURN DISTINCT * ORDER BY …`.
/// Expectation: Each prints as written and round-trips; the `ReturnBody`
///              has `star` set.
#[test]
fn rt_show_return_star() {
    for query in [
        "SHOW INDEXES YIELD name, type, labelsOrTypes, properties RETURN *;",
        "SHOW CONSTRAINTS YIELD name RETURN *;",
        "SHOW INDEXES YIELD name RETURN *, name AS n;",
        "SHOW INDEXES YIELD name RETURN DISTINCT * ORDER BY name LIMIT 2;",
    ] {
        let parsed = decypher::parse(query).unwrap();
        check!(parsed.to_cypher() == query, "query: {query}");
        roundtrip(query);
        let star = match parsed.statements.as_slice() {
            [
                decypher::ast::Statement {
                    body: decypher::ast::QueryBody::Show(show),
                    ..
                },
            ] => show.return_clause.as_ref().is_some_and(|r| r.star),
            _ => false,
        };
        check!(star, "query: {query}");
    }
}

/// Cypher 25's `FILTER`, `LET`, `FOR`, `RETURN ALL` and `GROUP BY` parse
/// and print in their Cypher 5 form (#183).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Each clause, plus names (`let`, `all`, `filter`, `for`)
///               that must stay names, and `RETRY FOR 2 SECONDS`.
/// Expectation: `FILTER` prints as `WITH * WHERE`, `LET` as `WITH *, … AS`,
///              `FOR` as `UNWIND`; `ALL` is dropped; `GROUP BY` prints as
///              written; the names round-trip.
#[test]
fn rt_gql_clauses() {
    for (query, printed) in [
        (
            "MATCH (n) FILTER n.x > 1 RETURN n;",
            "MATCH (n) WITH * WHERE n.x > 1 RETURN n;",
        ),
        (
            "MATCH (n) FILTER WHERE n.x > 1 RETURN n;",
            "MATCH (n) WITH * WHERE n.x > 1 RETURN n;",
        ),
        (
            "MATCH (n) LET x = n.a, y = 2 RETURN x, y;",
            "MATCH (n) WITH *, n.a AS x, 2 AS y RETURN x, y;",
        ),
        ("FOR x IN [1, 2] RETURN x;", "UNWIND [1, 2] AS x RETURN x;"),
        (
            "LET count = 1 RETURN count;",
            "WITH *, 1 AS count RETURN count;",
        ),
        ("MATCH (n) RETURN ALL n;", "MATCH (n) RETURN n;"),
        (
            "MATCH (n) RETURN n.a AS a, count(*) AS c GROUP BY a;",
            "MATCH (n) RETURN n.a AS a, COUNT(*) AS c GROUP BY a;",
        ),
        (
            "MATCH (n) RETURN count(*) AS c GROUP BY ();",
            "MATCH (n) RETURN COUNT(*) AS c GROUP BY ();",
        ),
        (
            "MATCH (n) WITH n.a AS a, count(*) AS c GROUP BY ALL RETURN a;",
            "MATCH (n) WITH n.a AS a, COUNT(*) AS c GROUP BY ALL RETURN a;",
        ),
        (
            "MATCH (n) WITH n AS let LET y = 1 RETURN y;",
            "MATCH (n) WITH n AS let WITH *, 1 AS y RETURN y;",
        ),
        (
            "WITH 1 AS all RETURN all + 1 AS y;",
            "WITH 1 AS `all` RETURN `all` + 1 AS y;",
        ),
        (
            "WITH 1 AS filter RETURN filter;",
            "WITH 1 AS `filter` RETURN `filter`;",
        ),
        (
            "WITH 1 AS all RETURN all ORDER BY all;",
            "WITH 1 AS `all` RETURN `all` ORDER BY `all`;",
        ),
        (
            "WITH 1 AS all RETURN all OFFSET 1;",
            "WITH 1 AS `all` RETURN `all` SKIP 1;",
        ),
        (
            "WITH 1 AS all WITH all WHERE all > 0 RETURN all UNION RETURN 2 AS all;",
            "WITH 1 AS `all` WITH `all` WHERE `all` > 0 RETURN `all` UNION RETURN 2 AS `all`;",
        ),
        (
            "MATCH (n) RETURN ALL NOT n.x AS a;",
            "MATCH (n) RETURN NOT n.x AS a;",
        ),
        (
            "RETURN ALL all(x IN [1] WHERE x > 0) AS a;",
            "RETURN ALL(x IN [1] WHERE x > 0) AS a;",
        ),
        (
            "MATCH (n) WITH n.a AS a, n.x = 1 AS eq RETURN eq;",
            "MATCH (n) WITH n.a AS a, n.x = 1 AS eq RETURN eq;",
        ),
        (
            "UNWIND [1] AS x CALL { WITH x CREATE (:A) } IN TRANSACTIONS ON ERROR RETRY FOR 2 SECONDS THEN FAIL RETURN 1 AS y;",
            "UNWIND [1] AS x CALL { WITH x CREATE (:A) } IN TRANSACTIONS ON ERROR RETRY FOR 2 SECONDS THEN FAIL RETURN 1 AS y;",
        ),
        (
            "WITH [1] AS for UNWIND for AS x RETURN x;",
            "WITH [1] AS for UNWIND for AS x RETURN x;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Cypher 25's `IS [NOT] [LABELED]` label predicate prints as `n:A` or
/// `NOT n:A`, and a pattern may start with `WHERE` (#183).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `IS NOT A`, `IS LABELED A`, `IS NOT LABELED A|B`, a label
///               named `LABELED`, the other `IS NOT` predicates, `(WHERE …)`
///               and `[WHERE …]`, and a variable named `where`.
/// Expectation: Label predicates print in colon form, negated with `NOT`;
///              `IS NOT NULL` and friends keep their meaning; a pattern
///              `WHERE` prints right after the bracket; `where` stays a name.
#[test]
fn rt_is_labeled_and_pattern_where() {
    for (query, printed) in [
        (
            "MATCH (n) WHERE n IS NOT A RETURN n;",
            "MATCH (n) WHERE NOT n:A RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS LABELED A RETURN n;",
            "MATCH (n) WHERE n:A RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS NOT LABELED A|B RETURN n;",
            "MATCH (n) WHERE NOT n:A|B RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS LABELED RETURN n;",
            "MATCH (n) WHERE n:LABELED RETURN n;",
        ),
        (
            "MATCH (n) WHERE n.x = 1 AND n IS NOT A OR true RETURN n;",
            "MATCH (n) WHERE n.x = 1 AND NOT n:A OR true RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS NOT NULL RETURN n;",
            "MATCH (n) WHERE n IS NOT NULL RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS NOT TYPED INTEGER RETURN n;",
            "MATCH (n) WHERE n IS NOT :: INTEGER RETURN n;",
        ),
        // `WHERE` right after the bracket is the keyword (Cypher 25).
        (
            "MATCH (WHERE true) RETURN 1 AS x;",
            "MATCH (WHERE true) RETURN 1 AS x;",
        ),
        (
            "MATCH ()-[WHERE true]->() RETURN 1 AS x;",
            "MATCH ()-[WHERE true]->() RETURN 1 AS x;",
        ),
        (
            "MATCH (n) WHERE (n)-->(WHERE true) RETURN n;",
            "MATCH (n) WHERE (n)-->(WHERE true) RETURN n;",
        ),
        (
            "MATCH (WHERE $p) RETURN 1 AS x;",
            "MATCH (WHERE $p) RETURN 1 AS x;",
        ),
        (
            "MATCH (WHERE {a: 1}.a = 1) RETURN 1 AS x;",
            "MATCH (WHERE {a: 1}.a = 1) RETURN 1 AS x;",
        ),
        (
            "MATCH (where /* c */) RETURN where;",
            "MATCH (where) RETURN where;",
        ),
        (
            "MATCH (n)-[where /* c */]->(m) RETURN where;",
            "MATCH (n)-[where]->(m) RETURN where;",
        ),
        (
            "MATCH (n)-[WHERE $p]->(m) RETURN n;",
            "MATCH (n)-[WHERE $p]->(m) RETURN n;",
        ),
        (
            "MATCH (n)-[WHERE {w: 1}.w = 1]->(m) RETURN n;",
            "MATCH (n)-[WHERE {w: 1}.w = 1]->(m) RETURN n;",
        ),
        // A label named `NOT` sits inside the label expression and negates
        // nothing.
        ("MATCH (n IS NOT) RETURN n;", "MATCH (n:NOT) RETURN n;"),
        (
            "MATCH (n) WHERE n:NOT RETURN n;",
            "MATCH (n) WHERE n:NOT RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS NOT A&!(B) RETURN n;",
            "MATCH (n) WHERE NOT n:A&!(B) RETURN n;",
        ),
        ("MATCH (where) RETURN where;", "MATCH (where) RETURN where;"),
        (
            "MATCH (where:A WHERE where.x = 1) RETURN where;",
            "MATCH (where:A WHERE where.x = 1) RETURN where;",
        ),
        (
            "MATCH (a)-[where]->(b) RETURN where;",
            "MATCH (a)-[where]->(b) RETURN where;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// An index, constraint or database name may be a keyword or a parameter
/// (Neo4j's `commandNameExpression`), and `SHOW DATABASE` takes an optional
/// name. A `FOREACH` variable may be a keyword.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `DROP INDEX` / `DROP CONSTRAINT` with a keyword or a
///               parameter as name, with and without `IF EXISTS`;
///               `CREATE INDEX` / `CREATE CONSTRAINT` named by a parameter;
///               `SHOW DATABASE` with no name, a name or a parameter; and
///               `FOREACH (node IN …)`.
/// Expectation: Each query prints as written and round-trips.
#[test]
fn rt_drop_and_show_names() {
    for query in [
        "DROP INDEX node;",
        "DROP INDEX index;",
        "DROP INDEX $name;",
        "DROP INDEX node IF EXISTS;",
        "DROP INDEX $name IF EXISTS;",
        "DROP CONSTRAINT constraint;",
        "DROP CONSTRAINT $c;",
        "DROP CONSTRAINT constraint IF EXISTS;",
        "DROP CONSTRAINT $c IF EXISTS;",
        "CREATE INDEX $n FOR (n:A) ON (n.x);",
        "CREATE INDEX $n IF NOT EXISTS FOR (n:A) ON (n.x);",
        "CREATE CONSTRAINT $c FOR (n:A) REQUIRE n.x IS UNIQUE;",
        "SHOW DATABASE;",
        "SHOW DATABASE YIELD name;",
        "SHOW DATABASE neo4j;",
        "SHOW DATABASE my_index;",
        "SHOW DATABASE $db;",
        "SHOW DATABASES;",
        "FOREACH (node IN [1] | CREATE ());",
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
        roundtrip(query);
    }
}

/// Cypher 25's `allReduce(acc = init, x IN list | step, predicate)` prints
/// as written; with other arguments it stays an ordinary call (#183).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `allReduce` with a predicate, `reduce`, `allReduce(1, 2)`
///               and a variable named `allReduce`.
/// Expectation: Each prints as written and round-trips.
#[test]
fn rt_all_reduce() {
    for query in [
        "RETURN allReduce(acc = 0, x IN [1, 2] | acc + x, acc < 10) AS a;",
        "RETURN reduce(acc = 0, x IN [1, 2] | acc + x) AS a;",
        "RETURN allReduce(1, 2) AS a;",
        "WITH 1 AS allReduce RETURN allReduce;",
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == query, "query: {query}");
        roundtrip(query);
    }
}

/// Cypher 25's `SEARCH` subclause of `MATCH` prints as written, before or
/// after the `MATCH`'s `WHERE` (#183).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Vector and full-text searches with every option, an index
///               parameter, `OFFSET`, `SCORE AS`, both orders with `WHERE`,
///               a variable named `search`, and a search without `LIMIT`.
/// Expectation: Each prints as written (`OFFSET` as `SKIP`) and round-trips;
///              the search without `LIMIT` is an error.
#[test]
fn rt_search_clause() {
    for (query, printed) in [
        (
            "MATCH (m:Movie) SEARCH m IN (VECTOR INDEX moviePlots FOR $vec LIMIT 5) SCORE AS score RETURN m, score;",
            "MATCH (m:Movie) SEARCH m IN (VECTOR INDEX moviePlots FOR $vec LIMIT 5) SCORE AS score RETURN m, score;",
        ),
        (
            "MATCH (m) SEARCH m IN (FULLTEXT INDEX titles FOR 'matrix' WITH ANALYZER 'english' WHERE m.year > 1990 SKIP 1 LIMIT 10) WHERE m.x = 1 RETURN m;",
            "MATCH (m) SEARCH m IN (FULLTEXT INDEX titles FOR 'matrix' WITH ANALYZER 'english' WHERE m.year > 1990 SKIP 1 LIMIT 10) WHERE m.x = 1 RETURN m;",
        ),
        (
            "MATCH (m) WHERE m.x = 1 SEARCH m IN (VECTOR INDEX $idx FOR [1.0, 2.0] OFFSET 2 LIMIT 3) RETURN m;",
            "MATCH (m) WHERE m.x = 1 SEARCH m IN (VECTOR INDEX $idx FOR [1.0, 2.0] SKIP 2 LIMIT 3) RETURN m;",
        ),
        (
            "MATCH (m) SEARCH m IN (VECTOR INDEX $0 FOR $v LIMIT 1) RETURN m;",
            "MATCH (m) SEARCH m IN (VECTOR INDEX $0 FOR $v LIMIT 1) RETURN m;",
        ),
        (
            "MATCH (search) RETURN search;",
            "MATCH (search) RETURN search;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
    check!(decypher::parse("MATCH (m) SEARCH m IN (VECTOR INDEX i FOR $v) RETURN m").is_err());
}

/// Round-trip `rt map comprehension`: Cypher 25's map comprehension in its
/// list and map forms (#183).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Both forms, with and without `WHERE`, a property access as
///               the key, nested comprehensions, and map literals whose value
///               is an `IN` test.
/// Expectation: Each comprehension prints back unchanged with the right key
///              and value; `{k: v IN xs}` and similar stay map literals.
#[test]
fn rt_map_comprehension() {
    for (query, pairs) in [
        (
            "RETURN {x IN [1, 2] | toString(x): x * 2} AS m;",
            vec![("toString(x)", "x * 2")],
        ),
        (
            "RETURN {k: v IN {a: 1} WHERE v > 0 | k: v + 1} AS m;",
            vec![("k", "v + 1")],
        ),
        (
            "RETURN {x IN l WHERE x.age > 1 | x.name: x.age} AS m;",
            vec![("x.name", "x.age")],
        ),
        (
            "RETURN {x IN l | x.a + x.b: x:Person} AS m;",
            vec![("x.a + x.b", "x:Person")],
        ),
        ("RETURN {x IN l | (x.a): 1} AS m;", vec![("(x.a)", "1")]),
        (
            "RETURN {x IN [1] | x: {y IN [2] | y: x}} AS m;",
            vec![("x", "{y IN [2] | y: x}"), ("y", "x")],
        ),
    ] {
        let emitted = parse(query).unwrap().to_cypher();
        check!(emitted == query);
        let expected: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        check!(map_comprehensions(query) == expected, "query: {query}");
        roundtrip(query);
    }

    for query in [
        "RETURN {k: v IN xs} AS m;",
        "RETURN {k: v IN xs, l: 1} AS m;",
        "MATCH (n) RETURN {k: v IN xs AND n:A|B} AS m;",
        "MATCH (n) RETURN {k: v IN xs, l: n:A|B} AS m;",
        "MATCH (n) RETURN {a: n:A|B} AS m;",
        "MATCH (n) RETURN n{.x, y: 1} AS m;",
    ] {
        let emitted = parse(query).unwrap().to_cypher();
        check!(emitted == query);
        check!(map_comprehensions(query).is_empty(), "query: {query}");
        roundtrip(query);
    }
}

/// Collects the `(key, value)` pairs of every map comprehension in a query,
/// printed as Cypher, outermost first.
#[derive(Default)]
struct MapComprehensions(Vec<(String, String)>);

impl<'ast> decypher::ast::visit::Visit<'ast> for MapComprehensions {
    fn visit_map_comprehension(&mut self, node: &'ast decypher::ast::expr::MapComprehension) {
        self.0.push((node.key.to_cypher(), node.value.to_cypher()));
        decypher::ast::visit::walk_map_comprehension(self, node);
    }
}

/// Parses `query` and returns the key and value of each map comprehension.
fn map_comprehensions(query: &str) -> Vec<(String, String)> {
    use decypher::ast::visit::Visit;
    let parsed = parse(query).unwrap_or_else(|e| panic!("query: {query}, got: {e}"));
    let mut collector = MapComprehensions::default();
    collector.visit_query(&parsed);
    collector.0
}

/// Round-trip `rt function all modifier`: `ALL` before the arguments of a
/// function is the default of `DISTINCT` (Cypher 25).
///
/// Unit: `ToCypher::to_cypher` / `parse` / `analyze`
/// Precondition: `count(ALL n)`, a namespaced call with `ALL`, `all` before a
///               sign, a property and `)`, and the `all(…)` quantifier.
/// Expectation: Each prints as written and round-trips. As in Neo4j, `ALL` is
///              the modifier where that parses: `count(all + 1)` counts `+1`
///              and `count(all)` has no argument; `all.x` and `all(…)` keep
///              their reading.
#[test]
fn rt_function_all_modifier() {
    for (query, printed) in [
        (
            "MATCH (n) RETURN count(ALL n)",
            "MATCH (n) RETURN count(ALL n);",
        ),
        ("RETURN ns.f(ALL 1, 2)", "RETURN ns.f(ALL 1, 2);"),
        ("RETURN count(all + 1)", "RETURN count(all + 1);"),
        ("RETURN count(ALL -1)", "RETURN count(ALL -1);"),
        (
            "WITH {x: 1} AS all RETURN count(all.x)",
            "WITH {x: 1} AS `all` RETURN count(all.x);",
        ),
        (
            "RETURN all(x IN [1] WHERE x > 0)",
            "RETURN all(x IN [1] WHERE x > 0);",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
    #[cfg(feature = "hir")]
    {
        check!(decypher::analyze("RETURN count(all + 1)").is_ok());
        let err = decypher::analyze("RETURN count(all)").unwrap_err();
        check!(
            err.to_string().contains("takes 1 argument, but got 0"),
            "got: {err}"
        );
    }
}

/// Round-trip `rt string newline`: a quoted string may contain a line break.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Single and double quoted strings with a raw line break, one
///               of them next to a concatenation, as langchain sends them.
/// Expectation: Each parses; the printed form writes the break as `\n`, and
///              that round-trips (a string with a break is printed in single
///              quotes).
#[test]
fn rt_string_literal_with_newline() {
    for (query, printed) in [
        ("RETURN 'a\nb' AS s", "RETURN 'a\\nb' AS s;"),
        ("RETURN \"a\nb\" AS s", "RETURN 'a\\nb' AS s;"),
        (
            "WITH \"type:\" + 'x' + \"\ntitle: \" AS c RETURN c",
            "WITH \"type:\" + 'x' + '\\ntitle: ' AS c RETURN c;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip `rt keyword map projection`: a non-reserved keyword is the
/// variable of a map projection, as in `node{.*, embedding: null}`.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Map projections whose variable is the keyword `node`, with
///               and without a space before the `{`, in `RETURN` and `WITH`.
/// Expectation: Each parses and keeps its items; the printed form, which
///              quotes the keyword, round-trips.
#[test]
fn rt_keyword_map_projection() {
    for (query, printed) in [
        (
            "MATCH (node) RETURN node{.*, embedding: null} AS p",
            "MATCH (node) RETURN `node`{.*, embedding: NULL} AS p;",
        ),
        (
            "MATCH (node) RETURN node {.name, x: 1} AS p",
            "MATCH (node) RETURN `node`{.name, x: 1} AS p;",
        ),
        (
            "MATCH (node) WITH node{.name} AS m RETURN m",
            "MATCH (node) WITH `node`{.name} AS m RETURN m;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// Round-trip interpolated strings (`s'Hello {name}!'`, Cypher 25).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Interpolated strings with both quotes, nesting, a map
///               inside an interpolation, escapes, no parts at all, inside
///               a node pattern and a map projection; `s` as a variable.
/// Expectation: Each prints as written (`S` as `s`) and round-trips; a lone
///              `}` in the text and unterminated strings are errors.
#[test]
fn rt_interpolated_strings() {
    for (query, printed) in [
        (
            "RETURN s'Hello {name}!' AS greeting",
            "RETURN s'Hello {name}!' AS greeting;",
        ),
        (
            r#"RETURN S"sum: {1 + 2}" AS t"#,
            r#"RETURN s"sum: {1 + 2}" AS t;"#,
        ),
        (
            "RETURN s'nested {s'inner {x}'} done' AS t",
            "RETURN s'nested {s'inner {x}'} done' AS t;",
        ),
        (
            "RETURN s'map {{a: 1}.a}' AS t",
            "RETURN s'map {{a: 1}.a}' AS t;",
        ),
        (
            r"RETURN s'esc \' and \{' AS t",
            r"RETURN s'esc \' and \{' AS t;",
        ),
        ("RETURN s'' AS empty", "RETURN s'' AS empty;"),
        ("WITH 1 AS s RETURN s", "WITH 1 AS s RETURN s;"),
        ("RETURN s + 'x'", "RETURN s + 'x';"),
        (
            "MATCH (n {name: s'{x}'})-->(m) RETURN n",
            "MATCH (n {name: s'{x}'})-->(m) RETURN n;",
        ),
        ("RETURN n{.a, b: s'{n.b}'}", "RETURN n{.a, b: s'{n.b}'};"),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
    for query in [
        "RETURN s'a } b' AS t",
        "RETURN s'abc",
        "RETURN s'a {x",
        "RETURN s'a {x' AS t",
        "RETURN s'a {x y}' AS t",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Round-trip `rt query composition`: `NEXT`, `WHEN … THEN … ELSE` and braced
/// queries (#183).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Cypher 25 query composition at the top level, nested in
///               braced queries and subqueries, and variables named `next`
///               and `when`.
/// Expectation: Each prints in its canonical form and round-trips.
#[test]
fn rt_query_composition() {
    for (query, printed) in [
        (
            "MATCH (n) RETURN n.x AS x NEXT RETURN x + 1 AS y",
            "MATCH (n) RETURN n.x AS x NEXT RETURN x + 1 AS y;",
        ),
        (
            "WHEN $p > 0 THEN RETURN 1 AS x WHEN $p < 0 THEN RETURN -1 AS x ELSE RETURN 0 AS x",
            "WHEN $p > 0 THEN RETURN 1 AS x WHEN $p < 0 THEN RETURN -1 AS x ELSE RETURN 0 AS x;",
        ),
        ("{ MATCH (n) RETURN n }", "{ MATCH (n) RETURN n };"),
        (
            "USE g { MATCH (n) RETURN n }",
            "USE g { MATCH (n) RETURN n };",
        ),
        (
            "{ MATCH (n) RETURN n } UNION { MATCH (m) RETURN m AS n }",
            "{ MATCH (n) RETURN n } UNION { MATCH (m) RETURN m AS n };",
        ),
        (
            "CALL () { WITH 1 AS a RETURN a NEXT RETURN a + 1 AS b } RETURN b",
            "CALL () { WITH 1 AS a RETURN a NEXT RETURN a + 1 AS b } RETURN b;",
        ),
        (
            "{{RETURN 1 AS x} NEXT RETURN x} UNION ALL USE h {RETURN 2 AS x} NEXT RETURN x",
            "{ { RETURN 1 AS x } NEXT RETURN x } UNION ALL USE h { RETURN 2 AS x } NEXT RETURN x;",
        ),
        (
            "RETURN 1 AS x NEXT WHEN x > 0 THEN { RETURN x NEXT RETURN x AS y } ELSE RETURN 0 AS y",
            "RETURN 1 AS x NEXT WHEN x > 0 THEN { RETURN x NEXT RETURN x AS y } ELSE RETURN 0 AS y;",
        ),
        (
            "MATCH (n) WHERE EXISTS { WITH n AS m RETURN m NEXT MATCH (m)-->() RETURN m } \
             RETURN COLLECT { WHEN n.x > 0 THEN RETURN 1 AS y ELSE RETURN 2 AS y } AS c, \
             COUNT { { MATCH (n)-->(o) RETURN o } } AS k",
            "MATCH (n) WHERE EXISTS { WITH n AS m RETURN m NEXT MATCH (m)-->() RETURN m } \
             RETURN COLLECT { WHEN n.x > 0 THEN RETURN 1 AS y ELSE RETURN 2 AS y } AS c, \
             COUNT { { MATCH (n)-->(o) RETURN o } } AS k;",
        ),
        (
            "WHEN true THEN RETURN CASE WHEN $a THEN 1 ELSE 2 END AS x ELSE RETURN 0 AS x",
            "WHEN true THEN RETURN CASE WHEN $a THEN 1 ELSE 2 END AS x ELSE RETURN 0 AS x;",
        ),
        ("WITH 1 AS next RETURN next", "WITH 1 AS next RETURN next;"),
        (
            "WITH 1 AS next RETURN next AS when NEXT RETURN when + next AS next",
            "WITH 1 AS next RETURN next AS `when` NEXT RETURN `when` + next AS next;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
    // A `WHEN` after a query needs a `;`; a query must follow `NEXT`.
    for query in [
        "RETURN 1 AS x WHEN true THEN RETURN 2 AS x",
        "RETURN 1 AS x NEXT",
        "CALL () { RETURN 1 AS x NEXT } RETURN x",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Local definitions (`DEFINE FUNCTION`, `DEFINE PROCEDURE`, Cypher 25)
/// print as written and round-trip, at the top level and in subqueries.
///
/// Unit: `parse()` / `ToCypher::to_cypher`
/// Precondition: Functions with typed, defaulted and namespaced parameters,
///               expression and query bodies; a procedure with output
///               fields; several definitions; definitions in `CALL`,
///               `EXISTS`, `COUNT`, `COLLECT` and braced queries; a
///               parenthesised body before a braced query; the bare and
///               `TYPED` type forms; `define` as a variable.
/// Expectation: Each prints as the expected text, which round-trips; the
///              bare and `TYPED` forms print as `::`; a query without
///              `DEFINE` stays a plain single query.
#[test]
fn rt_local_definitions() {
    for (query, printed) in [
        (
            "DEFINE FUNCTION double(x :: INTEGER) :: INTEGER = x * 2 RETURN double(21) AS r",
            "DEFINE FUNCTION double(x :: INTEGER) :: INTEGER = x * 2 RETURN double(21) AS r;",
        ),
        (
            "DEFINE FUNCTION greet(name = 'world') = 'hi ' + name RETURN greet() AS g",
            "DEFINE FUNCTION greet(name = 'world') = 'hi ' + name RETURN greet() AS g;",
        ),
        (
            "DEFINE FUNCTION my.ns.f(a, b) { RETURN a + b AS s } RETURN my.ns.f(1, 2) AS s",
            "DEFINE FUNCTION my.ns.f(a, b) { RETURN a + b AS s } RETURN my.ns.f(1, 2) AS s;",
        ),
        (
            "DEFINE PROCEDURE p(n :: INTEGER) :: (m :: INTEGER) { RETURN n + 1 AS m } CALL p(1) YIELD m RETURN m",
            "DEFINE PROCEDURE p(n :: INTEGER) :: (m :: INTEGER) { RETURN n + 1 AS m } CALL p(1) YIELD m RETURN m;",
        ),
        (
            "DEFINE FUNCTION f() = 1 DEFINE FUNCTION g() = f() + 1 RETURN g() AS x",
            "DEFINE FUNCTION f() = 1 DEFINE FUNCTION g() = f() + 1 RETURN g() AS x;",
        ),
        (
            "CALL { DEFINE FUNCTION f() = 1 RETURN f() AS x } RETURN x",
            "CALL { DEFINE FUNCTION f() = 1 RETURN f() AS x } RETURN x;",
        ),
        (
            "define function f(x integer = 1, y typed string) typed list<integer> = [x] return f() as z",
            "DEFINE FUNCTION f(x :: INTEGER = 1, y :: STRING) :: LIST<INTEGER> = [x] RETURN f() AS z;",
        ),
        (
            "MATCH (n) WHERE EXISTS { DEFINE FUNCTION f(x) = x > 1 RETURN f(n.v) AS b } RETURN COUNT { DEFINE FUNCTION g() = 1 RETURN g() AS c } AS k",
            "MATCH (n) WHERE EXISTS { DEFINE FUNCTION f(x) = x > 1 RETURN f(n.v) AS b } RETURN COUNT { DEFINE FUNCTION g() = 1 RETURN g() AS c } AS k;",
        ),
        (
            "{ DEFINE PROCEDURE p() { RETURN 1 AS one } CALL p() YIELD one RETURN one } NEXT RETURN one",
            "{ DEFINE PROCEDURE p() { RETURN 1 AS one } CALL p() YIELD one RETURN one } NEXT RETURN one;",
        ),
        (
            "RETURN COLLECT { DEFINE FUNCTION f() = 1 RETURN f() AS x } AS c",
            "RETURN COLLECT { DEFINE FUNCTION f() = 1 RETURN f() AS x } AS c;",
        ),
        // A variable body before a braced query keeps its parentheses, as
        // `x { … }` would be a map projection.
        (
            "DEFINE FUNCTION f(x) = (x) { RETURN f(1) AS y }",
            "DEFINE FUNCTION f(x) = (x) { RETURN f(1) AS y };",
        ),
        (
            "WITH 1 AS define RETURN define",
            "WITH 1 AS define RETURN define;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
    let ast = decypher::parse("WITH 1 AS define RETURN define").unwrap();
    check!(matches!(
        ast.statements.as_slice(),
        [decypher::ast::Statement {
            body: decypher::ast::QueryBody::SingleQuery(_),
            ..
        }]
    ));
}

/// The AST as JSON without source positions and source text (`raw`,
/// `expression_text`), which differ between a built and a parsed tree.
#[cfg(feature = "serde")]
fn shape(query: &decypher::Query) -> serde_json::Value {
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                fields.retain(|key, _| {
                    !key.ends_with("span") && key != "raw" && key != "expression_text"
                });
                fields.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(query).expect("the AST serialises");
    strip(&mut value);
    value
}

/// Removes every `Parenthesized` node, as an AST built in code has none.
#[cfg(feature = "serde")]
struct Unparenthesize;

#[cfg(feature = "serde")]
impl decypher::ast::visit::VisitMut for Unparenthesize {
    fn visit_expression(&mut self, node: &mut decypher::ast::expr::Expression) {
        while let decypher::ast::expr::Expression::Parenthesized { expression, .. } = node {
            let inner = std::mem::replace(
                expression.as_mut(),
                decypher::ast::expr::Expression::CountStar {
                    span: decypher::error::Span::new(0, 0),
                },
            );
            *node = inner;
        }
        decypher::ast::visit::walk_expression_mut(self, node);
    }
}

/// Parses `query` and drops its `Parenthesized` nodes.
#[cfg(feature = "serde")]
fn unparenthesized(query: &str) -> decypher::Query {
    use decypher::ast::visit::VisitMut;
    let mut ast = parse(query).unwrap_or_else(|e| panic!("{query}: {e}"));
    Unparenthesize.visit_query(&mut ast);
    ast
}

/// An expression tree without `Parenthesized` nodes prints with the
/// parentheses its structure needs.
///
/// Unit: `ToCypher for Expression`
/// Precondition: Queries whose parentheses carry meaning, with every
/// `Parenthesized` node removed from the AST, as when a tool builds it.
/// Expectation: The printed query parses back, after the same removal, to
/// the same structure; a closed form such as `x IS NULL` and a `NOT` keep
/// their parentheses as an operand of a tighter operator.
#[cfg(feature = "serde")]
#[test]
fn rt_precedence_without_parenthesized_nodes() {
    for (query, printed) in [
        ("RETURN NOT (a OR b) AS x", "RETURN NOT (a OR b) AS x;"),
        ("RETURN (a + b) * c AS x", "RETURN (a + b) * c AS x;"),
        ("RETURN -(2 ^ 2) AS x", "RETURN -(2 ^ 2) AS x;"),
        ("RETURN 1 - (2 - 3) AS x", "RETURN 1 - (2 - 3) AS x;"),
        ("RETURN 2 ^ (3 ^ 2) AS x", "RETURN 2 ^ (3 ^ 2) AS x;"),
        ("RETURN (a + b).p AS x", "RETURN (a + b).p AS x;"),
        ("RETURN (-x)[0] AS x", "RETURN (-x)[0] AS x;"),
        (
            "RETURN (a AND b) IS NULL AS x",
            "RETURN (a AND b) IS NULL AS x;",
        ),
        (
            "RETURN (NOT a) IS NULL AS x",
            "RETURN (NOT a) IS NULL AS x;",
        ),
        ("RETURN a IN (b = c) AS x", "RETURN a IN (b = c) AS x;"),
        ("RETURN (a = b) = c AS x", "RETURN (a = b) = c AS x;"),
        ("RETURN a = (b = c) AS x", "RETURN a = (b = c) AS x;"),
        ("RETURN (a < b) < c AS x", "RETURN (a < b) < c AS x;"),
        (
            "RETURN (a + (NOT b)) = c AS x",
            "RETURN a + (NOT b) = c AS x;",
        ),
        ("RETURN a = (NOT b) AS x", "RETURN a = (NOT b) AS x;"),
        ("RETURN a AND (NOT b) AS x", "RETURN a AND NOT b AS x;"),
        ("RETURN (a AND b):A AS x", "RETURN (a AND b) IS A AS x;"),
        (
            "RETURN a STARTS WITH (b STARTS WITH c) AS x",
            "RETURN a STARTS WITH (b STARTS WITH c) AS x;",
        ),
        ("RETURN (a OR b) XOR c AS x", "RETURN (a OR b) XOR c AS x;"),
        (
            "RETURN 1 + (x IS NULL) AS x",
            "RETURN 1 + (x IS NULL) AS x;",
        ),
        (
            "RETURN (x IS NULL) + 1 AS x",
            "RETURN (x IS NULL) + 1 AS x;",
        ),
        ("RETURN (x IS NULL) = y AS x", "RETURN x IS NULL = y AS x;"),
        ("RETURN (n:A) IS B AS x", "RETURN (n:A):B AS x;"),
        (
            "RETURN (x IS NULL):A:B AS x",
            "RETURN (x IS NULL):A:B AS x;",
        ),
        ("RETURN a + (b * c) AS x", "RETURN a + b * c AS x;"),
        (
            "RETURN (-9223372036854775808)[0] AS x",
            "RETURN (-9223372036854775808)[0] AS x;",
        ),
        (
            "RETURN n IS BEFORE (NOT m) AS x",
            "RETURN n IS BEFORE (NOT m) AS x;",
        ),
        (
            "RETURN a IS BEFORE (b AND c) AS x",
            "RETURN a IS BEFORE (b AND c) AS x;",
        ),
        (
            "RETURN a IS NOT AFTER (b IS NULL) AS x",
            "RETURN a IS NOT AFTER (b IS NULL) AS x;",
        ),
        (
            "RETURN a IS SAME INSTANT (b + c) AS x",
            "RETURN a IS SAME INSTANT b + c AS x;",
        ),
        (
            "RETURN a IS SAME REPRESENTATION (-1) AS x",
            "RETURN a IS SAME REPRESENTATION (-1) AS x;",
        ),
        (
            "RETURN (a IS BEFORE b) IS AFTER c AS x",
            "RETURN a IS BEFORE b IS AFTER c AS x;",
        ),
    ] {
        let ast = unparenthesized(query);
        let emitted = ast.to_cypher();
        check!(emitted == printed, "query: {query}");
        let reparsed = unparenthesized(&emitted);
        check!(shape(&ast) == shape(&reparsed), "query: {query}");
    }
}

/// A label check in an extended `CASE` alternative prints with `IS`.
///
/// Unit: `ToCypher for CaseExpression`
/// Precondition: `CASE n WHEN IS A …` with one label, a conjunction, a
/// disjunction and two checks in one `WHEN`.
/// Expectation: Each prints as written (`WHEN :A` does not parse) and
/// round-trips.
#[test]
fn rt_case_when_is_label() {
    for query in [
        "MATCH (n) RETURN CASE n WHEN IS A THEN 1 END AS x;",
        "MATCH (n) RETURN CASE n WHEN IS A&B THEN 1 END AS x;",
        "MATCH (n) RETURN CASE n WHEN IS A|B THEN 1 END AS x;",
        "MATCH (n) RETURN CASE n WHEN IS A THEN 1 WHEN IS B THEN 1 END AS x;",
    ] {
        check!(parse(query).unwrap().to_cypher() == query);
        roundtrip(query);
    }
}

/// The `RETURN` of `query`'s first statement, a single-part query.
fn first_return(query: &mut decypher::Query) -> &mut decypher::ast::clause::Return {
    use decypher::ast::query::{QueryBody, SinglePartBody, SingleQueryKind};
    let QueryBody::SingleQuery(single) = &mut query.statements[0].body else {
        panic!("not a single query");
    };
    let SingleQueryKind::SinglePart(part) = &mut single.kind else {
        panic!("not a single-part query");
    };
    let SinglePartBody::Return(ret) = &mut part.body else {
        panic!("no RETURN");
    };
    ret
}

/// The expression of the first item of the `RETURN` of `query`'s first
/// statement.
fn first_return_item(query: &mut decypher::Query) -> &mut decypher::ast::expr::Expression {
    &mut first_return(query).items[0].expression
}

/// The value of the string literal `expr`.
fn string_value(expr: &decypher::ast::expr::Expression) -> &str {
    match expr {
        decypher::ast::expr::Expression::Literal(decypher::ast::expr::Literal::String(s)) => {
            &s.value
        }
        other => panic!("not a string: {other:?}"),
    }
}

/// A string literal prints from its value when it has no source form, or
/// when a rewrite changed the value but left the stale source form.
///
/// Unit: `ToCypher for StringLiteral`
/// Precondition: A literal without `raw` whose value holds a line break,
/// a carriage return, a tab, a control character before a hex digit, a
/// quote and a backslash; and a parsed literal whose `value` was changed.
/// Expectation: Each prints on one line, parses back to the same value, and
/// the changed literal prints its new value.
#[test]
fn rt_string_literal_from_value() {
    use decypher::ast::expr::{Expression, Literal};
    let value = "a\nb\rc\td\u{1}b'\"\\";
    let mut ast = parse("RETURN 'x' AS s").unwrap();
    let Expression::Literal(Literal::String(s)) = first_return_item(&mut ast) else {
        panic!("not a string");
    };
    s.raw = None;
    s.value = value.to_owned();
    let printed = ast.to_cypher();
    check!(printed == r#"RETURN 'a\nb\rc\td\u0001b\'"\\' AS s;"#);
    let mut reparsed = parse(&printed).unwrap();
    check!(string_value(first_return_item(&mut reparsed)) == value);

    let mut ast = parse("RETURN 'old' AS s").unwrap();
    let Expression::Literal(Literal::String(s)) = first_return_item(&mut ast) else {
        panic!("not a string");
    };
    s.value = "new".to_owned();
    check!(ast.to_cypher() == "RETURN 'new' AS s;");
    // An unchanged literal keeps its source form.
    check!(parse(r#"RETURN "it's" AS s"#).unwrap().to_cypher() == r#"RETURN "it's" AS s;"#);
}

/// A text run of an interpolated string prints from its value when a rewrite
/// changed the value but left the stale source form.
///
/// Unit: `ToCypher for InterpolatedString`
/// Precondition: `s'x{1}y'` whose first text run's value is changed to one
/// with braces, a quote and a line break.
/// Expectation: The run prints escaped and parses back to the new value.
#[test]
fn rt_interpolated_text_from_value() {
    use decypher::ast::expr::{Expression, InterpolatedPart};
    let mut ast = parse("RETURN s'x{1}y' AS s").unwrap();
    let Expression::InterpolatedString(s) = first_return_item(&mut ast) else {
        panic!("not an interpolated string");
    };
    let Some(InterpolatedPart::Text { value, .. }) = s.parts.first_mut() else {
        panic!("no text run");
    };
    *value = "{a}'\n".to_owned();
    let printed = ast.to_cypher();
    check!(printed == r"RETURN s'\{a\}\'\n{1}y' AS s;");
    let mut reparsed = parse(&printed).unwrap();
    let Expression::InterpolatedString(s) = first_return_item(&mut reparsed) else {
        panic!("not an interpolated string");
    };
    check!(
        matches!(s.parts.first(), Some(InterpolatedPart::Text { value, .. }) if value == "{a}'\n")
    );
    check!(parse("RETURN s'x\\{{1}y' AS s").unwrap().to_cypher() == "RETURN s'x\\{{1}y' AS s;");
}

/// `EXPLAIN`, `PROFILE` and `CYPHER …` before a statement are kept and
/// printed, so a printed `EXPLAIN … DELETE` stays a dry run.
///
/// Unit: `parse` / `ToCypher for Statement`
/// Precondition: Each option alone, several in either order, an option on a
/// later statement, and `CYPHER` with a comment after its settings.
/// Expectation: Each prints as written (the comment dropped) and
/// round-trips; the options are on their statement in the AST.
#[test]
fn rt_query_options() {
    use decypher::ast::QueryOption;
    for (query, printed) in [
        (
            "EXPLAIN MATCH (n) DETACH DELETE n",
            "EXPLAIN MATCH (n) DETACH DELETE n;",
        ),
        ("profile MATCH (n) RETURN n", "PROFILE MATCH (n) RETURN n;"),
        (
            "CYPHER runtime=pipelined MATCH (n) RETURN n",
            "CYPHER runtime=pipelined MATCH (n) RETURN n;",
        ),
        (
            "CYPHER 5 runtime=slotted /* c */ EXPLAIN MATCH (n) RETURN n",
            "CYPHER 5 runtime=slotted EXPLAIN MATCH (n) RETURN n;",
        ),
        (
            "EXPLAIN CYPHER runtime=slotted MATCH (n) RETURN n",
            "EXPLAIN CYPHER runtime=slotted MATCH (n) RETURN n;",
        ),
        (
            "RETURN 1 AS a; EXPLAIN RETURN 2 AS b",
            "RETURN 1 AS a; EXPLAIN RETURN 2 AS b;",
        ),
        ("EXPLAIN SHOW INDEXES", "EXPLAIN SHOW INDEXES;"),
    ] {
        check!(
            parse(query).unwrap().to_cypher() == printed,
            "query: {query}"
        );
        roundtrip(printed);
    }
    let ast = parse("RETURN 1 AS a; CYPHER 5 EXPLAIN RETURN 2 AS b").unwrap();
    check!(ast.statements[0].options.is_empty());
    check!(
        ast.statements[1].options
            == vec![QueryOption::Cypher("5".to_owned()), QueryOption::Explain]
    );
}

/// Options with no statement after them are a syntax error rather than
/// being dropped or moved to the next statement.
///
/// Unit: `parse`
/// Precondition: `EXPLAIN` at the end, and `EXPLAIN;` before a statement.
/// Expectation: Both fail to parse.
#[test]
fn rt_query_options_need_a_statement() {
    for query in [
        "EXPLAIN",
        "RETURN 1 AS a; PROFILE",
        "EXPLAIN; MATCH (n) RETURN n",
    ] {
        check!(parse(query).is_err(), "query: {query}");
    }
}

/// Statements print in source order, schema commands among the others.
///
/// Unit: `parse` / `ToCypher for Query`
/// Precondition: A `RETURN` before a `CREATE INDEX` and a `DROP INDEX`.
/// Expectation: They print in the order written; schema commands came
/// first.
#[test]
fn rt_statement_order_with_schema_commands() {
    let query = "RETURN 1 AS a; CREATE INDEX i FOR (n:A) ON (n.x); RETURN 2 AS b; DROP INDEX i;";
    check!(parse(query).unwrap().to_cypher() == query);
    roundtrip(query);
}

/// Every keyword the lexer knows, read from the `SyntaxKind` names
/// (`KW_MATCH`, `NULL_KW`), plus the float words and the words that are
/// keywords only in some places.
#[cfg(feature = "serde")]
fn reserved_words() -> Vec<String> {
    use decypher::syntax::SyntaxKind;
    let mut words: Vec<String> = (0..=u16::MAX)
        .map(SyntaxKind::from)
        .take_while(|kind| *kind != SyntaxKind::ERROR)
        .filter_map(|kind| {
            let name = format!("{kind:?}");
            name.strip_prefix("KW_")
                .or_else(|| name.strip_suffix("_KW"))
                .map(str::to_owned)
        })
        .collect();
    words.extend(
        [
            "INF",
            "INFINITY",
            "NAN",
            "START",
            "NORMALIZED",
            "NFC",
            "NFD",
            "NFKC",
            "NFKD",
            "TYPED",
            "DEFINE",
            "NEXT",
            "EXPLAIN",
            "PROFILE",
            "CYPHER",
            "COLLECT",
            "LET",
            "INSERT",
            "OFFSET",
            "LABELED",
            "GROUP",
            "SEARCH",
            "ALLREDUCE",
            "BOTH",
            "LEADING",
            "TRAILING",
        ]
        .map(str::to_owned),
    );
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    words.extend(lower);
    words
}

/// A name that needs backticks keeps them in every position it can take.
///
/// Unit: `ToCypher for SymbolicName` / invocation names
/// Precondition: Each keyword, `INF`, `INFINITY` and `NAN`, upper and lower
/// case, written with backticks as a variable, path variable, alias, label,
/// relationship type, property key, map key, parameter, function name,
/// namespace, procedure name, `YIELD` field, index and constraint name,
/// dropped index and constraint name, graph name, a parameter naming an
/// index, a database or pattern properties, and a standalone procedure.
/// Expectation: Each query prints to one that parses to the same AST and
/// prints the same again.
#[cfg(feature = "serde")]
#[test]
fn rt_reserved_words_as_names() {
    let templates = [
        "WITH 1 AS {w} RETURN {w} AS x",
        "MATCH {w} = (a)-->(b) RETURN {w} AS x",
        "MATCH ({w}) RETURN {w} AS x",
        "MATCH ()-[{w}]->() RETURN {w} AS x",
        "UNWIND [1] AS {w} RETURN [{w} IN [1] | {w}] AS x",
        "RETURN 1 AS {w}",
        "MATCH (n:{w})-[:{w}]->() WHERE n IS {w} RETURN n:{w} AS x",
        "MATCH (n {{{w}: 1}}) SET n.{w} = 1 RETURN n{{.{w}}} AS x",
        "RETURN {{{w}: 1}}.{w} AS x, ${w} AS y",
        "RETURN {w}(1) AS x",
        "RETURN {w}.f(1) AS x",
        "RETURN f.{w}(1) AS x",
        "CALL {w}.p() YIELD {w} RETURN {w} AS x",
        "CALL p.{w}()",
        "CREATE INDEX {w} FOR (n:A) ON (n.x)",
        "CREATE CONSTRAINT {w} FOR (n:A) REQUIRE n.x IS UNIQUE",
        "DROP INDEX {w}",
        "DROP CONSTRAINT {w} IF EXISTS",
        "USE {w} MATCH (n) RETURN n",
        "DROP INDEX ${w}",
        "CREATE INDEX ${w} FOR (n:A) ON (n.x)",
        "SHOW DATABASE ${w}",
        "SHOW DATABASE {w}",
        "SHOW INDEXES YIELD name, {w} RETURN *",
        "SHOW INDEXES YIELD {w} AS x WHERE x RETURN x",
        "USE {w}.{w} MATCH (n) RETURN n",
        "CALL p() YIELD {w} AS x RETURN x",
        "CALL p() YIELD {w}",
        "CREATE INDEX {w} IF NOT EXISTS FOR (n:A) ON (n.x)",
        "MATCH (n ${w}) RETURN n",
        "CALL {w}()",
        "CALL {w}() YIELD a RETURN a",
        "CALL p.{w}",
        "CALL {w}",
        "WITH 'NFC' AS {w} RETURN normalize('a', {w}) AS x, trim({w}) AS y",
        "WITH {{a: 1}} AS {w} RETURN {w}{{.a}} AS x, {w}.a AS y",
        "WITH [1] AS {w} RETURN {w}[0] AS x, {w}[0..1] AS y",
        "MATCH ({w}) WHERE {w}.p = 1 AND {w}:A RETURN DISTINCT {w} AS x ORDER BY {w}",
        "WITH 1 AS {w} RETURN f({w}) AS x, -{w} AS y, NOT {w} AS z, {w} IS NULL AS u",
        "WITH 1 AS {w} RETURN CASE {w} WHEN {w} THEN {w} ELSE {w} END AS x, [{w}, {w}] AS y",
        "WITH 1 AS {w} WITH {w}, {w} + 1 AS y RETURN {w} AS x",
        "MATCH ({w}) SET {w}.p = 1, {w}:A REMOVE {w}.q DELETE {w}",
        "MATCH ({w}) RETURN {w}",
        "WITH 1 AS {w} RETURN {w} AS x SKIP {w} LIMIT {w}",
    ];
    let mut failures = Vec::new();
    for word in reserved_words() {
        for template in templates {
            let query = template.replace("{w}", &format!("`{word}`"));
            let query = query.replace("{{", "{").replace("}}", "}");
            let Ok(ast) = parse(&query) else {
                failures.push(format!("does not parse: {query}"));
                continue;
            };
            let printed = ast.to_cypher();
            match parse(&printed) {
                Ok(reparsed) if shape(&reparsed) == shape(&ast) => {
                    if reparsed.to_cypher() != printed {
                        failures.push(format!("unstable: {query} -> {printed}"));
                    }
                }
                Ok(_) => failures.push(format!("changes the AST: {query} -> {printed}")),
                Err(_) => failures.push(format!("does not reparse: {query} -> {printed}")),
            }
        }
    }
    check!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The result column names of `query`'s final `RETURN`.
fn columns(query: &decypher::Query) -> Vec<String> {
    let decypher::ast::QueryBody::SingleQuery(single) = &query.statements[0].body else {
        panic!("not a single query");
    };
    let ret = single.final_return().expect("a RETURN");
    ret.items.iter().map(|item| item.column().0).collect()
}

/// An item without an alias prints as written, so its result column keeps
/// its name.
///
/// Unit: `ToCypher for ProjectionItem`
/// Precondition: `count(*)`, a call with odd case and spacing, and literals
/// in lower case, each without an alias; and the same with an alias.
/// Expectation: The unaliased items print as written and the column names
/// survive a reprint; aliased items print in the canonical form.
#[test]
fn rt_column_names_survive_printing() {
    for (query, printed) in [
        ("RETURN count(*)", "RETURN count(*);"),
        (
            "MATCH (n) RETURN aVg(    n.aGe     )",
            "MATCH (n) RETURN aVg(    n.aGe     );",
        ),
        ("RETURN null OR [null]", "RETURN null OR [null];"),
        (
            "RETURN count(*) AS c, null AS n",
            "RETURN COUNT(*) AS c, NULL AS n;",
        ),
        (
            "MATCH (n) RETURN n.type, COUNT { RETURN count(*) } ",
            "MATCH (n) RETURN n.type, COUNT { RETURN count(*) };",
        ),
    ] {
        let ast = parse(query).unwrap();
        let emitted = ast.to_cypher();
        check!(emitted == printed, "query: {query}");
        check!(
            columns(&parse(&emitted).unwrap()) == columns(&ast),
            "query: {query}"
        );
    }
}

/// A rewritten item prints from the AST, not from its stale source text.
///
/// Unit: `ToCypher for ProjectionItem`
/// Precondition: `RETURN n.type` with the key renamed to `Type`, and
/// `RETURN 'a'` with the value changed to `b`, both leaving
/// `expression_text` as it was; and `RETURN n.x` whose text was set to
/// more than the item (`n.x LIMIT 1`, `DISTINCT n.x`, `n.x // c`).
/// Expectation: Each prints the new expression.
#[test]
fn rt_rewritten_item_ignores_stale_text() {
    use decypher::ast::expr::{Expression, Literal};
    let mut ast = parse("MATCH (n) RETURN n.type").unwrap();
    let Expression::PropertyLookup { property, .. } = first_return_item(&mut ast) else {
        panic!("not a property lookup");
    };
    property.name.name = "Type".to_owned();
    check!(ast.to_cypher() == "MATCH (n) RETURN n.Type;");

    let mut ast = parse("RETURN 'a'").unwrap();
    let Expression::Literal(Literal::String(s)) = first_return_item(&mut ast) else {
        panic!("not a string");
    };
    s.value = "b".to_owned();
    s.raw = None;
    check!(ast.to_cypher() == "RETURN 'b';");

    // Text that is more than the item is not printed as it.
    for text in ["n.x LIMIT 1", "DISTINCT n.x", "n.x // c"] {
        let mut ast = parse("MATCH (n) RETURN n.x").unwrap();
        first_return(&mut ast).items[0].expression_text = text.to_owned();
        check!(ast.to_cypher() == "MATCH (n) RETURN n.x;", "text: {text}");
    }
}

/// `\u` takes exactly four hex digits, a surrogate pair combines into one
/// character, and `\U` is no escape, as in Neo4j.
///
/// Unit: string literal decoding
/// Precondition: `'\u0041BC'`, `'\u0001b'`, surrogate pairs, and `\U` and
/// uppercase `\B \F \N \R \T`, which Neo4j has no escape for.
/// Expectation: `ABC`, a control character before `b`, one character for a
/// surrogate pair, and the unknown escapes kept as written.
#[test]
fn rt_unicode_escape_lengths() {
    for (query, value) in [
        (r"RETURN '\u0041BC' AS s", "ABC"),
        (r"RETURN '\u0001b' AS s", "\u{1}b"),
        (r"RETURN '\U0001F600!' AS s", r"\U0001F600!"),
        (r"RETURN '\U0041' AS s", r"\U0041"),
        (r"RETURN '\B\F\N\R\T' AS s", r"\B\F\N\R\T"),
        (r"RETURN '\b\f\n\r\t' AS s", "\u{8}\u{c}\n\r\t"),
        (r"RETURN '\uD83D\uDE00!' AS s", "\u{1F600}!"),
        (
            r"RETURN '\uD83D\uDE00\uD83D\uDE01' AS s",
            "\u{1F600}\u{1F601}",
        ),
        (r"RETURN '\uDBFF\uDFFF' AS s", "\u{10FFFF}"),
    ] {
        let mut ast = parse(query).unwrap_or_else(|e| panic!("{query}: {e}"));
        check!(
            string_value(first_return_item(&mut ast)) == value,
            "query: {query}"
        );
    }
}

/// A string literal with escapes Neo4j does not have round-trips.
///
/// Unit: `ToCypher for StringLiteral`
/// Precondition: `'\U0001F600'`, `'\B\F\N\R\T'` and a surrogate pair, as
/// parsed, and the same values without a source form.
/// Expectation: The printed query parses back to the same value, and a
/// value with a backslash before `U` prints the backslash doubled.
#[test]
fn rt_unknown_escapes_round_trip() {
    use decypher::ast::expr::{Expression, Literal};
    for query in [
        r"RETURN '\U0001F600' AS s",
        r"RETURN '\B\F\N\R\T' AS s",
        r"RETURN '\uD83D\uDE00' AS s",
    ] {
        roundtrip(&format!("{query};"));
        let mut ast = parse(query).unwrap();
        let value = string_value(first_return_item(&mut ast)).to_owned();
        let Expression::Literal(Literal::String(s)) = first_return_item(&mut ast) else {
            panic!("not a string");
        };
        s.raw = None;
        let printed = ast.to_cypher();
        let mut reparsed = parse(&printed).unwrap();
        check!(
            string_value(first_return_item(&mut reparsed)) == value,
            "query: {query}"
        );
    }
    let mut ast = parse(r"RETURN '\U0001F600' AS s").unwrap();
    let Expression::Literal(Literal::String(s)) = first_return_item(&mut ast) else {
        panic!("not a string");
    };
    s.raw = None;
    check!(ast.to_cypher() == r"RETURN '\\U0001F600' AS s;");
}

/// Floats print in their shortest round-trip form, which parses back.
///
/// Unit: `ToCypher for NumberLiteral`
/// Precondition: Floats that print with an exponent, very small and very
///               large values, and plain decimals.
/// Expectation: The printed text is the same `f64`, and a query holding it
///              round-trips.
#[test]
fn rt_float_literals_shortest_form() {
    use decypher::ast::expr::NumberLiteral;
    for value in [1.5e-5, 1e-7, 1e16, 1e300, 5e-324, 0.1, 1.0, f64::MAX] {
        let printed = NumberLiteral::Float(value).to_cypher();
        check!(
            printed.parse::<f64>().map(f64::to_bits) == Ok(value.to_bits()),
            "printed: {printed}"
        );
        roundtrip(&format!("RETURN {printed} AS x;"));
    }
}

/// Whether `query` parses, and its printed form parses and prints the same
/// again. Unlike [`roundtrip`] this ignores spans, which shift where the
/// printer quotes a name or rewrites a clause (`FILTER` to `WITH * WHERE`).
fn reprints(query: &str) -> bool {
    let Ok(ast) = parse(query) else {
        return false;
    };
    let printed = ast.to_cypher();
    parse(&printed).is_ok_and(|ast| ast.to_cypher() == printed)
}

/// The audit's reproducers: clauses after `USE graph` and in `CALL { … }`,
/// `NEXT` after `RETURN all`, and keyword-named variables.
///
/// Unit: `parse` / `ToCypher::to_cypher`
/// Precondition: Each query failed to parse or was misread before.
/// Expectation: Each parses and prints as given.
#[test]
fn rt_clause_keyword_reproducers() {
    for (query, printed) in [
        (
            "CALL { LOAD CSV FROM 'f' AS r RETURN r } RETURN r",
            "CALL { LOAD CSV FROM 'f' AS r RETURN r } RETURN r;",
        ),
        (
            "USE graph FILTER true RETURN 1",
            "USE graph WITH * WHERE true RETURN 1;",
        ),
        (
            "USE graph LET x = 1 RETURN x",
            "USE graph WITH *, 1 AS x RETURN x;",
        ),
        (
            "USE graph FOR x IN [1] RETURN x",
            "USE graph UNWIND [1] AS x RETURN x;",
        ),
        (
            "USE graph OFFSET 1 RETURN 1",
            "USE graph WITH * SKIP 1 RETURN 1;",
        ),
        (
            "USE graph INSERT (n) RETURN n",
            "USE graph INSERT (n) RETURN n;",
        ),
        (
            "WITH 1 AS all RETURN all NEXT RETURN 1 AS y",
            "WITH 1 AS `all` RETURN `all` NEXT RETURN 1 AS y;",
        ),
        (
            "MATCH (from) REMOVE from:Person RETURN from",
            "MATCH (from) REMOVE from:Person RETURN from;",
        ),
        (
            "MATCH from = (a)-->(b) RETURN from",
            "MATCH from = (a)-->(b) RETURN from;",
        ),
        (
            "RETURN [from = (a)-->() | from]",
            "RETURN [from = (a)-->() | from];",
        ),
    ] {
        let emitted = parse(query).map(|ast| ast.to_cypher()).ok();
        check!(emitted.as_deref() == Some(printed), "query: {query}");
        roundtrip(printed);
    }
}

/// Every clause start is a clause, not a graph name, a stray token or a
/// name, after `USE g`, at the start of `CALL { … }` and after `RETURN all`.
///
/// Unit: `parse` (`Parser::is_clause_start` and its users)
/// Precondition: Each clause the Neo4j grammar allows in that position,
/// keywords (`MATCH`, `FILTER`, `FOR`, `WHEN`, `UNION`, `LOAD CSV`,
/// `FINISH`) and bare words (`LET`, `INSERT`, `OFFSET`, `NEXT`) alike.
/// Expectation: Every query parses and prints the same again; `NEXT`,
/// `UNION` and `WHEN` after a lone `USE g`, which is no query, fail.
#[test]
fn rt_clause_starts_after_use_call_and_return() {
    let clauses = [
        "MATCH (n) RETURN n",
        "FILTER true RETURN 1 AS y",
        "LET x = 1 RETURN x",
        "FOR x IN [1] RETURN x",
        "INSERT (n) RETURN n",
        "OFFSET 1 RETURN 1 AS y",
        "LOAD CSV FROM 'f' AS r RETURN r",
        "FINISH",
    ];
    let mut queries: Vec<String> = Vec::new();
    for clause in clauses {
        queries.push(format!("USE g {clause}"));
        queries.push(format!("CALL {{ {clause} }} RETURN 1 AS z"));
    }
    queries.extend(
        [
            "CALL () { RETURN 1 AS x NEXT RETURN x } RETURN x",
            "CALL { RETURN 1 AS x UNION RETURN 2 AS x } RETURN x",
            "CALL () { WHEN true THEN RETURN 1 AS x } RETURN x",
            // After `RETURN` only a query may follow, or the projection's
            // own `OFFSET`.
            "WITH 1 AS all RETURN all NEXT RETURN 1 AS y",
            "WITH 1 AS all RETURN all UNION RETURN 1 AS all",
            "WITH 1 AS all RETURN all OFFSET 1",
        ]
        .map(String::from),
    );
    let failed: Vec<&String> = queries.iter().filter(|query| !reprints(query)).collect();
    check!(failed.is_empty(), "{failed:#?}");
    for query in [
        "USE graph NEXT RETURN 1",
        "USE graph UNION RETURN 1",
        "USE graph WHEN true THEN RETURN 1 AS x",
    ] {
        check!(parse(query).is_err(), "query: {query}");
    }
}

/// A keyword usable as a name is a variable in every binding position.
///
/// Unit: `parse` (variable positions) / `ToCypher::to_cypher`
/// Precondition: Each keyword that may be a name is bound by `REMOVE`, a
/// named path, a pattern comprehension, `FOREACH`, `UNWIND` and `SET`.
/// Expectation: Every query parses, and its printed form parses and prints
/// the same again.
#[test]
fn rt_keyword_names_in_every_variable_position() {
    // The names are only bound here, not read: as an expression some of
    // them start something else (`RETURN case`, `RETURN not`, `RETURN
    // distinct`), which is ambiguous in that position, not in these.
    let templates = [
        "MATCH (v) REMOVE v:L RETURN 1",
        "MATCH v = (a)-->(b) RETURN 1",
        "RETURN [v = (a)-->() | 1]",
        "FOREACH (v IN [1] | CREATE (:L))",
        "UNWIND [1] AS v RETURN 1",
        "LET v = 1 RETURN 1",
        "FOR v IN [1] RETURN 1",
        "MATCH (v) SET v:L RETURN 1",
    ];
    let failed: Vec<String> = KEYWORD_NAMES
        .iter()
        .flat_map(|word| templates.map(|t| t.replace('v', &word.to_lowercase())))
        .filter(|query| !reprints(query))
        .collect();
    check!(failed.is_empty(), "{failed:#?}");
}

/// Keywords that the parser accepts as names (`keyword_can_be_name`), in
/// source spelling. The lexer kinds `CALL {` and `IN TRANSACTIONS` span
/// several words, so they are not single names.
const KEYWORD_NAMES: &[&str] = &[
    "ACCESS",
    "ADD",
    "ALL",
    "AND",
    "ANY",
    "AS",
    "ASC",
    "ASCENDING",
    "BREAK",
    "BY",
    "CALL",
    "CASE",
    "CONTAINS",
    "CONTINUE",
    "CONSTRAINT",
    "CONSTRAINTS",
    "CREATE",
    "DATABASE",
    "DATABASES",
    "DELETE",
    "DESC",
    "DESCENDING",
    "DETACH",
    "DISTINCT",
    "DO",
    "DROP",
    "ELSE",
    "END",
    "ENDS",
    "ERROR",
    "EXISTS",
    "EXTRACT",
    "FAIL",
    "FILTER",
    "FOR",
    "FOREACH",
    "EACH",
    "FUNCTIONS",
    "GRAPH",
    "FULLTEXT",
    "IF",
    "IN",
    "INDEX",
    "INDEXES",
    "IS",
    "KEY",
    "LIMIT",
    "LOOKUP",
    "MANDATORY",
    "MATCH",
    "MERGE",
    "NODE",
    "NONE",
    "NOT",
    "OF",
    "ON",
    "OPTIONAL",
    "OPTIONS",
    "OR",
    "ORDER",
    "POINT",
    "PROCEDURES",
    "PROPERTY",
    "RANGE",
    "REDUCE",
    "REMOVE",
    "REQUIRE",
    "RETURN",
    "ROWS",
    "SCALAR",
    "SET",
    "SHOW",
    "SINGLE",
    "SKIP",
    "STARTS",
    "TEXT",
    "THEN",
    "TRANSACTIONS",
    "TYPE",
    "TYPES",
    "UNION",
    "UNIQUE",
    "UNWIND",
    "USE",
    "WHEN",
    "WHERE",
    "WITH",
    "XOR",
    "YIELD",
    "COUNT",
    "CONCURRENTLY",
    "FROM",
    "HEADERS",
    "LOAD",
    "CSV",
    "FINISH",
    "FIELDTERMINATOR",
];

/// Reading and updating clauses print in source order: Cypher 25 allows
/// them in any order, and they used to be sorted, reads first.
///
/// Unit: `parse()` / `SinglePartQuery::clauses`, `MultiPartQueryPart::clauses`
/// Precondition: Write clauses before later read clauses, in single parts,
///               WITH-separated parts, the final part and subquery bodies.
/// Expectation: The printed query keeps the source order and round-trips.
#[test]
fn rt_clause_order_is_kept() {
    for query in [
        "CREATE (a:A) MATCH (b) RETURN b;",
        "MATCH (b) SET b.x = 1 MATCH (c) RETURN c;",
        "MATCH (b) SET b.x = 1 CALL { MATCH (z) RETURN z } RETURN z;",
        "MATCH (a) CREATE (b) UNWIND [1] AS x WITH * MERGE (c) MATCH (d) RETURN d;",
        "MATCH (n) WITH n SET n.x = 1 MATCH (m) FINISH;",
        "MATCH (n) CALL (n) { SET n.x = 1 MATCH (m) RETURN m } RETURN m;",
        "MATCH (n) WHERE EXISTS { CREATE (a) MATCH (b) } RETURN n;",
        "MATCH (n) CALL (n) { SET n.x = 1 };",
        "MATCH (n) SET n.x = 1 CALL db.foo();",
        "MATCH (n) WITH n SET n.x = 1 CALL db.foo();",
    ] {
        let printed = parse(query).unwrap().to_cypher();
        check!(printed == query);
        roundtrip(query);
    }
}

/// A map comprehension's key ends at the `:` after its own `|`, not at a
/// `:`, `|` or `,` of a comprehension, list or call nested in it.
///
/// Unit: `parse()` / `ToCypher` (map comprehension lookahead table)
/// Precondition: Map comprehensions whose key or source holds another map
///               comprehension, a list with `,`, or a call with `,`.
/// Expectation: Each prints back as written and round-trips.
#[test]
fn rt_nested_map_comprehension_keys() {
    for query in [
        "RETURN {x IN [1] | {y IN [1] | a: 1}['k']: v};",
        "RETURN {k: v IN {a: x IN l | x: 1} | k: v};",
        "RETURN {k: v IN xs | f(a, b): 3};",
        "RETURN {k: v IN xs | [1, 2]: 3};",
    ] {
        let printed = parse(query).unwrap().to_cypher();
        check!(printed == query);
        roundtrip(query);
    }
}

/// An extended `WHEN` type test prints in a form that Cypher 5 and Cypher 25
/// both accept: `WHEN :: T`, or `WHEN IS NOT TYPED T` when negated. Cypher 5
/// reads `WHEN IS :: T` as a cast of a variable `IS`.
///
/// Unit: `ToCypher` (extended `CASE` alternatives)
/// Precondition: Aliased `CASE` items with every extended `WHEN` form, so the
///               item prints from the AST, not as written.
/// Expectation: The type tests print as `::` / `IS NOT TYPED`, the null and
///              normalization tests as written, and each round-trips.
#[test]
fn rt_extended_when_type_test_forms() {
    for (query, expected) in [
        (
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 END AS x;",
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 END AS x;",
        ),
        (
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 WHEN IS TYPED FLOAT THEN 2 END AS x;",
            "RETURN CASE 1 WHEN :: INTEGER THEN 1 WHEN :: FLOAT THEN 2 END AS x;",
        ),
        (
            "RETURN CASE 1 WHEN IS NOT TYPED STRING THEN 1 WHEN IS NOT TYPED INTEGER THEN 2 END AS x;",
            "RETURN CASE 1 WHEN IS NOT TYPED STRING THEN 1 WHEN IS NOT TYPED INTEGER THEN 2 END AS x;",
        ),
        (
            "RETURN CASE 'a' WHEN IS NULL THEN 1 WHEN IS NOT NULL THEN 2 WHEN IS NORMALIZED THEN 3 WHEN IS NOT NFKD NORMALIZED THEN 4 END AS x;",
            "RETURN CASE 'a' WHEN IS NULL THEN 1 WHEN IS NOT NULL THEN 2 WHEN IS NORMALIZED THEN 3 WHEN IS NOT NFKD NORMALIZED THEN 4 END AS x;",
        ),
        (
            "RETURN 1 IS :: INTEGER AS a, 1 IS NOT TYPED STRING AS b;",
            "RETURN 1 IS :: INTEGER AS a, 1 IS NOT :: STRING AS b;",
        ),
    ] {
        let printed = parse(query).unwrap().to_cypher();
        check!(printed == expected);
        roundtrip(expected);
    }
}

/// Round-trip `rt show where`: a `SHOW` command takes a `WHERE` filter
/// without `YIELD` (Neo4j's `showCommandYield`).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `WHERE` after each modelled `SHOW` kind, and after `YIELD`.
/// Expectation: Each prints as written, keeps its filter in
///              `Show::where_clause` and round-trips. `RETURN` or `YIELD`
///              after a bare `WHERE`, and `RETURN` without `YIELD`, are
///              errors, as in Neo4j.
#[test]
fn rt_show_where() {
    use decypher::ast::QueryBody;
    for query in [
        "SHOW INDEXES WHERE name = 'x';",
        "SHOW INDEXES WHERE owningConstraint IS NOT NULL;",
        "SHOW CONSTRAINTS WHERE ownedIndex IS NOT NULL;",
        "SHOW FUNCTIONS WHERE name = 'abs';",
        "SHOW PROCEDURES WHERE name STARTS WITH 'db.';",
        "SHOW DATABASES WHERE name = 'neo4j';",
        "SHOW DATABASE neo4j WHERE name = 'neo4j';",
        "SHOW DATABASE WHERE name = 'neo4j';",
        "SHOW INDEXES YIELD name WHERE name = 'x' RETURN name;",
    ] {
        let parsed = decypher::parse(query).unwrap();
        check!(
            matches!(
                parsed.statements.as_slice(),
                [decypher::ast::Statement {
                    body: QueryBody::Show(decypher::ast::schema::Show {
                        where_clause: Some(_),
                        ..
                    }),
                    ..
                }]
            ),
            "query: {query}"
        );
        check!(parsed.to_cypher() == query, "query: {query}");
        roundtrip(query);
    }
    for query in [
        "SHOW INDEXES WHERE name = 'x' RETURN name",
        "SHOW INDEXES WHERE name = 'x' YIELD name",
        "SHOW INDEXES RETURN name",
        "SHOW FUNCTIONS WHERE",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Bounds take digit separators, and a variable-length range keeps the
/// hexadecimal and octal bounds of openCypher's `RangeLiteral` (#251).
///
/// Unit: `ToCypher::to_cypher` / `parse` / `analyze`
/// Precondition: `1_0` as a range bound, a quantifier bound and a path count;
///               `0x` and `0o` range bounds.
/// Expectation: Each prints its decimal value and round-trips. Neo4j rejects
///              the hexadecimal and octal range bounds, openCypher accepts
///              them, so decypher does too.
#[test]
fn rt_decimal_and_radix_bounds() {
    for (query, printed) in [
        (
            "MATCH (a)-[*1_0]->(b) RETURN a",
            "MATCH (a)-[*10..10]->(b) RETURN a;",
        ),
        (
            "MATCH (a) ((x)-->(y)){1_0} (b) RETURN a",
            "MATCH (a) ((x)-->(y)){10} (b) RETURN a;",
        ),
        (
            "MATCH p = ANY 1_0 (a)-->(b) RETURN p",
            "MATCH p = ANY 10 (a)-->(b) RETURN p;",
        ),
        (
            "MATCH (a)-[*0x10..0o7]->(b) RETURN a",
            "MATCH (a)-[*16..7]->(b) RETURN a;",
        ),
        (
            "MATCH (a)-[*0x2]->(b) RETURN a",
            "MATCH (a)-[*2..2]->(b) RETURN a;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_ok(), "query: {query}");
    }
}

/// Round-trip `rt vector index with properties`: a Cypher 25 vector index
/// lists additional filter properties after `WITH`.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `WITH [n.p]` on a node and a relationship vector index, with
///               several properties, multiple labels, and before `OPTIONS`.
/// Expectation: Each prints with the indexed property in parentheses and
///              round-trips.
#[test]
fn rt_vector_index_with_properties() {
    for (query, printed) in [
        (
            "CREATE VECTOR INDEX i FOR (n:A) ON n.e WITH [n.p]",
            "CREATE VECTOR INDEX i FOR (n:A) ON (n.e) WITH [n.p];",
        ),
        (
            "CREATE VECTOR INDEX i IF NOT EXISTS FOR (n:A|B) ON n.e WITH [n.p, n.q] OPTIONS {}",
            "CREATE VECTOR INDEX i IF NOT EXISTS FOR (n:A|B) ON (n.e) WITH [n.p, n.q] OPTIONS {};",
        ),
        (
            "CREATE VECTOR INDEX FOR ()-[r:R]-() ON r.e WITH [r.p]",
            "CREATE VECTOR INDEX FOR ()-[r:R]-() ON (r.e) WITH [r.p];",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
    }
}

/// `order`, `skip` and `limit` are names wherever a projection item can
/// start, as in Neo4j; only `ORDER BY`, `SKIP n` and `LIMIT n` begin the
/// clause tail there (#257).
///
/// Unit: `ToCypher::to_cypher` / `parse` / `analyze`
/// Precondition: `order`, `skip` and `limit` as aliases and as projection
///               items, also after `ALL`, with and without a following
///               `ORDER BY`, `SKIP` or `LIMIT`; `all` before `SKIP` or
///               `LIMIT` with any count expression.
/// Expectation: Each prints with the names in backticks and round-trips.
#[test]
fn rt_order_skip_limit_as_names() {
    for (query, printed) in [
        (
            "WITH 1 AS order RETURN order",
            "WITH 1 AS `order` RETURN `order`;",
        ),
        (
            "WITH 1 AS order RETURN order ORDER BY order",
            "WITH 1 AS `order` RETURN `order` ORDER BY `order`;",
        ),
        (
            "MATCH (order) RETURN order",
            "MATCH (`order`) RETURN `order`;",
        ),
        (
            "WITH 1 AS order, 2 AS by RETURN order, by",
            "WITH 1 AS `order`, 2 AS by RETURN `order`, by;",
        ),
        (
            "WITH 1 AS skip RETURN skip SKIP 1 LIMIT 2",
            "WITH 1 AS `skip` RETURN `skip` SKIP 1 LIMIT 2;",
        ),
        (
            "WITH 1 AS limit WITH limit RETURN limit LIMIT 1",
            "WITH 1 AS `limit` WITH `limit` RETURN `limit` LIMIT 1;",
        ),
        (
            "WITH 1 AS order RETURN ALL order",
            "WITH 1 AS `order` RETURN `order`;",
        ),
        (
            "WITH 1 AS skip RETURN 1 AS x, skip",
            "WITH 1 AS `skip` RETURN 1 AS x, `skip`;",
        ),
        (
            "WITH 1 AS skip RETURN skip, 1",
            "WITH 1 AS `skip` RETURN `skip`, 1;",
        ),
        ("RETURN 1 AS limit, $n", "RETURN 1 AS `limit`, $n;"),
        ("RETURN 1 AS skip, 2", "RETURN 1 AS `skip`, 2;"),
        (
            "WITH 1 AS skip RETURN ALL skip",
            "WITH 1 AS `skip` RETURN `skip`;",
        ),
        (
            "WITH 1 AS limit RETURN ALL limit AS l",
            "WITH 1 AS `limit` RETURN `limit` AS l;",
        ),
        (
            "WITH 1 AS skip RETURN ALL skip SKIP 1",
            "WITH 1 AS `skip` RETURN `skip` SKIP 1;",
        ),
        (
            "WITH 1 AS all RETURN all SKIP 1",
            "WITH 1 AS `all` RETURN `all` SKIP 1;",
        ),
        (
            "WITH 1 AS all RETURN all LIMIT toInteger(1)",
            "WITH 1 AS `all` RETURN `all` LIMIT toInteger(1);",
        ),
        (
            "UNWIND [1] AS order RETURN DISTINCT order",
            "UNWIND [1] AS `order` RETURN DISTINCT `order`;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_ok(), "query: {query}");
    }
    check!(decypher::parse("RETURN ORDER BY 1").is_err());
    check!(decypher::parse("RETURN SKIP 1").is_err());
    check!(decypher::parse("WITH 1 AS skip RETURN skip 1").is_err());
    check!(decypher::parse("WITH 1 AS limit RETURN limit $n").is_err());
}

/// Round-trip `rt show executable by`: `SHOW FUNCTIONS` and `SHOW
/// PROCEDURES` take Neo4j's `EXECUTABLE [BY (CURRENT USER | name)]`.
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: `EXECUTABLE` alone, `BY CURRENT USER`, `BY` a user name, a
///               user named `current`, and a `YIELD` after it.
/// Expectation: Each prints as written, keeps its filter in the `ShowKind`
///              and round-trips. `BY` without a user name is an error.
#[test]
fn rt_show_executable_by() {
    use decypher::ast::QueryBody;
    use decypher::ast::schema::{Show, ShowExecutable, ShowKind};
    // The filter as text: `EXECUTABLE`, `CURRENT USER` or the user name.
    let filter = |e: &ShowExecutable| match e {
        ShowExecutable::Executable => "EXECUTABLE".to_owned(),
        ShowExecutable::ByCurrentUser => "CURRENT USER".to_owned(),
        ShowExecutable::ByUser(user) => user.name.clone(),
    };
    for (query, expected) in [
        ("SHOW FUNCTIONS EXECUTABLE BY CURRENT USER;", "CURRENT USER"),
        ("SHOW FUNCTIONS EXECUTABLE;", "EXECUTABLE"),
        ("SHOW PROCEDURES EXECUTABLE BY jake;", "jake"),
        ("SHOW FUNCTIONS EXECUTABLE BY current;", "current"),
        (
            "SHOW FUNCTIONS EXECUTABLE BY CURRENT USER YIELD name, category;",
            "CURRENT USER",
        ),
        (
            "SHOW PROCEDURES EXECUTABLE YIELD name WHERE name = 'x';",
            "EXECUTABLE",
        ),
    ] {
        let parsed = decypher::parse(query).unwrap();
        let [
            decypher::ast::Statement {
                body: QueryBody::Show(Show { kind, .. }),
                ..
            },
        ] = parsed.statements.as_slice()
        else {
            panic!("not a SHOW command: {query}");
        };
        let (ShowKind::Functions(Some(executable)) | ShowKind::Procedures(Some(executable))) = kind
        else {
            panic!("no EXECUTABLE filter: {query}");
        };
        check!(filter(executable) == expected, "query: {query}");
        check!(parsed.to_cypher() == query, "query: {query}");
        roundtrip(query);
    }
    for query in [
        "SHOW FUNCTIONS EXECUTABLE BY",
        "SHOW FUNCTIONS EXECUTABLE BY $u",
        "SHOW FUNCTIONS EXECUTABLE BY a.b",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Round-trip `rt subpath variable`: parentheses around a path may name it
/// (`(p = …)`; Cypher 25 and GQL), next to their `WHERE`.
///
/// Unit: `ToCypher::to_cypher` / `parse` / `analyze`
/// Precondition: A subpath variable under `SHORTEST`, `ANY SHORTEST` and
///               `ANY`, with and without `WHERE`, around a quantified path
///               pattern, next to a path variable, and in positions Neo4j
///               rejects; a parenthesized comparison in `WHERE`.
/// Expectation: Each prints as written and round-trips. `analyze` accepts the
///              variable only around the whole path under a selector other
///              than `ALL`, as Neo4j does, and the inner `WHERE` sees it.
#[test]
fn rt_subpath_variable() {
    for (query, printed) in [
        (
            "MATCH SHORTEST 1 (p = (a)--+(b) WHERE length(p) > 1) RETURN b",
            "MATCH SHORTEST 1 (p = (a)--{1,}(b) WHERE length(p) > 1) RETURN b;",
        ),
        (
            "MATCH SHORTEST 1 (p = ()--+() WHERE length(p) % 2 = 0) RETURN p",
            "MATCH SHORTEST 1 (p = ()--{1,}() WHERE length(p) % 2 = 0) RETURN p;",
        ),
        (
            "MATCH ANY SHORTEST (p = (a)-[r]->+(b)) RETURN p, r",
            "MATCH ANY SHORTEST (p = (a)-[r]->{1,}(b)) RETURN p, r;",
        ),
        (
            "MATCH ANY 2 (p = (a)--+(b)) RETURN p",
            "MATCH ANY 2 (p = (a)--{1,}(b)) RETURN p;",
        ),
        (
            "MATCH q = SHORTEST 1 (p = (a)--+(b)) RETURN p, q",
            "MATCH q = SHORTEST 1 (p = (a)--{1,}(b)) RETURN p, q;",
        ),
        (
            "MATCH SHORTEST 1 (p = ((a)-->(b))+) RETURN p",
            "MATCH SHORTEST 1 (p = ((a)-->(b)){1,}) RETURN p;",
        ),
        (
            "MATCH (a), (b) WHERE (a = b) RETURN a",
            "MATCH (a), (b) WHERE (a = b) RETURN a;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_ok(), "query: {query}");
        #[cfg(feature = "hir")]
        check!(
            decypher::sema::analyze(&decypher::parse(query).unwrap()).is_ok(),
            "query: {query}"
        );
    }
    // Neo4j rejects these: "Sub-path assignment is currently not supported"
    // and "Variable `p` already declared".
    for query in [
        "MATCH (p = (a)-->(b)) RETURN p",
        "MATCH ALL (p = (a)--(b)) RETURN p",
        "MATCH (:A)-[:S]->(:B) (p = ((a)-[r]->(b))+) RETURN 1",
        "CREATE (p = (a)-[:R]->(b))",
        "MATCH p = SHORTEST 1 (p = (a)--+(b)) RETURN p",
        "MATCH SHORTEST 1 (p = (a)--+(b) WHERE length(q) > 1) RETURN p",
    ] {
        let printed = decypher::parse(query).unwrap().to_cypher();
        roundtrip(&printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_err(), "query: {query}");
    }
}

/// Round-trip `rt parenthesized path elements`: parentheses around a path
/// hold juxtaposed elements and, in Neo4j's grammar, a path selector
/// (`parenthesizedPath: ( pattern [WHERE] )`) (#273).
///
/// Unit: `ToCypher::to_cypher` / `parse` / `analyze`
/// Precondition: Juxtaposed elements inside the parentheses, with and
///               without a selector, subpath variable or `WHERE`; and the
///               forms Neo4j rejects: a selector or path mode inside the
///               parentheses, plain parentheses around a subpath variable,
///               and a parenthesized path juxtaposed with a node.
/// Expectation: Each prints as written and round-trips. `analyze` accepts
///              the first group and rejects the second, as Neo4j 5.26 and
///              2026.x do. `(shortest)` and `(trail WHERE …)` stay node patterns.
#[test]
fn rt_parenthesized_path_elements() {
    for (query, printed) in [
        (
            "MATCH SHORTEST 1 (p = (a) (()--())+ (b)) RETURN p",
            "MATCH SHORTEST 1 (p = (a) (()--()){1,} (b)) RETURN p;",
        ),
        (
            "MATCH SHORTEST 1 ((a) (()--())+ (b)) RETURN 1",
            "MATCH SHORTEST 1 (a) (()--()){1,} (b) RETURN 1;",
        ),
        (
            "MATCH ((a) (()--())+ (b) WHERE a.x = 1) RETURN 1",
            "MATCH ((a) (()--()){1,} (b) WHERE a.x = 1) RETURN 1;",
        ),
        (
            "MATCH (x) ((a)--(b))+ ((c)--(d) WHERE true) RETURN 1",
            "MATCH (x) ((a)--(b)){1,} ((c)--(d) WHERE true) RETURN 1;",
        ),
        (
            "MATCH SHORTEST 1 (p = ((a)--+(b))) RETURN p",
            "MATCH SHORTEST 1 (p = (a)--{1,}(b)) RETURN p;",
        ),
        (
            "MATCH (shortest), (trail WHERE true) RETURN 1",
            "MATCH (shortest), (trail WHERE true) RETURN 1;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_ok(), "query: {query}");
    }
    // Neo4j rejects these: "Path selectors such as `SHORTEST 1 PATHS` are
    // not supported within parenthesized path patterns", "Sub-path
    // assignment is currently not supported" and "Juxtaposition is
    // currently only supported for quantified path patterns".
    for (query, printed) in [
        (
            "MATCH (SHORTEST 1 (a)--+(b)) RETURN 1",
            "MATCH (SHORTEST 1 (a)--{1,}(b)) RETURN 1;",
        ),
        (
            "MATCH (ANY (a)--+(b)) RETURN 1",
            "MATCH (ANY (a)--{1,}(b)) RETURN 1;",
        ),
        (
            "MATCH (ALL (a)--(b)) RETURN 1",
            "MATCH (ALL (a)--(b)) RETURN 1;",
        ),
        (
            "MATCH (ACYCLIC (a)--+(b)) RETURN 1",
            "MATCH (ACYCLIC (a)--{1,}(b)) RETURN 1;",
        ),
        (
            "MATCH (p = ANY $k TRAIL PATHS (a)--+(b)) RETURN 1",
            "MATCH (p = ANY $k TRAIL (a)--{1,}(b)) RETURN 1;",
        ),
        (
            "MATCH (shortest 2 GROUPS (a)--+(b)) RETURN 1",
            "MATCH (SHORTEST 2 GROUPS (a)--{1,}(b)) RETURN 1;",
        ),
        (
            "MATCH SHORTEST 1 ((p = (a)--+(b))) RETURN p",
            "MATCH SHORTEST 1 ((p = (a)--{1,}(b))) RETURN p;",
        ),
        (
            "MATCH (x) (((a)--(b))+) RETURN 1",
            "MATCH (x) (((a)--(b)){1,}) RETURN 1;",
        ),
        (
            "MATCH (x) ((()--())+ (c)) RETURN 1",
            "MATCH (x) ((()--()){1,} (c)) RETURN 1;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_err(), "query: {query}");
    }
}

/// Round-trip `rt show yield order by`: the `YIELD` of a `SHOW` command takes
/// `ORDER BY`, `SKIP` / `OFFSET` and `LIMIT`, then `WHERE` (Neo4j's
/// `yieldClause`).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: Each of the three alone, all of them with `WHERE`, each
///               after `YIELD *` (Neo4j 5.26 and 2026.x accept those), and
///               before a `RETURN` with its own `ORDER BY`.
/// Expectation: Each prints as written (`OFFSET` as `SKIP`), fills exactly
///              the `Show` fields it names and round-trips. `WHERE` before `ORDER BY`
///              and `LIMIT` before `SKIP` are errors, as in Neo4j.
#[test]
fn rt_show_yield_order_by() {
    use decypher::ast::QueryBody;
    use decypher::ast::schema::Show;
    // Each case names which of `order`, `skip` and `limit` it fills.
    for (query, printed, (has_order, has_skip, has_limit)) in [
        (
            "SHOW CONSTRAINTS YIELD name ORDER BY name",
            "SHOW CONSTRAINTS YIELD name ORDER BY name;",
            (true, false, false),
        ),
        (
            "SHOW INDEXES YIELD name, type ORDER BY name DESC, type SKIP 1 LIMIT 2 WHERE name <> 'x'",
            "SHOW INDEXES YIELD name, type ORDER BY name DESC, type SKIP 1 LIMIT 2 WHERE name <> 'x';",
            (true, true, true),
        ),
        (
            "SHOW INDEXES YIELD name OFFSET 1",
            "SHOW INDEXES YIELD name SKIP 1;",
            (false, true, false),
        ),
        (
            "SHOW FUNCTIONS YIELD name LIMIT 3",
            "SHOW FUNCTIONS YIELD name LIMIT 3;",
            (false, false, true),
        ),
        (
            "SHOW INDEXES YIELD * ORDER BY name",
            "SHOW INDEXES YIELD * ORDER BY name;",
            (true, false, false),
        ),
        (
            "SHOW INDEXES YIELD * SKIP 1",
            "SHOW INDEXES YIELD * SKIP 1;",
            (false, true, false),
        ),
        (
            "SHOW INDEXES YIELD * LIMIT 1",
            "SHOW INDEXES YIELD * LIMIT 1;",
            (false, false, true),
        ),
        (
            "SHOW DATABASES YIELD name ORDER BY name SKIP 1 RETURN name ORDER BY name DESC",
            "SHOW DATABASES YIELD name ORDER BY name SKIP 1 RETURN name ORDER BY name DESC;",
            (true, true, false),
        ),
    ] {
        let parsed = decypher::parse(query).unwrap();
        let [
            decypher::ast::Statement {
                body:
                    QueryBody::Show(Show {
                        order, skip, limit, ..
                    }),
                ..
            },
        ] = parsed.statements.as_slice()
        else {
            panic!("not a SHOW command: {query}");
        };
        check!(order.is_some() == has_order, "query: {query}");
        check!(skip.is_some() == has_skip, "query: {query}");
        check!(limit.is_some() == has_limit, "query: {query}");
        check!(parsed.to_cypher() == printed, "query: {query}");
        roundtrip(printed);
    }
    for query in [
        "SHOW INDEXES YIELD name WHERE name = 'x' ORDER BY name",
        "SHOW INDEXES YIELD name LIMIT 1 SKIP 1",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Cypher 25's chronological comparisons `IS [NOT] BEFORE`, `AFTER`,
/// `SAME INSTANT` and `SAME REPRESENTATION` parse at the level of
/// `STARTS WITH`, with an additive right operand (#257). Without an operand,
/// `n IS BEFORE` stays a label predicate, as in Neo4j 5.26 and 2026.10.
///
/// Unit: `ToCypher::to_cypher` / `parse` / `analyze`
/// Precondition: The manual's listings, an extended `WHEN`, negation, an
///               additive and a parenthesised operand, and the label forms.
/// Expectation: Each prints as expected and round-trips; an operand that
///              would read as a label (`-1`) is printed in parentheses.
#[test]
fn rt_chronological_comparison() {
    for (query, printed) in [
        ("RETURN 1 IS BEFORE 2", "RETURN 1 IS BEFORE 2;"),
        (
            "RETURN date('2020-01-01') IS BEFORE datetime('2020-01-01T00:00Z') AS beforeMixedGroups, 1 IS NOT BEFORE 2 AS notBeforeNumbers, 1 IS NOT SAME INSTANT 2 AS notSameInstantNumbers",
            "RETURN date('2020-01-01') IS BEFORE datetime('2020-01-01T00:00Z') AS beforeMixedGroups, 1 IS NOT BEFORE 2 AS notBeforeNumbers, 1 IS NOT SAME INSTANT 2 AS notSameInstantNumbers;",
        ),
        (
            "RETURN datetime('2020-01-01T12:00Z') IS SAME INSTANT datetime('2020-01-01T13:00+01:00') AS sameInstant, datetime('2020-01-01T12:00Z') IS SAME REPRESENTATION datetime('2020-01-01T13:00+01:00') AS sameRepresentation",
            "RETURN datetime('2020-01-01T12:00Z') IS SAME INSTANT datetime('2020-01-01T13:00+01:00') AS sameInstant, datetime('2020-01-01T12:00Z') IS SAME REPRESENTATION datetime('2020-01-01T13:00+01:00') AS sameRepresentation;",
        ),
        (
            "MATCH (e:Event) WHERE e.startsAt IS AFTER datetime('2026-10-05T11:00:00Z') RETURN e.name AS name",
            "MATCH (e:Event) WHERE e.startsAt IS AFTER datetime('2026-10-05T11:00:00Z') RETURN e.name AS name;",
        ),
        (
            "MATCH (e:Event) RETURN CASE e.startsAt WHEN IS BEFORE datetime('2026-10-05T11:00:00Z') THEN 'before' WHEN IS NOT SAME INSTANT datetime('2026-10-05T11:00:00Z') THEN 'after' END AS position",
            "MATCH (e:Event) RETURN CASE e.startsAt WHEN IS BEFORE datetime('2026-10-05T11:00:00Z') THEN 'before' WHEN IS NOT SAME INSTANT datetime('2026-10-05T11:00:00Z') THEN 'after' END AS position;",
        ),
        (
            "WITH date() AS d WHERE d is not after d + duration('P1D') RETURN d",
            "WITH date() AS d WHERE d IS NOT AFTER d + duration('P1D') RETURN d;",
        ),
        (
            "WITH date() AS d WHERE (d IS BEFORE d) = false AND NOT d IS AFTER d RETURN d",
            "WITH date() AS d WHERE (d IS BEFORE d) = false AND NOT d IS AFTER d RETURN d;",
        ),
        (
            "WITH 1 AS x WHERE x IS SAME REPRESENTATION -1 RETURN x",
            "WITH 1 AS x WHERE x IS SAME REPRESENTATION (-1) RETURN x;",
        ),
        (
            "MATCH (n) WHERE n IS BEFORE RETURN n",
            "MATCH (n) WHERE n:BEFORE RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS NOT AFTER RETURN n",
            "MATCH (n) WHERE NOT n:AFTER RETURN n;",
        ),
        (
            "MATCH (n) WHERE n IS SAME RETURN n",
            "MATCH (n) WHERE n:SAME RETURN n;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_ok(), "query: {query}");
    }
    #[cfg(feature = "hir")]
    check!(decypher::analyze("RETURN 1 IS BEFORE x").is_err());
}

/// `SAME INSTANT` and `SAME REPRESENTATION` parse as comparisons outside an
/// extended `WHEN`, and only a `NOT` right after `IS` negates one.
///
/// Unit: `parse` / `build_chronological`
/// Precondition: `SAME` forms in `RETURN`, and a negated right operand with
///               and without `IS NOT`.
/// Expectation: Each is a `Chronological` with the operator and `negated`
///              as written.
#[test]
fn chronological_comparison_operator_and_negation() {
    use decypher::ast::expr::{ChronologicalOperator as Op, Expression};

    for (query, want_op, want_negated) in [
        ("RETURN x IS SAME INSTANT y", Op::SameInstant, false),
        (
            "RETURN 1 IS NOT SAME REPRESENTATION 2",
            Op::SameRepresentation,
            true,
        ),
        ("RETURN x IS BEFORE (NOT y)", Op::Before, false),
        ("RETURN x IS NOT BEFORE (NOT y)", Op::Before, true),
        ("RETURN x IS SAME INSTANT (NOT y)", Op::SameInstant, false),
    ] {
        let mut ast = parse(query).unwrap();
        let Expression::Chronological { op, negated, .. } = first_return_item(&mut ast) else {
            panic!("not chronological: {query}");
        };
        check!((*op, *negated) == (want_op, want_negated), "query: {query}");
    }
}

/// Round-trip `rt query annotations`: `@Name(…)` before a clause attaches
/// metadata to a query (Neo4j 2026.12).
///
/// Unit: `ToCypher::to_cypher` / `parse` / `analyze`
/// Precondition: The manual's annotations without, with one bare and with
///               several named arguments of every allowed type, stacked,
///               before `WITH` and `RETURN`, in `CALL () { … }` and in the
///               second branch of a `UNION`.
/// Expectation: Each prints in place and round-trips; `analyze` accepts the
///              query and ignores the annotations.
#[test]
fn rt_query_annotations() {
    for (query, printed) in [
        (
            "@Deprecated()\nMATCH (u:User {status: \"active\"})\nRETURN id(u) AS userId",
            "@Deprecated() MATCH (u:User {status: \"active\"}) RETURN id(u) AS userId;",
        ),
        (
            "@Description(\"x\") MATCH (n) RETURN n",
            "@Description(\"x\") MATCH (n) RETURN n;",
        ),
        (
            "@Author(name: \"John Doe\", year: 2023) @Note(-1.5) MATCH (n) RETURN n",
            "@Author(name: \"John Doe\", year: 2023) @Note(-1.5) MATCH (n) RETURN n;",
        ),
        (
            "@Config(\n  targetEnv: \"production\",\n  retryLimit: 3,\n  supportedRegions: [\"us-east\", \"eu-west\"],\n  settings: {autoCommit: true, threshold: 0.95}\n)\nMATCH (a:Account)\nRETURN a.id AS accountId",
            "@Config(targetEnv: \"production\", retryLimit: 3, supportedRegions: [\"us-east\", \"eu-west\"], settings: {autoCommit: true, threshold: 0.95}) MATCH (a:Account) RETURN a.id AS accountId;",
        ),
        (
            "@Author(name: \"Maja\", year: 2026)\nMATCH (u:User)-[:POSTED]->(p:Post)\n@Note(\"Return a count of posts per user\")\nRETURN u.name AS user, count(p) AS posts",
            "@Author(name: \"Maja\", year: 2026) MATCH (u:User)-[:POSTED]->(p:Post) @Note(\"Return a count of posts per user\") RETURN u.name AS user, count(p) AS posts;",
        ),
        (
            "MATCH (n) @Step() WITH n @Step() RETURN n",
            "MATCH (n) @Step() WITH n @Step() RETURN n;",
        ),
        (
            "MATCH (n) CALL (n) { @Inner() RETURN n.x AS x } RETURN x",
            "MATCH (n) CALL (n) { @Inner() RETURN n.x AS x } RETURN x;",
        ),
        (
            "RETURN 1 AS x UNION @Second() RETURN 2 AS x",
            "RETURN 1 AS x UNION @Second() RETURN 2 AS x;",
        ),
    ] {
        let emitted = decypher::parse(query).unwrap().to_cypher();
        check!(emitted == printed, "query: {query}");
        roundtrip(printed);
        #[cfg(feature = "hir")]
        check!(decypher::analyze(query).is_ok(), "query: {query}");
    }
}

/// Round-trip `rt composable show`: a `SHOW` command is a clause of a query
/// in Cypher 25 (Neo4j's `composableShowCommandClauses`), so `UNION`, `NEXT`,
/// `WITH`, `MATCH`, another `SHOW` and `CALL { … }` combine with it (#272).
///
/// Unit: `ToCypher::to_cypher` / `parse`
/// Precondition: The `UNION` query of the manual's `clauses/show.adoc`,
///               `SHOW` before and after other clauses, two `SHOW`s, and
///               `SHOW` in `CALL { … }`, `COUNT { … }` and after `NEXT`
///               (all accepted by Neo4j 2026.10.2); then the forms Neo4j
///               rejects.
/// Expectation: Each prints as written, is a query rather than a
///              standalone `QueryBody::Show`, and round-trips. A combined
///              `SHOW` without `YIELD` or with `YIELD *`, and a query that
///              ends with a `SHOW` or a `WITH`, are errors.
#[test]
fn rt_composable_show() {
    use decypher::ast::QueryBody;
    for query in [
        "SHOW PROCEDURES YIELD name, signature RETURN name, signature, 'procedure' AS type UNION SHOW FUNCTIONS YIELD name, signature RETURN name, signature, 'function' AS type;",
        "SHOW FUNCTIONS YIELD name, signature WITH name RETURN name;",
        "SHOW FUNCTIONS YIELD name ORDER BY name LIMIT 2 WHERE name STARTS WITH 'a' WITH name RETURN name;",
        "SHOW FUNCTIONS YIELD name MATCH (n) RETURN name, n;",
        "MATCH (n) SHOW INDEXES YIELD name RETURN n, name;",
        "SHOW FUNCTIONS YIELD name AS n SHOW PROCEDURES YIELD name RETURN n, name;",
        "SHOW FUNCTIONS YIELD name FINISH;",
        "CALL () { SHOW FUNCTIONS YIELD name RETURN name } RETURN name;",
        "RETURN COUNT { SHOW FUNCTIONS YIELD name RETURN name } AS c;",
        "SHOW FUNCTIONS YIELD name RETURN name NEXT SHOW PROCEDURES YIELD name AS p RETURN name, p;",
    ] {
        let parsed = decypher::parse(query).unwrap();
        check!(
            !matches!(parsed.statements[0].body, QueryBody::Show(_)),
            "query: {query}"
        );
        check!(parsed.to_cypher() == query, "query: {query}");
        roundtrip(query);
    }
    for query in [
        "SHOW FUNCTIONS RETURN 1",
        "SHOW FUNCTIONS UNION SHOW PROCEDURES",
        "MATCH (n) SHOW FUNCTIONS YIELD * RETURN n",
        "SHOW FUNCTIONS YIELD name SHOW PROCEDURES YIELD name AS p",
        "SHOW FUNCTIONS YIELD name WITH name",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// The kinds of the `SHOW` commands in `query`, in source order.
fn show_kinds(query: &str) -> Vec<decypher::ast::schema::ShowKind> {
    use decypher::ast::visit::Visit;

    /// Collects the kind of each `SHOW` it visits.
    struct Kinds(Vec<decypher::ast::schema::ShowKind>);
    impl<'ast> Visit<'ast> for Kinds {
        fn visit_show(&mut self, node: &'ast decypher::ast::schema::Show) {
            self.0.push(node.kind.clone());
        }
    }

    let mut kinds = Kinds(Vec::new());
    kinds.visit_query(&parse(query).unwrap());
    kinds.0
}

/// How many `USE` clauses a visitor sees in `query`.
fn use_count(query: &str) -> usize {
    use decypher::ast::visit::Visit;

    /// Counts the `USE` clauses it visits.
    struct Uses(usize);
    impl<'ast> Visit<'ast> for Uses {
        fn visit_use(&mut self, _: &'ast decypher::ast::schema::Use) {
            self.0 += 1;
        }
    }

    let mut uses = Uses(0);
    uses.visit_query(&parse(query).unwrap());
    uses.0
}

/// The `SHOW` forms of #279: a lone `SHOW` as a subquery body, `USE` before
/// a standalone `SHOW`, the kinds kept as text inside a query, `TERMINATE`,
/// and a `SKIP`/`LIMIT` value that only a `RETURN` may follow. Checked with
/// `EXPLAIN` on Neo4j 2026.10.2.
#[test]
fn rt_show_leftovers() {
    use decypher::ast::QueryBody;
    use decypher::ast::schema::{Show, ShowKind};
    for query in [
        "CALL { SHOW FUNCTIONS } RETURN 1;",
        "CALL { SHOW FUNCTIONS YIELD name } RETURN name;",
        "CALL { SHOW FUNCTIONS YIELD * RETURN name } RETURN name;",
        "CALL { SHOW FUNCTIONS WHERE name = 'abs' } RETURN 1;",
        "CALL { USE neo4j SHOW FUNCTIONS } RETURN 1;",
        "CALL { SHOW FUNCTIONS YIELD name UNION SHOW PROCEDURES YIELD name } RETURN name;",
        "RETURN COUNT { SHOW FUNCTIONS } AS c;",
        "RETURN EXISTS { SHOW FUNCTIONS YIELD name } AS e;",
        "RETURN COLLECT { SHOW FUNCTIONS YIELD * RETURN name } AS c;",
        "MATCH (n) SHOW SETTINGS YIELD name RETURN n, name;",
        "SHOW RANGE INDEXES YIELD name WITH name RETURN name;",
        "MATCH (n) SHOW NODE UNIQUE CONSTRAINTS YIELD name RETURN name;",
        "MATCH (n) SHOW USER DEFINED FUNCTIONS EXECUTABLE BY CURRENT USER YIELD name RETURN name;",
        "MATCH (n) SHOW CURRENT USER YIELD user RETURN user;",
        "MATCH (n) SHOW TRANSACTIONS n.id YIELD transactionId RETURN transactionId;",
        "MATCH (n) SHOW SETTINGS 'a', 'b' YIELD name RETURN name;",
        "WITH 'x' AS t TERMINATE TRANSACTIONS t YIELD message RETURN message;",
        "CALL { TERMINATE TRANSACTIONS 'x' } RETURN 1;",
        "SHOW FUNCTIONS YIELD name SKIP $p RETURN name;",
        "SHOW FUNCTIONS YIELD name LIMIT 1 + 1 WITH name RETURN name;",
    ] {
        check!(
            decypher::parse(query).unwrap().to_cypher() == query,
            "query: {query}"
        );
        roundtrip(query);
    }

    for query in [
        "USE neo4j SHOW FUNCTIONS;",
        "USE neo4j SHOW TRANSACTIONS YIELD * RETURN 1;",
    ] {
        let parsed = decypher::parse(query).unwrap();
        check!(
            matches!(
                parsed.statements[0].body,
                QueryBody::Show(Show {
                    use_clause: Some(_),
                    ..
                })
            ),
            "query: {query}"
        );
        check!(parsed.to_cypher() == query, "query: {query}");
    }

    check!(
        show_kinds("WITH 1 AS x SHOW RANGE INDEXES YIELD name RETURN name")
            == [ShowKind::Other("RANGE INDEXES".into())]
    );
    check!(
        show_kinds("WITH 't' AS t TERMINATE TRANSACTIONS t YIELD message RETURN message")
            == [ShowKind::Terminate("TRANSACTIONS t".into())]
    );
    check!(
        show_kinds("MATCH (n) SHOW RANGE /* x */ INDEXES YIELD name RETURN name")
            == [ShowKind::Other("RANGE INDEXES".into())]
    );
    check!(
        show_kinds("MATCH (n) SHOW TRANSACTIONS 'a',\n  'b' // ids\n YIELD transactionId RETURN 1")
            == [ShowKind::Other("TRANSACTIONS 'a', 'b'".into())]
    );
    for query in [
        "USE neo4j SHOW FUNCTIONS",
        "USE neo4j SHOW FUNCTIONS YIELD name RETURN name",
        "CALL { USE neo4j SHOW FUNCTIONS } RETURN 1",
    ] {
        check!(use_count(query) == 1, "query: {query}");
    }

    for query in [
        "CALL { SHOW FUNCTIONS }",
        "CALL { SHOW FUNCTIONS RETURN 1 } RETURN 1",
        "CALL () { SHOW FUNCTIONS } RETURN 1",
        "CALL () { SHOW FUNCTIONS YIELD * RETURN name } RETURN name",
        "CALL { SHOW FUNCTIONS YIELD name SKIP $p } RETURN 1",
        "{ SHOW FUNCTIONS }",
        "USE neo4j SHOW USERS",
        "MATCH (n) SHOW USERS YIELD user RETURN user",
        "MATCH (n) SHOW `RANGE` INDEXES YIELD name RETURN name",
        "MATCH (n) SHOW TRANSACTIONS n.id, 'a' YIELD transactionId RETURN 1",
        "WITH 'x' AS t TERMINATE TRANSACTIONS t, 'y' YIELD message RETURN message",
        "MATCH (n) SHOW ALL ROLES YIELD role RETURN role",
        "MATCH (n) SHOW TRANSACTIONS RETURN 1",
        "WITH 'x' AS t TERMINATE TRANSACTIONS t",
        "SHOW FUNCTIONS YIELD name SKIP $p",
        "SHOW FUNCTIONS YIELD name LIMIT 1 + 1",
        "SHOW FUNCTIONS YIELD name SKIP 1 LIMIT $p",
        "SHOW FUNCTIONS YIELD name SKIP $p WHERE name = 'x' RETURN name",
    ] {
        check!(decypher::parse(query).is_err(), "query: {query}");
    }
}

/// Parameter names that start with a digit (#286). Checked with `EXPLAIN` on
/// Neo4j 2026.10.2; 5.26 accepts only some of them.
///
/// Unit: `parse` / `ToCypher::to_cypher`
/// Precondition: digit-led names wherever a parameter may stand, and text
/// after `$` that reads as a number literal or starts with another character.
/// Expectation: each name is kept whole and round-trips; the rest is rejected.
#[test]
fn rt_digit_parameter_names() {
    for (query, printed) in [
        // Without an alias the item keeps its text, which names the column.
        ("RETURN $0hello", "RETURN $0hello;"),
        ("RETURN $`1e5` AS x", "RETURN $`1e5` AS x;"),
        ("RETURN $ 0hello AS x", "RETURN $`0hello` AS x;"),
        ("RETURN $1a.b AS x", "RETURN $`1a`.b AS x;"),
        ("RETURN $1e AS x", "RETURN $`1e` AS x;"),
        ("RETURN $1_000 AS x", "RETURN $`1_000` AS x;"),
        ("RETURN $0Xyz AS x", "RETURN $`0Xyz` AS x;"),
        ("RETURN $1_e5 AS x", "RETURN $`1_e5` AS x;"),
        ("RETURN $017 AS x", "RETURN $`017` AS x;"),
        ("RETURN $`00` AS x", "RETURN $`00` AS x;"),
        ("RETURN $`0` AS x", "RETURN $0 AS x;"),
        ("RETURN $`10` AS x", "RETURN $10 AS x;"),
        ("RETURN $`0x1F` AS x", "RETURN $`0x1F` AS x;"),
        ("RETURN $0return AS x", "RETURN $`0return` AS x;"),
        ("RETURN $1hello + 1 AS x", "RETURN $`1hello` + 1 AS x;"),
        (
            "RETURN [1, 2][$0a..$1b] AS x",
            "RETURN [1, 2][$`0a`..$`1b`] AS x;",
        ),
        (
            "CREATE (n $0props) RETURN n",
            "CREATE (n $`0props`) RETURN n;",
        ),
        (
            "MATCH (n) RETURN n SKIP $0skip LIMIT $1limit",
            "MATCH (n) RETURN n SKIP $`0skip` LIMIT $`1limit`;",
        ),
    ] {
        check!(parse(query).unwrap().to_cypher() == printed);
        roundtrip(printed);
    }

    for query in [
        "RETURN $1e5 AS x",
        "RETURN $1e5x AS x",
        "RETURN $1e_5 AS x",
        "RETURN $1AS x",
        "RETURN $1e-5 AS x",
        "RETURN $1.5 AS x",
        "RETURN $0xyz AS x",
        "RETURN $0x1F AS x",
        "RETURN $0x AS x",
        "RETURN $·a AS x",
        "RETURN 0hello AS x",
    ] {
        check!(parse(query).is_err(), "query: {query}");
    }
}
