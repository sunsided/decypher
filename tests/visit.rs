//! Visitor tests: `Visit` and `VisitMut` reach the same nodes, and
//! `VisitMut` edits stick on every part of a query.

use assert2::check;
use decypher::ast::names::Variable;
use decypher::ast::visit::{Visit, VisitMut, walk_expression, walk_expression_mut};
use decypher::ast::{Expression, Query, SingleQuery, ToCypher};
use decypher::parse;

/// Renames every variable `n` to `renamed`.
struct Rename;

impl VisitMut for Rename {
    fn visit_variable(&mut self, node: &mut Variable) {
        if node.name.name == "n" {
            node.name.name = "renamed".to_string();
        }
    }
}

/// Parses `input`, applies [`Rename`] and prints the result.
fn rename(input: &str) -> String {
    let mut query = parse(input).expect("parse should succeed");
    Rename.visit_query(&mut query);
    query.to_cypher()
}

/// `VisitMut` edits reach the final part of multi-part queries.
///
/// Unit: `walk_single_query_mut`
/// Precondition: Queries where `n` appears in the final part after `WITH`,
/// `UNION`, `NEXT`, a `CALL { }` body and an `EXISTS { }` subquery.
/// Expectation: No `n` survives; each occurrence becomes `renamed`.
#[test]
fn visit_mut_renames_final_part_of_multi_part_queries() {
    for input in [
        "MATCH (n) WITH n RETURN n",
        "MATCH (n) WITH n MATCH (n)-->(m) WITH n, m RETURN n",
        "MATCH (n) WITH n RETURN n UNION MATCH (n) WITH n RETURN n",
        "MATCH (n) WITH n RETURN n AS x NEXT MATCH (n) WITH n RETURN n AS x",
        "MATCH (m) CALL { MATCH (n) WITH n RETURN n } RETURN n",
        "MATCH (m) WHERE EXISTS { MATCH (n) WITH n MATCH (n) RETURN n } RETURN m",
        "MATCH (n) WITH n SET n.x = 1 RETURN n",
    ] {
        let printed = rename(input);
        check!(
            !printed.contains("(n)") && !printed.contains(" n") && printed.contains("renamed"),
            "input: {input}\nprinted: {printed}"
        );
    }
}

/// Counts `visit_single_query` calls.
#[derive(Default)]
struct CountSingleQueries(usize);

impl<'ast> Visit<'ast> for CountSingleQueries {
    fn visit_single_query(&mut self, node: &'ast SingleQuery) {
        self.0 += 1;
        decypher::ast::visit::walk_single_query(self, node);
    }
}

impl VisitMut for CountSingleQueries {
    fn visit_single_query(&mut self, node: &mut SingleQuery) {
        self.0 += 1;
        decypher::ast::visit::walk_single_query_mut(self, node);
    }
}

/// `visit_single_query` fires once per real single query, not again on
/// a synthetic node for the final part.
///
/// Unit: `walk_single_query` / `walk_single_query_mut`
/// Precondition: A multi-part query, and a `UNION` of two multi-part queries.
/// Expectation: One call per single query in both visitors.
#[test]
fn visit_single_query_fires_once_per_single_query() {
    for (input, expected) in [
        ("MATCH (n) WITH n RETURN n", 1),
        (
            "MATCH (n) WITH n RETURN n UNION MATCH (n) WITH n RETURN n",
            2,
        ),
    ] {
        let mut query = parse(input).expect("parse should succeed");
        let mut shared = CountSingleQueries::default();
        Visit::visit_query(&mut shared, &query);
        let mut exclusive = CountSingleQueries::default();
        VisitMut::visit_query(&mut exclusive, &mut query);
        check!(shared.0 == expected, "Visit, input: {input}");
        check!(exclusive.0 == expected, "VisitMut, input: {input}");
    }
}

/// Counts `visit_variable` and `visit_expression` calls.
#[derive(Default, Debug, PartialEq, Eq)]
struct CountNodes {
    /// Number of `visit_variable` calls.
    variables: usize,
    /// Number of `visit_expression` calls.
    expressions: usize,
}

impl<'ast> Visit<'ast> for CountNodes {
    fn visit_variable(&mut self, _node: &'ast Variable) {
        self.variables += 1;
    }
    fn visit_expression(&mut self, node: &'ast Expression) {
        self.expressions += 1;
        walk_expression(self, node);
    }
}

impl VisitMut for CountNodes {
    fn visit_variable(&mut self, _node: &mut Variable) {
        self.variables += 1;
    }
    fn visit_expression(&mut self, node: &mut Expression) {
        self.expressions += 1;
        walk_expression_mut(self, node);
    }
}

/// Parses every query of the `tests/suite-*.cypher` corpora that parses.
fn corpus() -> Vec<Query> {
    [
        include_str!("suite-1.cypher"),
        include_str!("suite-2.cypher"),
        include_str!("suite-3.cypher"),
        include_str!("suite-4.cypher"),
    ]
    .iter()
    .flat_map(|source| {
        format!("\n{source}")
            .split("\n// ")
            .skip(1)
            .map(str::to_string)
            .collect::<Vec<_>>()
    })
    .filter_map(|block| {
        let query = block[block.find('\n')?..].trim().to_string();
        parse(&query).ok()
    })
    .collect()
}

/// `Visit` and `VisitMut` walk the same fields.
///
/// Unit: `walk_*` / `walk_*_mut`
/// Precondition: Every query of the parser test corpora.
/// Expectation: Both visitors see the same number of variables and
/// expressions.
#[test]
fn visit_and_visit_mut_reach_the_same_nodes() {
    let queries = corpus();
    check!(queries.len() > 100);
    for mut query in queries {
        let mut shared = CountNodes::default();
        Visit::visit_query(&mut shared, &query);
        let mut exclusive = CountNodes::default();
        VisitMut::visit_query(&mut exclusive, &mut query);
        check!(shared == exclusive, "query: {}", query.to_cypher());
    }
}
