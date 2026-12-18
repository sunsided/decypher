use crate::error::{Expected, Span};
use crate::parser::Parser;
use crate::syntax::SyntaxKind;
use std::borrow::Cow;

/// Precedence levels for Pratt parsing (lowest to highest). The printer
/// uses the same levels to decide where a built expression needs
/// parentheses.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Prec(u8);

impl Prec {
    pub(crate) const MIN: Self = Self(0);
    pub(crate) const OR: Self = Self(1);
    pub(crate) const XOR: Self = Self(2);
    pub(crate) const AND: Self = Self(3);
    pub(crate) const NOT: Self = Self(4);
    pub(crate) const COMPARISON: Self = Self(5);
    /// `IN`, `STARTS WITH` / `ENDS WITH` / `CONTAINS` and the `IS …`
    /// predicates: looser than arithmetic (`[1]+2 IN [3]+4` tests `[1, 2]`),
    /// tighter than comparison (`a = b IS NULL` is `a = (b IS NULL)`).
    pub(crate) const PREDICATE: Self = Self(6);
    pub(crate) const ADD_SUB: Self = Self(7);
    pub(crate) const MUL_DIV_MOD: Self = Self(8);
    pub(crate) const POWER: Self = Self(9);
    pub(crate) const UNARY_ADD_SUB: Self = Self(10);
    pub(crate) const POSTFIX: Self = Self(11);

    /// The level just above this one: where the right operand of a
    /// left-associative operator at this level is parsed.
    pub(crate) const fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

fn expr_bp(p: &mut Parser, min_bp: Prec) {
    // Every nested expression passes through here, so this bounds the
    // recursion (see `MAX_NESTING`).
    if !p.enter() {
        return;
    }
    expr_bp_inner(p, min_bp);
    p.leave();
}

fn expr_bp_inner(p: &mut Parser, min_bp: Prec) {
    // Handle prefix unary operators: NOT, +, -. `NOT` binds looser than
    // comparison, so it cannot start a tighter operand (`a + NOT b`,
    // `a = NOT b`, `-NOT a`); there `parse_atom` reads it as the variable
    // `not`, as Neo4j does, and the operand after it is an error.
    let (prec, node_kind) = if p.at(SyntaxKind::KW_NOT) {
        (Prec::NOT, SyntaxKind::NOT_EXPR)
    } else {
        (Prec::UNARY_ADD_SUB, SyntaxKind::UNARY_ADD_SUB_EXPR)
    };
    if is_unary_prefix(p) && prec >= min_bp {
        p.start_node(node_kind);
        p.bump();
        p.skip_trivia();
        expr_bp(p, prec);
        p.builder.finish_node();
        parse_expr_postfix(p, min_bp, prec);
    } else {
        parse_atom(p);
        parse_expr_postfix(p, min_bp, Prec::POSTFIX);
    }
}

/// The infix and postfix operators after an operand, as far as `min_bp`
/// allows. The operand is the previous sibling node: an atom, or the empty
/// `CASE_OPERAND` of an extended `WHEN` (`CASE x WHEN > 0 …`).
///
/// `left` is the level of the operand so far. An operator that binds tighter
/// than it cannot follow: `x IS NULL + 1` and `1 IS :: INT:A` need
/// parentheses, as in openCypher and Neo4j, so the loop stops there and the
/// caller reports the operator.
fn parse_expr_postfix(p: &mut Parser, min_bp: Prec, mut left: Prec) {
    // The last operator was a label predicate: `:A` (`Some(false)`) or
    // `IS A` (`Some(true)`).
    let mut after_label = None;
    loop {
        p.skip_trivia();
        let Some(bp) = postfix_op_bp(p) else {
            break;
        };
        if bp < min_bp || bp > left {
            break;
        }
        left = bp;
        let label = after_label.take();
        if infix_op_bp(p).is_some() {
            parse_infix_tail(p, bp);
        } else if p.at(SyntaxKind::DOT) {
            parse_property_lookup(p);
        } else if p.at(SyntaxKind::L_BRACKET) {
            parse_list_index(p);
        } else if p.at(SyntaxKind::KW_IS) && is_label_predicate_after_is(p) {
            // `n:A IS B` and `n IS A IS B` test a label of a boolean, which
            // Neo4j rejects.
            if label.is_some() {
                break;
            }
            parse_is_label(p);
            // Neo4j 5 reads `n IS A + [1]` as `(n IS A) + [1]`, like `n:A`.
            left = Prec::POSTFIX;
            after_label = Some(true);
        } else if p.at(SyntaxKind::KW_IS) {
            parse_is_null(p);
        } else if is_string_op(p) {
            parse_string_op(p);
        } else if p.at(SyntaxKind::KW_IN) {
            p.start_node(SyntaxKind::LIST_OP_EXPR);
            p.bump();
            p.skip_trivia();
            expr_bp(p, Prec::ADD_SUB);
            p.builder.finish_node();
        } else if at_double_colon(p) {
            // `x :: INTEGER`, the bare form of `x IS :: INTEGER`.
            p.start_node(SyntaxKind::TYPE_PREDICATE_EXPR);
            p.bump();
            p.expect(SyntaxKind::COLON);
            p.skip_trivia();
            parse_type_expr(p);
            p.builder.finish_node();
        } else {
            if label == Some(true) {
                report_colon_after_is(p);
            }
            parse_postfix_node_labels(p);
            after_label = Some(false);
        }
    }
}

/// Reports the `:` of `n IS A:B`: Neo4j rejects `IS` and `:` mixed between
/// the labels of one label predicate.
fn report_colon_after_is(p: &mut Parser) {
    p.error_here_with_help(
        &[Expected::Symbol(Cow::Borrowed("&"))],
        "`IS` and `:` cannot be mixed between labels; write `IS A&B`",
    );
}

/// Reports the `:` of `SET n IS A:B` or `REMOVE n IS A:B`: Neo4j takes one
/// label after `IS` there.
fn report_colon_after_set_is(p: &mut Parser) {
    p.error_here_with_help(
        &[Expected::Symbol(Cow::Borrowed(","))],
        "`IS` takes one label here; write `n:A:B` for several",
    );
}

/// The level of the infix or postfix operator at the cursor, if any.
fn postfix_op_bp(p: &Parser) -> Option<Prec> {
    if let Some((bp, _)) = infix_op_bp(p) {
        Some(bp)
    } else if p.at(SyntaxKind::DOT) || p.at(SyntaxKind::L_BRACKET) {
        Some(Prec::POSTFIX)
    } else if p.at(SyntaxKind::KW_IS)
        || is_string_op(p)
        || p.at(SyntaxKind::KW_IN)
        || at_double_colon(p)
    {
        Some(Prec::PREDICATE)
    } else if p.at(SyntaxKind::COLON) && p.key_colon != Some(p.byte_pos) && is_label_check_follow(p)
    {
        Some(Prec::POSTFIX)
    } else {
        None
    }
}

fn is_unary_prefix(p: &Parser) -> bool {
    matches!(
        p.current_kind(),
        SyntaxKind::KW_NOT | SyntaxKind::PLUS | SyntaxKind::MINUS
    )
}

fn infix_op_bp(p: &Parser) -> Option<(Prec, ())> {
    let kind = p.current_kind();
    match kind {
        SyntaxKind::KW_OR => Some((Prec::OR, ())),
        SyntaxKind::KW_XOR => Some((Prec::XOR, ())),
        SyntaxKind::KW_AND => Some((Prec::AND, ())),
        SyntaxKind::EQ
        | SyntaxKind::NE
        | SyntaxKind::LT
        | SyntaxKind::GT
        | SyntaxKind::LE
        | SyntaxKind::GE
        | SyntaxKind::TILDE_EQ => Some((Prec::COMPARISON, ())),
        SyntaxKind::PLUS | SyntaxKind::MINUS | SyntaxKind::PIPE_PIPE => Some((Prec::ADD_SUB, ())),
        SyntaxKind::STAR | SyntaxKind::SLASH | SyntaxKind::PERCENT => Some((Prec::MUL_DIV_MOD, ())),
        SyntaxKind::POW => Some((Prec::POWER, ())),
        _ => None,
    }
}

fn parse_infix_tail(p: &mut Parser, bp: Prec) {
    let op = p.current_kind();
    let node_kind = match op {
        SyntaxKind::KW_OR => SyntaxKind::OR_EXPR,
        SyntaxKind::KW_XOR => SyntaxKind::XOR_EXPR,
        SyntaxKind::KW_AND => SyntaxKind::AND_EXPR,
        SyntaxKind::EQ
        | SyntaxKind::NE
        | SyntaxKind::LT
        | SyntaxKind::GT
        | SyntaxKind::LE
        | SyntaxKind::GE
        | SyntaxKind::TILDE_EQ => SyntaxKind::COMPARISON_EXPR,
        SyntaxKind::PLUS | SyntaxKind::MINUS | SyntaxKind::PIPE_PIPE => SyntaxKind::ADD_SUB_EXPR,
        SyntaxKind::STAR | SyntaxKind::SLASH | SyntaxKind::PERCENT => SyntaxKind::MUL_DIV_MOD_EXPR,
        SyntaxKind::POW => SyntaxKind::POWER_EXPR,
        _ => SyntaxKind::EXPRESSION,
    };

    p.start_node(node_kind);
    p.bump();
    p.skip_trivia();

    // Every infix operator is left-associative, `^` included (openCypher:
    // `2 ^ 3 ^ 2` is `(2 ^ 3) ^ 2`).
    expr_bp(p, bp.next());
    p.builder.finish_node();
}

/// `trim([[BOTH | LEADING | TRAILING] [character] FROM] source)`, or the
/// plain comma-separated arguments. `BOTH`, `LEADING`, `TRAILING` and `FROM`
/// are not reserved: they are keywords only where something follows that does
/// not continue an expression, so `trim(both)`, `trim(leading + x)` and
/// `trim(from.name)` still read the variables. A spec word followed by `(` or
/// `[` is read as a call or an index, also where a `FROM` comes further on.
/// A leading `FROM` takes a `(`, but `trim(from[0])` stays an index into
/// `from`.
fn parse_trim_arguments(p: &mut Parser) {
    let is_spec = ["BOTH", "LEADING", "TRAILING"]
        .iter()
        .any(|spec| current_text(p).eq_ignore_ascii_case(spec))
        && match peek_kinds(p).next() {
            Some(SyntaxKind::L_PAREN | SyntaxKind::L_BRACKET) | None => false,
            Some(next) => !continues_expression(next),
        };
    if is_spec {
        p.start_node(SyntaxKind::TRIM_SPEC);
        p.bump();
        p.builder.finish_node();
        p.skip_trivia();
        // A `FROM` here is the keyword, unless another one follows it that is
        // not the source: then it names the character.
        let (next, after) = peek_two(p);
        let names_character = next == Some(SyntaxKind::KW_FROM)
            && after
                .is_some_and(|kind| kind != SyntaxKind::L_BRACKET && !continues_expression(kind));
        if !p.at(SyntaxKind::KW_FROM) || names_character {
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
        }
        p.expect(SyntaxKind::KW_FROM);
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        return;
    }
    if p.at(SyntaxKind::KW_FROM) {
        // `FROM source` with neither spec nor character. A second `FROM`
        // makes the first one the character, unless it is the source.
        let is_keyword = match peek_two(p) {
            (Some(SyntaxKind::KW_FROM), after) => after.is_none_or(only_continues_expression),
            (Some(SyntaxKind::L_BRACKET), _) => false,
            (Some(next), _) => !continues_expression(next),
            (None, _) => false,
        };
        if is_keyword {
            p.bump();
            p.skip_trivia();
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
            return;
        }
    }
    if p.at(SyntaxKind::R_PAREN) {
        return;
    }
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    if p.eat(SyntaxKind::KW_FROM) {
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        return;
    }
    while p.eat(SyntaxKind::COMMA) {
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
}

/// Whether the identifier at the current position is the float literal
/// `Inf`, `Infinity` or `NaN` (case-insensitive) rather than a name. A call
/// (`nan(…)`), a property lookup (`inf.x`) or a map projection (`inf {.x}`)
/// needs a name, so the word stays one there.
fn is_float_keyword(p: &Parser) -> bool {
    ["INF", "INFINITY", "NAN"]
        .iter()
        .any(|kw| current_text(p).eq_ignore_ascii_case(kw))
        && !matches!(
            p.peek_next_non_trivia(),
            Some(SyntaxKind::L_PAREN | SyntaxKind::DOT | SyntaxKind::L_BRACE)
        )
}

fn parse_property_lookup(p: &mut Parser) {
    p.start_node(SyntaxKind::PROPERTY_LOOKUP);
    p.bump(); // DOT
    p.skip_trivia();
    parse_property_lookup_key(p);
    p.builder.finish_node();
}

/// The key after the `.` of a property lookup. Any name works as a key,
/// keywords included (`n.count`); a missing one is reported here rather than
/// leaving an empty lookup behind.
fn parse_property_lookup_key(p: &mut Parser) {
    if p.at(SyntaxKind::IDENT) || p.at(SyntaxKind::ESCAPED_IDENT) || at_any_keyword(p) {
        p.start_node(SyntaxKind::PROPERTY_KEY_NAME);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("property name"))]);
    }
}

fn parse_list_index(p: &mut Parser) {
    p.start_node(SyntaxKind::LIST_OP_EXPR);
    p.bump(); // L_BRACKET
    p.skip_trivia();
    let has_start = !p.at(SyntaxKind::DOT_DOT) && !p.at(SyntaxKind::R_BRACKET);
    if has_start {
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    if p.at(SyntaxKind::DOT_DOT) {
        p.bump();
        p.skip_trivia();
        if !p.at(SyntaxKind::R_BRACKET) {
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
        }
    } else if !has_start {
        // `l[]`: an index needs an expression; only a slice may omit both
        // bounds (`l[..]`).
        p.error_here(&[
            Expected::Category(Cow::Borrowed("expression")),
            Expected::Symbol(Cow::Borrowed("..")),
        ]);
    }
    p.expect(SyntaxKind::R_BRACKET);
    p.builder.finish_node();
}

fn parse_is_null(p: &mut Parser) {
    // `IS [NOT] NULL`, `IS [NOT] [NFC|NFD|NFKC|NFKD] NORMALIZED` (GQL string
    // normalization) or `IS [NOT] :: <type>` / `IS [NOT] TYPED <type>` (GQL type
    // predicate). The node kind is decided after `IS [NOT]`.
    let checkpoint = p.checkpoint();
    p.bump(); // IS
    p.skip_trivia();
    p.eat(SyntaxKind::KW_NOT);
    p.skip_trivia();
    let is_form = ["NFC", "NFD", "NFKC", "NFKD"]
        .iter()
        .any(|form| p.at_bare_word(form));
    if at_chronological_operator(p) {
        p.start_node_at(checkpoint, SyntaxKind::CHRONOLOGICAL_PREDICATE_EXPR);
        if p.at_bare_word("SAME") {
            p.bump();
            p.skip_trivia();
        }
        p.bump(); // BEFORE, AFTER, INSTANT or REPRESENTATION
        p.skip_trivia();
        expr_bp(p, Prec::ADD_SUB);
    } else if p.at_bare_word("NORMALIZED") || is_form {
        p.start_node_at(checkpoint, SyntaxKind::NORMALIZED_PREDICATE_EXPR);
        if is_form {
            p.bump();
            p.skip_trivia();
        }
        if p.at_bare_word("NORMALIZED") {
            p.bump();
        } else {
            p.error_here(&[Expected::Keyword(Cow::Borrowed("NORMALIZED"))]);
        }
    } else if p.at(SyntaxKind::COLON) || p.at_bare_word("TYPED") {
        p.start_node_at(checkpoint, SyntaxKind::TYPE_PREDICATE_EXPR);
        if p.at(SyntaxKind::COLON) {
            p.bump();
            p.expect(SyntaxKind::COLON);
        } else {
            p.bump(); // TYPED
        }
        p.skip_trivia();
        parse_type_expr(p);
    } else {
        p.start_node_at(checkpoint, SyntaxKind::NULL_OP_EXPR);
        p.expect(SyntaxKind::NULL_KW);
    }
    p.builder.finish_node();
}

/// Whether a chronological comparison (Cypher 25) follows `IS [NOT]`:
/// `SAME INSTANT`, `SAME REPRESENTATION`, or `BEFORE` or `AFTER` before the
/// start of an operand.
///
/// Without an operand, `n IS BEFORE` stays a label predicate, as in Neo4j
/// 5.26 and 2026.10. So do `n IS BEFORE + 1` and `n IS BEFORE [0]`, which
/// already parsed that way.
fn at_chronological_operator(p: &Parser) -> bool {
    if p.at_bare_word("SAME") {
        return peek_texts(p, 1).first().is_some_and(|w| {
            w.eq_ignore_ascii_case("INSTANT") || w.eq_ignore_ascii_case("REPRESENTATION")
        });
    }
    (p.at_bare_word("BEFORE") || p.at_bare_word("AFTER"))
        && starts_chronological_operand(&p.lookahead())
}

/// Whether the operand of `IS BEFORE` or `IS AFTER` starts at the cursor:
/// a literal, a name, a parameter, a parenthesised expression, a map, `CASE`,
/// `EXISTS`, or a call such as `count(…)`. A clause or the end of a query
/// after the word leaves it a label.
fn starts_chronological_operand(p: &Parser) -> bool {
    match p.current_kind() {
        SyntaxKind::INTEGER
        | SyntaxKind::FLOAT
        | SyntaxKind::STRING
        | SyntaxKind::INTERPOLATED_START
        | SyntaxKind::ESCAPED_IDENT
        | SyntaxKind::L_PAREN
        | SyntaxKind::L_BRACE
        | SyntaxKind::DOLLAR
        | SyntaxKind::TRUE_KW
        | SyntaxKind::FALSE_KW
        | SyntaxKind::NULL_KW
        | SyntaxKind::KW_CASE
        | SyntaxKind::KW_EXISTS => true,
        SyntaxKind::IDENT => {
            !(p.is_clause_start()
                || at_query_end(p)
                || (p.at_bare_word("GROUP") && p.peek_next_non_trivia() == Some(SyntaxKind::KW_BY)))
        }
        kind => keyword_starts_call(kind) && p.peek_next_non_trivia() == Some(SyntaxKind::L_PAREN),
    }
}

/// Whether `text` starts with what [`starts_chronological_operand`] takes,
/// so that the printer can put any other operand of `IS BEFORE` in
/// parentheses (`n IS BEFORE (-1)`).
pub(crate) fn text_starts_chronological_operand(text: &str) -> bool {
    starts_chronological_operand(&Parser::new(text))
}

/// Words that may appear in a GQL value type (`INTEGER`, `LIST<STRING>`,
/// `ZONED DATETIME`, `UNSIGNED INTEGER32`, `DOUBLE PRECISION`, …): the
/// Neo4j type names plus GQL's exact and approximate numeric types.
const TYPE_WORDS: &[&str] = &[
    // Neo4j / common
    "ANY",
    "NOTHING",
    "NULL",
    "BOOL",
    "BOOLEAN",
    "STRING",
    "VARCHAR",
    "INT",
    "INTEGER",
    "SIGNED",
    "FLOAT",
    "DATE",
    "LOCAL",
    "ZONED",
    "TIME",
    "DATETIME",
    "TIMESTAMP",
    "DURATION",
    "POINT",
    "NODE",
    "VERTEX",
    "RELATIONSHIP",
    "EDGE",
    "MAP",
    "LIST",
    "ARRAY",
    "PATH",
    "PROPERTY",
    "VALUE",
    // Cypher 25
    "UUID",
    "VECTOR",
    "BFLOAT16",
    // GQL exact numeric types
    "UNSIGNED",
    "INTEGER8",
    "INTEGER16",
    "INTEGER32",
    "INTEGER64",
    "INTEGER128",
    "INTEGER256",
    "INT8",
    "INT16",
    "INT32",
    "INT64",
    "INT128",
    "INT256",
    "UINT",
    "UINT8",
    "UINT16",
    "UINT32",
    "UINT64",
    "UINT128",
    "UINT256",
    "SMALLINT",
    "BIGINT",
    "USMALLINT",
    "UBIGINT",
    "DECIMAL",
    "DEC",
    // GQL approximate numeric types
    "FLOAT16",
    "FLOAT32",
    "FLOAT64",
    "FLOAT128",
    "FLOAT256",
    "REAL",
    "DOUBLE",
    "PRECISION",
];

/// The text of the current token.
fn current_text<'a>(p: &Parser<'a>) -> &'a str {
    p.input
        .get(p.byte_pos..p.byte_pos + p.current_len)
        .unwrap_or_default()
}

/// The texts of the next `n` significant tokens after the current one.
fn peek_texts<'a>(p: &Parser<'a>, n: usize) -> Vec<&'a str> {
    let mut lx = p.lexer.clone();
    let mut texts = Vec::new();
    while texts.len() < n {
        match lx.advance() {
            Some(tok) if matches!(tok.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) => {}
            Some(tok) => {
                let end = lx.position();
                texts.push(p.input.get(end - tok.text_len..end).unwrap_or_default());
            }
            None => break,
        }
    }
    texts
}

