//! Deeply nested input is rejected with `NestingTooDeep` instead of
//! overflowing the stack, which would abort the process.

use decypher::ErrorKind;

/// Queries nesting each recursive construct `n` levels deep.
fn nested(n: usize) -> Vec<(&'static str, String)> {
    vec![
        (
            "parentheses",
            format!("RETURN {}1{}", "(".repeat(n), ")".repeat(n)),
        ),
        (
            "lists",
            format!("RETURN {}1{}", "[".repeat(n), "]".repeat(n)),
        ),
        (
            "maps",
            format!("RETURN {}1{}", "{a:".repeat(n), "}".repeat(n)),
        ),
        (
            "calls",
            format!("RETURN {}1{}", "abs(".repeat(n), ")".repeat(n)),
        ),
        ("NOT", format!("RETURN {}true", "NOT ".repeat(n))),
        (
            "CALL subqueries",
            format!(
                "{}RETURN 1 AS x{}",
                "CALL { ".repeat(n),
                " } RETURN x".repeat(n)
            ),
        ),
        (
            "braced queries",
            format!("{}RETURN 1 AS x{}", "{ ".repeat(n), " }".repeat(n)),
        ),
        (
            "EXISTS",
            format!(
                "MATCH (n) WHERE {}true{} RETURN n",
                "EXISTS { MATCH (m) WHERE ".repeat(n),
                " }".repeat(n)
            ),
        ),
        (
            "label expressions",
            format!("MATCH (n:{}A{}) RETURN n", "(".repeat(n), ")".repeat(n)),
        ),
        (
            "label negation",
            format!("MATCH (n:{}A) RETURN n", "!".repeat(n)),
        ),
        (
            "patterns",
            format!("MATCH {}(a)-->(b){} RETURN a", "(".repeat(n), ")".repeat(n)),
        ),
        (
            "FOREACH",
            format!(
                "MATCH (n) {}SET n.x = 1{}",
                "FOREACH (x IN [1] | ".repeat(n),
                ")".repeat(n)
            ),
        ),
        (
            "quantified path patterns",
            format!(
                "MATCH {}(a)-->(b){} RETURN a",
                "(".repeat(n),
                "){1,2}".repeat(n)
            ),
        ),
        (
            "reduce",
            format!(
                "RETURN {}0{}",
                "reduce(a = 0, x IN [1] | ".repeat(n),
                ")".repeat(n)
            ),
        ),
        (
            "list comprehensions",
            format!("RETURN {}1{}", "[x IN ".repeat(n), " | x]".repeat(n)),
        ),
        // Operator chains nest in the AST without nesting in the parser.
        ("additions", format!("RETURN 1{}", " + 1".repeat(n))),
        (
            "property lookups",
            format!("WITH {{a: 1}} AS m RETURN m{}", ".a".repeat(n)),
        ),
        ("index chains", format!("RETURN [1]{}", "[0]".repeat(n))),
        // So do label alternatives, folded into `Or` / `And` chains.
        (
            "label alternatives",
            format!("MATCH (n:A{}) RETURN n", "|A".repeat(n)),
        ),
        (
            "label conjunctions",
            format!("MATCH (n:A{}) RETURN n", "&A".repeat(n)),
        ),
        (
            "relationship types",
            format!("MATCH ()-[:A{}]->() RETURN 1", "|A".repeat(n)),
        ),
    ]
}

#[test]
fn deep_nesting_is_an_error_not_a_stack_overflow() {
    for (what, query) in nested(50_000) {
        let err = decypher::parse(query.as_str()).expect_err(what);
        assert!(
            matches!(err.kind, ErrorKind::NestingTooDeep { .. }),
            "{what}: {}",
            err.kind
        );
        #[cfg(feature = "hir")]
        assert!(decypher::analyze(query.as_str()).is_err(), "{what}");

        // The CST stays lossless: after a nesting error the unparsed rest is
        // kept in an error node. (Operator chains do not nest in the CST.)
        let cst = decypher::parse_cst(query.as_str());
        assert_eq!(cst.tree.text().to_string(), query, "{what}");
    }
}

/// The deepest version of each construct the parser accepts goes through
/// the whole pipeline on the test thread's default stack (2 MB, in a debug
/// build), so a change that grows a recursive stack frame fails here rather
/// than in a user's process.
#[test]
fn deepest_accepted_input_fits_the_default_stack() {
    let names: Vec<_> = nested(1).into_iter().map(|(what, _)| what).collect();
    for what in names {
        let query = |n: usize| nested(n).into_iter().find(|(w, _)| *w == what).unwrap().1;
        // Every probed depth is either within the limits or rejected, so
        // probing is safe on this thread too.
        let accepted = |n: usize| decypher::parse(query(n).as_str()).is_ok();
        let (mut lo, mut hi) = (1usize, 400usize);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if accepted(mid) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        // Pinned so the limits documented in the README and changelog cannot
        // drift from the code.
        let documented = match what {
            "CALL subqueries" | "braced queries" => 15,
            "EXISTS" => 14,
            "label expressions" | "label negation" => 30,
            "FOREACH" => 126,
            "patterns" | "quantified path patterns" => 42,
            "reduce" => 31,
            "additions" | "property lookups" => 255,
            "index chains" => 254,
            "label alternatives" | "label conjunctions" | "relationship types" => 256,
            _ => 127,
        };
        assert_eq!(lo, documented, "{what}: deepest accepted input");
        let deepest = query(lo);
        let ast = decypher::parse(deepest.as_str()).unwrap_or_else(|e| panic!("{what}: {e}"));
        let _ = decypher::ast::ToCypher::to_cypher(&ast);
        #[cfg(feature = "hir")]
        let _ = decypher::analyze(deepest.as_str());
    }
}

/// The map comprehension lookaheads stay linear on input that opens many
/// `{`s without closing them.
///
/// Unit: `parse_cst()`
/// Precondition: About 200 KB of `{k: v IN ` and of `{x IN [1] | 1 `
///               repeated, where every `{` used to scan to the end of input.
/// Expectation: Each parses within a few seconds even in a debug build (the
///              quadratic scans took minutes).
#[test]
fn map_comprehension_lookaheads_are_linear() {
    for (what, unit) in [
        ("map form", "RETURN {k: v IN "),
        ("pipe colon", "RETURN {x IN [1] | 1 "),
    ] {
        let query = unit.repeat(200_000 / unit.len());
        let start = std::time::Instant::now();
        let _ = decypher::parse_cst(query.as_str());
        let elapsed = start.elapsed();
        assert!(elapsed.as_secs() < 5, "{what}: {elapsed:?}");
    }
}
