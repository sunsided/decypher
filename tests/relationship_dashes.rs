//! A relationship has a dash on both sides of its detail. `(a)>(b)` and the
//! other shapes below are not Cypher (Neo4j 5.26 and 2026.10 give a syntax
//! error for each), so they must not parse as a relationship.

use decypher::parse;

/// Valid relationships, with and without detail, direction and quantifier.
#[test]
fn relationships_with_both_dashes_parse() {
    for rel in [
        "--",
        "-->",
        "<--",
        "<-->",
        "-[r]-",
        "-[r]->",
        "<-[r]-",
        "<-[r]->",
        "-[]-",
        "-[:T]->*",
        "-[r]->+",
        "--+",
        "⟨-[]-⟩",
        "-[]-⟩",
        "<--〉",
    ] {
        let q = format!("MATCH (a){rel}(b) RETURN a");
        assert!(parse(&q).is_ok(), "`{q}` should parse");
    }
}

/// Each malformed arrow is a syntax error at the first place a dash is
/// missing, in a MATCH, a path variable, an expression and a pattern
/// comprehension.
#[test]
fn relationships_missing_a_dash_are_errors() {
    // (relationship text, byte offset of the error inside it)
    let shapes = [
        (">", 0),
        ("<", 1),
        ("->", 1),
        ("<-", 2),
        ("-", 1),
        ("-[r]", 4),
        ("-[r]>", 4),
        ("<[r]-", 1),
        ("<[r]", 1),
        ("<-[r]", 5),
        (">+", 0),
        (">*", 0),
        ("-*", 1),
        ("<*", 1),
        ("—", 3),
        ("—>", 3),
        ("⟩", 0),
        ("⟨", 3),
        ("⟨⟩", 3),
    ];
    for (rel, offset) in shapes {
        for template in [
            "MATCH (a){}(b) RETURN a",
            "MATCH p = (a){}(b) RETURN p",
            "MATCH (a)-->(b){}(c) RETURN a",
            "MATCH (a) WHERE EXISTS { (a){}(b) } RETURN a",
            "CREATE (a){}(b)",
        ] {
            let q = template.replace("{}", rel);
            let start = template.find("{}").unwrap();
            let err = match parse(&q) {
                Err(e) => e,
                Ok(_) => panic!("`{q}` should be a syntax error"),
            };
            let (span_start, _) = (err.span().start, 0);
            assert_eq!(
                span_start,
                start + offset,
                "error position for `{q}`: {err:?}"
            );
            assert!(
                err.render(&q).contains("dash on both sides"),
                "error for `{q}` should show the right form"
            );
        }
    }
}