/// The kinds of the significant tokens after the current one.
fn peek_kinds<'p>(p: &'p Parser<'_>) -> impl Iterator<Item = SyntaxKind> + 'p {
    let mut lx = p.lexer.clone();
    std::iter::from_fn(move || lx.advance().map(|tok| tok.kind))
        .filter(|kind| !matches!(kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
}

/// The kinds of the next two significant tokens after the current one.
fn peek_two(p: &Parser) -> (Option<SyntaxKind>, Option<SyntaxKind>) {
    let mut kinds = peek_kinds(p);
    (kinds.next(), kinds.next())
}

/// Whether `kind` can follow an expression as part of it or end it, without
/// being able to start a new one. `+` and `-` count as operators here.
pub(crate) fn continues_expression(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::R_PAREN
            | SyntaxKind::COMMA
            | SyntaxKind::DOT
            | SyntaxKind::COLON
            | SyntaxKind::L_BRACE
            | SyntaxKind::EQ
            | SyntaxKind::NE
            | SyntaxKind::LT
            | SyntaxKind::GT
            | SyntaxKind::LE
            | SyntaxKind::GE
            | SyntaxKind::TILDE_EQ
            | SyntaxKind::PLUS
            | SyntaxKind::MINUS
            | SyntaxKind::PIPE_PIPE
            | SyntaxKind::STAR
            | SyntaxKind::SLASH
            | SyntaxKind::PERCENT
            | SyntaxKind::POW
            | SyntaxKind::KW_AND
            | SyntaxKind::KW_OR
            | SyntaxKind::KW_XOR
            | SyntaxKind::KW_IS
            | SyntaxKind::KW_IN
            | SyntaxKind::KW_STARTS
            | SyntaxKind::KW_ENDS
            | SyntaxKind::KW_CONTAINS
    )
}

/// Whether `kind` continues or ends an expression and cannot start one: not a
/// sign, a map or an operator spelled as a word, which can name a variable.
fn only_continues_expression(kind: SyntaxKind) -> bool {
    continues_expression(kind)
        && !matches!(
            kind,
            SyntaxKind::PLUS
                | SyntaxKind::MINUS
                | SyntaxKind::L_BRACE
                | SyntaxKind::KW_AND
                | SyntaxKind::KW_OR
                | SyntaxKind::KW_XOR
                | SyntaxKind::KW_IS
                | SyntaxKind::KW_IN
                | SyntaxKind::KW_STARTS
                | SyntaxKind::KW_ENDS
                | SyntaxKind::KW_CONTAINS
        )
}

/// Parses a GQL value type into a TYPE_EXPR node: type words, `<…>`
/// parameters, `|` unions, and `NOT NULL` / `!` suffixes. Anything else ends
/// the type, so a following `AND`, `AS` or clause keyword is left alone.
fn parse_type_expr(p: &mut Parser) {
    p.start_node(SyntaxKind::TYPE_EXPR);
    let mut depth = 0usize;
    let mut previous_was_time = false;
    let mut in_vector = false;
    loop {
        let text = current_text(p).to_ascii_uppercase();
        let is_time = matches!(text.as_str(), "TIME" | "DATETIME" | "TIMESTAMP");
        in_vector |= text == "VECTOR";
        // `VECTOR(3)`, `VECTOR<INT8>(3)` and `VECTOR(3, INT8)`: the dimension
        // (and coordinate type) in parentheses ends the vector type.
        if in_vector && depth == 0 && p.at(SyntaxKind::L_PAREN) {
            p.bump();
            p.skip_trivia();
            while !p.at(SyntaxKind::R_PAREN) && p.current_len() > 0 {
                let word = current_text(p).to_ascii_uppercase();
                let ok = matches!(
                    p.current_kind(),
                    SyntaxKind::INTEGER | SyntaxKind::MINUS | SyntaxKind::COMMA
                ) || TYPE_WORDS.contains(&word.as_str());
                if !ok {
                    break;
                }
                p.bump();
                p.skip_trivia();
            }
            p.expect(SyntaxKind::R_PAREN);
            p.skip_trivia();
            in_vector = false;
            continue;
        }
        let take = match p.current_kind() {
            SyntaxKind::LT => {
                depth += 1;
                true
            }
            SyntaxKind::GT if depth > 0 => {
                depth -= 1;
                true
            }
            SyntaxKind::PIPE | SyntaxKind::BANG => true,
            SyntaxKind::KW_NOT => peek_texts(p, 1)
                .first()
                .is_some_and(|t| t.eq_ignore_ascii_case("NULL")),
            // `TIME WITH TIME ZONE`, `TIMESTAMP WITHOUT TIMEZONE`
            _ if previous_was_time && matches!(text.as_str(), "WITH" | "WITHOUT") => {
                let next = peek_texts(p, 2);
                next.first()
                    .is_some_and(|t| t.eq_ignore_ascii_case("TIMEZONE"))
                    || (next.len() == 2
                        && next[0].eq_ignore_ascii_case("TIME")
                        && next[1].eq_ignore_ascii_case("ZONE"))
            }
            _ if text == "ZONE" || text == "TIMEZONE" => true,
            _ => TYPE_WORDS.contains(&text.as_str()),
        };
        if !take || p.current_len() == 0 {
            break;
        }
        previous_was_time = is_time;
        p.bump();
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn is_collect_keyword(p: &Parser) -> bool {
    if p.current_len() == 0 {
        return false;
    }
    let start = p.byte_pos;
    let end = start + p.current_len;
    p.input
        .get(start..end)
        .is_some_and(|s| s.eq_ignore_ascii_case("collect"))
}

fn is_string_op(p: &Parser) -> bool {
    matches!(
        p.current_kind(),
        SyntaxKind::KW_STARTS | SyntaxKind::KW_ENDS | SyntaxKind::KW_CONTAINS
    )
}

fn parse_string_op(p: &mut Parser) {
    p.start_node(SyntaxKind::STRING_OP_EXPR);
    let op = p.current_kind();
    p.bump();
    if op == SyntaxKind::KW_STARTS || op == SyntaxKind::KW_ENDS {
        p.skip_trivia();
        p.expect(SyntaxKind::KW_WITH);
    }
    p.skip_trivia();
    expr_bp(p, Prec::ADD_SUB);
    p.builder.finish_node();
}

fn is_label_check_follow(p: &Parser) -> bool {
    match p.peek_next_non_trivia() {
        Some(
            SyntaxKind::IDENT
            | SyntaxKind::ESCAPED_IDENT
            | SyntaxKind::COLON
            | SyntaxKind::L_PAREN
            | SyntaxKind::DOLLAR
            | SyntaxKind::BANG
            | SyntaxKind::PERCENT,
        ) => true,
        // A keyword label such as `m:TYPE`, `m:Null`.
        Some(kind) => {
            (keyword_can_be_name(kind)
                || matches!(
                    kind,
                    SyntaxKind::TRUE_KW | SyntaxKind::FALSE_KW | SyntaxKind::NULL_KW
                ))
                && kind != SyntaxKind::KW_WHERE
        }
        None => false,
    }
}

/// A lookahead parser at the word after the `IS [NOT]` at the cursor.
fn after_is<'a>(p: &Parser<'a>) -> Parser<'a> {
    let next = p.lookahead();
    if next.at(SyntaxKind::KW_NOT) {
        next.lookahead()
    } else {
        next
    }
}

/// Whether `IS` at the current position starts a GQL label predicate
/// (`n IS Person`) rather than `IS [NOT] NULL`, `IS [NOT] [form] NORMALIZED`
/// or the type predicate `IS :: <type>` / `IS TYPED <type>`.
fn is_label_predicate_after_is(p: &Parser) -> bool {
    let mut lx = p.lexer.clone();
    let mut next = || loop {
        match lx.advance() {
            Some(tok) if matches!(tok.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) => {}
            other => break other.map(|tok| (tok, lx.position())),
        }
    };
    let Some((mut tok, mut end)) = next() else {
        return false;
    };
    // `IS NOT A` (Cypher 25) negates the label predicate.
    if tok.kind == SyntaxKind::KW_NOT {
        let Some(after_not) = next() else {
            return false;
        };
        (tok, end) = after_not;
    }
    let text = p.input.get(end - tok.text_len..end).unwrap_or_default();
    if tok.kind == SyntaxKind::IDENT && at_chronological_operator(&after_is(p)) {
        return false;
    }
    match tok.kind {
        SyntaxKind::NULL_KW | SyntaxKind::KW_NOT | SyntaxKind::COLON => false,
        // `IS [form] NORMALIZED` and `IS TYPED <type>` keep their meaning; a
        // label with one of these names needs backticks here.
        SyntaxKind::IDENT => !["NORMALIZED", "NFC", "NFD", "NFKC", "NFKD", "TYPED"]
            .iter()
            .any(|word| text.eq_ignore_ascii_case(word)),
        // A quoted name, a parenthesised or negated label expression, a
        // dynamic label `$(expr)` or the wildcard `%`.
        SyntaxKind::ESCAPED_IDENT
        | SyntaxKind::L_PAREN
        | SyntaxKind::BANG
        | SyntaxKind::DOLLAR
        | SyntaxKind::PERCENT => true,
        kind => keyword_can_be_name(kind),
    }
}

/// `n IS [NOT] [LABELED] Person` (GQL): a label predicate, equivalent to
/// `n:Person`, or to `NOT n:Person` with `NOT`. `IS` and `NOT` stay in the
/// `PROPERTY_OR_LABELS_EXPR`, before its `NODE_LABELS`.
fn parse_is_label(p: &mut Parser) {
    p.start_node(SyntaxKind::PROPERTY_OR_LABELS_EXPR);
    p.bump(); // IS
    p.skip_trivia();
    p.eat(SyntaxKind::KW_NOT);
    p.skip_trivia();
    p.start_node(SyntaxKind::NODE_LABELS);
    // `LABELED` is the optional keyword when a label follows; alone, it is
    // the label. A keyword after it is the next clause (`n IS LABELED
    // RETURN n`), so a label named like a keyword needs backticks here.
    if p.at_bare_word("LABELED")
        && matches!(
            p.peek_next_non_trivia(),
            Some(
                SyntaxKind::IDENT
                    | SyntaxKind::ESCAPED_IDENT
                    | SyntaxKind::L_PAREN
                    | SyntaxKind::BANG
                    | SyntaxKind::DOLLAR
                    | SyntaxKind::PERCENT
            )
        )
    {
        p.bump();
        p.skip_trivia();
    }
    parse_label_expression(
        p,
        SyntaxKind::NODE_LABEL,
        SyntaxKind::LABEL_NAME,
        SyntaxKind::DYNAMIC_LABEL,
    );
    p.builder.finish_node();
    p.builder.finish_node();
    p.skip_trivia();
}

fn parse_postfix_node_labels(p: &mut Parser) {
    p.start_node(SyntaxKind::PROPERTY_OR_LABELS_EXPR);
    while p.at(SyntaxKind::COLON) {
        p.start_node(SyntaxKind::NODE_LABELS);
        p.bump();
        p.skip_trivia();
        parse_label_expression(
            p,
            SyntaxKind::NODE_LABEL,
            SyntaxKind::LABEL_NAME,
            SyntaxKind::DYNAMIC_LABEL,
        );
        p.builder.finish_node();
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_label_expression(
    p: &mut Parser,
    static_kind: SyntaxKind,
    name_kind: SyntaxKind,
    dynamic_kind: SyntaxKind,
) {
    // Parenthesised label expressions nest through here (see `MAX_NESTING`).
    if !p.enter() {
        return;
    }
    p.start_node(SyntaxKind::LABEL_EXPRESSION);
    parse_label_or(p, static_kind, name_kind, dynamic_kind);
    p.builder.finish_node();
    p.leave();
}

fn parse_label_or(
    p: &mut Parser,
    static_kind: SyntaxKind,
    name_kind: SyntaxKind,
    dynamic_kind: SyntaxKind,
) {
    p.start_node(SyntaxKind::LABEL_OR);
    parse_label_and(p, static_kind, name_kind, dynamic_kind);
    p.skip_trivia();
    while p.at(SyntaxKind::PIPE) {
        p.bump();
        p.skip_trivia();
        // Legacy relationship-type alternation `[:A|:B]` repeats the colon.
        if name_kind == SyntaxKind::REL_TYPE_NAME && p.eat(SyntaxKind::COLON) {
            p.skip_trivia();
        }
        parse_label_and(p, static_kind, name_kind, dynamic_kind);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_label_and(
    p: &mut Parser,
    static_kind: SyntaxKind,
    name_kind: SyntaxKind,
    dynamic_kind: SyntaxKind,
) {
    p.start_node(SyntaxKind::LABEL_AND);
    parse_label_not(p, static_kind, name_kind, dynamic_kind);
    p.skip_trivia();
    while p.at(SyntaxKind::AMPERSAND) {
        p.bump();
        p.skip_trivia();
        parse_label_not(p, static_kind, name_kind, dynamic_kind);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_label_not(
    p: &mut Parser,
    static_kind: SyntaxKind,
    name_kind: SyntaxKind,
    dynamic_kind: SyntaxKind,
) {
    // `!!!A` and parenthesised label expressions both recurse through here.
    if !p.enter_weighted(LABEL_WEIGHT) {
        return;
    }
    if p.at(SyntaxKind::BANG) {
        p.start_node(SyntaxKind::LABEL_NOT);
        p.bump();
        p.skip_trivia();
        parse_label_not(p, static_kind, name_kind, dynamic_kind);
        p.builder.finish_node();
    } else {
        parse_label_primary(p, static_kind, name_kind, dynamic_kind);
    }
    p.leave_weighted(LABEL_WEIGHT);
}

fn parse_label_primary(
    p: &mut Parser,
    static_kind: SyntaxKind,
    name_kind: SyntaxKind,
    dynamic_kind: SyntaxKind,
) {
    if p.at(SyntaxKind::L_PAREN) {
        p.start_node(SyntaxKind::LABEL_PAREN);
        p.bump();
        p.skip_trivia();
        parse_label_or(p, static_kind, name_kind, dynamic_kind);
        p.skip_trivia();
        p.expect(SyntaxKind::R_PAREN);
        p.builder.finish_node();
    } else {
        parse_label_atom(p, static_kind, name_kind, dynamic_kind);
    }
}

fn parse_label_atom(
    p: &mut Parser,
    static_kind: SyntaxKind,
    name_kind: SyntaxKind,
    dynamic_kind: SyntaxKind,
) {
    p.start_node(SyntaxKind::LABEL_ATOM);
    if p.at(SyntaxKind::PERCENT) {
        // `%` (GQL): any label / relationship type.
        p.bump();
    } else if p.at(SyntaxKind::DOLLAR) {
        p.start_node(dynamic_kind);
        p.bump();
        p.skip_trivia();
        // `$any(…)` / `$all(…)` (Neo4j's `dynamicAnyAllExpression`).
        if p.at(SyntaxKind::KW_ANY) || p.at(SyntaxKind::KW_ALL) {
            p.bump();
            p.skip_trivia();
        }
        p.expect(SyntaxKind::L_PAREN);
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        p.expect(SyntaxKind::R_PAREN);
        p.builder.finish_node();
    } else if p.at(SyntaxKind::IDENT) || p.at(SyntaxKind::ESCAPED_IDENT) || at_any_keyword(p) {
        p.start_node(static_kind);
        if name_kind != static_kind {
            p.start_node(name_kind);
        }
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        if name_kind != static_kind {
            p.builder.finish_node();
        }
        p.builder.finish_node();
    } else {
        p.error_here_with_help(
            &[
                Expected::Category(Cow::Borrowed("label name")),
                Expected::Category(Cow::Borrowed("dynamic label expression")),
                Expected::Symbol(Cow::Borrowed("(")),
            ],
            "label expressions use names, parentheses, `!`, `|`, `&`, or dynamic forms like `$(label)`",
        );
    }
    p.builder.finish_node();
}

/// Parses a quantifier into a `RELATIONSHIP_QUANTIFIER` node: `{n}`,
/// `{n,m}`, `{n,}`, `{,m}`, or the shorthands `+` (`{1,}`) and `*` (`{0,}`).
fn parse_relationship_quantifier(p: &mut Parser) {
    p.start_node(SyntaxKind::RELATIONSHIP_QUANTIFIER);
    if p.at(SyntaxKind::PLUS) || p.at(SyntaxKind::STAR) {
        p.bump();
        p.builder.finish_node();
        return;
    }
    p.bump();
    p.skip_trivia();
    let mut saw_bound = false;
    if p.at(SyntaxKind::INTEGER) {
        parse_integer_bound(p, IntegerBound::Decimal);
        p.skip_trivia();
        saw_bound = true;
    }
    if p.eat(SyntaxKind::COMMA) {
        p.skip_trivia();
        if p.at(SyntaxKind::INTEGER) {
            parse_integer_bound(p, IntegerBound::Decimal);
            p.skip_trivia();
            saw_bound = true;
        }
    }
    if !saw_bound {
        p.error_here_with_help(
            &[Expected::Category(Cow::Borrowed("quantifier bound"))],
            "quantifiers use `{n}`, `{n,m}`, `{n,}`, or `{,m}`",
        );
    }
    p.expect(SyntaxKind::R_BRACE);
    p.builder.finish_node();
}

/// Parses the body of `EXISTS { … }` or `COUNT { … }`: either a full
/// subquery, or a pattern with an optional `WHERE` (`COUNT { (n)-->() }`).
fn parse_pattern_or_subquery_body(p: &mut Parser) {
    // Anything but a node pattern is a subquery; an empty or malformed body
    // gets the subquery hint.
    if !p.at(SyntaxKind::L_PAREN) {
        parse_subquery_body(p);
        return;
    }
    parse_node_pattern_for_atom(p);
    p.skip_trivia();
    while is_relationship_chain_start(p) {
        p.start_node(SyntaxKind::PATTERN_ELEMENT_CHAIN);
        parse_relationship_pattern(p);
        p.skip_trivia();
        parse_node_pattern_for_atom(p);
        p.builder.finish_node();
        p.skip_trivia();
    }
    parse_optional_where(p);
}

/// An optional `WHERE expr` as a `WHERE_CLAUSE` node, with the trivia after
/// it.
fn parse_optional_where(p: &mut Parser) {
    if p.at(SyntaxKind::KW_WHERE) {
        p.start_node(SyntaxKind::WHERE_CLAUSE);
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
    }
}

/// [`parse_subquery_body_unguarded`] within the nesting limit (see `MAX_NESTING`).
fn parse_subquery_body(p: &mut Parser) {
    // Building a subquery level takes several times the stack of an
    // expression level, so it counts `SUBQUERY_WEIGHT` levels.
    if !p.enter_weighted(SUBQUERY_WEIGHT) {
        return;
    }
    parse_subquery_body_unguarded(p);
    p.leave_weighted(SUBQUERY_WEIGHT);
}

fn parse_subquery_body_unguarded(p: &mut Parser) {
    if !parse_next_statement(p, parse_query_part) {
        p.error_here_with_help(
            &[Expected::Category(Cow::Borrowed("subquery clause"))],
            "subquery bodies usually start with clauses like `MATCH`, `WITH`, `CALL`, or `RETURN`",
        );
    }
}

/// Parses the clauses of one single query, returning whether there were
/// any: [`parse_query_part`] in braces, `Parser::parse_query_body` at the
/// top level.
pub(crate) type ParseClauses = fn(&mut Parser) -> bool;

/// Whether the current token ends a single query: `UNION`, `NEXT`, or the
/// `WHEN` or `ELSE` of a `WHEN` query. Only checked where a clause could
/// start, so a `CASE … WHEN … ELSE` or a variable named `next` is never seen.
pub(crate) fn at_query_end(p: &Parser) -> bool {
    p.at(SyntaxKind::KW_UNION)
        || p.at(SyntaxKind::KW_WHEN)
        || p.at(SyntaxKind::KW_ELSE)
        || p.at_bare_word("NEXT")
}

/// Parses `[DEFINE …]* q1 NEXT q2 …` (Neo4j's `queryWithLocalDefinitions`)
/// into the current node: each local definition in a `LOCAL_DEFINITION`
/// node, the first query's parts directly, each later one in a `NEXT` node.
/// Returns whether the first query had any clause.
pub(crate) fn parse_next_statement(p: &mut Parser, clauses: ParseClauses) -> bool {
    p.skip_trivia();
    let saw_clause = if at_local_definition(p) {
        while at_local_definition(p) {
            parse_local_definition(p);
            p.skip_trivia();
        }
        // Definitions need a query after them; `expect_query` reports it
        // missing, so the caller need not.
        expect_query(p, |p| parse_regular_query(p, clauses));
        true
    } else {
        parse_regular_query(p, clauses)
    };
    p.skip_trivia();
    while p.at_bare_word("NEXT") {
        report_in_unscoped_call(p);
        p.start_node(SyntaxKind::NEXT);
        p.bump();
        p.skip_trivia();
        expect_query(p, |p| parse_regular_query(p, clauses));
        p.builder.finish_node();
        p.skip_trivia();
    }
    saw_clause
}

/// Whether a local definition, `DEFINE …` (Cypher 25), starts here. `DEFINE`
/// is no keyword, so a variable named `define` elsewhere is untouched.
pub(crate) fn at_local_definition(p: &Parser) -> bool {
    p.at_bare_word("DEFINE")
}

/// `DEFINE FUNCTION …` or `DEFINE PROCEDURE …` as a `LOCAL_DEFINITION` node.
fn parse_local_definition(p: &mut Parser) {
    p.start_node(SyntaxKind::LOCAL_DEFINITION);
    p.bump(); // DEFINE
    p.skip_trivia();
    if p.at_bare_word("FUNCTION") {
        parse_local_function(p);
    } else if p.at_bare_word("PROCEDURE") {
        parse_local_procedure(p);
    } else {
        p.expect_one_of(&[
            Expected::Keyword(Cow::Borrowed("FUNCTION")),
            Expected::Keyword(Cow::Borrowed("PROCEDURE")),
        ]);
    }
    p.builder.finish_node();
}

/// `FUNCTION name(params) [:: type] (= expr | { query })` as a
/// `LOCAL_FUNCTION` node (Neo4j's `localFunctionDefinition`).
fn parse_local_function(p: &mut Parser) {
    p.start_node(SyntaxKind::LOCAL_FUNCTION);
    p.bump(); // FUNCTION
    p.skip_trivia();
    parse_local_name(p, SyntaxKind::FUNCTION_NAME);
    parse_local_fields(p, true);
    if at_typed(p) {
        parse_typed(p);
    }
    if p.eat(SyntaxKind::EQ) {
        p.skip_trivia();
        expect_expression(p);
    } else if p.at(SyntaxKind::L_BRACE) {
        parse_query_block(p);
    } else {
        p.expect_one_of(&[
            Expected::Symbol(Cow::Borrowed("=")),
            Expected::Symbol(Cow::Borrowed("{")),
        ]);
    }
    p.builder.finish_node();
}

/// `PROCEDURE name(params) [:: (fields)] { query }` as a `LOCAL_PROCEDURE`
/// node (Neo4j's `localProcedureDefinition`).
fn parse_local_procedure(p: &mut Parser) {
    p.start_node(SyntaxKind::LOCAL_PROCEDURE);
    p.bump(); // PROCEDURE
    p.skip_trivia();
    parse_local_name(p, SyntaxKind::PROCEDURE_NAME);
    parse_local_fields(p, true);
    if at_typed(p) {
        bump_typed(p);
        parse_local_fields(p, false);
    }
    if p.at(SyntaxKind::L_BRACE) {
        parse_query_block(p);
    } else {
        p.expect_one_of(&[Expected::Symbol(Cow::Borrowed("{"))]);
    }
    p.builder.finish_node();
}

/// The namespaced name of a local definition (`a.b.f`) as a `kind` node of
/// `SYMBOLIC_NAME`s, reporting a missing part.
fn parse_local_name(p: &mut Parser, kind: SyntaxKind) {
    p.start_node(kind);
    loop {
        if !at_name(p) {
            p.expect_one_of(&[Expected::Category(Cow::Borrowed("name"))]);
            break;
        }
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.skip_trivia();
        if !p.eat(SyntaxKind::DOT) {
            break;
        }
        p.skip_trivia();
    }
    p.builder.finish_node();
    p.skip_trivia();
}

/// Whether the current token can be a name: an identifier, escaped or not,
/// or a keyword usable as one.
fn at_name(p: &Parser) -> bool {
    p.at(SyntaxKind::IDENT) || p.at(SyntaxKind::ESCAPED_IDENT) || is_keyword_as_name(p)
}

/// `(field, …)` as a `LOCAL_FIELDS` node: the parameters of a local
/// definition, which may have defaults, or (`!parameters`) the output fields
/// of a procedure, which may not.
fn parse_local_fields(p: &mut Parser, parameters: bool) {
    p.start_node(SyntaxKind::LOCAL_FIELDS);
    if p.eat(SyntaxKind::L_PAREN) {
        p.skip_trivia();
        if !p.at(SyntaxKind::R_PAREN) {
            loop {
                parse_local_field(p, parameters);
                if !p.eat(SyntaxKind::COMMA) {
                    break;
                }
                p.skip_trivia();
            }
        }
        p.expect(SyntaxKind::R_PAREN);
    } else {
        p.expect_one_of(&[Expected::Symbol(Cow::Borrowed("("))]);
    }
    p.builder.finish_node();
    p.skip_trivia();
}

/// `name [[:: | TYPED] type] [= default]` as a `LOCAL_FIELD` node; the
/// default only for a parameter.
fn parse_local_field(p: &mut Parser, parameter: bool) {
    p.start_node(SyntaxKind::LOCAL_FIELD);
    if at_name(p) {
        parse_required_variable(p);
    } else {
        p.expect_one_of(&[Expected::Category(Cow::Borrowed("name"))]);
    }
    p.skip_trivia();
    if at_typed(p) {
        parse_typed(p);
    } else if at_type_word(p) {
        parse_checked_type(p);
    }
    if parameter && p.eat(SyntaxKind::EQ) {
        p.skip_trivia();
        expect_expression(p);
    }
    p.builder.finish_node();
}

/// Whether `::` or `TYPED` (Neo4j's `typed`) starts here.
fn at_typed(p: &Parser) -> bool {
    at_double_colon(p) || p.at_bare_word("TYPED")
}

/// Whether the current token is a word that starts a type.
fn at_type_word(p: &Parser) -> bool {
    TYPE_WORDS.contains(&current_text(p).to_ascii_uppercase().as_str())
}

/// Bumps the `::` or `TYPED` that [`at_typed`] found.
fn bump_typed(p: &mut Parser) {
    if p.at(SyntaxKind::COLON) {
        p.bump();
    }
    p.bump(); // `:` or TYPED
    p.skip_trivia();
}

/// `:: type` or `TYPED type`: the marker, then a `TYPE_EXPR`.
fn parse_typed(p: &mut Parser) {
    bump_typed(p);
    parse_checked_type(p);
}

/// A `TYPE_EXPR`, reporting the type missing unless a type word starts it.
fn parse_checked_type(p: &mut Parser) {
    if !at_type_word(p) {
        p.error_here(&[Expected::Category(Cow::Borrowed("type"))]);
    }
    parse_type_expr(p);
    p.skip_trivia();
}

/// An expression, reporting it missing if nothing was consumed.
fn expect_expression(p: &mut Parser) {
    let start = p.byte_pos;
    expr_bp(p, Prec::MIN);
    if p.byte_pos == start {
        p.error_here(&[Expected::Category(Cow::Borrowed("expression"))]);
    }
    p.skip_trivia();
}

/// Parses a `WHEN` query, or a single query and its `UNION`s, returning
/// whether there was any clause.
fn parse_regular_query(p: &mut Parser, clauses: ParseClauses) -> bool {
    p.skip_trivia();
    if p.at(SyntaxKind::KW_WHEN) {
        report_in_unscoped_call(p);
        parse_when_query(p, clauses);
        return true;
    }
    let saw_clause = parse_single_query(p, clauses);
    p.skip_trivia();
    while p.at(SyntaxKind::KW_UNION) {
        p.start_node(SyntaxKind::UNION);
        p.bump();
        p.skip_trivia();
        // `UNION DISTINCT` (GQL) spells out the default `UNION`.
        if !p.eat(SyntaxKind::KW_ALL) {
            p.eat(SyntaxKind::KW_DISTINCT);
        }
        p.skip_trivia();
        expect_query(p, |p| parse_single_query(p, clauses));
        p.builder.finish_node();
        p.skip_trivia();
    }
    saw_clause
}

/// `WHEN cond THEN q … [ELSE q]` as a `WHEN_QUERY` node.
fn parse_when_query(p: &mut Parser, clauses: ParseClauses) {
    p.start_node(SyntaxKind::WHEN_QUERY);
    while p.at(SyntaxKind::KW_WHEN) {
        p.start_node(SyntaxKind::WHEN_BRANCH);
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        p.expect(SyntaxKind::KW_THEN);
        p.skip_trivia();
        expect_query(p, |p| parse_single_query(p, clauses));
        p.builder.finish_node();
        p.skip_trivia();
    }
    if p.at(SyntaxKind::KW_ELSE) {
        p.start_node(SyntaxKind::ELSE_BRANCH);
        p.bump();
        p.skip_trivia();
        expect_query(p, |p| parse_single_query(p, clauses));
        p.builder.finish_node();
    }
    p.builder.finish_node();
}

/// Runs `parse` on the query that must follow `UNION`, `NEXT`, `THEN` or
/// `ELSE`, reporting it missing if `parse` consumed nothing. (Stray tokens
/// are reported where they are skipped.)
fn expect_query(p: &mut Parser, parse: impl FnOnce(&mut Parser) -> bool) {
    let start = p.byte_pos;
    if !parse(p) && p.byte_pos == start {
        p.error_here(&[Expected::Category(Cow::Borrowed("clause"))]);
    }
}

/// Parses a single query: its clauses, or a braced `{ … }` query after an
/// optional `USE`. Returns whether there was any clause.
fn parse_single_query(p: &mut Parser, clauses: ParseClauses) -> bool {
    p.skip_trivia();
    if p.at(SyntaxKind::KW_USE) {
        parse_use_clause(p);
        p.skip_trivia();
        if !p.at(SyntaxKind::L_BRACE) {
            clauses(p);
            return true;
        }
    }
    if p.at(SyntaxKind::L_BRACE) {
        report_in_unscoped_call(p);
        parse_query_block(p);
        return true;
    }
    clauses(p)
}

/// Reports a `NEXT`, `WHEN` or braced query at the top level of the body of
/// a `CALL { … }` without a scope, which Neo4j rejects (42N3C).
fn report_in_unscoped_call(p: &mut Parser) {
    if p.unscoped_call_depth == Some(p.depth) {
        p.error_here_with_help(
            &[Expected::Category(Cow::Borrowed("a clause"))],
            "`CALL { … }` cannot enclose `NEXT`, `WHEN` or `{ … }`; write `CALL () { … }`",
        );
    }
}

/// A braced query, `{ … }`, as a `QUERY_BLOCK` node, within the nesting
/// limit (see `MAX_NESTING`).
fn parse_query_block(p: &mut Parser) {
    if !p.enter_weighted(SUBQUERY_WEIGHT) {
        return;
    }
    p.start_node(SyntaxKind::QUERY_BLOCK);
    p.bump(); // {
    // An empty `{ }` has no query to build.
    if !parse_next_statement(p, parse_query_part) {
        p.error_here(&[Expected::Category(Cow::Borrowed("clause"))]);
    }
    p.expect(SyntaxKind::R_BRACE);
    p.builder.finish_node();
    p.leave_weighted(SUBQUERY_WEIGHT);
}

/// Check if this looks like `count(*)`; only then do we use the
/// specialized count-star parsing. `count(DISTINCT *)` is not Cypher: it
/// takes the general call path, which rejects the `*`.
fn is_count_star(p: &Parser) -> bool {
    if p.peek_next_non_trivia() != Some(SyntaxKind::L_PAREN) {
        return false;
    }
    // Need to look past `count(` to see if next is STAR
    let mut lx = p.lexer.clone();
    let mut count = 0;
    loop {
        let tok = match lx.advance() {
            Some(t) => t,
            None => return false,
        };
        if tok.kind == SyntaxKind::WHITESPACE {
            continue;
        }
        match count {
            0 => {
                // First non-trivia should be L_PAREN
                if tok.kind != SyntaxKind::L_PAREN {
                    return false;
                }
                count = 1;
            }
            // After `(`, should be STAR
            _ => return tok.kind == SyntaxKind::STAR,
        }
    }
}

/// Parses `s'text {expr} text'` (Neo4j's `interpolatedStringLiteral`) into
/// an `INTERPOLATED_STRING` node holding the lexer's tokens, with each
/// expression in an `INTERPOLATION` node between its `{` and `}`.
fn parse_interpolated_string(p: &mut Parser) {
    p.start_node(SyntaxKind::INTERPOLATED_STRING);
    p.bump(); // s' or s"
    loop {
        match p.current_kind() {
            SyntaxKind::INTERPOLATED_TEXT => p.bump(),
            SyntaxKind::INTERPOLATED_EXPR_START => {
                p.bump();
                p.start_node(SyntaxKind::INTERPOLATION);
                p.skip_trivia();
                expr_bp(p, Prec::MIN);
                p.skip_trivia();
                p.builder.finish_node();
                p.expect(SyntaxKind::R_BRACE);
            }
            // A `}` in the text that no `{` opened (the lexer's only error
            // token in a text mode): it must be escaped as `\}`.
            SyntaxKind::ERROR if p.current_len() > 0 => {
                p.error_here_with_help(
                    &[Expected::Category(Cow::Borrowed("string text"))],
                    "escape a literal `}` as `\\}`",
                );
                p.start_node(SyntaxKind::ERROR);
                p.bump();
                p.builder.finish_node();
            }
            _ => break,
        }
    }
    p.expect(SyntaxKind::INTERPOLATED_END);
    p.builder.finish_node();
}

fn parse_atom(p: &mut Parser) {
    match p.current_kind() {
        SyntaxKind::IDENT if at_all_reduce(p) => parse_all_reduce(p),
        SyntaxKind::INTEGER | SyntaxKind::FLOAT => {
            if p.at(SyntaxKind::INTEGER) && has_leading_zero(current_text(p)) {
                p.error_here_with_help(
                    &[Expected::Category(Cow::Borrowed(
                        "integer without a leading zero",
                    ))],
                    "write an octal integer as `0o17`, or drop the leading zero",
                );
            }

            p.start_node(SyntaxKind::NUMBER_LITERAL);
            p.bump();
            p.builder.finish_node();
        }
        SyntaxKind::STRING => {
            p.start_node(SyntaxKind::STRING_LITERAL);
            p.bump();
            p.builder.finish_node();
        }
        SyntaxKind::INTERPOLATED_START => parse_interpolated_string(p),
        SyntaxKind::TRUE_KW | SyntaxKind::FALSE_KW => {
            p.start_node(SyntaxKind::BOOLEAN_LITERAL);
            p.bump();
            p.builder.finish_node();
        }
        SyntaxKind::NULL_KW => {
            p.start_node(SyntaxKind::NULL_KW);
            p.bump();
            p.builder.finish_node();
        }
        SyntaxKind::KW_COUNT if p.peek_next_non_trivia() == Some(SyntaxKind::L_BRACE) => {
            p.start_node(SyntaxKind::COUNT_SUBQUERY);
            p.bump(); // COUNT
            p.skip_trivia();
            p.bump(); // {
            p.skip_trivia();
            parse_pattern_or_subquery_body(p);
            p.expect(SyntaxKind::R_BRACE);
            p.builder.finish_node();
        }
        SyntaxKind::IDENT
            if is_collect_keyword(p) && p.peek_next_non_trivia() == Some(SyntaxKind::L_BRACE) =>
        {
            p.start_node(SyntaxKind::COLLECT_SUBQUERY);
            p.bump(); // COLLECT
            p.skip_trivia();
            p.bump(); // {
            p.skip_trivia();
            parse_subquery_body(p);
            p.expect(SyntaxKind::R_BRACE);
            p.builder.finish_node();
        }
        SyntaxKind::KW_COUNT if is_count_star(p) => {
            p.start_node(SyntaxKind::FUNCTION_INVOCATION);
            p.start_node(SyntaxKind::FUNCTION_NAME);
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            p.builder.finish_node();
            p.skip_trivia();
            p.bump(); // L_PAREN
            p.skip_trivia();
            if p.at(SyntaxKind::STAR) {
                p.bump(); // STAR token as direct child of FUNCTION_INVOCATION
                p.skip_trivia();
            }
            p.expect(SyntaxKind::R_PAREN);
            p.builder.finish_node();
        }
        // `Inf`, `Infinity` and `NaN` are float literals, tried before a
        // variable as in Neo4j's grammar (see `is_float_keyword`).
        SyntaxKind::IDENT if is_float_keyword(p) => {
            p.start_node(SyntaxKind::NUMBER_LITERAL);
            p.bump();
            p.builder.finish_node();
        }
        kind if is_name_token(kind) || keyword_starts_call(kind) => {
            // Detect qualified function calls: `ns1.ns2.name(args)`. We can't
            // rewrite from a VARIABLE + PROPERTY_LOOKUP chain after the fact,
            // so look ahead before committing and build a FUNCTION_INVOCATION
            // with a FUNCTION_NAME containing all SYMBOLIC_NAME parts.
            let is_qcall = p.looks_like_qualified_call();
            if is_qcall {
                p.start_node(SyntaxKind::FUNCTION_INVOCATION);
                p.start_node(SyntaxKind::FUNCTION_NAME);
                // First part
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                // Subsequent `.IDENT` parts
                loop {
                    p.skip_trivia();
                    if !p.at(SyntaxKind::DOT) {
                        break;
                    }
                    p.bump(); // DOT
                    p.skip_trivia();
                    if at_name(p) {
                        p.start_node(SyntaxKind::SYMBOLIC_NAME);
                        p.bump();
                        p.builder.finish_node();
                    } else {
                        break;
                    }
                }
                p.builder.finish_node(); // FUNCTION_NAME
                p.skip_trivia();
                p.expect(SyntaxKind::L_PAREN);
                p.skip_trivia();
                if !p.eat(SyntaxKind::KW_DISTINCT) {
                    eat_call_all_modifier(p);
                }
                p.skip_trivia();
                if !p.at(SyntaxKind::R_PAREN) {
                    expr_bp(p, Prec::MIN);
                    p.skip_trivia();
                    while p.eat(SyntaxKind::COMMA) {
                        p.skip_trivia();
                        expr_bp(p, Prec::MIN);
                        p.skip_trivia();
                    }
                }
                p.expect(SyntaxKind::R_PAREN);
                p.builder.finish_node(); // FUNCTION_INVOCATION
                return;
            }
            // Consume identifier first
            // Check if next is L_BRACE (map projection or collect subquery) or L_PAREN (function call)
            let next = p.peek_next_non_trivia();
            if next == Some(SyntaxKind::L_BRACE) && is_collect_keyword(p) {
                // COLLECT { subquery } expression
                p.start_node(SyntaxKind::EXISTS_SUBQUERY);
                p.bump(); // COLLECT
                p.skip_trivia();
                p.bump(); // {
                p.skip_trivia();
                parse_subquery_body(p);
                p.expect(SyntaxKind::R_BRACE);
                p.builder.finish_node();
            } else if next == Some(SyntaxKind::L_BRACE) {
                // MapProjection: var { ... }
                parse_map_projection(p);
            } else if next == Some(SyntaxKind::L_PAREN) {
                // FunctionInvocation: var(args)
                let is_trim = current_text(p).eq_ignore_ascii_case("trim");
                p.start_node(SyntaxKind::FUNCTION_INVOCATION);
                p.start_node(SyntaxKind::FUNCTION_NAME);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
                p.skip_trivia();
                p.bump(); // L_PAREN
                p.skip_trivia();
                if !p.eat(SyntaxKind::KW_DISTINCT) {
                    eat_call_all_modifier(p);
                }
                p.skip_trivia();
                if is_trim {
                    parse_trim_arguments(p);
                } else if !p.at(SyntaxKind::R_PAREN) {
                    expr_bp(p, Prec::MIN);
                    p.skip_trivia();
                    while p.eat(SyntaxKind::COMMA) {
                        p.skip_trivia();
                        expr_bp(p, Prec::MIN);
                        p.skip_trivia();
                    }
                }
                p.expect(SyntaxKind::R_PAREN);
                p.builder.finish_node();
            } else {
                // Plain variable
                p.start_node(SyntaxKind::VARIABLE);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
            }
        }
        SyntaxKind::L_PAREN => {
            // Check if this is a RelationshipsPattern (pattern-as-atom)
            // Peeking: after ( should be optional var, optional :Label, optional {props}, then )
            // followed by - or < for chain start
            if looks_like_relationships_pattern(p) {
                p.start_node(SyntaxKind::RELATIONSHIPS_PATTERN);
                parse_node_pattern_for_atom(p);
                p.skip_trivia();
                while is_relationship_chain_start(p) {
                    p.start_node(SyntaxKind::PATTERN_ELEMENT_CHAIN);
                    parse_relationship_pattern(p);
                    p.skip_trivia();
                    parse_node_pattern_for_atom(p);
                    p.builder.finish_node();
                    p.skip_trivia();
                }
                p.builder.finish_node();
            } else {
                p.start_node(SyntaxKind::PARENTHESIZED_EXPR);
                p.bump();
                p.skip_trivia();
                expr_bp(p, Prec::MIN);
                p.skip_trivia();
                p.expect(SyntaxKind::R_PAREN);
                p.builder.finish_node();
            }
        }
        SyntaxKind::L_BRACKET => {
            // Disambiguate: ListComprehension vs PatternComprehension vs ListLiteral
            parse_bracket_expr(p);
        }
        SyntaxKind::L_BRACE if map_comprehension_follows(p) => parse_map_comprehension(p),
        SyntaxKind::L_BRACE => {
            p.start_node(SyntaxKind::MAP_LITERAL);
            p.bump();
            p.skip_trivia();
            if !p.at(SyntaxKind::R_BRACE) {
                parse_map_entry(p);
                p.skip_trivia();
                while p.eat(SyntaxKind::COMMA) {
                    p.skip_trivia();
                    parse_map_entry(p);
                    p.skip_trivia();
                }
            }
            p.expect(SyntaxKind::R_BRACE);
            p.builder.finish_node();
        }
        SyntaxKind::DOLLAR => parse_parameter(p),
        SyntaxKind::KW_CASE => {
            parse_case_expr(p);
        }
        SyntaxKind::KW_ALL
        | SyntaxKind::KW_ANY
        | SyntaxKind::KW_NONE
        | SyntaxKind::KW_SINGLE
        | SyntaxKind::KW_FILTER
        | SyntaxKind::KW_EXTRACT => {
            if p.peek_next_non_trivia() == Some(SyntaxKind::L_PAREN) {
                let is_quantifier = matches!(
                    p.current_kind(),
                    SyntaxKind::KW_ALL
                        | SyntaxKind::KW_ANY
                        | SyntaxKind::KW_NONE
                        | SyntaxKind::KW_SINGLE
                );
                if !is_quantifier {
                    // Still parsed below, so the tree keeps the whole call.
                    p.error_here_with_help(
                        &[Expected::Category(Cow::Borrowed("expression"))],
                        "`filter(…)` and `extract(…)` were removed in Neo4j 5; use a list \
                         comprehension, `[x IN list WHERE predicate | projection]`",
                    );
                }
                p.start_node(SyntaxKind::FUNCTION_INVOCATION);
                p.start_node(SyntaxKind::FUNCTION_NAME);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
                p.skip_trivia();
                p.bump();
                p.skip_trivia();
                if is_quantifier {
                    // ALL/ANY/NONE/SINGLE(variable IN list [WHERE predicate])
                    parse_filter_expression(p);
                } else {
                    parse_filter_like_expr(p);
                }
                p.skip_trivia();
                p.expect(SyntaxKind::R_PAREN);
                p.builder.finish_node();
            } else {
                p.start_node(SyntaxKind::VARIABLE);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
            }
        }
        SyntaxKind::KW_REDUCE => {
            if p.peek_next_non_trivia() == Some(SyntaxKind::L_PAREN) {
                p.start_node(SyntaxKind::FUNCTION_INVOCATION);
                p.start_node(SyntaxKind::FUNCTION_NAME);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
                p.skip_trivia();
                p.bump();
                p.skip_trivia();
                parse_reduce_expr(p);
                p.skip_trivia();
                p.expect(SyntaxKind::R_PAREN);
                p.builder.finish_node();
            } else {
                p.start_node(SyntaxKind::VARIABLE);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
            }
        }
        SyntaxKind::KW_EXISTS => {
            if p.peek_next_non_trivia() == Some(SyntaxKind::L_BRACE) {
                p.start_node(SyntaxKind::EXISTS_SUBQUERY);
                p.bump(); // EXISTS
                p.skip_trivia();
                p.bump(); // {
                p.skip_trivia();
                parse_pattern_or_subquery_body(p);
                p.expect(SyntaxKind::R_BRACE);
                p.builder.finish_node();
            } else if p.peek_next_non_trivia() == Some(SyntaxKind::L_PAREN) {
                // EXISTS(...) - could be EXISTS(pattern) or exists(property)
                if exists_call_wraps_pattern(p) {
                    // Parse as EXISTS_SUBQUERY with a pattern
                    p.start_node(SyntaxKind::EXISTS_SUBQUERY);
                    p.bump(); // EXISTS
                    p.skip_trivia();
                    p.bump(); // L_PAREN
                    p.skip_trivia();
                    parse_node_pattern_for_atom(p);
                    p.skip_trivia();
                    while is_relationship_chain_start(p) {
                        p.start_node(SyntaxKind::PATTERN_ELEMENT_CHAIN);
                        parse_relationship_pattern(p);
                        p.skip_trivia();
                        parse_node_pattern_for_atom(p);
                        p.builder.finish_node();
                        p.skip_trivia();
                    }
                    p.skip_trivia();
                    parse_optional_where(p);
                    p.expect(SyntaxKind::R_PAREN);
                    p.builder.finish_node();
                } else {
                    // Regular function call: exists(property)
                    p.start_node(SyntaxKind::FUNCTION_INVOCATION);
                    p.start_node(SyntaxKind::FUNCTION_NAME);
                    p.start_node(SyntaxKind::SYMBOLIC_NAME);
                    p.bump();
                    p.builder.finish_node();
                    p.builder.finish_node();
                    p.skip_trivia();
                    p.bump(); // L_PAREN
                    p.skip_trivia();
                    if !p.at(SyntaxKind::R_PAREN) {
                        expr_bp(p, Prec::MIN);
                        p.skip_trivia();
                    }
                    p.expect(SyntaxKind::R_PAREN);
                    p.builder.finish_node();
                }
            } else {
                p.start_node(SyntaxKind::VARIABLE);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
            }
        }
        // Every keyword with a meaning of its own in expression position has
        // been handled above, so any other non-reserved keyword here is a name:
        // `WITH collect(row) AS rows UNWIND rows AS node RETURN node`.
        _ if is_keyword_as_name(p) && p.peek_next_non_trivia() == Some(SyntaxKind::L_BRACE) => {
            // A keyword used as the variable of a map projection: `node{.*}`.
            parse_map_projection(p);
        }
        _ if is_keyword_as_name(p) => {
            p.start_node(SyntaxKind::VARIABLE);
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            p.builder.finish_node();
        }
        _ => {
            if p.current_len() > 0 {
                let start = p.byte_pos;
                let end = start + p.current_len;
                if let Some(text) = p.input.get(start..end) {
                    if text.starts_with('\'') || text.starts_with('"') {
                        // The lexer runs a string without its closing quote to
                        // the end of input, so point at the opening quote only.
                        p.error_at(
                            Span::new(start, start + 1),
                            &[Expected::Category(Cow::Borrowed(
                                "closing quote for unterminated string",
                            ))],
                            Vec::new(),
                        );
                    } else {
                        p.error_here(&[Expected::Category(Cow::Borrowed("expression"))]);
                    }
                } else {
                    p.error_here(&[Expected::Category(Cow::Borrowed("expression"))]);
                }
            } else {
                p.error_here(&[Expected::Category(Cow::Borrowed("expression"))]);
            }
            p.start_node(SyntaxKind::ERROR);
            if p.current_len() > 0 {
                p.bump();
            }
            p.builder.finish_node();
        }
    }
}

/// `$name`, `$0`, `$0name` or `` $`odd name` ``, in a `PARAMETER` node. A
/// `$` alone is reported as a missing parameter name, and so is a number literal
/// after it (`$1e5`, `$0x1F`).
fn parse_parameter(p: &mut Parser) {
    p.start_node(SyntaxKind::PARAMETER);
    p.bump(); // DOLLAR
    p.skip_trivia();
    if p.at(SyntaxKind::IDENT)
        || p.at(SyntaxKind::ESCAPED_IDENT)
        || (p.at(SyntaxKind::INTEGER) && !p.at_hex_integer())
        || is_keyword_as_name(p)
    {
        p.bump();
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("parameter name"))]);
    }
    p.builder.finish_node();
}

/// One element of a map projection (Neo4j's `mapProjectionElement`):
/// `key: expr`, `.key`, `variable` or `.*`. Anything else is reported, and
/// its tokens up to the next `,` or `}` are skipped.
fn parse_map_projection_item(p: &mut Parser) {
    if p.at(SyntaxKind::DOT) {
        p.start_node(SyntaxKind::MAP_PROJECTION_ITEM);
        p.bump();
        if p.at(SyntaxKind::STAR) {
            p.bump();
        } else if at_name(p) {
            p.start_node(SyntaxKind::PROPERTY_KEY_NAME);
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            p.builder.finish_node();
        } else {
            p.error_here(&[
                Expected::Category(Cow::Borrowed("property key")),
                Expected::Symbol(Cow::Borrowed("*")),
            ]);
        }
        p.builder.finish_node();
    } else if at_name(p) {
        // Peek ahead to determine what this identifier starts:
        // - key: expr → labeled expression
        // - key( or key. → expression (function call / property lookup)
        // - key → bare property name shorthand
        let next = {
            let mut lx = p.lexer.clone();
            loop {
                match lx.advance() {
                    Some(t) if t.kind == SyntaxKind::WHITESPACE => continue,
                    other => break other,
                }
            }
        };
        match next {
            Some(t) if t.kind == SyntaxKind::COLON => {
                // key: expr
                p.start_node(SyntaxKind::MAP_PROJECTION_ITEM);
                p.start_node(SyntaxKind::PROPERTY_KEY_NAME);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
                p.skip_trivia();
                p.bump(); // COLON
                p.skip_trivia();
                expr_bp(p, Prec::MIN);
                p.builder.finish_node();
            }
            Some(t) if t.kind == SyntaxKind::L_PAREN || t.kind == SyntaxKind::DOT => {
                // `p {id(p)}`, `p {a.b}`: an expression needs a key.
                report_bad_map_projection_item(p);
            }
            _ => {
                // bare PropertyKeyName shorthand
                p.start_node(SyntaxKind::MAP_PROJECTION_ITEM);
                p.start_node(SyntaxKind::PROPERTY_KEY_NAME);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
                p.builder.finish_node();
            }
        }
    } else {
        report_bad_map_projection_item(p);
    }
}

/// Reports a map projection element that is not one of the four forms, and
/// skips its tokens up to the next `,` or `}`.
fn report_bad_map_projection_item(p: &mut Parser) {
    p.error_here(&[
        Expected::Symbol(Cow::Borrowed(".")),
        Expected::Category(Cow::Borrowed("property key")),
        Expected::Category(Cow::Borrowed("variable")),
    ]);
    skip_stray_tokens(p, |p| p.at(SyntaxKind::COMMA));
}

/// Determine if we're looking at a RelationshipsPattern starting from `(`.
/// Heuristic: after (, we expect optional var, optional :Label, optional {props}, )
/// and then - or < for a chain. If there's no chain after ), it's just a parenthesized expr.
/// Whether the `(` at the current position starts a relationship pattern such
/// as `(a)-->(b)` rather than a parenthesised expression.
fn looks_like_relationships_pattern(p: &Parser) -> bool {
    // `p` is at `(`; the cloned lexer yields the tokens after it.
    relationship_pattern_follows(p, &p.lexer)
}

/// Whether `exists` at the current position is followed by `(` and a
/// relationship pattern, as in `exists((n)-->())`.
fn exists_call_wraps_pattern(p: &Parser) -> bool {
    let mut lx = p.lexer.clone();
    for expected in [SyntaxKind::L_PAREN, SyntaxKind::L_PAREN] {
        let kind = loop {
            match lx.advance() {
                Some(tok) if matches!(tok.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) => {}
                other => break other.map(|t| t.kind),
            }
        };
        if kind != Some(expected) {
            return false;
        }
    }
    relationship_pattern_follows(p, &lx)
}

/// How many nesting levels a subquery body counts as (see `MAX_NESTING`):
/// building its clauses takes several times the stack of an expression level.
const SUBQUERY_WEIGHT: usize = 8;

/// How many nesting levels a label-expression level counts as (see
/// `MAX_NESTING`); label expressions are built and lowered by recursion
/// outside the expression depth limit.
const LABEL_WEIGHT: usize = 4;

/// Given a lexer positioned just after a `(`, decides whether a relationship
/// follows its matching `)` (node patterns may contain nested parentheses,
/// e.g. in a property map).
fn relationship_pattern_follows(p: &Parser, lx: &crate::parser::lexer::Lexer<'_>) -> bool {
    p.relationship_pattern_follows_at(lx.position())
}

/// For every `(` in `input`, keyed by the byte offset just after it, whether
/// a relationship follows its matching `)`. One pass with a stack instead of
/// a scan to the matching `)` per `(`, which is quadratic when they nest.
pub(crate) fn relationship_pattern_table(input: &str) -> std::collections::HashMap<usize, bool> {
    let mut lexer = crate::parser::lexer::Lexer::new(input);
    // Significant tokens as (kind, end offset).
    let mut tokens = Vec::new();
    while let Some(tok) = lexer.advance() {
        if !matches!(tok.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) {
            tokens.push((tok.kind, lexer.position()));
        }
    }
    let mut table = std::collections::HashMap::new();
    let mut open = Vec::new();
    for (i, &(kind, end)) in tokens.iter().enumerate() {
        match kind {
            SyntaxKind::L_PAREN => {
                open.push(end);
                table.insert(end, false);
            }
            SyntaxKind::R_PAREN => {
                if let Some(after_open) = open.pop() {
                    let kind_at = |k: usize| tokens.get(i + k).map(|&(kind, _)| kind);
                    table.insert(
                        after_open,
                        relationship_follows([kind_at(1), kind_at(2), kind_at(3)]),
                    );
                }
            }
            _ => {}
        }
    }
    table
}

/// Whether the three significant tokens after a node pattern's `)` start a
/// relationship.
fn relationship_follows(ahead: [Option<SyntaxKind>; 3]) -> bool {
    use SyntaxKind::{ARROW_LEFT, ARROW_RIGHT, DASH, GT, L_BRACKET, L_PAREN, LT, MINUS};
    // ASCII arrows are lexed as separate `<`, `-`, `>` tokens, so `(a) - 1`
    // and `(a) < -1` share prefixes with `(a)-->(b)` and `(a)<-[r]-(b)`. A
    // relationship continues with `[`, a second dash, or an arrowhead.
    let dash = |k: Option<SyntaxKind>| matches!(k, Some(MINUS | DASH));
    match ahead {
        [Some(ARROW_LEFT), ..] => true,
        [Some(LT), d, Some(L_BRACKET)] if dash(d) => true,
        [Some(LT), d1, d2] if dash(d1) && dash(d2) => true,
        [d, Some(L_BRACKET | GT | ARROW_RIGHT), _] if dash(d) => true,
        [d1, d2, Some(L_PAREN | GT | ARROW_RIGHT)] if dash(d1) && dash(d2) => true,
        _ => false,
    }
}

/// Parses `$param` as the PROPERTIES of a node or relationship pattern.
fn parse_parameter_properties(p: &mut Parser) {
    p.start_node(SyntaxKind::PROPERTIES);
    parse_atom(p);
    p.builder.finish_node();
    p.skip_trivia();
}

fn parse_node_pattern_for_atom(p: &mut Parser) {
    // Parse ( optional var :Label* {props}? )
    p.start_node(SyntaxKind::NODE_PATTERN);
    p.bump(); // (
    p.skip_trivia();
    if at_pattern_variable(p) {
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
    }
    parse_node_pattern_labels(p);
    if p.at(SyntaxKind::L_BRACE) {
        p.start_node(SyntaxKind::PROPERTIES);
        p.start_node(SyntaxKind::MAP_LITERAL);
        p.bump();
        p.skip_trivia();
        if !p.at(SyntaxKind::R_BRACE) {
            parse_map_entry(p);
            p.skip_trivia();
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                parse_map_entry(p);
                p.skip_trivia();
            }
        }
        p.expect(SyntaxKind::R_BRACE);
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
    } else if p.at(SyntaxKind::DOLLAR) {
        // `(n $props)`: a parameter supplying the property map.
        parse_parameter_properties(p);
    }
    parse_optional_where(p);
    p.expect(SyntaxKind::R_PAREN);
    p.builder.finish_node();
}

/// Disambiguate [ ... ] as ListComprehension, PatternComprehension, or ListLiteral.
fn parse_bracket_expr(p: &mut Parser) {
    let checkpoint = p.checkpoint();
    // Peek inside to disambiguate. The parser has already consumed L_BRACKET,
    // so the cloned lexer is positioned after it.
    let mut lx = p.lexer.clone();
    // Skip whitespace to get first meaningful token
    let first = loop {
        match lx.advance() {
            Some(tok) if tok.kind == SyntaxKind::WHITESPACE => continue,
            other => break other,
        }
    };
    let mut is_list_comprehension = false;
    let mut is_pattern_comprehension = false;

    let next_significant = |lx: &mut crate::parser::lexer::Lexer<'_>| loop {
        match lx.advance() {
            Some(t) if matches!(t.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) => {}
            other => break other.map(|t| t.kind),
        }
    };
    if let Some(tok) = first {
        if tok.kind == SyntaxKind::IDENT
            || tok.kind == SyntaxKind::ESCAPED_IDENT
            || keyword_can_be_name(tok.kind)
        {
            match next_significant(&mut lx) {
                Some(SyntaxKind::KW_IN) => is_list_comprehension = true,
                // `[p = (a)-->(b) | …]`; `[x = 1]` is a list holding a
                // comparison, so a relationship pattern must follow.
                Some(SyntaxKind::EQ) => {
                    is_pattern_comprehension = next_significant(&mut lx)
                        == Some(SyntaxKind::L_PAREN)
                        && relationship_pattern_follows(p, &lx);
                }
                _ => {}
            }
        } else if tok.kind == SyntaxKind::L_PAREN {
            // `[(a)-->(b) | …]` rather than a list starting with a
            // parenthesised expression such as `[(1 + 2) * 3]`.
            is_pattern_comprehension = relationship_pattern_follows(p, &lx);
        }
    }

    if is_pattern_comprehension {
        p.start_node_at(checkpoint, SyntaxKind::PATTERN_COMPREHENSION);
        p.bump(); // [
        p.skip_trivia();
        // Optional variable =
        if at_name(p) {
            let next = p.peek_next_non_trivia();
            if next == Some(SyntaxKind::EQ) {
                p.start_node(SyntaxKind::VARIABLE);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
                p.skip_trivia();
                p.bump(); // =
                p.skip_trivia();
            }
        }
        // RelationshipsPattern
        parse_relationships_pattern_body(p);
        p.skip_trivia();
        // Optional WHERE
        parse_optional_where(p);
        p.expect(SyntaxKind::PIPE);
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        p.expect(SyntaxKind::R_BRACKET);
        p.builder.finish_node();
    } else if is_list_comprehension {
        p.start_node_at(checkpoint, SyntaxKind::LIST_COMPREHENSION);
        p.bump(); // [
        p.skip_trivia();
        // FilterExpression: IdInColl (WHERE)?
        parse_filter_expression(p);
        p.skip_trivia();
        // Optional | body
        if p.at(SyntaxKind::PIPE) {
            p.bump();
            p.skip_trivia();
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
        }
        p.expect(SyntaxKind::R_BRACKET);
        p.builder.finish_node();
    } else {
        // Plain ListLiteral
        p.start_node_at(checkpoint, SyntaxKind::LIST_LITERAL);
        p.bump(); // [
        p.skip_trivia();
        if !p.at(SyntaxKind::R_BRACKET) {
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                expr_bp(p, Prec::MIN);
                p.skip_trivia();
            }
        }
        p.expect(SyntaxKind::R_BRACKET);
        p.builder.finish_node();
    }
}

/// Whether the `{` at the current position starts a map comprehension
/// rather than a map literal.
///
/// `{x IN …` is always the list form, because a map literal needs `key:`.
/// `{k: v IN …` is the map form only when a `|` at depth 0 follows, and a
/// `:` at depth 0 follows that `|`. Otherwise it is a map literal whose value
/// is `v IN …`, such as `{k: v IN xs}` or `{k: v IN xs AND n:A|B}`.
fn map_comprehension_follows(p: &Parser) -> bool {
    let mut lx = p.lexer.clone();
    let mut next = || loop {
        match lx.advance() {
            Some(t) if matches!(t.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) => {}
            other => break other.map(|t| t.kind),
        }
    };
    let is_name =
        |kind: Option<SyntaxKind>| kind.is_some_and(|k| is_name_token(k) || keyword_can_be_name(k));
    if !is_name(next()) {
        return false;
    }

    match next() {
        Some(SyntaxKind::KW_IN) => true,
        Some(SyntaxKind::COLON) => {
            is_name(next())
                && next() == Some(SyntaxKind::KW_IN)
                && p.map_comprehension_table()
                    .pipe_then_colon
                    .contains(&p.byte_pos)
        }
        _ => false,
    }
}

/// The answers of the map comprehension lookaheads for every `{` and `|` in
/// the input, from one pass with a stack. Scanning ahead from each `{` or `|`
/// instead is quadratic when they nest or repeat (`{k: v IN {k: v IN …`).
#[derive(Default)]
pub(crate) struct MapComprehensionTable {
    /// The offsets of the `{`s whose braces hold a `|` and then a `:`, both
    /// at the braces' own depth, before any `,` at that depth.
    pub(crate) pipe_then_colon: std::collections::HashSet<usize>,
    /// For each `|`, keyed by its offset: the offset of the first `:` after it
    /// at the same depth, before the enclosing brackets close.
    pub(crate) colon_after_pipe: std::collections::HashMap<usize, usize>,
}

/// Builds the [`MapComprehensionTable`] of `input`.
pub(crate) fn map_comprehension_table(input: &str) -> MapComprehensionTable {
    /// The scan state of one open bracket (or of the top level).
    #[derive(Default)]
    struct Frame {
        /// The offset of the `{`, or `None` for other brackets.
        brace: Option<usize>,
        /// Whether a `|` was seen at this depth before any `,`.
        seen_pipe: bool,
        /// Whether a `,` or the `:` after a `|` ended the brace's search.
        done: bool,
        /// The offsets of the `|`s at this depth still waiting for a `:`.
        pipes: Vec<usize>,
    }

    let mut table = MapComprehensionTable::default();
    let mut lexer = crate::parser::lexer::Lexer::new(input);
    let mut frames = vec![Frame::default()];
    while let Some(tok) = lexer.advance() {
        let start = lexer.position() - tok.text_len;
        match tok.kind {
            SyntaxKind::L_PAREN | SyntaxKind::L_BRACKET | SyntaxKind::L_BRACE => {
                frames.push(Frame {
                    brace: (tok.kind == SyntaxKind::L_BRACE).then_some(start),
                    ..Frame::default()
                });
            }
            SyntaxKind::R_PAREN | SyntaxKind::R_BRACKET | SyntaxKind::R_BRACE => {
                if frames.len() > 1 {
                    frames.pop();
                } else {
                    frames[0].pipes.clear();
                }
            }
            kind => {
                let frame = frames.last_mut().expect("the top level frame stays");
                match kind {
                    SyntaxKind::COMMA => frame.done = true,
                    SyntaxKind::PIPE => {
                        frame.seen_pipe = true;
                        frame.pipes.push(start);
                    }
                    SyntaxKind::COLON => {
                        if let Some(brace) = frame.brace.filter(|_| frame.seen_pipe && !frame.done)
                        {
                            table.pipe_then_colon.insert(brace);
                            frame.done = true;
                        }
                        for pipe in frame.pipes.drain(..) {
                            table.colon_after_pipe.insert(pipe, start);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    table
}

/// A map projection `var { ... }` whose base variable is the current token
/// and whose `{` follows it.
fn parse_map_projection(p: &mut Parser) {
    p.start_node(SyntaxKind::MAP_PROJECTION);
    // Parse base variable inside MAP_PROJECTION
    p.start_node(SyntaxKind::VARIABLE);
    p.start_node(SyntaxKind::SYMBOLIC_NAME);
    p.bump();
    p.builder.finish_node();
    p.builder.finish_node();
    p.skip_trivia();
    p.bump(); // {
    p.skip_trivia();
    if !p.at(SyntaxKind::R_BRACE) {
        parse_map_projection_item(p);
        p.skip_trivia();
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            parse_map_projection_item(p);
            p.skip_trivia();
        }
    }
    p.expect(SyntaxKind::R_BRACE);
    p.builder.finish_node();
}

/// Whether `kind` is an identifier token, plain or quoted.
fn is_name_token(kind: SyntaxKind) -> bool {
    matches!(kind, SyntaxKind::IDENT | SyntaxKind::ESCAPED_IDENT)
}

/// Cypher 25's map comprehension, in its list form
/// `{x IN list [WHERE pred] | key: value}` or its map form
/// `{k: v IN map [WHERE pred] | key: value}`.
///
/// The key is an additive-level expression (Neo4j's `expression6`). The `:`
/// after it is recorded in [`Parser::key_colon`], so that `x.name: x.age`
/// does not parse as the label check `x.name:x`.
fn parse_map_comprehension(p: &mut Parser) {
    p.start_node(SyntaxKind::MAP_COMPREHENSION);
    p.bump(); // {
    p.skip_trivia();
    if p.peek_next_non_trivia() == Some(SyntaxKind::COLON) {
        parse_plain_variable(p);
        p.skip_trivia();
        p.bump(); // :
        p.skip_trivia();
    }

    parse_filter_expression(p);
    p.skip_trivia();
    let key_colon = p
        .at(SyntaxKind::PIPE)
        .then(|| {
            p.map_comprehension_table()
                .colon_after_pipe
                .get(&p.byte_pos)
                .copied()
        })
        .flatten();
    p.expect(SyntaxKind::PIPE);
    p.skip_trivia();
    let outer = std::mem::replace(&mut p.key_colon, key_colon);
    expr_bp(p, Prec::ADD_SUB);
    p.key_colon = outer;
    p.skip_trivia();
    p.expect(SyntaxKind::COLON);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    p.expect(SyntaxKind::R_BRACE);
    p.builder.finish_node();
}

/// A `VARIABLE` node holding the name at the current position.
fn parse_plain_variable(p: &mut Parser) {
    p.start_node(SyntaxKind::VARIABLE);
    p.start_node(SyntaxKind::SYMBOLIC_NAME);
    p.bump();
    p.builder.finish_node();
    p.builder.finish_node();
}

fn parse_relationships_pattern_body(p: &mut Parser) {
    // Parse: NodePattern (PatternElementChain)+
    parse_node_pattern_for_atom(p);
    p.skip_trivia();
    while is_relationship_chain_start(p) {
        p.start_node(SyntaxKind::PATTERN_ELEMENT_CHAIN);
        parse_relationship_pattern(p);
        p.skip_trivia();
        parse_node_pattern_for_atom(p);
        p.builder.finish_node();
        p.skip_trivia();
    }
}

fn parse_filter_expression(p: &mut Parser) {
    // IdInColl (WHERE)?
    p.start_node(SyntaxKind::FILTER_EXPRESSION);
    // Variable
    p.start_node(SyntaxKind::ID_IN_COLL);
    p.start_node(SyntaxKind::VARIABLE);
    p.start_node(SyntaxKind::SYMBOLIC_NAME);
    if at_name(p) {
        p.bump();
    }
    p.builder.finish_node();
    p.builder.finish_node();
    p.skip_trivia();
    // IN
    p.expect(SyntaxKind::KW_IN);
    p.skip_trivia();
    // Expression (collection)
    expr_bp(p, Prec::MIN);
    p.builder.finish_node(); // ID_IN_COLL
    p.skip_trivia();
    // Optional WHERE
    if p.at(SyntaxKind::KW_WHERE) {
        // WHERE is a child of FILTER_EXPRESSION, sibling of ID_IN_COLL
        p.start_node(SyntaxKind::WHERE_CLAUSE);
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
    }
    p.builder.finish_node(); // FILTER_EXPRESSION
}

fn parse_filter_like_expr(p: &mut Parser) {
    // Parse the inner expression for ALL/ANY/NONE/SINGLE/FILTER/EXTRACT(...)
    // These use: variable IN expression (WHERE predicate)? , expression
    // variable IN expression (WHERE predicate)? | expression
    // variable IN expression
    if at_name(p) {
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
    }
    if p.at(SyntaxKind::KW_IN) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    if p.at(SyntaxKind::KW_WHERE) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    // Optional , or | separator followed by another expression
    if p.at(SyntaxKind::COMMA) || p.at(SyntaxKind::PIPE) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
}

fn parse_reduce_expr(p: &mut Parser) {
    // reduce(accumulator = initial, variable IN list | expression)
    //
    // Produces, inside the FUNCTION_INVOCATION:
    //   REDUCE_ACCUMULATOR { VARIABLE, EQ, <initial> }
    //   COMMA
    //   ID_IN_COLL { VARIABLE, KW_IN, <list> }
    //   PIPE
    //   <expression>
    p.start_node(SyntaxKind::REDUCE_ACCUMULATOR);
    parse_required_variable(p);
    p.skip_trivia();
    p.expect(SyntaxKind::EQ);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.builder.finish_node();
    p.skip_trivia();
    p.expect(SyntaxKind::COMMA);
    p.skip_trivia();
    p.start_node(SyntaxKind::ID_IN_COLL);
    parse_required_variable(p);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_IN);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.builder.finish_node();
    p.skip_trivia();
    p.expect(SyntaxKind::PIPE);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
}

/// Whether `allReduce(acc = …` (Cypher 25) starts here. Otherwise
/// `allReduce(…)` is an ordinary call, which analysis reports.
fn at_all_reduce(p: &Parser) -> bool {
    p.at_bare_word("allReduce")
        && nth_significant_kind(p, 1) == Some(SyntaxKind::L_PAREN)
        && nth_significant_kind(p, 3) == Some(SyntaxKind::EQ)
}

/// `allReduce(acc = init, x IN list | step, predicate)` (Cypher 25): the
/// `reduce` layout inside a `FUNCTION_INVOCATION`, then `COMMA` and the
/// predicate.
fn parse_all_reduce(p: &mut Parser) {
    p.start_node(SyntaxKind::FUNCTION_INVOCATION);
    p.start_node(SyntaxKind::FUNCTION_NAME);
    p.start_node(SyntaxKind::SYMBOLIC_NAME);
    p.bump();
    p.builder.finish_node();
    p.builder.finish_node();
    p.skip_trivia();
    p.bump(); // (
    p.skip_trivia();
    parse_reduce_expr(p);
    p.expect(SyntaxKind::COMMA);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    p.expect(SyntaxKind::R_PAREN);
    p.builder.finish_node();
}

/// One `key: value` entry of a map literal. `.key` and `.*` belong to map
/// projections only (`n {.key}`), so here they are a missing key.
fn parse_map_entry(p: &mut Parser) {
    p.start_node(SyntaxKind::MAP_ENTRY);
    // Property keys may be any name, including the reserved literals
    // `null`, `true` and `false` (`{null: 'Mats'}`).
    let at_key = p.at(SyntaxKind::IDENT)
        || p.at(SyntaxKind::ESCAPED_IDENT)
        || is_keyword_as_name(p)
        || p.at(SyntaxKind::NULL_KW)
        || p.at(SyntaxKind::TRUE_KW)
        || p.at(SyntaxKind::FALSE_KW);
    if !at_key {
        p.error_here(&[Expected::Category(Cow::Borrowed("property key"))]);
        skip_stray_tokens(p, |p| p.at(SyntaxKind::COMMA));
    } else {
        p.start_node(SyntaxKind::PROPERTY_KEY_NAME);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
        if p.eat(SyntaxKind::COLON) {
            p.skip_trivia();
            expr_bp(p, Prec::MIN);
        } else if p.at(SyntaxKind::R_BRACE) {
            // `{name}` alone: the parameter syntax that Neo4j 4 removed.
            p.error_here_with_help(
                &[Expected::Symbol(Cow::Borrowed(":"))],
                "parameters are written `$name`; the `{name}` form was removed in Neo4j 4",
            );
        } else {
            p.error_here(&[Expected::Symbol(Cow::Borrowed(":"))]);
        }
    }
    p.builder.finish_node();
}

/// Whether a `WHEN` operand of a simple `CASE` starts with an operator that
/// tests the `CASE` operand: a comparison, `=~`, `STARTS WITH`, `ENDS WITH`,
/// `CONTAINS`, `IN`, an `IS …` predicate or `::`. `IN` followed by `THEN` or
/// `,` is a variable named `in`.
fn at_extended_when(p: &Parser) -> bool {
    match p.current_kind() {
        SyntaxKind::EQ
        | SyntaxKind::NE
        | SyntaxKind::LT
        | SyntaxKind::GT
        | SyntaxKind::LE
        | SyntaxKind::GE
        | SyntaxKind::TILDE_EQ
        | SyntaxKind::KW_IS
        | SyntaxKind::KW_STARTS
        | SyntaxKind::KW_ENDS
        | SyntaxKind::KW_CONTAINS => true,
        SyntaxKind::KW_IN => !matches!(
            next_significant_kind(p),
            Some(SyntaxKind::KW_THEN | SyntaxKind::COMMA)
        ),
        SyntaxKind::COLON => at_double_colon(p),
        _ => false,
    }
}

/// The kind of the next token that is neither whitespace nor a comment.
fn next_significant_kind(p: &Parser) -> Option<SyntaxKind> {
    let mut lx = p.lexer.clone();
    loop {
        match lx.advance() {
            Some(tok) if matches!(tok.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) => {}
            Some(tok) => return Some(tok.kind),
            None => return None,
        }
    }
}

/// Whether the current `:` and the next token form `::`. Neo4j lexes `::` as
/// one token, so nothing may stand between the colons.
fn at_double_colon(p: &Parser) -> bool {
    p.at(SyntaxKind::COLON)
        && p.lexer
            .clone()
            .advance()
            .is_some_and(|tok| tok.kind == SyntaxKind::COLON)
}

fn parse_case_expr(p: &mut Parser) {
    p.start_node(SyntaxKind::CASE_EXPR);
    p.bump();
    p.skip_trivia();
    let simple = !p.at(SyntaxKind::KW_WHEN);
    if simple {
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    while p.at(SyntaxKind::KW_WHEN) {
        p.start_node(SyntaxKind::CASE_ALTERNATIVE);
        p.bump();
        p.skip_trivia();
        if simple {
            // `WHEN a, > b, IS NULL THEN …` (Neo4j's `extendedCaseAlternative`).
            loop {
                if at_extended_when(p) {
                    p.start_node(SyntaxKind::CASE_OPERAND);
                    p.builder.finish_node();
                    parse_expr_postfix(p, Prec::COMPARISON, Prec::POSTFIX);
                } else {
                    expr_bp(p, Prec::MIN);
                }
                p.skip_trivia();
                if !p.eat(SyntaxKind::COMMA) {
                    break;
                }
                p.skip_trivia();
            }
        } else {
            expr_bp(p, Prec::MIN);
        }
        p.skip_trivia();
        p.expect(SyntaxKind::KW_THEN);
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
    }
    if p.eat(SyntaxKind::KW_ELSE) {
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    p.expect(SyntaxKind::KW_END);
    p.builder.finish_node();
}

pub fn parse_clause(p: &mut Parser) {
    p.skip_trivia();
    match p.current_kind() {
        SyntaxKind::KW_OPTIONAL if nth_significant_kind(p, 1) == Some(SyntaxKind::KW_CALL) => {
            parse_call_clause(p)
        }
        SyntaxKind::KW_MATCH | SyntaxKind::KW_OPTIONAL => parse_match_clause(p),
        SyntaxKind::KW_RETURN => parse_return_clause(p),
        SyntaxKind::KW_FILTER => parse_filter_clause(p),
        SyntaxKind::KW_FOR if at_for_clause(p) => parse_for_clause(p),
        SyntaxKind::IDENT if at_let_clause(p) => parse_let_clause(p),
        SyntaxKind::IDENT if p.at_bare_word("INSERT") => parse_create_pattern(p),
        SyntaxKind::IDENT if p.at_bare_word("NODETACH") => parse_delete_clause(p),
        SyntaxKind::KW_ORDER | SyntaxKind::KW_SKIP | SyntaxKind::KW_LIMIT => {
            parse_order_skip_limit_clause(p)
        }
        SyntaxKind::IDENT if p.at_bare_word("OFFSET") => parse_order_skip_limit_clause(p),
        SyntaxKind::KW_WITH => parse_with_clause(p),
        SyntaxKind::KW_UNWIND => parse_unwind_clause(p),
        SyntaxKind::KW_CREATE => parse_create_clause(p),
        SyntaxKind::KW_MERGE => parse_merge_clause(p),
        SyntaxKind::KW_DELETE | SyntaxKind::KW_DETACH => parse_delete_clause(p),
        SyntaxKind::KW_SET => parse_set_clause(p),
        SyntaxKind::KW_REMOVE => parse_remove_clause(p),
        SyntaxKind::KW_FOREACH => parse_foreach_clause(p),
        SyntaxKind::KW_CALL => parse_call_clause(p),
        SyntaxKind::KW_DROP => parse_drop_clause(p),
        SyntaxKind::KW_SHOW => parse_show_clause(p),
        SyntaxKind::IDENT if at_terminate_clause(p) => parse_terminate_clause(p),
        SyntaxKind::KW_USE => parse_use_clause(p),
        SyntaxKind::KW_LOAD => parse_load_csv_clause(p),
        SyntaxKind::KW_FINISH => parse_finish_clause(p),
        SyntaxKind::AT => parse_annotation(p),
        _ => {}
    }
}

/// A query annotation, `@Name([argument, …])` (Neo4j 2026.12), in an
/// `ANNOTATION` node. An argument is a value or `name: value`; the AST
/// builder checks that the values are literals. A clause must follow.
fn parse_annotation(p: &mut Parser) {
    p.start_node(SyntaxKind::ANNOTATION);
    p.bump(); // @
    p.skip_trivia();
    parse_annotation_name(p);
    p.skip_trivia();
    p.expect(SyntaxKind::L_PAREN);
    p.skip_trivia();
    if !p.at(SyntaxKind::R_PAREN) {
        parse_annotation_argument(p);
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            parse_annotation_argument(p);
        }
    }
    p.expect(SyntaxKind::R_PAREN);
    p.builder.finish_node();
    p.skip_trivia();
    if !p.is_clause_start() {
        p.error_here(&[Expected::Category(Cow::Borrowed(
            "clause after an annotation",
        ))]);
    }
}

/// The name of an annotation or of one of its arguments, as a
/// `SYMBOLIC_NAME` node; keywords are names too.
fn parse_annotation_name(p: &mut Parser) {
    if at_name(p) {
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("annotation name"))]);
    }
}

/// One argument of a query annotation, `[name:] value`, in an
/// `ANNOTATION_ARGUMENT` node.
fn parse_annotation_argument(p: &mut Parser) {
    p.start_node(SyntaxKind::ANNOTATION_ARGUMENT);
    if at_name(p) && p.peek_next_non_trivia() == Some(SyntaxKind::COLON) {
        parse_annotation_name(p);
        p.skip_trivia();
        p.bump(); // :
        p.skip_trivia();
    }
    expr_bp(p, Prec::MIN);
    p.builder.finish_node();
    p.skip_trivia();
}

fn parse_match_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::MATCH_CLAUSE);
    p.eat(SyntaxKind::KW_OPTIONAL);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_MATCH);
    p.skip_trivia();
    parse_match_mode(p);
    parse_pattern(p, true);
    p.skip_trivia();
    while p.at_bare_word("USING") {
        parse_hint(p);
        p.skip_trivia();
    }
    // `WHERE` and `SEARCH` (Cypher 25) come in either order.
    let mut where_seen = false;
    let mut search_seen = false;
    loop {
        if !where_seen && p.at(SyntaxKind::KW_WHERE) {
            where_seen = true;
            p.start_node(SyntaxKind::WHERE_CLAUSE);
            p.bump();
            p.skip_trivia();
            expr_bp(p, Prec::MIN);
            p.builder.finish_node();
            p.skip_trivia();
        } else if !search_seen && at_search_clause(p) {
            search_seen = true;
            parse_search_clause(p);
            p.skip_trivia();
        } else {
            break;
        }
    }
    p.builder.finish_node();
}

/// Whether `SEARCH name IN (` (Cypher 25) starts here.
fn at_search_clause(p: &Parser) -> bool {
    p.at_bare_word("SEARCH")
        && nth_significant_kind(p, 2) == Some(SyntaxKind::KW_IN)
        && nth_significant_kind(p, 3) == Some(SyntaxKind::L_PAREN)
}

/// Neo4j's `searchClause`: `SEARCH x IN ((FULLTEXT | VECTOR) INDEX name FOR
/// query [WITH ANALYZER e] [WHERE p] [SKIP | OFFSET n] LIMIT m) [SCORE AS s]`.
fn parse_search_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::SEARCH_CLAUSE);
    p.bump(); // SEARCH
    p.skip_trivia();
    parse_required_variable(p);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_IN);
    p.skip_trivia();
    p.expect(SyntaxKind::L_PAREN);
    p.skip_trivia();
    if p.at(SyntaxKind::KW_FULLTEXT) || p.at_bare_word("VECTOR") {
        p.bump();
    } else {
        p.error_here(&[
            Expected::Keyword(Cow::Borrowed("FULLTEXT")),
            Expected::Keyword(Cow::Borrowed("VECTOR")),
        ]);
    }
    p.skip_trivia();
    p.expect(SyntaxKind::KW_INDEX);
    p.skip_trivia();
    if p.at(SyntaxKind::DOLLAR) {
        parse_atom(p);
    } else if at_name(p) {
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("an index name"))]);
    }
    p.skip_trivia();
    p.expect(SyntaxKind::KW_FOR);
    p.skip_trivia();
    p.start_node(SyntaxKind::SEARCH_QUERY);
    expr_bp(p, Prec::MIN);
    p.builder.finish_node();
    p.skip_trivia();
    if p.at(SyntaxKind::KW_WITH) {
        p.bump();
        p.skip_trivia();
        if p.at_bare_word("ANALYZER") {
            p.bump();
        } else {
            p.error_here(&[Expected::Keyword(Cow::Borrowed("ANALYZER"))]);
        }
        p.skip_trivia();
        p.start_node(SyntaxKind::SEARCH_ANALYZER);
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
    }
    parse_optional_where(p);
    if p.at(SyntaxKind::KW_SKIP) || p.at_bare_word("OFFSET") {
        p.start_node(SyntaxKind::SKIP_CLAUSE);
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
    }
    p.start_node(SyntaxKind::LIMIT_CLAUSE);
    p.expect(SyntaxKind::KW_LIMIT);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.builder.finish_node();
    p.skip_trivia();
    p.expect(SyntaxKind::R_PAREN);
    p.skip_trivia();
    if p.at_bare_word("SCORE") && p.peek_next_non_trivia() == Some(SyntaxKind::KW_AS) {
        p.bump(); // SCORE
        p.skip_trivia();
        p.expect(SyntaxKind::KW_AS);
        p.skip_trivia();
        parse_required_variable(p);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

/// Neo4j's `matchMode`: `REPEATABLE (ELEMENT [BINDINGS] | ELEMENTS)` or
/// `DIFFERENT (RELATIONSHIP [BINDINGS] | RELATIONSHIPS)`. The words stay
/// tokens of the `MATCH_CLAUSE`; a variable named `repeatable` or
/// `different` is not followed by them.
fn parse_match_mode(p: &mut Parser) {
    let words = peek_texts(p, 1);
    let next = words.first().map(|w| w.to_ascii_uppercase());
    let mode = (p.at_bare_word("REPEATABLE")
        && matches!(next.as_deref(), Some("ELEMENT" | "ELEMENTS")))
        || (p.at_bare_word("DIFFERENT")
            && matches!(next.as_deref(), Some("RELATIONSHIP" | "RELATIONSHIPS")));
    if !mode {
        return;
    }
    p.bump();
    p.skip_trivia();
    let singular = p.at_bare_word("ELEMENT") || p.at_bare_word("RELATIONSHIP");
    p.bump();
    p.skip_trivia();
    if singular && p.at_bare_word("BINDINGS") {
        p.bump();
        p.skip_trivia();
    }
}

/// A planner hint (Neo4j's `hint`): `USING [TEXT | RANGE | POINT | BTREE]
/// INDEX [SEEK] n:A(x, …)`, `USING JOIN ON n, …`, `USING SCAN n:A`, or
/// `USING EXPAND [ALL | INTO] FROM a TO b [VIA r] | [ALL | INTO] VIA r, …`.
fn parse_hint(p: &mut Parser) {
    p.start_node(SyntaxKind::HINT);
    p.bump(); // USING
    p.skip_trivia();
    let name = |p: &mut Parser| {
        if at_name(p) {
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
        } else {
            p.error_here(&[Expected::Category(Cow::Borrowed("a name"))]);
        }
        p.skip_trivia();
    };
    if p.at_bare_word("JOIN") {
        p.bump();
        p.skip_trivia();
        p.expect(SyntaxKind::KW_ON);
        p.skip_trivia();
        loop {
            parse_required_variable(p);
            p.skip_trivia();
            if !p.eat(SyntaxKind::COMMA) {
                break;
            }
            p.skip_trivia();
        }
    } else if p.at_bare_word("SCAN") {
        p.bump();
        p.skip_trivia();
        parse_required_variable(p);
        p.skip_trivia();
        p.expect(SyntaxKind::COLON);
        p.skip_trivia();
        name(p);
    } else if p.at_bare_word("EXPAND") {
        // Neo4j 5 has no `USING EXPAND`; Neo4j 2026 parses it but rejects
        // it, so it is read only to report it.
        p.error_here_with_help(
            &[
                Expected::Keyword(Cow::Borrowed("INDEX")),
                Expected::Keyword(Cow::Borrowed("JOIN")),
                Expected::Keyword(Cow::Borrowed("SCAN")),
            ],
            "Neo4j does not support `USING EXPAND` hints",
        );
        p.bump();
        p.skip_trivia();
        loop {
            if p.at(SyntaxKind::KW_ALL) || p.at_bare_word("INTO") {
                p.bump();
                p.skip_trivia();
            }
            if p.eat(SyntaxKind::KW_FROM) {
                p.skip_trivia();
                parse_required_variable(p);
                p.skip_trivia();
                if p.at_bare_word("TO") {
                    p.bump();
                    p.skip_trivia();
                } else {
                    p.error_here(&[Expected::Keyword(Cow::Borrowed("TO"))]);
                }
                parse_required_variable(p);
                p.skip_trivia();
            }
            if p.at_bare_word("VIA") {
                p.bump();
                p.skip_trivia();
                parse_required_variable(p);
                p.skip_trivia();
            }
            if !p.eat(SyntaxKind::COMMA) {
                break;
            }
            p.skip_trivia();
        }
    } else {
        if p.at_keyword(SyntaxKind::KW_TEXT)
            || p.at_keyword(SyntaxKind::KW_RANGE)
            || p.at_keyword(SyntaxKind::KW_POINT)
            || p.at_bare_word("BTREE")
        {
            p.start_node(SyntaxKind::INDEX_KIND);
            p.bump();
            p.builder.finish_node();
            p.skip_trivia();
        }
        p.expect(SyntaxKind::KW_INDEX);
        p.skip_trivia();
        if p.at_bare_word("SEEK") {
            p.bump();
            p.skip_trivia();
        }
        parse_required_variable(p);
        p.skip_trivia();
        p.expect(SyntaxKind::COLON);
        p.skip_trivia();
        name(p);
        p.expect(SyntaxKind::L_PAREN);
        p.skip_trivia();
        loop {
            name(p);
            if !p.eat(SyntaxKind::COMMA) {
                break;
            }
            p.skip_trivia();
        }
        p.expect(SyntaxKind::R_PAREN);
    }
    p.builder.finish_node();
}

fn parse_return_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::RETURN_CLAUSE);
    p.bump();
    parse_projection_body(p);
    p.builder.finish_node();
}

/// `ORDER BY … [SKIP …] [LIMIT …]` (also `OFFSET` for `SKIP`) as a clause of
/// its own (Neo4j's `orderBySkipLimitClause`). It means `WITH * ORDER BY …`,
/// so it is a `WITH_CLAUSE` without the `WITH` and the `*`.
fn parse_order_skip_limit_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::WITH_CLAUSE);
    // No items: `OFFSET` here is the keyword, not a variable named offset.
    p.start_node(SyntaxKind::PROJECTION_BODY);
    parse_order_skip_limit(p);
    p.builder.finish_node();
    p.builder.finish_node();
}

/// Whether the token at `next` after a projection item ends it or continues
/// its expression (`RETURN all ORDER BY …`, `RETURN all NEXT …`,
/// `RETURN all AND x`), so an `ALL` before it is a name, not the modifier.
fn ends_projection_item(next: &Parser) -> bool {
    if next.at(SyntaxKind::KW_SKIP) || next.at(SyntaxKind::KW_LIMIT) {
        return !is_whole_item(next);
    }
    ends_item_before(next)
}

/// Whether the `SKIP` or `LIMIT` at `next` is a whole projection item
/// (`RETURN ALL skip`, `count(ALL limit)`). Then the token after it ends the
/// item. Otherwise it starts the clause with its count, which can be any
/// expression (`RETURN all LIMIT toInteger(1)`), as in Neo4j.
fn is_whole_item(next: &Parser) -> bool {
    let after = next.lookahead();
    after.current_len() == 0
        || matches!(
            after.current_kind(),
            SyntaxKind::SEMICOLON | SyntaxKind::COMMA | SyntaxKind::R_PAREN | SyntaxKind::R_BRACE
        )
        || ends_item_before(&after)
}

/// Whether the token at `next` ends a projection item before it, where
/// `SKIP` and `LIMIT` always start their clause.
fn ends_item_before(next: &Parser) -> bool {
    // `ORDER` without `BY` is a name (`RETURN ALL order`).
    (next.is_clause_start() && !next.at(SyntaxKind::KW_ORDER))
        || at_order_skip_limit(next)
        || at_query_end(next)
        // `GROUP BY` (Cypher 25) ends the items without starting a clause.
        || next.at_bare_word("GROUP")
        || matches!(
            next.current_kind(),
            SyntaxKind::KW_AS
                | SyntaxKind::KW_WHERE
                | SyntaxKind::KW_AND
                | SyntaxKind::KW_OR
                | SyntaxKind::KW_XOR
                | SyntaxKind::KW_IS
                | SyntaxKind::KW_IN
                | SyntaxKind::KW_STARTS
                | SyntaxKind::KW_ENDS
                | SyntaxKind::KW_CONTAINS
        )
}

/// Whether `LET` at the current position starts Cypher 25's `letClause`:
/// `LET name = …`.
pub(crate) fn at_let_clause(p: &Parser) -> bool {
    p.at_bare_word("LET")
        && p.peek_next_non_trivia().is_some_and(|kind| {
            matches!(kind, SyntaxKind::IDENT | SyntaxKind::ESCAPED_IDENT)
                || keyword_can_be_name(kind)
        })
        && nth_significant_kind(p, 2) == Some(SyntaxKind::EQ)
}

/// Whether `FOR` at the current position starts Cypher 25's `forListClause`
/// (`FOR name IN …`), not the `FOR 2 SECONDS` of `ON ERROR RETRY`.
pub(crate) fn at_for_clause(p: &Parser) -> bool {
    p.at(SyntaxKind::KW_FOR)
        && p.peek_next_non_trivia().is_some_and(|kind| {
            matches!(kind, SyntaxKind::IDENT | SyntaxKind::ESCAPED_IDENT)
                || keyword_can_be_name(kind)
        })
}

/// Cypher 25's `FILTER [WHERE] expr`, which means `WITH * WHERE expr`: a
/// `WITH_CLAUSE` without `WITH` and items, with a `WHERE_CLAUSE`.
fn parse_filter_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::WITH_CLAUSE);
    p.bump(); // FILTER
    p.skip_trivia();
    p.start_node(SyntaxKind::PROJECTION_BODY);
    p.builder.finish_node();
    p.start_node(SyntaxKind::WHERE_CLAUSE);
    p.eat(SyntaxKind::KW_WHERE);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.builder.finish_node();
    p.builder.finish_node();
}

/// Cypher 25's `LET name = expr, …`, which means `WITH *, expr AS name, …`:
/// a `WITH_CLAUSE` without `WITH` whose items are `name = expr`.
fn parse_let_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::WITH_CLAUSE);
    p.bump(); // LET
    p.skip_trivia();
    p.start_node(SyntaxKind::PROJECTION_BODY);
    p.start_node(SyntaxKind::PROJECTION_ITEMS);
    loop {
        p.start_node(SyntaxKind::PROJECTION_ITEM);
        parse_required_variable(p);
        p.skip_trivia();
        p.expect(SyntaxKind::EQ);
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
        if !p.eat(SyntaxKind::COMMA) {
            break;
        }
        p.skip_trivia();
    }
    p.builder.finish_node();
    p.builder.finish_node();
    p.builder.finish_node();
}

/// Cypher 25's `FOR name IN list`, which means `UNWIND list AS name`: an
/// `UNWIND_CLAUSE` with the variable first.
fn parse_for_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::UNWIND_CLAUSE);
    p.bump(); // FOR
    p.skip_trivia();
    parse_required_variable(p);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_IN);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.builder.finish_node();
}

fn parse_with_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::WITH_CLAUSE);
    p.bump();
    parse_projection_body(p);
    p.skip_trivia();
    if p.at(SyntaxKind::KW_WHERE) {
        p.start_node(SyntaxKind::WHERE_CLAUSE);
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
    }
    p.builder.finish_node();
}

fn parse_unwind_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::UNWIND_CLAUSE);
    p.bump();
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_AS);
    p.skip_trivia();
    parse_required_variable(p);
    p.builder.finish_node();
}

fn parse_create_clause(p: &mut Parser) {
    p.skip_trivia();
    let next = p.peek_next_non_trivia();
    if at_create_index(p) {
        parse_create_index(p);
    } else if next == Some(SyntaxKind::KW_CONSTRAINT) {
        parse_create_constraint(p);
    } else if next == Some(SyntaxKind::KW_DATABASE) || next == Some(SyntaxKind::KW_DATABASES) {
        parse_admin_command(p);
    } else {
        parse_create_pattern(p);
    }
}

/// `CREATE pattern`, or GQL's `INSERT pattern` (Neo4j's `insertClause`),
/// which is a `CREATE_CLAUSE` too.
fn parse_create_pattern(p: &mut Parser) {
    p.start_node(SyntaxKind::CREATE_CLAUSE);
    let insert = p.at_bare_word("INSERT");
    p.bump();
    p.skip_trivia();
    parse_pattern(p, !insert);
    p.builder.finish_node();
}

fn parse_merge_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::MERGE_CLAUSE);
    p.bump();
    p.skip_trivia();
    parse_pattern_part(p);
    p.skip_trivia();
    while p.at(SyntaxKind::KW_ON) {
        p.start_node(SyntaxKind::MERGE_ACTION);
        p.bump();
        p.skip_trivia();
        // `ON MATCH SET …` / `ON CREATE SET …`; both keywords are required.
        let has_kind = p.eat(SyntaxKind::KW_MATCH) || p.eat(SyntaxKind::KW_CREATE);
        if !has_kind {
            p.error_here(&[
                Expected::Keyword(Cow::Borrowed("MATCH")),
                Expected::Keyword(Cow::Borrowed("CREATE")),
            ]);
            // Reported once; resume at `SET` or the next clause.
            skip_stray_tokens(p, |p| p.at(SyntaxKind::KW_SET) || p.at(SyntaxKind::KW_ON));
        }
        p.skip_trivia();
        if p.at(SyntaxKind::KW_SET) {
            p.bump();
            p.skip_trivia();
            parse_set_item(p);
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                parse_set_item(p);
            }
        } else if has_kind {
            p.error_here(&[Expected::Keyword(Cow::Borrowed("SET"))]);
        }
        p.builder.finish_node();
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_delete_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::DELETE_CLAUSE);
    // `NODETACH DELETE` (Neo4j's `deleteClause`) is a plain `DELETE`.
    if !p.eat(SyntaxKind::KW_DETACH) && p.at_bare_word("NODETACH") {
        p.bump();
    }
    p.skip_trivia();
    p.bump();
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    while p.eat(SyntaxKind::COMMA) {
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_set_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::SET_CLAUSE);
    p.bump();
    p.skip_trivia();
    parse_set_item(p);
    p.skip_trivia();
    while p.eat(SyntaxKind::COMMA) {
        p.skip_trivia();
        parse_set_item(p);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_set_item(p: &mut Parser) {
    p.start_node(SyntaxKind::SET_ITEM);
    let has_target = if at_name(p) {
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        true
    } else if p.at(SyntaxKind::L_PAREN) {
        // `SET (n).name = …`: a parenthesised target expression. Only a
        // property can be set through it, so a `.key` must follow.
        parse_atom(p);
        p.skip_trivia();
        if !p.at(SyntaxKind::DOT) {
            p.error_here(&[Expected::Symbol(Cow::Borrowed("."))]);
        }
        true
    } else {
        false
    };
    if !has_target {
        // `SET = 1`, `SET :A`, or `SET` alone. Reported once; resume at the
        // next item or clause.
        p.error_here(&[Expected::Category(Cow::Borrowed("variable"))]);
        skip_stray_tokens(p, |p| p.at(SyntaxKind::COMMA));
        p.builder.finish_node();
        return;
    }

    p.skip_trivia();
    // `+=` merges a map into a variable's entity, never into a property.
    let property_target = p.at(SyntaxKind::DOT) || p.at(SyntaxKind::L_BRACKET);
    while p.at(SyntaxKind::DOT) {
        p.start_node(SyntaxKind::PROPERTY_LOOKUP);
        p.bump();
        p.skip_trivia();
        parse_property_lookup_key(p);
        p.builder.finish_node();
        p.skip_trivia();
    }

    // Dynamic property key: `n[$key] = $value`
    if p.at(SyntaxKind::L_BRACKET) {
        p.start_node(SyntaxKind::DYNAMIC_PROPERTY);
        p.bump(); // [
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        p.expect(SyntaxKind::R_BRACKET);
        p.builder.finish_node();
        p.skip_trivia();
    }

    if property_target && p.at(SyntaxKind::PLUSEQ) {
        p.error_here(&[Expected::Symbol(Cow::Borrowed("="))]);
    }
    if p.at(SyntaxKind::PLUSEQ) || p.at(SyntaxKind::EQ) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
    } else if p.at(SyntaxKind::COLON) || p.at(SyntaxKind::KW_IS) {
        // `SET n:A:B`, or `SET n IS A` (Neo4j's `nodeLabelsIs`), whose `IS`
        // takes the place of the `:`. `SET n IS A:B` mixes the two.
        let is = p.at(SyntaxKind::KW_IS);
        let mut first = true;
        while p.at(SyntaxKind::COLON) || (first && is) {
            if !first && is {
                report_colon_after_set_is(p);
            }
            first = false;
            p.start_node(SyntaxKind::NODE_LABELS);
            p.bump();
            p.skip_trivia();
            parse_set_or_remove_label(p);
            p.builder.finish_node();
            p.skip_trivia();
        }
    } else {
        // `SET n.x` without a value, or `SET n` without labels.
        p.error_here(&[
            Expected::Symbol(Cow::Borrowed("=")),
            Expected::Symbol(Cow::Borrowed("+=")),
            Expected::Symbol(Cow::Borrowed(":")),
            Expected::Keyword(Cow::Borrowed("IS")),
        ]);
    }
    p.builder.finish_node();
}

/// Wraps tokens in an `ERROR` node, without reporting them, until `stop`
/// holds or a clause, `;`, `}` or the end of input follows, so a malformed
/// item is reported once instead of once per token.
fn skip_stray_tokens(p: &mut Parser, stop: impl Fn(&Parser) -> bool) {
    let at_boundary = |p: &Parser| {
        p.current_len() == 0
            || stop(p)
            || p.at(SyntaxKind::SEMICOLON)
            || p.at(SyntaxKind::R_BRACE)
            || is_clause_start_for_subquery(p)
            || at_query_end(p)
    };
    if at_boundary(p) {
        return;
    }
    p.start_node(SyntaxKind::ERROR);
    while !at_boundary(p) {
        p.bump();
        p.skip_trivia();
    }
    p.builder.finish_node();
}

/// The labels of a node pattern: `(n:A:B)`, or `(n IS A)` (GQL), which is
/// `(n:A)`. Neo4j rejects `IS` mixed with `:` there (`(n IS A:B)`,
/// `(n:A IS B)`).
fn parse_node_pattern_labels(p: &mut Parser) {
    // Which form the labels started with: a later label in the other form
    // is the mix Neo4j rejects.
    let started_with_is = p.at(SyntaxKind::KW_IS);
    let mut first = true;
    while p.at(SyntaxKind::COLON) || p.at(SyntaxKind::KW_IS) {
        if !first && started_with_is {
            report_colon_after_is(p);
        } else if !first && p.at(SyntaxKind::KW_IS) {
            p.error_here(&[Expected::Symbol(Cow::Borrowed(":"))]);
        }
        first = false;
        p.start_node(SyntaxKind::NODE_LABELS);
        p.bump();
        p.skip_trivia();
        parse_label_expression(
            p,
            SyntaxKind::NODE_LABEL,
            SyntaxKind::LABEL_NAME,
            SyntaxKind::DYNAMIC_LABEL,
        );
        p.builder.finish_node();
        p.skip_trivia();
    }
}

/// The label after a `:` in `SET n:A` / `REMOVE n:A`, or a dynamic one,
/// `SET n:$(expr)`. A missing one is reported here; skipping it silently
/// accepted `SET n:` and printed `SET n`.
fn parse_set_or_remove_label(p: &mut Parser) {
    if p.at(SyntaxKind::DOLLAR) {
        p.start_node(SyntaxKind::DYNAMIC_LABEL);
        p.bump();
        p.skip_trivia();
        p.expect(SyntaxKind::L_PAREN);
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        p.expect(SyntaxKind::R_PAREN);
        p.builder.finish_node();
    } else if p.at(SyntaxKind::IDENT) || p.at(SyntaxKind::ESCAPED_IDENT) || at_any_keyword(p) {
        p.start_node(SyntaxKind::NODE_LABEL);
        p.start_node(SyntaxKind::LABEL_NAME);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.builder.finish_node();
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("label name"))]);
    }
}

fn parse_remove_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::REMOVE_CLAUSE);
    p.bump();
    p.skip_trivia();
    parse_remove_item(p);
    while p.eat(SyntaxKind::COMMA) {
        p.skip_trivia();
        parse_remove_item(p);
    }
    p.builder.finish_node();
}

fn parse_remove_item(p: &mut Parser) {
    p.start_node(SyntaxKind::REMOVE_ITEM);
    if at_name(p) {
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
        // A label or property must follow: `REMOVE n` removes nothing.
        if !p.at(SyntaxKind::COLON)
            && !p.at(SyntaxKind::KW_IS)
            && !p.at(SyntaxKind::DOT)
            && !p.at(SyntaxKind::L_BRACKET)
        {
            p.error_here(&[
                Expected::Symbol(Cow::Borrowed(":")),
                Expected::Symbol(Cow::Borrowed(".")),
                Expected::Symbol(Cow::Borrowed("[")),
            ]);
        }
        // `REMOVE n:A:B` removes several labels, as `SET n:A:B` sets them;
        // `REMOVE n IS A` is `REMOVE n:A` (Neo4j's `nodeLabelsIs`), and
        // `REMOVE n IS A:B` mixes the two.
        if p.at(SyntaxKind::KW_IS) {
            p.start_node(SyntaxKind::NODE_LABELS);
            p.bump();
            p.skip_trivia();
            parse_set_or_remove_label(p);
            p.builder.finish_node();
            p.skip_trivia();
            if p.at(SyntaxKind::COLON) {
                report_colon_after_set_is(p);
            }
        }
        while p.at(SyntaxKind::COLON) {
            p.start_node(SyntaxKind::NODE_LABELS);
            p.bump();
            p.skip_trivia();
            parse_set_or_remove_label(p);
            p.builder.finish_node();
            p.skip_trivia();
        }
        while p.at(SyntaxKind::DOT) {
            p.start_node(SyntaxKind::PROPERTY_LOOKUP);
            p.bump();
            p.skip_trivia();
            parse_property_lookup_key(p);
            p.builder.finish_node();
            p.skip_trivia();
        }
        // Dynamic property key: `REMOVE n[$key]`
        if p.at(SyntaxKind::L_BRACKET) {
            p.start_node(SyntaxKind::DYNAMIC_PROPERTY);
            p.bump(); // [
            p.skip_trivia();
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
            p.expect(SyntaxKind::R_BRACKET);
            p.builder.finish_node();
            p.skip_trivia();
        }
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("variable"))]);
        // Reported once; resume at the next item or clause.
        skip_stray_tokens(p, |p| p.at(SyntaxKind::COMMA));
    }
    p.builder.finish_node();
}

/// A comma-separated pattern; `named_paths` is false after `INSERT`, which
/// Neo4j gives no `p = …` paths.
fn parse_pattern(p: &mut Parser, named_paths: bool) {
    p.start_node(SyntaxKind::PATTERN);
    loop {
        if !named_paths && at_name(p) && p.peek_next_non_trivia() == Some(SyntaxKind::EQ) {
            p.error_here_with_help(
                &[Expected::Symbol(Cow::Borrowed("("))],
                "`INSERT` cannot name a path; use `CREATE` or drop the name",
            );
        }
        parse_pattern_part(p);
        p.skip_trivia();
        if !p.eat(SyntaxKind::COMMA) {
            break;
        }
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_pattern_part(p: &mut Parser) {
    p.start_node(SyntaxKind::PATTERN_PART);
    if at_name(p) {
        let next = p.peek_next_non_trivia();
        if next == Some(SyntaxKind::EQ) {
            p.start_node(SyntaxKind::VARIABLE);
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            p.builder.finish_node();
            p.skip_trivia();
            p.bump();
            p.skip_trivia();
        }
    }
    if at_path_selector(p) {
        parse_path_selector(p);
        p.skip_trivia();
    }
    // shortestPath(...) / allShortestPaths(...) wrappers around a pattern element.
    if (p.at_bare_word("shortestPath") || p.at_bare_word("allShortestPaths"))
        && p.peek_next_non_trivia() == Some(SyntaxKind::L_PAREN)
    {
        p.bump();
        p.skip_trivia();
        p.expect(SyntaxKind::L_PAREN);
        p.skip_trivia();
        parse_anonymous_pattern_part(p);
        p.skip_trivia();
        p.expect(SyntaxKind::R_PAREN);
    } else {
        parse_anonymous_pattern_part(p);
    }
    p.builder.finish_node();
}

/// Whether the parser is at a GQL path selector (`ANY SHORTEST`,
/// `SHORTEST 2 GROUPS`, `ALL`, `TRAIL`, …) at the start of a pattern part.
///
/// `ANY` and `ALL` are keywords and cannot start a node pattern. `SHORTEST`
/// is a selector only before a count, a parameter, a path mode or `GROUPS`,
/// and a path mode only before `(` or `PATH[S]`, so variables with those
/// names still parse.
fn at_path_selector(p: &Parser) -> bool {
    if p.at(SyntaxKind::KW_ANY) || p.at(SyntaxKind::KW_ALL) {
        return true;
    }
    if p.at_bare_word("shortest") {
        return matches!(
            p.peek_next_non_trivia(),
            Some(SyntaxKind::INTEGER | SyntaxKind::IDENT | SyntaxKind::DOLLAR)
        );
    }
    at_path_mode(p)
        && (p.peek_next_non_trivia() == Some(SyntaxKind::L_PAREN)
            || peek_texts(p, 1)
                .first()
                .is_some_and(|w| w.eq_ignore_ascii_case("PATH") || w.eq_ignore_ascii_case("PATHS")))
}

/// Whether the current word is a path mode: `WALK`, `TRAIL` or `ACYCLIC`.
fn at_path_mode(p: &Parser) -> bool {
    ["WALK", "TRAIL", "ACYCLIC"]
        .iter()
        .any(|m| p.at_bare_word(m))
}

/// Parses a GQL path selector into a `PATH_SELECTOR` node (Neo4j's
/// `pathPatternPrefix`):
///
/// - `ALL`, `ANY [k]`, or only a path mode
/// - `ALL SHORTEST`, `ANY SHORTEST`
/// - `SHORTEST k`, `SHORTEST [k] … GROUP[S]`
///
/// Each form can go on with a path mode (`WALK`, `TRAIL`, `ACYCLIC`) and
/// `PATH` or `PATHS`, before the `GROUP[S]` of `SHORTEST`. The count is an
/// integer or a parameter.
fn parse_path_selector(p: &mut Parser) {
    p.start_node(SyntaxKind::PATH_SELECTOR);
    let mut shortest_counted = None;
    if p.at(SyntaxKind::KW_ALL) || p.at(SyntaxKind::KW_ANY) {
        let any = p.at(SyntaxKind::KW_ANY);
        p.bump();
        p.skip_trivia();
        if p.at_bare_word("shortest") {
            p.bump();
            p.skip_trivia();
        } else if any && (p.at(SyntaxKind::INTEGER) || p.at(SyntaxKind::DOLLAR)) {
            parse_selector_count(p);
        }
    } else if p.at_bare_word("shortest") {
        p.bump();
        p.skip_trivia();
        let counted = p.at(SyntaxKind::INTEGER) || p.at(SyntaxKind::DOLLAR);
        if counted {
            parse_selector_count(p);
        }
        shortest_counted = Some(counted);
    }
    if at_path_mode(p) {
        p.bump();
        p.skip_trivia();
    }
    if p.at_bare_word("path") || p.at_bare_word("paths") {
        p.bump();
        p.skip_trivia();
    }
    if let Some(counted) = shortest_counted {
        if p.at_bare_word("groups") || p.at_bare_word("group") {
            p.bump();
            p.skip_trivia();
        } else if !counted {
            p.error_here_with_help(
                &[Expected::Category(Cow::Borrowed("path count"))],
                "use `SHORTEST k` or `SHORTEST [k] GROUPS`",
            );
        }
    }
    p.builder.finish_node();
}

/// Parses the path count of a path selector: an integer in a
/// `NUMBER_LITERAL` node, or a parameter.
fn parse_selector_count(p: &mut Parser) {
    if p.at(SyntaxKind::DOLLAR) {
        parse_atom(p);
    } else {
        parse_integer_bound(p, IntegerBound::Decimal);
    }
    p.skip_trivia();
}

/// Whether `text`, the text of an `INTEGER` token, is a decimal integer
/// with a leading zero (`017`, `00`, `0_1`).
///
/// Neo4j rejects this legacy octal form, and openCypher has no such
/// `IntegerLiteral`; only `0` itself may start with a zero (#270).
fn has_leading_zero(text: &str) -> bool {
    matches!(text.as_bytes(), [b'0', b'0'..=b'9' | b'_', ..])
}

/// The integer forms a bound or count of a pattern takes.
#[derive(Clone, Copy)]
enum IntegerBound {
    /// A decimal integer without a leading zero (`0`, `12`, `1_0`), as in a
    /// quantifier (`{2}`) or a path count (`SHORTEST 2`). Neo4j rejects
    /// hexadecimal and octal there.
    Decimal,
    /// A decimal, `0x` hexadecimal or `0o` octal integer, as in a
    /// variable-length range (`*1..0x10`).
    ///
    /// Neo4j rejects hexadecimal and octal here as well, but openCypher's
    /// `RangeLiteral` takes any `IntegerLiteral`, so they stay (#251).
    Range,
}

impl IntegerBound {
    /// Whether `text`, the text of an `INTEGER` token, has this form.
    fn accepts(self, text: &str) -> bool {
        let bytes = text.as_bytes();
        let radix_prefix = matches!(bytes, [b'0', b'x' | b'X' | b'o' | b'O', ..]);
        let decimal = !radix_prefix && !has_leading_zero(text);
        let radix_prefixed = radix_prefix && !text.contains('_');
        match self {
            Self::Decimal => decimal,
            Self::Range => decimal || radix_prefixed,
        }
    }

    /// The help note for a bound that does not have this form.
    fn help(self) -> &'static str {
        match self {
            Self::Decimal => "use a decimal integer without a leading zero, like `2`",
            Self::Range => {
                "use a decimal integer without a leading zero, like `2`, or a `0x` or `0o` integer"
            }
        }
    }
}

/// Parses the `INTEGER` token at the cursor into a `NUMBER_LITERAL` node,
/// and reports it when it does not have the `form` of the bound it is.
fn parse_integer_bound(p: &mut Parser, form: IntegerBound) {
    if !form.accepts(current_text(p)) {
        p.error_here_with_help(
            &[Expected::Category(Cow::Borrowed("integer bound"))],
            form.help(),
        );
    }
    p.start_node(SyntaxKind::NUMBER_LITERAL);
    p.bump();
    p.builder.finish_node();
}

/// Parses a path: one pattern element, or several juxtaposed ones
/// (`(:A) ((a)-[:R]->(b)){1,3} (:B)`). Juxtaposed elements stay in one
/// `ANONYMOUS_PATTERN_PART`, so they form one path.
fn parse_anonymous_pattern_part(p: &mut Parser) {
    p.start_node(SyntaxKind::ANONYMOUS_PATTERN_PART);
    parse_pattern_element(p);
    p.skip_trivia();
    while p.at(SyntaxKind::L_PAREN) {
        parse_pattern_element(p);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

/// [`parse_pattern_element_unguarded`] within the nesting limit (see `MAX_NESTING`).
fn parse_pattern_element(p: &mut Parser) {
    if !p.enter() {
        return;
    }
    parse_pattern_element_unguarded(p);
    p.leave();
}

fn parse_pattern_element_unguarded(p: &mut Parser) {
    let checkpoint = p.checkpoint();
    p.start_node(SyntaxKind::PATTERN_ELEMENT);
    let mut is_nested = false;
    if p.at(SyntaxKind::L_PAREN) {
        // Check if this is a parenthesized PatternElement: ((a)-[r]->(b))
        // or just a regular node pattern: (a)-[r]->(b)
        // Use the same heuristic as parse_atom
        is_nested = looks_like_nested_pattern_element(p)
            || looks_like_subpath_variable(p)
            || looks_like_parenthesized_selector(p);
        if is_nested {
            // ((a)-[r]->(b)) — outer parens wrapping inner PatternElement
            p.bump(); // outer (
            p.skip_trivia();
            // `(p = (a)-->(b))`: a subpath variable (Neo4j's `pattern` in
            // `parenthesizedPath`).
            if at_name(p) && p.peek_next_non_trivia() == Some(SyntaxKind::EQ) {
                p.start_node(SyntaxKind::VARIABLE);
                p.start_node(SyntaxKind::SYMBOLIC_NAME);
                p.bump();
                p.builder.finish_node();
                p.builder.finish_node();
                p.skip_trivia();
                p.bump(); // =
                p.skip_trivia();
            }
            // `(SHORTEST 1 (a)--+(b))`: Neo4j's grammar takes a selector
            // here; `analyze` rejects it, as Neo4j does.
            if at_path_selector(p) {
                parse_path_selector(p);
            }
            // Inner could be another L_PAREN (recursive nested) or NodePattern
            if p.at(SyntaxKind::L_PAREN) {
                parse_pattern_element(p);
                p.skip_trivia();
                // `((a) (()--())+ (b))`: juxtaposed elements form one path.
                while p.at(SyntaxKind::L_PAREN) {
                    parse_pattern_element(p);
                    p.skip_trivia();
                }
            } else {
                parse_node_pattern(p);
                p.skip_trivia();
                while is_relationship_chain_start(p) {
                    parse_pattern_element_chain(p);
                    p.skip_trivia();
                }
            }
            p.skip_trivia();
            // `((a)-->(b) WHERE a.x < b.x)` (Neo4j's `parenthesizedPath`).
            parse_optional_where(p);
            p.expect(SyntaxKind::R_PAREN);
        } else {
            // Regular node pattern with optional chains
            parse_node_pattern(p);
            p.skip_trivia();
            while is_relationship_chain_start(p) {
                parse_pattern_element_chain(p);
                p.skip_trivia();
            }
        }
    } else {
        // Not a valid pattern element start — emit error and recover
        p.expect_one_of(&[
            Expected::Symbol(Cow::Borrowed("(")),
            Expected::Category(Cow::Borrowed("node pattern")),
        ]);
    }
    // Optional quantified postfix on the whole element: {m,n}; `+` and `*`
    // only after a parenthesized group, as in `((a)-->(b))+`.
    if p.at(SyntaxKind::L_BRACE) || (is_nested && at_quantifier(p)) {
        p.builder.finish_node();
        p.start_node_at(checkpoint, SyntaxKind::QUANTIFIED_PATH_PATTERN);
        parse_relationship_quantifier(p);
        p.builder.finish_node();
    } else {
        p.builder.finish_node();
    }
}

fn looks_like_nested_pattern_element(p: &Parser) -> bool {
    // After (, if next non-ws is another (, it's a nested PatternElement
    let mut lx = p.lexer.clone();
    loop {
        match lx.advance() {
            Some(tok) if tok.kind == SyntaxKind::WHITESPACE => continue,
            Some(tok) => return tok.kind == SyntaxKind::L_PAREN,
            None => return false,
        }
    }
}

/// Whether the parser is at `( name =`, a parenthesized path with a subpath
/// variable. A node pattern never has `=` after its variable.
fn looks_like_subpath_variable(p: &Parser) -> bool {
    let mut lx = p.lexer.clone();
    let mut significant = std::iter::from_fn(|| lx.advance())
        .filter(|tok| tok.kind != SyntaxKind::WHITESPACE)
        .map(|tok| tok.kind);
    significant.next();
    significant.next() == Some(SyntaxKind::EQ)
}

/// Whether the parser is at `(` before a path selector or a path mode, as in
/// `(SHORTEST 1 (a)--+(b))` or `(ACYCLIC (a)--+(b))`.
///
/// The selector words are also node variables (`(shortest)`, `(all:L)`), so
/// only the token after a selector decides: a `(` or another selector word.
/// `(shortest $p)` stays a node pattern with parameter properties.
fn looks_like_parenthesized_selector(p: &Parser) -> bool {
    let kinds: Vec<SyntaxKind> = peek_kinds(p).take(4).collect();
    let texts = peek_texts(p, 4);
    let word_at = |i: usize, words: &[&str]| {
        kinds.get(i) == Some(&SyntaxKind::IDENT)
            && texts
                .get(i)
                .is_some_and(|t| words.iter().any(|w| t.eq_ignore_ascii_case(w)))
    };
    let selector_follows = |i: usize| {
        kinds.get(i) == Some(&SyntaxKind::L_PAREN)
            || word_at(
                i,
                &[
                    "SHORTEST", "WALK", "TRAIL", "ACYCLIC", "PATH", "PATHS", "GROUP", "GROUPS",
                ],
            )
    };
    // After `ANY` or `SHORTEST`: an optional count, then the selector goes on.
    let counted_selector_follows = |i: usize| match kinds.get(i) {
        Some(SyntaxKind::INTEGER) => true,
        Some(SyntaxKind::DOLLAR) => selector_follows(i + 2),
        _ => selector_follows(i),
    };

    match kinds.first() {
        Some(SyntaxKind::KW_ANY | SyntaxKind::KW_ALL) => counted_selector_follows(1),
        _ if word_at(0, &["SHORTEST"]) => counted_selector_follows(1),
        _ if word_at(0, &["WALK", "TRAIL", "ACYCLIC"]) => selector_follows(1),
        _ => false,
    }
}

fn parse_pattern_element_chain(p: &mut Parser) {
    p.start_node(SyntaxKind::PATTERN_ELEMENT_CHAIN);
    parse_relationship_pattern(p);
    p.skip_trivia();
    parse_node_pattern(p);
    p.builder.finish_node();
}

fn parse_relationship_pattern(p: &mut Parser) {
    p.start_node(SyntaxKind::RELATIONSHIP_PATTERN);
    if p.at(SyntaxKind::LT) || p.at(SyntaxKind::ARROW_LEFT) {
        p.bump();
        p.skip_trivia();
    }
    // A relationship has a dash on both sides of its detail: `--`, `-->`,
    // `<-[r]-`. A missing dash is reported once, where the first one is
    // missing, and every token is still consumed so that the chain loops
    // make progress.
    let mut reported = false;
    eat_relationship_dash(p, &mut reported);
    if p.at(SyntaxKind::L_BRACKET) {
        parse_relationship_detail(p);
        p.skip_trivia();
    }
    eat_relationship_dash(p, &mut reported);
    if p.at(SyntaxKind::GT) || p.at(SyntaxKind::ARROW_RIGHT) {
        p.bump();
        p.skip_trivia();
    }
    if at_quantifier(p) {
        parse_relationship_quantifier(p);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

/// Consumes the dash on one side of a relationship's detail. When there is
/// none, reports it unless `reported` says an earlier dash was already
/// reported for this relationship.
fn eat_relationship_dash(p: &mut Parser, reported: &mut bool) {
    if p.at(SyntaxKind::MINUS) || p.at(SyntaxKind::DASH) {
        p.bump();
        p.skip_trivia();
    } else if !*reported {
        *reported = true;
        p.error_here_with_help(
            &[Expected::Symbol(Cow::Borrowed("-"))],
            "a relationship has a dash on both sides, as in `-->`, `-[:T]->`, `<-[:T]-` or `--`",
        );
    }
}

/// Whether the parser is at a quantifier of a relationship or a path
/// pattern: `{m,n}`, `+` or `*`.
fn at_quantifier(p: &Parser) -> bool {
    p.at(SyntaxKind::L_BRACE) || p.at(SyntaxKind::PLUS) || p.at(SyntaxKind::STAR)
}

fn parse_relationship_detail(p: &mut Parser) {
    p.start_node(SyntaxKind::RELATIONSHIP_DETAIL);
    p.bump();
    p.skip_trivia();
    if at_pattern_variable(p) {
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
    }
    // `[r IS KNOWS]` (GQL) is `[r:KNOWS]`.
    if p.at(SyntaxKind::COLON) || p.at(SyntaxKind::KW_IS) {
        p.start_node(SyntaxKind::RELATIONSHIP_TYPES);
        p.bump();
        p.skip_trivia();
        parse_label_expression(
            p,
            SyntaxKind::REL_TYPE_NAME,
            SyntaxKind::REL_TYPE_NAME,
            SyntaxKind::DYNAMIC_REL_TYPE,
        );
        p.builder.finish_node();
    }
    if p.at(SyntaxKind::STAR) {
        p.start_node(SyntaxKind::RANGE_LITERAL);
        p.bump();
        p.skip_trivia();
        if p.at(SyntaxKind::INTEGER) {
            parse_integer_bound(p, IntegerBound::Range);
            p.skip_trivia();
        }
        if p.at(SyntaxKind::DOT_DOT) {
            p.bump();
            p.skip_trivia();
            if p.at(SyntaxKind::INTEGER) {
                parse_integer_bound(p, IntegerBound::Range);
            }
        }
        p.builder.finish_node();
        p.skip_trivia();
    }
    if p.at(SyntaxKind::L_BRACE) {
        p.start_node(SyntaxKind::PROPERTIES);
        p.start_node(SyntaxKind::MAP_LITERAL);
        p.bump();
        p.skip_trivia();
        if !p.at(SyntaxKind::R_BRACE) {
            parse_map_entry(p);
            p.skip_trivia();
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                parse_map_entry(p);
                p.skip_trivia();
            }
        }
        p.expect(SyntaxKind::R_BRACE);
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
    } else if p.at(SyntaxKind::DOLLAR) {
        // `[r:FOO $props]`: a parameter supplying the relationship's property map.
        parse_parameter_properties(p);
    }
    parse_optional_where(p);
    p.expect(SyntaxKind::R_BRACKET);
    p.builder.finish_node();
}

/// Whether a node or relationship pattern's variable starts here. Neo4j
/// reads `WHERE` there as the keyword (`(WHERE n.x > 1)`, also `(WHERE $p)`
/// and `(WHERE {…}…)`), unless what follows cannot start an expression
/// (`(where)`, `(where:A)`).
fn at_pattern_variable(p: &Parser) -> bool {
    if p.at(SyntaxKind::KW_WHERE) {
        return matches!(
            nth_significant_kind(p, 1),
            Some(
                SyntaxKind::R_PAREN
                    | SyntaxKind::R_BRACKET
                    | SyntaxKind::COLON
                    | SyntaxKind::STAR
                    | SyntaxKind::KW_IS
                    | SyntaxKind::KW_WHERE
            )
        );
    }
    at_name(p)
}

fn parse_node_pattern(p: &mut Parser) {
    p.start_node(SyntaxKind::NODE_PATTERN);
    p.bump();
    p.skip_trivia();
    if at_pattern_variable(p) {
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
    }
    parse_node_pattern_labels(p);
    if p.at(SyntaxKind::L_BRACE) {
        p.start_node(SyntaxKind::PROPERTIES);
        p.start_node(SyntaxKind::MAP_LITERAL);
        p.bump();
        p.skip_trivia();
        if !p.at(SyntaxKind::R_BRACE) {
            parse_map_entry(p);
            p.skip_trivia();
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                parse_map_entry(p);
                p.skip_trivia();
            }
        }
        p.expect(SyntaxKind::R_BRACE);
        p.builder.finish_node();
        p.builder.finish_node();
        p.skip_trivia();
    } else if p.at(SyntaxKind::DOLLAR) {
        // `(n $props)`: a parameter supplying the property map.
        parse_parameter_properties(p);
    }
    parse_optional_where(p);
    p.expect(SyntaxKind::R_PAREN);
    p.builder.finish_node();
}

/// Eats the `ALL` of `RETURN ALL x` or `count(ALL x)` (Cypher 25), the default
/// of `DISTINCT`. It is the modifier only where an item starts after it;
/// `all(…)`, `all.x` or `all + 1` read a name or the quantifier.
fn eat_all_modifier(p: &mut Parser) {
    if p.at(SyntaxKind::KW_ALL) && {
        let next = p.lookahead();
        !ends_projection_item(&next)
            && (at_name(&next)
                || matches!(
                    next.current_kind(),
                    SyntaxKind::INTEGER
                        | SyntaxKind::FLOAT
                        | SyntaxKind::STRING
                        | SyntaxKind::DOLLAR
                        | SyntaxKind::STAR
                        | SyntaxKind::L_BRACE
                        | SyntaxKind::TRUE_KW
                        | SyntaxKind::FALSE_KW
                        | SyntaxKind::NULL_KW
                ))
    } {
        p.bump();
    }
}

/// Eats the `ALL` of `count(ALL x)`. Neo4j reads `ALL` as the modifier
/// wherever that parses: also before a sign (`count(all + 1)` counts `+1`)
/// and before `)` (`count(all)` is `count()` without arguments).
fn eat_call_all_modifier(p: &mut Parser) {
    if p.at(SyntaxKind::KW_ALL)
        && matches!(
            p.peek_next_non_trivia(),
            Some(SyntaxKind::PLUS | SyntaxKind::MINUS | SyntaxKind::R_PAREN)
        )
    {
        p.bump();
    } else {
        eat_all_modifier(p);
    }
}

fn parse_projection_body(p: &mut Parser) {
    p.start_node(SyntaxKind::PROJECTION_BODY);
    p.skip_trivia();
    if !p.eat(SyntaxKind::KW_DISTINCT) {
        eat_all_modifier(p);
    }
    p.skip_trivia();
    parse_projection_items(p);
    p.skip_trivia();
    // `GROUP BY ()`, `GROUP BY ALL` or `GROUP BY e, …` (Cypher 25).
    if p.at_bare_word("GROUP") && p.peek_next_non_trivia() == Some(SyntaxKind::KW_BY) {
        p.start_node(SyntaxKind::GROUP_BY);
        p.bump();
        p.skip_trivia();
        p.bump(); // BY
        p.skip_trivia();
        if p.at(SyntaxKind::L_PAREN) && p.peek_next_non_trivia() == Some(SyntaxKind::R_PAREN) {
            p.bump();
            p.skip_trivia();
            p.bump();
        } else if !p.eat(SyntaxKind::KW_ALL) {
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                expr_bp(p, Prec::MIN);
                p.skip_trivia();
            }
        }
        p.builder.finish_node();
        p.skip_trivia();
    }
    parse_order_skip_limit(p);
    p.builder.finish_node();
}

/// The `ORDER BY`, `SKIP` (or `OFFSET`) and `LIMIT` of a projection body.
fn parse_order_skip_limit(p: &mut Parser) {
    if p.at(SyntaxKind::KW_ORDER) {
        p.start_node(SyntaxKind::ORDER_BY);
        p.bump();
        p.skip_trivia();
        p.expect(SyntaxKind::KW_BY);
        p.skip_trivia();
        parse_sort_item(p);
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            parse_sort_item(p);
        }
        p.builder.finish_node();
        p.skip_trivia();
    }
    // `OFFSET` is Cypher 25's and GQL's spelling of `SKIP`.
    if p.at(SyntaxKind::KW_SKIP) || p.at_bare_word("OFFSET") {
        p.start_node(SyntaxKind::SKIP_CLAUSE);
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
    }
    if p.at(SyntaxKind::KW_LIMIT) {
        p.start_node(SyntaxKind::LIMIT_CLAUSE);
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.builder.finish_node();
        p.skip_trivia();
    }
}

/// Whether `ORDER BY`, `SKIP n` or `LIMIT n` starts at the cursor, where
/// projection items are missing (`RETURN ORDER BY 1`). Without `BY` or a
/// count, `order`, `skip` and `limit` are names (`RETURN order`), as in Neo4j.
/// A name followed by a count (`RETURN skip 1`) is invalid in Neo4j too, so it
/// is reported as a missing projection, where Neo4j reports the count.
fn at_order_skip_limit(p: &Parser) -> bool {
    let next = p.peek_next_non_trivia();
    if p.at(SyntaxKind::KW_ORDER) {
        return next == Some(SyntaxKind::KW_BY);
    }
    (p.at(SyntaxKind::KW_SKIP) || p.at(SyntaxKind::KW_LIMIT))
        && matches!(next, Some(SyntaxKind::INTEGER | SyntaxKind::DOLLAR))
}

fn parse_projection_items(p: &mut Parser) {
    p.start_node(SyntaxKind::PROJECTION_ITEMS);
    if p.at(SyntaxKind::STAR) {
        p.bump();
        p.skip_trivia();
        if p.at(SyntaxKind::COMMA) {
            p.bump();
            p.skip_trivia();
            parse_projection_item(p);
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                parse_projection_item(p);
                p.skip_trivia();
            }
        }
    } else if at_order_skip_limit(p)
        || p.at(SyntaxKind::SEMICOLON)
        || p.at(SyntaxKind::KW_UNION)
        || p.at(SyntaxKind::KW_END)
        || p.current_len() == 0
    {
        // No projection items — skip creating empty item nodes
    } else {
        parse_projection_item(p);
        p.skip_trivia();
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            parse_projection_item(p);
            p.skip_trivia();
        }
    }
    p.builder.finish_node();
}

fn parse_projection_item(p: &mut Parser) {
    p.start_node(SyntaxKind::PROJECTION_ITEM);
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    if p.at(SyntaxKind::KW_AS) {
        p.bump();
        p.skip_trivia();
        if at_name(p) {
            p.start_node(SyntaxKind::VARIABLE);
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            p.builder.finish_node();
        }
    }
    p.builder.finish_node();
}

fn parse_sort_item(p: &mut Parser) {
    p.start_node(SyntaxKind::SORT_ITEM);
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    if p.at(SyntaxKind::KW_ASCENDING)
        || p.at(SyntaxKind::KW_ASC)
        || p.at(SyntaxKind::KW_DESCENDING)
        || p.at(SyntaxKind::KW_DESC)
    {
        p.bump();
    }
    p.builder.finish_node();
}

fn is_relationship_chain_start(p: &Parser) -> bool {
    matches!(
        p.current_kind(),
        SyntaxKind::LT
            | SyntaxKind::GT
            | SyntaxKind::ARROW_LEFT
            | SyntaxKind::ARROW_RIGHT
            | SyntaxKind::MINUS
            | SyntaxKind::DASH
    )
}

// ── FOREACH clause ──────────────────────────────────────────────

/// [`parse_foreach_clause_unguarded`] within the nesting limit (see `MAX_NESTING`).
fn parse_foreach_clause(p: &mut Parser) {
    if !p.enter() {
        return;
    }
    parse_foreach_clause_unguarded(p);
    p.leave();
}

fn parse_foreach_clause_unguarded(p: &mut Parser) {
    p.start_node(SyntaxKind::FOREACH_CLAUSE);
    p.bump(); // FOREACH
    p.skip_trivia();
    // FOREACH (variable IN list | clauses )
    if !p.at(SyntaxKind::L_PAREN) {
        p.expect(SyntaxKind::L_PAREN);
    } else {
        p.bump();
        p.skip_trivia();
        // `IN` names the variable only before another `IN`: `FOREACH (in IN …)`.
        if p.at(SyntaxKind::KW_IN) && p.peek_next_non_trivia() != Some(SyntaxKind::KW_IN) {
            p.error_here(&[Expected::Category(Cow::Borrowed("variable"))]);
        } else {
            parse_required_variable(p);
        }
        p.skip_trivia();
        // IN
        p.expect(SyntaxKind::KW_IN);
        p.skip_trivia();
        // list expression
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        // PIPE
        p.expect(SyntaxKind::PIPE);
        p.skip_trivia();
        // nested clauses
        while !p.at(SyntaxKind::R_PAREN) && p.current_len() > 0 && is_clause_start_in_foreach(p) {
            parse_clause(p);
            p.skip_trivia();
        }
        p.expect(SyntaxKind::R_PAREN);
    }
    p.builder.finish_node();
}

fn is_clause_start_in_foreach(p: &Parser) -> bool {
    matches!(
        p.current_kind(),
        SyntaxKind::KW_MATCH
            | SyntaxKind::KW_OPTIONAL
            | SyntaxKind::KW_CREATE
            | SyntaxKind::KW_MERGE
            | SyntaxKind::KW_DELETE
            | SyntaxKind::KW_DETACH
            | SyntaxKind::KW_SET
            | SyntaxKind::KW_REMOVE
            | SyntaxKind::KW_FOREACH
    )
}

// ── CALL clause (procedures) ────────────────────────────────────

/// The kind of the `n`-th token after the current one (from 1) that is
/// neither whitespace nor a comment.
fn nth_significant_kind(p: &Parser, n: usize) -> Option<SyntaxKind> {
    let mut lx = p.lexer.clone();
    let mut seen = 0;
    loop {
        match lx.advance() {
            Some(tok) if matches!(tok.kind, SyntaxKind::WHITESPACE | SyntaxKind::COMMENT) => {}
            Some(tok) => {
                seen += 1;
                if seen == n {
                    return Some(tok.kind);
                }
            }
            None => return None,
        }
    }
}

/// `[OPTIONAL] CALL proc(…)` or `[OPTIONAL] CALL [(scope)] { … }`; the
/// `OPTIONAL` goes into the clause node.
fn parse_call_clause(p: &mut Parser) {
    p.skip_trivia();
    // Check if this is CALL { ... } (subquery) or CALL proc() (procedure)
    let after_call = if p.at(SyntaxKind::KW_OPTIONAL) { 2 } else { 1 };
    let next = nth_significant_kind(p, after_call);
    // A procedure always has a name, so `CALL (` starts a subquery scope.
    if next == Some(SyntaxKind::L_BRACE) || next == Some(SyntaxKind::L_PAREN) {
        parse_call_subquery(p);
    } else {
        parse_procedure_call(p);
    }
}

fn parse_procedure_call(p: &mut Parser) {
    // Determine if standalone or in-query based on context
    // For now, parse as standalone call
    p.start_node(SyntaxKind::STANDALONE_CALL);
    if p.eat(SyntaxKind::KW_OPTIONAL) {
        p.skip_trivia();
    }
    p.bump(); // CALL
    p.skip_trivia();
    p.start_node(SyntaxKind::IMPLICIT_PROCEDURE_INVOCATION);
    parse_procedure_name(p);
    p.skip_trivia();
    if p.at(SyntaxKind::L_PAREN) {
        // Explicit: CALL proc(args)
        p.start_node(SyntaxKind::EXPLICIT_PROCEDURE_INVOCATION);
        p.bump(); // L_PAREN
        p.skip_trivia();
        // Arguments
        if !p.at(SyntaxKind::R_PAREN) {
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                expr_bp(p, Prec::MIN);
                p.skip_trivia();
            }
        }
        p.expect(SyntaxKind::R_PAREN);
        p.builder.finish_node();
    }
    // else: Implicit — no parens, just the procedure name
    p.builder.finish_node();
    p.skip_trivia();
    // Optional YIELD
    if p.at(SyntaxKind::KW_YIELD) {
        p.bump();
        p.skip_trivia();
        parse_yield_items(p);
    }
    p.builder.finish_node();
}

fn parse_procedure_name(p: &mut Parser) {
    p.start_node(SyntaxKind::PROCEDURE_NAME);
    // Namespace parts: e.g., db.labels
    loop {
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        if at_name(p) {
            p.bump();
        } else {
            p.expect_one_of(&[Expected::Category(Cow::Borrowed("a procedure name"))]);
        }
        p.builder.finish_node();
        p.skip_trivia();
        if p.at(SyntaxKind::DOT) {
            p.bump();
            p.skip_trivia();
        } else {
            break;
        }
    }
    p.builder.finish_node();
}

fn parse_yield_items(p: &mut Parser) {
    p.start_node(SyntaxKind::YIELD_ITEMS);
    // YIELD * or YIELD field1, field2
    if p.at(SyntaxKind::STAR) {
        p.bump();
    } else {
        parse_yield_item(p);
        p.skip_trivia();
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            parse_yield_item(p);
            p.skip_trivia();
        }
    }
    p.skip_trivia();
    // Optional WHERE
    if p.at(SyntaxKind::KW_WHERE) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    p.builder.finish_node();
}

fn parse_yield_item(p: &mut Parser) {
    p.start_node(SyntaxKind::YIELD_ITEM);
    // procedure field
    p.start_node(SyntaxKind::PROCEDURE_RESULT_FIELD);
    p.start_node(SyntaxKind::SYMBOLIC_NAME);
    if at_name(p) {
        p.bump();
    }
    p.builder.finish_node();
    p.builder.finish_node();
    p.skip_trivia();
    // Optional AS alias
    if p.at(SyntaxKind::KW_AS) {
        p.bump();
        p.skip_trivia();
        if at_name(p) {
            p.start_node(SyntaxKind::VARIABLE);
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            p.builder.finish_node();
        }
    }
    p.builder.finish_node();
}

// ── CALL SUBQUERY ───────────────────────────────────────────────

fn parse_call_subquery(p: &mut Parser) {
    p.start_node(SyntaxKind::CALL_SUBQUERY_CLAUSE);
    if p.eat(SyntaxKind::KW_OPTIONAL) {
        p.skip_trivia();
    }
    p.bump(); // CALL
    p.skip_trivia();
    // `(a, b)`, `(*)` or `()`: Neo4j's `subqueryScope`.
    let scoped = p.at(SyntaxKind::L_PAREN);
    if scoped {
        p.start_node(SyntaxKind::SUBQUERY_SCOPE);
        p.bump();
        p.skip_trivia();
        if !p.eat(SyntaxKind::STAR) && !p.at(SyntaxKind::R_PAREN) {
            loop {
                parse_required_variable(p);
                p.skip_trivia();
                if !p.eat(SyntaxKind::COMMA) {
                    break;
                }
                p.skip_trivia();
            }
        }
        p.skip_trivia();
        p.expect(SyntaxKind::R_PAREN);
        p.builder.finish_node();
        p.skip_trivia();
    }
    // { subquery }
    if p.at(SyntaxKind::L_BRACE) {
        p.bump();
        p.skip_trivia();
        // The inner query, with `UNION`, `NEXT` and `WHEN`, the last two only
        // after a scope; `parse_subquery_body` enters `SUBQUERY_WEIGHT` levels.
        let outer = p.unscoped_call_depth;
        p.unscoped_call_depth = (!scoped).then_some(p.depth + SUBQUERY_WEIGHT);
        parse_subquery_body(p);
        p.unscoped_call_depth = outer;
        p.expect(SyntaxKind::R_BRACE);
    } else {
        p.error_here(&[Expected::Symbol(Cow::Borrowed("{"))]);
    }
    p.skip_trivia();
    // `IN …` after a subquery can only be `IN [n] [CONCURRENT] TRANSACTIONS`.
    if p.at(SyntaxKind::KW_IN) {
        parse_in_transactions(p);
    }
    p.builder.finish_node();
}

/// `IN [n CONCURRENT | CONCURRENT] TRANSACTIONS` and its parameters, in any
/// order (Neo4j's `subqueryInTransactionsParameters`): `OF n ROW[S]`,
/// `ON ERROR CONTINUE | BREAK | FAIL`, `ON ERROR RETRY [FOR d SECONDS]
/// [THEN CONTINUE | BREAK | FAIL]`, `REPORT STATUS AS s`, and (Cypher 25)
/// `DISJOINT BY AUTO | NONE | (exprs)`.
fn parse_in_transactions(p: &mut Parser) {
    p.start_node(SyntaxKind::IN_TRANSACTIONS);
    p.bump(); // IN
    p.skip_trivia();
    if !p.at(SyntaxKind::KW_TRANSACTIONS) {
        // Only `CONCURRENT`: Neo4j's grammar has no `CONCURRENTLY` here.
        if !p.at_bare_word("CONCURRENT") {
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
        }
        if p.at_bare_word("CONCURRENT") {
            p.bump();
            p.skip_trivia();
        } else {
            p.error_here(&[Expected::Keyword(Cow::Borrowed("CONCURRENT"))]);
        }
    }
    p.expect(SyntaxKind::KW_TRANSACTIONS);
    p.skip_trivia();
    loop {
        if p.at_keyword(SyntaxKind::KW_OF) {
            p.bump();
            p.skip_trivia();
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
            if !p.eat(SyntaxKind::KW_ROWS) && !p.at_bare_word("ROW") {
                p.error_here(&[Expected::Keyword(Cow::Borrowed("ROWS"))]);
            } else if p.at_bare_word("ROW") {
                p.bump();
            }
        } else if p.at_keyword(SyntaxKind::KW_ON)
            && p.peek_next_non_trivia() == Some(SyntaxKind::KW_ERROR)
        {
            p.bump(); // ON
            p.skip_trivia();
            p.bump(); // ERROR
            p.skip_trivia();
            if p.at_bare_word("RETRY") {
                p.bump();
                p.skip_trivia();
                let at_mode = |p: &Parser| {
                    p.at(SyntaxKind::KW_CONTINUE)
                        || p.at(SyntaxKind::KW_BREAK)
                        || p.at(SyntaxKind::KW_FAIL)
                };
                if !p.at(SyntaxKind::KW_THEN) && !at_mode(p) && !at_in_transactions_end(p) {
                    p.eat(SyntaxKind::KW_FOR);
                    p.skip_trivia();
                    expr_bp(p, Prec::MIN);
                    p.skip_trivia();
                    if ["SEC", "SECOND", "SECONDS"]
                        .iter()
                        .any(|w| p.at_bare_word(w))
                    {
                        p.bump();
                    } else {
                        p.error_here(&[Expected::Keyword(Cow::Borrowed("SECONDS"))]);
                    }
                    p.skip_trivia();
                }
                if p.eat(SyntaxKind::KW_THEN) {
                    p.skip_trivia();
                    if at_mode(p) {
                        p.bump();
                    } else {
                        p.error_here(&[Expected::Keyword(Cow::Borrowed("CONTINUE"))]);
                    }
                }
            } else if p.at(SyntaxKind::KW_CONTINUE)
                || p.at(SyntaxKind::KW_BREAK)
                || p.at(SyntaxKind::KW_FAIL)
            {
                p.bump();
            } else {
                p.error_here(&[Expected::Keyword(Cow::Borrowed("CONTINUE"))]);
            }
        } else if p.at_bare_word("REPORT") {
            p.bump();
            p.skip_trivia();
            if p.at_bare_word("STATUS") {
                p.bump();
            } else {
                p.error_here(&[Expected::Keyword(Cow::Borrowed("STATUS"))]);
            }
            p.skip_trivia();
            p.expect(SyntaxKind::KW_AS);
            p.skip_trivia();
            parse_required_variable(p);
            p.skip_trivia();
        } else if p.at_bare_word("DISJOINT") {
            p.bump();
            p.skip_trivia();
            p.expect(SyntaxKind::KW_BY);
            p.skip_trivia();
            if p.at_bare_word("AUTO") || p.at(SyntaxKind::KW_NONE) {
                p.bump();
            } else if p.eat(SyntaxKind::L_PAREN) {
                p.skip_trivia();
                expr_bp(p, Prec::MIN);
                p.skip_trivia();
                while p.eat(SyntaxKind::COMMA) {
                    p.skip_trivia();
                    expr_bp(p, Prec::MIN);
                    p.skip_trivia();
                }
                p.expect(SyntaxKind::R_PAREN);
            } else {
                p.error_here(&[Expected::Keyword(Cow::Borrowed("AUTO"))]);
            }
        } else {
            break;
        }
        p.skip_trivia();
    }
    p.builder.finish_node();
}

/// Whether nothing more of `IN TRANSACTIONS` follows: another parameter, a
/// clause, `}`, `;` or the end.
fn at_in_transactions_end(p: &Parser) -> bool {
    p.current_len() == 0
        || p.at(SyntaxKind::R_BRACE)
        || p.at(SyntaxKind::SEMICOLON)
        || p.at_keyword(SyntaxKind::KW_OF)
        || p.at_keyword(SyntaxKind::KW_ON)
        || p.at_bare_word("REPORT")
        || p.at_bare_word("DISJOINT")
        || p.is_clause_start()
        || at_query_end(p)
}

/// Parses the clauses of one single query in braces: until `UNION`, `NEXT`,
/// `WHEN`, `ELSE`, `}` or the end. Returns whether there were any.
fn parse_query_part(p: &mut Parser) -> bool {
    let mut saw_clause = false;
    let mut reported = false;
    loop {
        p.skip_trivia();
        if p.at(SyntaxKind::R_BRACE) || p.current_len() == 0 || at_query_end(p) {
            break;
        }
        if is_clause_start_for_subquery(p) {
            parse_clause(p);
            saw_clause = true;
            reported = false;
        } else {
            skip_stray_token(p, &mut reported);
        }
    }
    saw_clause
}

/// Wraps a token that cannot start a clause of a subquery body in an `ERROR`
/// node, reporting the first of a run of such tokens.
fn skip_stray_token(p: &mut Parser, reported: &mut bool) {
    if !*reported {
        p.error_here(&[Expected::Category(Cow::Borrowed("clause"))]);
        *reported = true;
    }
    p.start_node(SyntaxKind::ERROR);
    p.bump();
    p.builder.finish_node();
}

/// Whether a clause of a subquery body starts here. Neo4j's subquery bodies
/// are `queryWithLocalDefinitions`, so only query clauses, not commands such
/// as `DROP`. `SHOW` is a query clause in Cypher 25
/// (`composableShowCommandClauses`).
fn is_clause_start_for_subquery(p: &Parser) -> bool {
    p.is_clause_start() && !p.at(SyntaxKind::KW_DROP)
}

// ── Schema commands ─────────────────────────────────────────────

/// Whether `CREATE` starts an index command: `CREATE [kind] INDEX`. The kinds
/// `VECTOR` and `BTREE` are not keywords, so they are matched by text.
pub(crate) fn at_create_index(p: &Parser) -> bool {
    let next = p.peek_next_non_trivia();
    matches!(
        next,
        Some(
            SyntaxKind::KW_INDEX
                | SyntaxKind::KW_TEXT
                | SyntaxKind::KW_LOOKUP
                | SyntaxKind::KW_RANGE
                | SyntaxKind::KW_POINT
                | SyntaxKind::KW_FULLTEXT
        )
    ) || {
        let words = peek_texts(p, 2);
        matches!(words.as_slice(), [kind, index]
            if (kind.eq_ignore_ascii_case("VECTOR") || kind.eq_ignore_ascii_case("BTREE"))
                && index.eq_ignore_ascii_case("INDEX"))
    }
}

/// `CREATE [kind] INDEX [name] [IF NOT EXISTS] FOR pattern ON properties
/// [WITH [properties]] [OPTIONS map]` (Neo4j's `createIndex`,
/// `createVectorIndex`, `createFulltextIndex` and `createLookupIndex`). The
/// properties are `(n.a, n.b)`, `n.a`,
/// `EACH [n.a, n.b]` (full-text) or `EACH labels(n)` / `EACH type(r)`
/// (token lookup).
fn parse_create_index(p: &mut Parser) {
    p.start_node(SyntaxKind::CREATE_INDEX);
    p.bump(); // CREATE
    p.skip_trivia();
    if p.at_keyword(SyntaxKind::KW_LOOKUP)
        || p.at_keyword(SyntaxKind::KW_TEXT)
        || p.at_keyword(SyntaxKind::KW_RANGE)
        || p.at_keyword(SyntaxKind::KW_POINT)
        || p.at_keyword(SyntaxKind::KW_FULLTEXT)
        || p.at_bare_word("VECTOR")
        || p.at_bare_word("BTREE")
    {
        if p.at_bare_word("BTREE") {
            p.error_here_with_help(
                &[Expected::Keyword(Cow::Borrowed("INDEX"))],
                "`BTREE` indexes were removed in Neo4j 5; use `RANGE`, `POINT` or `TEXT`",
            );
        }
        p.start_node(SyntaxKind::INDEX_KIND);
        p.bump();
        p.builder.finish_node();
        p.skip_trivia();
    }
    p.expect(SyntaxKind::KW_INDEX);
    p.skip_trivia();
    parse_schema_name_and_if_not_exists(p);
    p.expect(SyntaxKind::KW_FOR);
    p.skip_trivia();
    parse_index_pattern(p);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_ON);
    p.skip_trivia();
    p.eat(SyntaxKind::KW_EACH);
    p.skip_trivia();
    p.start_node(SyntaxKind::PROPERTIES);
    if p.at(SyntaxKind::L_PAREN) || p.at(SyntaxKind::L_BRACKET) {
        let close = if p.at(SyntaxKind::L_PAREN) {
            SyntaxKind::R_PAREN
        } else {
            SyntaxKind::R_BRACKET
        };
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            expr_bp(p, Prec::MIN);
            p.skip_trivia();
        }
        p.expect(close);
    } else {
        expr_bp(p, Prec::MIN);
    }
    p.builder.finish_node();
    p.skip_trivia();
    parse_index_with_properties(p);
    parse_options(p);
    p.builder.finish_node();
}

/// `WITH [n.a, n.b]`, the additional filter properties of a Cypher 25
/// vector index (Neo4j's `withProperties`), if present. It is parsed for
/// every index kind; the AST builder rejects it on other kinds.
fn parse_index_with_properties(p: &mut Parser) {
    if !p.at_keyword(SyntaxKind::KW_WITH) {
        return;
    }
    p.start_node(SyntaxKind::INDEX_WITH_PROPERTIES);
    p.bump(); // WITH
    p.skip_trivia();
    p.expect(SyntaxKind::L_BRACKET);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    while p.eat(SyntaxKind::COMMA) {
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
    p.expect(SyntaxKind::R_BRACKET);
    p.builder.finish_node();
    p.skip_trivia();
}

/// The optional name of an index or constraint and `IF NOT EXISTS`, in this
/// order, as in Neo4j's grammar. `FOR`, `ON` and `IF` end the name position,
/// so `CREATE INDEX FOR …` has none.
fn parse_schema_name_and_if_not_exists(p: &mut Parser) {
    let at_name = !p.at_keyword(SyntaxKind::KW_FOR)
        && !p.at_keyword(SyntaxKind::KW_ON)
        && !p.at_keyword(SyntaxKind::KW_IF);
    if at_name && parse_command_name(p) {
        p.skip_trivia();
    }
    if p.at_keyword(SyntaxKind::KW_IF) {
        parse_if_not_exists(p);
    }
}

/// A name of an index, constraint or database (Neo4j's
/// `commandNameExpression`): a symbolic name, keywords included, or a
/// `$parameter`, in a `SCHEMA_NAME` node. Returns `false`, and consumes
/// nothing, when no name starts here. The caller excludes the keywords that
/// can follow the name.
fn parse_command_name(p: &mut Parser) -> bool {
    if p.at(SyntaxKind::DOLLAR) {
        p.start_node(SyntaxKind::SCHEMA_NAME);
        parse_parameter(p);
        p.builder.finish_node();
    } else if at_name(p) {
        p.start_node(SyntaxKind::SCHEMA_NAME);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
    } else {
        return false;
    }

    true
}

fn parse_if_not_exists(p: &mut Parser) {
    p.bump(); // IF
    p.skip_trivia();
    p.expect(SyntaxKind::KW_NOT);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_EXISTS);
    p.skip_trivia();
}

/// `OPTIONS map` or `OPTIONS $param`, if present.
fn parse_options(p: &mut Parser) {
    if p.at_keyword(SyntaxKind::KW_OPTIONS) {
        p.bump();
        p.skip_trivia();
        parse_options_clause(p);
        p.skip_trivia();
    }
}

/// The pattern of an index or constraint: `(n:Label)`, `(n)` (token
/// lookup), or `()-[r:TYPE]-()` with optional arrows; full-text indexes list
/// several labels or types with `|`.
fn parse_index_pattern(p: &mut Parser) {
    if !p.at(SyntaxKind::L_PAREN) {
        p.error_here(&[Expected::Symbol(Cow::Borrowed("("))]);
        return;
    }
    p.start_node(SyntaxKind::NODE_PATTERN);
    p.bump();
    p.skip_trivia();
    // A relationship pattern starts with `()`; a node pattern names its
    // variable, as every index and constraint pattern does.
    let relationship = p.at(SyntaxKind::R_PAREN);
    if !relationship {
        parse_required_variable(p);
        p.skip_trivia();
    }
    if p.at(SyntaxKind::COLON) {
        p.start_node(SyntaxKind::NODE_LABELS);
        p.bump();
        p.skip_trivia();
        parse_schema_names(p, SyntaxKind::NODE_LABEL, SyntaxKind::LABEL_NAME);
        p.builder.finish_node();
    }
    p.expect(SyntaxKind::R_PAREN);
    p.builder.finish_node();
    p.skip_trivia();
    if !relationship {
        return;
    }
    parse_schema_arrow_line(p, true);
    p.start_node(SyntaxKind::RELATIONSHIP_DETAIL);
    p.expect(SyntaxKind::L_BRACKET);
    p.skip_trivia();
    parse_required_variable(p);
    p.skip_trivia();
    if p.at(SyntaxKind::COLON) {
        p.start_node(SyntaxKind::RELATIONSHIP_TYPES);
        p.bump();
        p.skip_trivia();
        parse_schema_names(p, SyntaxKind::REL_TYPE_NAME, SyntaxKind::REL_TYPE_NAME);
        p.builder.finish_node();
    }
    p.expect(SyntaxKind::R_BRACKET);
    p.builder.finish_node();
    p.skip_trivia();
    parse_schema_arrow_line(p, false);
    p.start_node(SyntaxKind::NODE_PATTERN);
    p.expect(SyntaxKind::L_PAREN);
    p.skip_trivia();
    p.expect(SyntaxKind::R_PAREN);
    p.builder.finish_node();
}

/// One side of `()-[r]-()`: `-`, `<-` before the brackets (`left`), or
/// `-`, `->` after them. The arrow is only read; an index or constraint
/// covers relationships in both directions.
fn parse_schema_arrow_line(p: &mut Parser, left: bool) {
    match p.current_kind() {
        SyntaxKind::ARROW_LEFT if left => p.bump(),
        SyntaxKind::ARROW_RIGHT if !left => p.bump(),
        SyntaxKind::LT if left => {
            p.bump();
            p.expect(SyntaxKind::MINUS);
        }
        SyntaxKind::MINUS | SyntaxKind::DASH => {
            p.bump();
            if !left {
                p.eat(SyntaxKind::GT);
            }
        }
        _ => p.error_here(&[Expected::Symbol(Cow::Borrowed("-"))]),
    }
    p.skip_trivia();
}

/// `A | B | …`: label or type names, each in an `outer` node holding an
/// `inner` node holding the symbolic name (`inner == outer` nests once).
fn parse_schema_names(p: &mut Parser, outer: SyntaxKind, inner: SyntaxKind) {
    loop {
        if at_name(p) {
            p.start_node(outer);
            if inner != outer {
                p.start_node(inner);
            }
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            if inner != outer {
                p.builder.finish_node();
            }
            p.builder.finish_node();
        } else {
            p.error_here(&[Expected::Category(Cow::Borrowed("a name"))]);
            return;
        }
        p.skip_trivia();
        if !p.eat(SyntaxKind::PIPE) {
            return;
        }
        p.skip_trivia();
    }
}

fn parse_options_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::OPTIONS_CLAUSE);
    if p.at(SyntaxKind::L_BRACE) {
        p.start_node(SyntaxKind::MAP_LITERAL);
        p.bump();
        p.skip_trivia();
        if !p.at(SyntaxKind::R_BRACE) {
            parse_map_entry(p);
            p.skip_trivia();
            while p.eat(SyntaxKind::COMMA) {
                p.skip_trivia();
                parse_map_entry(p);
                p.skip_trivia();
            }
        }
        p.expect(SyntaxKind::R_BRACE);
        p.builder.finish_node();
    } else if p.at(SyntaxKind::DOLLAR) {
        expr_bp(p, Prec::POSTFIX);
    } else {
        p.error_here(&[Expected::Symbol(Cow::Borrowed("{"))]);
    }
    p.builder.finish_node();
}

/// `CREATE CONSTRAINT [name] [IF NOT EXISTS] FOR pattern REQUIRE properties
/// kind [OPTIONS map]` (Neo4j's `createConstraint`; `ON` is the older
/// spelling of `FOR`). The kind is `IS [NODE | RELATIONSHIP | REL] UNIQUE`,
/// `IS [NODE | RELATIONSHIP | REL] KEY`, `IS NOT NULL`, or a property type
/// after `::`, `IS ::` or `IS TYPED`.
fn parse_create_constraint(p: &mut Parser) {
    p.start_node(SyntaxKind::CREATE_CONSTRAINT);
    p.bump(); // CREATE
    p.skip_trivia();
    p.expect(SyntaxKind::KW_CONSTRAINT);
    p.skip_trivia();
    parse_schema_name_and_if_not_exists(p);
    if p.at_keyword(SyntaxKind::KW_ON) {
        p.error_here_with_help(
            &[Expected::Keyword(Cow::Borrowed("FOR"))],
            "`CREATE CONSTRAINT … ON …` was removed in Neo4j 5; write `FOR`",
        );
        p.bump();
    } else {
        p.expect(SyntaxKind::KW_FOR);
    }
    p.skip_trivia();
    parse_index_pattern(p);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_REQUIRE);
    p.skip_trivia();
    // The properties stop before `IS` and `::`, which start the kind.
    p.start_node(SyntaxKind::PROPERTIES);
    if p.at(SyntaxKind::L_PAREN) {
        p.bump();
        p.skip_trivia();
        parse_constraint_property(p);
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            parse_constraint_property(p);
        }
        p.expect(SyntaxKind::R_PAREN);
    } else {
        parse_constraint_property(p);
    }
    p.builder.finish_node();
    p.skip_trivia();
    parse_constraint_kind(p);
    p.skip_trivia();
    parse_options(p);
    p.builder.finish_node();
}

/// `variable.property` (Neo4j's `variable property`); a general expression
/// would read the `::` of a type constraint as a label.
fn parse_constraint_property(p: &mut Parser) {
    parse_required_variable(p);
    p.skip_trivia();
    if p.at(SyntaxKind::DOT) {
        parse_property_lookup(p);
    } else {
        p.error_here(&[Expected::Symbol(Cow::Borrowed("."))]);
    }
    p.skip_trivia();
}

fn parse_constraint_kind(p: &mut Parser) {
    p.start_node(SyntaxKind::CONSTRAINT_KIND);
    if p.at(SyntaxKind::COLON) {
        p.bump();
        p.expect(SyntaxKind::COLON);
        p.skip_trivia();
        parse_type_expr(p);
    } else if p.eat(SyntaxKind::KW_IS) {
        p.skip_trivia();
        if p.at(SyntaxKind::COLON) {
            p.bump();
            p.expect(SyntaxKind::COLON);
            p.skip_trivia();
            parse_type_expr(p);
        } else if p.at_bare_word("TYPED") {
            p.bump();
            p.skip_trivia();
            parse_type_expr(p);
        } else if p.eat(SyntaxKind::KW_NOT) {
            p.skip_trivia();
            p.expect(SyntaxKind::NULL_KW);
        } else {
            if p.at(SyntaxKind::KW_NODE) || p.at_bare_word("RELATIONSHIP") || p.at_bare_word("REL")
            {
                p.bump();
                p.skip_trivia();
            }
            if !p.eat(SyntaxKind::KW_UNIQUE) && !p.eat(SyntaxKind::KW_KEY) {
                p.error_here(&[
                    Expected::Keyword(Cow::Borrowed("UNIQUE")),
                    Expected::Keyword(Cow::Borrowed("KEY")),
                ]);
            }
        }
    } else {
        p.error_here(&[
            Expected::Keyword(Cow::Borrowed("IS")),
            Expected::Symbol(Cow::Borrowed("::")),
        ]);
    }
    p.builder.finish_node();
}

/// Whether the statement at the current position is an administration
/// command that decypher has no AST for (Neo4j's `command` rule): users,
/// roles, privileges, databases, aliases, servers, transactions, settings,
/// and `SHOW` kinds other than the plain `INDEXES`, `CONSTRAINTS`,
/// `FUNCTIONS`, `PROCEDURES` and `DATABASES`. Such a command is kept as
/// written (see [`parse_admin_command`]).
pub(crate) fn at_admin_command(p: &Parser) -> bool {
    const STARTS: &[&str] = &[
        "TERMINATE",
        "GRANT",
        "DENY",
        "REVOKE",
        "ENABLE",
        "ALTER",
        "RENAME",
        "DEALLOCATE",
        "REALLOCATE",
        "DRYRUN",
    ];
    if STARTS.iter().any(|w| p.at_bare_word(w)) {
        return true;
    }
    let next = p.peek_next_non_trivia();
    // `START DATABASE` / `STOP DATABASE`; other uses of these words are no
    // command.
    if (p.at_bare_word("START") || p.at_bare_word("STOP")) && next == Some(SyntaxKind::KW_DATABASE)
    {
        return true;
    }
    let next_word = peek_texts(p, 1)
        .first()
        .map(|w| w.to_ascii_uppercase())
        .unwrap_or_default();
    if p.at(SyntaxKind::KW_SHOW) {
        // The modelled kinds, with nothing between `SHOW` and the kind. A
        // bare `SHOW` is left to `parse_show_clause`, which reports it.
        return !matches!(
            next,
            None | Some(
                SyntaxKind::SEMICOLON
                    | SyntaxKind::KW_INDEX
                    | SyntaxKind::KW_INDEXES
                    | SyntaxKind::KW_CONSTRAINT
                    | SyntaxKind::KW_CONSTRAINTS
                    | SyntaxKind::KW_FUNCTIONS
                    | SyntaxKind::KW_PROCEDURES
                    | SyntaxKind::KW_DATABASE
                    | SyntaxKind::KW_DATABASES
            )
        );
    }
    if p.at(SyntaxKind::KW_CREATE) || p.at(SyntaxKind::KW_DROP) {
        return matches!(
            next,
            Some(SyntaxKind::KW_OR | SyntaxKind::KW_DATABASE | SyntaxKind::KW_DATABASES)
        ) || matches!(
            next_word.as_str(),
            "COMPOSITE" | "ALIAS" | "USER" | "ROLE" | "AUTH" | "SERVER"
        );
    }
    false
}

/// An administration command without an AST (see [`at_admin_command`]): its
/// tokens up to the next `;` form a `SCHEMA_COMMAND` node, which the AST
/// keeps as text.
pub(crate) fn parse_admin_command(p: &mut Parser) {
    p.start_node(SyntaxKind::SCHEMA_COMMAND);
    while p.current_len() > 0 && !p.at(SyntaxKind::SEMICOLON) {
        p.bump();
    }
    p.builder.finish_node();
}

fn parse_drop_clause(p: &mut Parser) {
    p.skip_trivia();
    let next = p.peek_next_non_trivia();
    match next {
        Some(SyntaxKind::KW_INDEX) => {
            parse_drop_schema(p, SyntaxKind::DROP_INDEX, SyntaxKind::KW_INDEX);
        }
        Some(SyntaxKind::KW_CONSTRAINT) => {
            parse_drop_schema(p, SyntaxKind::DROP_CONSTRAINT, SyntaxKind::KW_CONSTRAINT);
        }
        Some(SyntaxKind::KW_DATABASE) | Some(SyntaxKind::KW_DATABASES) => parse_admin_command(p),
        _ => {
            p.start_node(SyntaxKind::ERROR);
            p.bump(); // DROP
            p.skip_trivia();
            p.error_here(&[
                Expected::Keyword(Cow::Borrowed("INDEX")),
                Expected::Keyword(Cow::Borrowed("CONSTRAINT")),
                Expected::Keyword(Cow::Borrowed("DATABASE")),
            ]);
            p.builder.finish_node();
        }
    }
}

/// `DROP INDEX name [IF EXISTS]` or `DROP CONSTRAINT name [IF EXISTS]`
/// (Neo4j's `dropIndex` / `dropConstraint`), in a `node` node; `keyword`
/// is `INDEX` or `CONSTRAINT`. The name is required.
fn parse_drop_schema(p: &mut Parser, node: SyntaxKind, keyword: SyntaxKind) {
    p.start_node(node);
    p.bump(); // DROP
    p.skip_trivia();
    p.expect(keyword);
    p.skip_trivia();
    // Optional CONCURRENTLY
    if p.at_keyword(SyntaxKind::KW_CONCURRENTLY) {
        p.bump();
        p.skip_trivia();
    }

    parse_drop_schema_name(p);
    p.skip_trivia();
    // Optional IF EXISTS
    if p.at_keyword(SyntaxKind::KW_IF) {
        p.bump();
        p.skip_trivia();
        p.expect(SyntaxKind::KW_EXISTS);
    }
    p.builder.finish_node();
}

/// The required name of a `DROP INDEX` or `DROP CONSTRAINT` command. `IF`
/// before `EXISTS` starts the clause after the name. `ON` before `:` or
/// `(` is the form that Neo4j 5 removed, which a help note points out.
fn parse_drop_schema_name(p: &mut Parser) {
    let next = p.peek_next_non_trivia();
    let expected = [Expected::Category(Cow::Borrowed("a name"))];
    if p.at_keyword(SyntaxKind::KW_ON)
        && matches!(next, Some(SyntaxKind::COLON | SyntaxKind::L_PAREN))
    {
        p.error_here_with_help(
            &expected,
            "`DROP … ON …` was removed in Neo4j 5; drop the index or constraint by its name",
        );
    } else if (p.at_keyword(SyntaxKind::KW_IF) && next == Some(SyntaxKind::KW_EXISTS))
        || !parse_command_name(p)
    {
        p.error_here(&expected);
    }
}

// ── SHOW clause ─────────────────────────────────────────────────

/// `SHOW kind [YIELD … | WHERE expr]` (Neo4j's `showCommandYieldWhere`). A
/// `RETURN` after it is a clause of its own, so a `SHOW` composes with other
/// clauses (Cypher 25). A `WHERE` without `YIELD` is a direct child of the
/// `SHOW_CLAUSE` node.
fn parse_show_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::SHOW_CLAUSE);
    p.bump(); // SHOW
    p.skip_trivia();
    // SHOW kind: INDEXES, CONSTRAINTS, DATABASES, PROCEDURES, FUNCTIONS, etc.
    parse_show_kind(p);
    p.skip_trivia();
    parse_show_yield_or_where(p);
    p.builder.finish_node();
}

/// The `YIELD …` or `WHERE expr` of a `SHOW` or `TERMINATE` command, if
/// any (Neo4j's `showCommandYieldWhere`).
fn parse_show_yield_or_where(p: &mut Parser) {
    if p.at(SyntaxKind::KW_YIELD) {
        p.bump();
        p.skip_trivia();
        parse_show_yield(p);
    } else if p.at(SyntaxKind::KW_WHERE) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
    }
}

/// Whether `TERMINATE TRANSACTION(S)` starts a clause here (Cypher 25's
/// composable `terminateCommand`). `TERMINATE` is no keyword, so the word
/// after it decides.
pub(crate) fn at_terminate_clause(p: &Parser) -> bool {
    p.at_bare_word("TERMINATE")
        && peek_texts(p, 1).first().is_some_and(|word| {
            word.eq_ignore_ascii_case("TRANSACTION") || word.eq_ignore_ascii_case("TRANSACTIONS")
        })
}

/// `TERMINATE TRANSACTION(S) ids [YIELD … | WHERE expr]` as a clause, in a
/// `SHOW_CLAUSE` node whose `SHOW_KIND` holds `TRANSACTIONS` and the ids.
fn parse_terminate_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::SHOW_CLAUSE);
    p.bump(); // TERMINATE
    p.skip_trivia();
    p.start_node(SyntaxKind::SHOW_KIND);
    p.bump(); // TRANSACTION(S)
    p.skip_trivia();
    parse_show_arguments(p);
    p.builder.finish_node();
    p.skip_trivia();
    parse_show_yield_or_where(p);
    p.builder.finish_node();
}

/// The words of a `SHOW` kind that decypher keeps as text (Cypher 25's
/// `composableShowCommandClauses`): `RANGE INDEXES`, `NODE KEY
/// CONSTRAINTS`, `BUILT IN FUNCTIONS`, `CURRENT GRAPH TYPE AS GRAPH`,
/// `TRANSACTIONS`, `SETTINGS`, `HOME DATABASE`, ….
const SHOW_KIND_WORDS: &[&str] = &[
    "ALL",
    "FULLTEXT",
    "LOOKUP",
    "POINT",
    "RANGE",
    "TEXT",
    "VECTOR",
    "INDEX",
    "INDEXES",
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
    "CONSTRAINT",
    "CONSTRAINTS",
    "CURRENT",
    "USER",
    "GRAPH",
    "AS",
    "BUILT",
    "IN",
    "DEFINED",
    "FUNCTION",
    "FUNCTIONS",
    "PROCEDURE",
    "PROCEDURES",
    "TRANSACTION",
    "TRANSACTIONS",
    "SETTING",
    "SETTINGS",
    "DEFAULT",
    "HOME",
    "DATABASE",
];

/// The words of a `SHOW` kind from [`SHOW_KIND_WORDS`], then the ids of
/// `TRANSACTIONS` or the names of `SETTINGS`, or the `EXECUTABLE BY …` of
/// `FUNCTIONS` and `PROCEDURES`. Returns whether there was a word.
fn parse_show_kind_words(p: &mut Parser) -> bool {
    let mut last = None;
    while let Some(word) = SHOW_KIND_WORDS.iter().find(|w| p.at_word(w)) {
        last = Some(*word);
        p.bump();
        p.skip_trivia();
    }
    match last {
        Some("TRANSACTION" | "TRANSACTIONS" | "SETTING" | "SETTINGS") => {
            if !at_show_kind_end(p) {
                parse_show_arguments(p);
            }
        }
        Some("FUNCTION" | "FUNCTIONS" | "PROCEDURE" | "PROCEDURES") => {
            parse_show_executable_by(p);
        }
        _ => {}
    }

    last.is_some()
}

/// Whether the `SHOW` kind ends here, before its `YIELD` or `WHERE`, the
/// next clause or the end of the query.
fn at_show_kind_end(p: &Parser) -> bool {
    p.current_len() == 0
        || p.is_clause_start()
        || p.at_bare_word("NEXT")
        || matches!(
            p.current_kind(),
            SyntaxKind::KW_YIELD
                | SyntaxKind::KW_WHERE
                | SyntaxKind::KW_UNION
                | SyntaxKind::SEMICOLON
                | SyntaxKind::R_BRACE
        )
}

/// The ids of `SHOW`/`TERMINATE TRANSACTIONS` or the names of `SHOW
/// SETTINGS`: expressions separated by commas (Neo4j's
/// `stringsOrExpression`).
fn parse_show_arguments(p: &mut Parser) {
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    while p.eat(SyntaxKind::COMMA) {
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
        p.skip_trivia();
    }
}

/// What a `SHOW` command shows, in a `SHOW_KIND` node: the kind keyword and
/// what belongs to it (a database name, `EXECUTABLE BY …`).
fn parse_show_kind(p: &mut Parser) {
    p.start_node(SyntaxKind::SHOW_KIND);
    if p.at_keyword(SyntaxKind::KW_PROCEDURES) || p.at_keyword(SyntaxKind::KW_FUNCTIONS) {
        p.bump();
        p.skip_trivia();
        parse_show_executable_by(p);
    } else if p.at(SyntaxKind::KW_INDEX)
        || p.at(SyntaxKind::KW_INDEXES)
        || p.at(SyntaxKind::KW_CONSTRAINT)
        || p.at(SyntaxKind::KW_CONSTRAINTS)
        || p.at_keyword(SyntaxKind::KW_DATABASES)
        || p.at_keyword(SyntaxKind::KW_TYPES)
    {
        p.bump();
    } else if p.at_keyword(SyntaxKind::KW_DATABASE) {
        // `SHOW DATABASE [name | $param]`; the name is optional.
        p.bump();
        p.skip_trivia();
        let at_clause =
            p.at(SyntaxKind::KW_YIELD) || p.at(SyntaxKind::KW_WHERE) || p.at(SyntaxKind::KW_RETURN);
        if !at_clause {
            parse_command_name(p);
        }
    } else if p.at_keyword(SyntaxKind::KW_PROPERTY)
        && p.peek_next_non_trivia() == Some(SyntaxKind::KW_GRAPH)
    {
        p.bump();
        p.skip_trivia();
        if p.at_keyword(SyntaxKind::KW_GRAPH) {
            p.bump();
            p.skip_trivia();
            if p.at(SyntaxKind::L_PAREN) {
                p.bump();
                p.skip_trivia();
                if at_name(p) {
                    p.start_node(SyntaxKind::VARIABLE);
                    p.start_node(SyntaxKind::SYMBOLIC_NAME);
                    p.bump();
                    p.builder.finish_node();
                    p.builder.finish_node();
                }
                p.skip_trivia();
                p.expect(SyntaxKind::R_PAREN);
            }
        }
    } else if p.at_keyword(SyntaxKind::KW_ACCESS) {
        p.bump();
        p.skip_trivia();
        p.eat(SyntaxKind::KW_FOR);
        p.skip_trivia();
        if at_name(p) {
            p.start_node(SyntaxKind::VARIABLE);
            p.start_node(SyntaxKind::SYMBOLIC_NAME);
            p.bump();
            p.builder.finish_node();
            p.builder.finish_node();
        }
    } else if parse_show_kind_words(p) {
        // A kind kept as text; the AST builder checks its words.
    } else if p.current_len() > 0 && !p.at(SyntaxKind::SEMICOLON) {
        // Generic - just bump the token
        p.bump();
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("what to show"))]);
    }
    p.builder.finish_node();
}

/// The optional `EXECUTABLE [BY (CURRENT USER | name)]` of `SHOW FUNCTIONS`
/// and `SHOW PROCEDURES` (Neo4j's `executableBy`). `BY CURRENT` without
/// `USER` names a user called `CURRENT`, as in Neo4j. The user name is a
/// `SYMBOLIC_NAME` node.
fn parse_show_executable_by(p: &mut Parser) {
    if !p.at_bare_word("EXECUTABLE") {
        return;
    }

    p.bump();
    p.skip_trivia();
    if !p.eat(SyntaxKind::KW_BY) {
        return;
    }

    p.skip_trivia();
    let current_user = p.at_bare_word("CURRENT")
        && peek_texts(p, 1)
            .first()
            .is_some_and(|word| word.eq_ignore_ascii_case("USER"));
    if current_user {
        p.bump();
        p.skip_trivia();
        p.bump(); // USER
    } else if at_name(p) {
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
    } else {
        p.error_here(&[
            Expected::Category(Cow::Borrowed("a user name")),
            Expected::Keyword(Cow::Borrowed("CURRENT USER")),
        ]);
    }
}

/// The items after a `SHOW` command's `YIELD`, then `ORDER BY`, `SKIP` /
/// `OFFSET`, `LIMIT` and `WHERE`, in that order (Neo4j's `yieldClause`), in
/// a `SHOW_RETURN` node.
fn parse_show_yield(p: &mut Parser) {
    p.start_node(SyntaxKind::SHOW_RETURN);
    if p.at(SyntaxKind::STAR) {
        p.bump();
    } else {
        parse_yield_item(p);
        p.skip_trivia();
        while p.eat(SyntaxKind::COMMA) {
            p.skip_trivia();
            parse_yield_item(p);
            p.skip_trivia();
        }
    }
    p.skip_trivia();
    // shortcut: SKIP and LIMIT take any expression, as Neo4j 2026.x does
    // before a RETURN; Neo4j 5 takes only an integer literal here.
    parse_order_skip_limit(p);
    // Optional WHERE
    if p.at(SyntaxKind::KW_WHERE) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
    }
    p.builder.finish_node();
}

// ── USE clause ──────────────────────────────────────────────────

fn parse_use_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::USE_CLAUSE);
    p.bump(); // USE
    p.skip_trivia();
    // `USE GRAPH name` (Neo4j's `useClause`). `GRAPH` before `.` is the
    // namespace of `graph.byName(…)`, and alone it names a graph.
    // A keyword can name a graph too (`USE GRAPH index`), unless it starts
    // the next clause or query (`USE graph MATCH …`, `USE graph LET x = …`
    // and `USE graph NEXT …` use a graph named `graph`).
    if p.at(SyntaxKind::KW_GRAPH) && {
        let next = p.lookahead();
        at_name(&next) && !next.is_clause_start() && !at_query_end(&next)
    } {
        p.bump();
        p.skip_trivia();
    }
    if at_name(p) && p.peek_next_non_trivia() == Some(SyntaxKind::L_BRACE) {
        // `USE g { … }`: the brace starts a query, not a map projection.
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
        p.builder.finish_node();
        return;
    }
    // A graph name (`db`, `composite.part`) or a graph function call
    // (`graph.byName('g')`), parsed as an expression and checked by the AST
    // builder.
    expr_bp(p, Prec::POSTFIX);
    p.builder.finish_node();
}

fn parse_load_csv_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::LOAD_CSV_CLAUSE);
    p.bump(); // LOAD
    p.skip_trivia();
    p.expect(SyntaxKind::KW_CSV);
    p.skip_trivia();
    // Optional WITH HEADERS
    if p.at_keyword(SyntaxKind::KW_WITH) {
        p.bump(); // WITH
        p.skip_trivia();
        p.expect(SyntaxKind::KW_HEADERS);
        p.skip_trivia();
    }
    p.expect(SyntaxKind::KW_FROM);
    p.skip_trivia();
    expr_bp(p, Prec::MIN);
    p.skip_trivia();
    p.expect(SyntaxKind::KW_AS);
    p.skip_trivia();
    parse_required_variable(p);
    p.skip_trivia();
    if p.at_keyword(SyntaxKind::KW_FIELDTERMINATOR) {
        p.bump();
        p.skip_trivia();
        expr_bp(p, Prec::MIN);
    }
    p.builder.finish_node();
}

fn parse_finish_clause(p: &mut Parser) {
    p.start_node(SyntaxKind::FINISH_CLAUSE);
    p.bump(); // FINISH
    p.builder.finish_node();
}

// ── Helpers ─────────────────────────────────────────────────────

/// A variable that the grammar requires, in a `VARIABLE` node. A missing one
/// is reported as "expected variable".
fn parse_required_variable(p: &mut Parser) {
    if at_name(p) {
        p.start_node(SyntaxKind::VARIABLE);
        p.start_node(SyntaxKind::SYMBOLIC_NAME);
        p.bump();
        p.builder.finish_node();
        p.builder.finish_node();
    } else {
        p.error_here(&[Expected::Category(Cow::Borrowed("variable"))]);
    }
}

fn is_keyword_as_name(p: &Parser) -> bool {
    keyword_can_be_name(p.current_kind())
}

/// Whether the current token is any keyword, the literals `TRUE`, `FALSE`
/// and `NULL` included. Neo4j's `symbolicNameString` admits all of them as
/// a label, relationship type or property key, where the position leaves no
/// other reading (`n.null`, `:Where`, `:TRUE`).
fn at_any_keyword(p: &Parser) -> bool {
    is_keyword_as_name(p)
        || matches!(
            p.current_kind(),
            SyntaxKind::TRUE_KW | SyntaxKind::FALSE_KW | SyntaxKind::NULL_KW | SyntaxKind::KW_WHERE
        )
}

/// Whether the keyword `kind` may start a function call or the namespace of
/// one, as an identifier can (`count(n)`, `type(r)`). `range` and `point`
/// are also `CREATE … INDEX` keywords, and `graph` a `USE` keyword. The
/// printer leaves these bare in that position and quotes other keywords.
pub(crate) fn keyword_starts_call(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::KW_COUNT
            | SyntaxKind::KW_TYPE
            | SyntaxKind::KW_KEY
            | SyntaxKind::KW_RANGE
            | SyntaxKind::KW_POINT
            | SyntaxKind::KW_GRAPH
    )
}

/// Whether the non-reserved keyword `kind` may be used as a name (variable,
/// alias, label, property key, …).
pub(crate) fn keyword_can_be_name(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::KW_ACCESS
            | SyntaxKind::KW_ADD
            | SyntaxKind::KW_ALL
            | SyntaxKind::KW_AND
            | SyntaxKind::KW_ANY
            | SyntaxKind::KW_AS
            | SyntaxKind::KW_ASC
            | SyntaxKind::KW_ASCENDING
            | SyntaxKind::KW_BREAK
            | SyntaxKind::KW_BY
            | SyntaxKind::KW_CALL
            | SyntaxKind::KW_CASE
            | SyntaxKind::KW_CONTAINS
            | SyntaxKind::KW_CONTINUE
            | SyntaxKind::KW_CONSTRAINT
            | SyntaxKind::KW_CONSTRAINTS
            | SyntaxKind::KW_CREATE
            | SyntaxKind::KW_DATABASE
            | SyntaxKind::KW_DATABASES
            | SyntaxKind::KW_DELETE
            | SyntaxKind::KW_DESC
            | SyntaxKind::KW_DESCENDING
            | SyntaxKind::KW_DETACH
            | SyntaxKind::KW_DISTINCT
            | SyntaxKind::KW_DO
            | SyntaxKind::KW_DROP
            | SyntaxKind::KW_ELSE
            | SyntaxKind::KW_END
            | SyntaxKind::KW_ENDS
            | SyntaxKind::KW_ERROR
            | SyntaxKind::KW_EXISTS
            | SyntaxKind::KW_EXTRACT
            | SyntaxKind::KW_FAIL
            | SyntaxKind::KW_FILTER
            | SyntaxKind::KW_FOR
            | SyntaxKind::KW_FOREACH
            | SyntaxKind::KW_EACH
            | SyntaxKind::KW_FUNCTIONS
            | SyntaxKind::KW_GRAPH
            | SyntaxKind::KW_FULLTEXT
            | SyntaxKind::KW_IF
            | SyntaxKind::KW_IN
            | SyntaxKind::KW_INDEX
            | SyntaxKind::KW_INDEXES
            | SyntaxKind::KW_IS
            | SyntaxKind::KW_KEY
            | SyntaxKind::KW_LIMIT
            | SyntaxKind::KW_LOOKUP
            | SyntaxKind::KW_MANDATORY
            | SyntaxKind::KW_MATCH
            | SyntaxKind::KW_MERGE
            | SyntaxKind::KW_NODE
            | SyntaxKind::KW_NONE
            | SyntaxKind::KW_NOT
            | SyntaxKind::KW_OF
            | SyntaxKind::KW_ON
            | SyntaxKind::KW_OPTIONAL
            | SyntaxKind::KW_OPTIONS
            | SyntaxKind::KW_OR
            | SyntaxKind::KW_ORDER
            | SyntaxKind::KW_POINT
            | SyntaxKind::KW_PROCEDURES
            | SyntaxKind::KW_PROPERTY
            | SyntaxKind::KW_RANGE
            | SyntaxKind::KW_REDUCE
            | SyntaxKind::KW_REMOVE
            | SyntaxKind::KW_REQUIRE
            | SyntaxKind::KW_RETURN
            | SyntaxKind::KW_ROWS
            | SyntaxKind::KW_SCALAR
            | SyntaxKind::KW_SET
            | SyntaxKind::KW_SHOW
            | SyntaxKind::KW_SINGLE
            | SyntaxKind::KW_SKIP
            | SyntaxKind::KW_STARTS
            | SyntaxKind::KW_TEXT
            | SyntaxKind::KW_THEN
            | SyntaxKind::KW_TRANSACTIONS
            | SyntaxKind::KW_TYPE
            | SyntaxKind::KW_TYPES
            | SyntaxKind::KW_UNION
            | SyntaxKind::KW_UNIQUE
            | SyntaxKind::KW_UNWIND
            | SyntaxKind::KW_USE
            | SyntaxKind::KW_WHEN
            | SyntaxKind::KW_WHERE
            | SyntaxKind::KW_WITH
            | SyntaxKind::KW_XOR
            | SyntaxKind::KW_YIELD
            | SyntaxKind::KW_COUNT
            | SyntaxKind::KW_IN_TRANSACTIONS
            | SyntaxKind::KW_CONCURRENTLY
            | SyntaxKind::KW_FROM
            | SyntaxKind::KW_HEADERS
            | SyntaxKind::KW_LOAD
            | SyntaxKind::KW_CSV
            | SyntaxKind::KW_FINISH
            | SyntaxKind::KW_FIELDTERMINATOR
    )
}
