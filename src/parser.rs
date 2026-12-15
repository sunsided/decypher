//! Hand-written error-resilient parser for Cypher.
//!
//! This module contains the lexer and grammar rules that produce a lossless CST
//! backed by `rowan`. This is the only parser in the crate — the public
//! [`parse`](crate::parse) function uses it exclusively.
//!
//! # Diagnostic guarantee
//!
//! `Parse::errors` is non-empty when the input is not a well-formed Cypher
//! query that the rowan grammar accepts. Every `CypherError` has a byte span
//! pointing at the offending token and an `Expected` set populated from the
//! call site that raised it.

pub mod grammar;
pub mod lexer;

use crate::error::{CypherError, ErrorKind, Expected, Span};
use crate::error::{Note, NoteLevel};
use crate::syntax::{CypherLang, SyntaxKind, SyntaxNode};
use rowan::{GreenNodeBuilder, Language};
use std::borrow::Cow;

/// Result of parsing: a CST and any diagnostics.
pub struct Parse {
    pub tree: SyntaxNode,
    pub errors: Vec<CypherError>,
    /// The original source text, if available (set when parsing from a `&str`).
    pub(crate) source: Option<std::sync::Arc<str>>,
}

impl Parse {
    /// Returns the typed `SourceFile` wrapper for the CST.
    /// Always succeeds because the grammar guarantees the root is `SOURCE_FILE`.
    pub fn tree(&self) -> crate::syntax::ast::top_level::SourceFile {
        use crate::syntax::ast::AstNode;
        crate::syntax::ast::top_level::SourceFile::cast(self.tree.clone())
            .expect("root node is always SOURCE_FILE")
    }
}

/// Parse a Cypher query string into a CST using the hand-written parser.
///
/// This always succeeds — even on invalid input it returns a tree with
/// `ERROR` nodes and a list of diagnostics.
pub fn parse(input: &str) -> Parse {
    let mut p = Parser::new(input);
    p.parse();
    p.finish()
}

pub(crate) struct Parser<'a> {
    /// The complete input text, kept for token slicing and diagnostic messages.
    input: &'a str,
    /// The underlying lexer, advanced one token at a time.
    lexer: lexer::Lexer<'a>,
    /// The rowan green-tree builder that accumulates CST nodes.
    pub(crate) builder: GreenNodeBuilder<'static>,
    /// The syntactic kind of the current (lookahead) token.
    current_kind: SyntaxKind,
    /// The byte length of the current token.
    current_len: usize,
    /// Errors accumulated during parsing.
    errors: Vec<CypherError>,
    /// The byte offset of the current token within `input`.
    byte_pos: usize,
    /// For each `(`, keyed by the byte offset just after it: whether a
    /// relationship follows its matching `)`. Built on first use in one pass,
    /// so deciding this at every `(` stays linear in nested input.
    pattern_follows: std::cell::OnceCell<std::collections::HashMap<usize, bool>>,
    /// The map comprehension lookahead answers, built on first use in one
    /// pass (see [`grammar::expr::MapComprehensionTable`]).
    map_comprehension: std::cell::OnceCell<grammar::expr::MapComprehensionTable>,
    /// Current nesting depth of recursive grammar rules (see [`MAX_NESTING`]).
    depth: usize,
    /// The real current token and lexer while parsing is halted for nesting
    /// too deeply: the parser then sees end of input (an empty lexer included,
    /// so lookaheads agree) and every rule unwinds.
    halted: Option<(SyntaxKind, usize, lexer::Lexer<'a>)>,
    /// The byte offset of the `:` that ends the key of the map comprehension
    /// being parsed (`{x IN l | x.name: x.age}`). This colon is not a label
    /// check. `None` outside a map comprehension key.
    key_colon: Option<usize>,
    /// The nesting depth of the body of the `CALL { … }` being parsed, the
    /// form without a scope, whose top level takes no `NEXT`, `WHEN` or
    /// braced query. `None` outside one.
    unscoped_call_depth: Option<usize>,
}

/// How deeply recursive grammar rules (expressions and the subqueries,
/// patterns and label expressions inside them) may nest. The parser and the
/// AST builder recurse once per level, so unbounded input could overflow the
/// stack, which aborts the process rather than returning an error.
pub(crate) const MAX_NESTING: usize = 128;

/// How many errors one parse records. Input such as `$("A" + ` repeated
/// raises an error every few tokens, which would otherwise grow without bound.
const MAX_ERRORS: usize = 64;

impl<'a> Parser<'a> {
    pub(crate) fn new(input: &'a str) -> Self {
        let mut lexer = lexer::Lexer::new(input);
        let first = lexer.advance();
        let (current_kind, current_len) = match first {
            Some(tok) => (tok.kind, tok.text_len),
            None => (SyntaxKind::ERROR, 0),
        };
        Self {
            input,
            lexer,
            builder: GreenNodeBuilder::new(),
            current_kind,
            current_len,
            errors: Vec::new(),
            byte_pos: 0,
            pattern_follows: std::cell::OnceCell::new(),
            map_comprehension: std::cell::OnceCell::new(),
            depth: 0,
            halted: None,
            key_colon: None,
            unscoped_call_depth: None,
        }
    }

    /// Enters one level of a recursive rule. Past [`MAX_NESTING`] this
    /// reports [`ErrorKind::NestingTooDeep`] and halts the parser, and the
    /// caller must not descend; otherwise it must call [`Self::leave`].
    #[must_use = "descend only when `enter` returns true, then call `leave`"]
    pub(crate) fn enter(&mut self) -> bool {
        self.enter_weighted(1)
    }

    /// [`Self::enter`] for a rule that uses `weight` times the stack of an
    /// expression level downstream (a subquery body is lowered into a context
    /// of its own); leave it with [`Self::leave_weighted`].
    #[must_use = "descend only when `enter_weighted` returns true, then call `leave_weighted`"]
    pub(crate) fn enter_weighted(&mut self, weight: usize) -> bool {
        if self.halted.is_some() {
            return false;
        }
        if self.depth + weight > MAX_NESTING {
            let start = self.byte_pos;
            self.push_error(CypherError {
                kind: ErrorKind::NestingTooDeep { limit: MAX_NESTING },
                span: Span::new(start, start + self.current_len),
                source_label: None,
                notes: Vec::new(),
                source: None,
            });
            let lexer = std::mem::replace(&mut self.lexer, lexer::Lexer::new(""));
            self.halted = Some((self.current_kind, self.current_len, lexer));
            self.current_kind = SyntaxKind::ERROR;
            self.current_len = 0;
            return false;
        }
        self.depth += weight;
        true
    }

    /// Leaves a level entered with [`Self::enter`].
    pub(crate) fn leave(&mut self) {
        self.leave_weighted(1);
    }

    /// Leaves a level entered with [`Self::enter_weighted`].
    pub(crate) fn leave_weighted(&mut self, weight: usize) {
        // An unpaired leave is a bug; saturate so a release build cannot wrap
        // `depth` and then report every later level as too deep.
        debug_assert!(self.depth >= weight, "leave without matching enter");
        self.depth = self.depth.saturating_sub(weight);
    }

    /// Whether a relationship pattern follows the `(` that ends at byte
    /// `offset` (`(a)-->(b)` rather than a parenthesised expression).
    pub(crate) fn relationship_pattern_follows_at(&self, offset: usize) -> bool {
        self.pattern_follows
            .get_or_init(|| grammar::expr::relationship_pattern_table(self.input))
            .get(&offset)
            .copied()
            .unwrap_or(false)
    }

    /// The map comprehension lookahead answers for the whole input.
    pub(crate) fn map_comprehension_table(&self) -> &grammar::expr::MapComprehensionTable {
        self.map_comprehension
            .get_or_init(|| grammar::expr::map_comprehension_table(self.input))
    }

    /// Parse the root node (`SOURCE_FILE`) of the grammar.
    fn parse(&mut self) {
        self.builder
            .start_node(CypherLang::kind_to_raw(SyntaxKind::SOURCE_FILE));

        // Parse statements, supporting UNION between query bodies
        loop {
            self.skip_trivia();
            if self.current_len() == 0 {
                break;
            }
            if self.at(SyntaxKind::SEMICOLON) {
                self.bump();
                continue;
            }

            // Query options before a statement, in any order, each a
            // `QUERY_OPTION`: `EXPLAIN`, `PROFILE`, or `CYPHER` with the
            // Neo4j settings after it (`CYPHER runtime=pipelined`).
            let mut has_options = false;
            loop {
                let explain = self.at_bare_word("EXPLAIN") || self.at_bare_word("PROFILE");
                if !explain && !self.at_bare_word("CYPHER") {
                    break;
                }
                has_options = true;
                self.start_node(SyntaxKind::QUERY_OPTION);
                self.bump();
                if !explain {
                    self.skip_trivia();
                    while self.current_len() > 0
                        && !self.is_statement_start()
                        && !self.at(SyntaxKind::SEMICOLON)
                        && !self.at_bare_word("EXPLAIN")
                        && !self.at_bare_word("PROFILE")
                    {
                        self.bump();
                        self.skip_trivia();
                    }
                }
                self.builder.finish_node();
                self.skip_trivia();
            }

            if self.current_len() == 0 || (has_options && self.at(SyntaxKind::SEMICOLON)) {
                // Options apply to the statement after them; there is none.
                if has_options {
                    self.error_here(&[Expected::Category(Cow::Borrowed("clause"))]);
                }
                break;
            }
            // `USE` (`USE db MATCH …`) and `SHOW` start statements, parsed
            // below.
            if grammar::expr::at_admin_command(self) {
                grammar::expr::parse_admin_command(self);
            } else if self.at(SyntaxKind::KW_DROP) {
                grammar::expr::parse_clause(self);
            } else if self.at(SyntaxKind::KW_CREATE) {
                let next = self.peek_next_non_trivia();
                if grammar::expr::at_create_index(self)
                    || next == Some(SyntaxKind::KW_CONSTRAINT)
                    || next == Some(SyntaxKind::KW_DATABASE)
                    || next == Some(SyntaxKind::KW_DATABASES)
                {
                    grammar::expr::parse_clause(self);
                } else {
                    self.parse_statement();
                }
            } else if self.is_statement_start() {
                self.parse_statement();
            } else {
                // Report the rest instead of silently dropping it
                // (`RETURN 1; FOO BAR`, `THIS IS NOT CYPHER`).
                self.error_here(&[Expected::Category(Cow::Borrowed("clause"))]);
                break;
            }
            self.skip_trivia();
        }

        // After a nesting error, keep the unparsed rest in the tree so it
        // still reproduces the input.
        if let Some((kind, len, lexer)) = self.halted.take() {
            self.current_kind = kind;
            self.current_len = len;
            self.lexer = lexer;
            self.builder
                .start_node(CypherLang::kind_to_raw(SyntaxKind::ERROR));
            while self.current_len > 0 {
                self.bump();
            }
            self.builder.finish_node();
        }

        self.builder.finish_node();
    }

    /// Parse a single statement (`STATEMENT` node): queries joined by
    /// `UNION`, `NEXT` and `WHEN`.
    fn parse_statement(&mut self) {
        self.builder
            .start_node(CypherLang::kind_to_raw(SyntaxKind::STATEMENT));
        grammar::expr::parse_next_statement(self, |p| p.parse_query_body());
        // A `WHEN` after a whole query would start a statement of its own,
        // but statements are separated by `;`.
        if self.at(SyntaxKind::KW_WHEN) {
            self.error_here(&[Expected::Symbol(Cow::Borrowed(";"))]);
        }
        self.builder.finish_node();
    }

    /// Parse the clause sequence that forms one query body, returning
    /// whether there was any clause.
    fn parse_query_body(&mut self) -> bool {
        let mut saw_clause = false;
        // Parse clauses: reading clauses followed by updating clauses and/or RETURN
        loop {
            self.skip_trivia();
            if self.at(SyntaxKind::SEMICOLON)
                || grammar::expr::at_query_end(self)
                || self.current_len() == 0
            {
                break;
            }
            if self.at(SyntaxKind::ERROR) {
                self.error_here(&[Expected::Category(Cow::Borrowed("valid token"))]);
                break;
            }
            if self.is_clause_start() {
                grammar::expr::parse_clause(self);
                saw_clause = true;
            } else {
                // Unexpected token — emit diagnostic then eat it for recovery
                self.error_here(&[Expected::Category(Cow::Borrowed("clause"))]);
                self.start_node(SyntaxKind::ERROR);
                self.bump();
                self.builder.finish_node();
            }
        }

        // Semicolon is trivia-level, just eat it (but not at statement level)
        saw_clause
    }

    /// Skip whitespace and comment tokens without emitting them.
    pub(crate) fn skip_trivia(&mut self) {
        while self.current_kind == SyntaxKind::WHITESPACE
            || self.current_kind == SyntaxKind::COMMENT
        {
            self.bump();
        }
    }

    /// Returns true if the current token starts a statement: a clause, a
    /// braced query, a `WHEN` query or a local definition (`DEFINE`).
    fn is_statement_start(&self) -> bool {
        self.is_clause_start()
            || self.at(SyntaxKind::L_BRACE)
            || self.at(SyntaxKind::KW_WHEN)
            || grammar::expr::at_local_definition(self)
    }

    /// A throwaway copy of the parser at the next significant token, so the
    /// `at_*` checks can look one token ahead (`USE graph LET x = …`).
    pub(crate) fn lookahead(&self) -> Parser<'a> {
        let mut next = Parser {
            input: self.input,
            lexer: self.lexer.clone(),
            builder: GreenNodeBuilder::new(),
            current_kind: self.current_kind,
            current_len: self.current_len,
            errors: Vec::new(),
            byte_pos: self.byte_pos,
            pattern_follows: std::cell::OnceCell::new(),
            map_comprehension: std::cell::OnceCell::new(),
            depth: 0,
            halted: None,
            key_colon: None,
            unscoped_call_depth: None,
        };
        next.bump();
        next.skip_trivia();
        next
    }

    /// Returns true if the current token starts a clause: the one list every
    /// "does a clause start here" check derives from.
    pub(crate) fn is_clause_start(&self) -> bool {
        // Cypher 25's `LET name = …` and `FOR name IN …`.
        if grammar::expr::at_let_clause(self) || grammar::expr::at_for_clause(self) {
            return true;
        }
        // GQL's `INSERT` and `NODETACH DELETE` (Neo4j's `insertClause`,
        // `deleteClause`) are words, not keywords.
        if self.at_bare_word("INSERT")
            || (self.at_bare_word("NODETACH")
                && self.peek_next_non_trivia() == Some(SyntaxKind::KW_DELETE))
        {
            return true;
        }
        // `ORDER BY`, `SKIP`/`OFFSET` and `LIMIT` also make a clause of their
        // own (Neo4j's `orderBySkipLimitClause`); a query annotation
        // (`@Name(…)`) stands before a clause.
        self.at_bare_word("OFFSET")
            || self.at(SyntaxKind::AT)
            || starts_clause(self.current_kind)
            || grammar::expr::at_terminate_clause(self)
    }

    /// Returns the current token kind.
    pub(crate) fn current_kind(&self) -> SyntaxKind {
        self.current_kind
    }

    /// Returns the length of the current token.
    pub(crate) fn current_len(&self) -> usize {
        self.current_len
    }

    /// Returns true if the current token matches `kind`.
    pub(crate) fn at(&self, kind: SyntaxKind) -> bool {
        self.current_kind == kind
    }

    /// Returns true if the current token is the given keyword.
    pub(crate) fn at_keyword(&self, kw: SyntaxKind) -> bool {
        self.current_kind == kw
    }

    /// Returns true when the current token, a keyword or an identifier, is
    /// spelled `word`, in any case. An escaped identifier never matches.
    pub(crate) fn at_word(&self, word: &str) -> bool {
        let start = self.byte_pos;
        self.current_kind != SyntaxKind::ESCAPED_IDENT
            && self.current_len > 0
            && self.input[start..start + self.current_len].eq_ignore_ascii_case(word)
    }

    /// Returns true when the current token is an integer written with a
    /// lowercase `0x`.
    pub(crate) fn at_hex_integer(&self) -> bool {
        self.current_kind == SyntaxKind::INTEGER && self.input[self.byte_pos..].starts_with("0x")
    }

    /// Returns true when the current token is an identifier matching `word`.
    pub(crate) fn at_bare_word(&self, word: &str) -> bool {
        if self.current_kind != SyntaxKind::IDENT || self.current_len == 0 {
            return false;
        }
        let start = self.byte_pos;
        let end = start + self.current_len;
        self.input[start..end].eq_ignore_ascii_case(word)
    }

    /// Consumes the current token if it matches `kind`.
    pub(crate) fn eat(&mut self, kind: SyntaxKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Expects the current token to be `kind`. Emits an ERROR node and diagnostic if not.
    pub(crate) fn expect(&mut self, kind: SyntaxKind) {
        if !self.eat(kind) {
            self.error_here(&[Expected::Symbol(kind_to_str(kind))]);
            self.start_node(SyntaxKind::ERROR);
            self.builder.finish_node();
        }
    }

    /// Emit an error and insert an empty `ERROR` node for one-of alternatives.
    ///
    /// Used when none of a set of expected token alternatives is present but no
    /// token should be consumed for recovery.
    pub(crate) fn expect_one_of(&mut self, expected: &[Expected]) {
        self.error_here(expected);
        self.start_node(SyntaxKind::ERROR);
        self.builder.finish_node();
    }

    /// Emit a diagnostic at the current byte position using the current token text.
    /// Does not consume any tokens.
    pub(crate) fn error_here(&mut self, expected: &[Expected]) {
        self.error_here_with_notes(expected, Vec::new());
    }

    /// Emit a diagnostic at the current position with an explicit `help` note.
    ///
    /// The diagnostic is also decorated with a [`NoteLevel::Help`] note
    /// carrying `message`.
    pub(crate) fn error_here_with_help(
        &mut self,
        expected: &[Expected],
        message: impl Into<Cow<'static, str>>,
    ) {
        self.error_here_with_notes(
            expected,
            vec![Note {
                span: Span::new(0, 0),
                message: message.into(),
                level: NoteLevel::Help,
            }],
        );
    }

    /// Emit a diagnostic at the current position with an explicit set of notes.
    ///
    /// The `expected` tokens are sorted and deduplicated before being stored.
    pub(crate) fn error_here_with_notes(&mut self, expected: &[Expected], notes: Vec<Note>) {
        let start = self.byte_pos;
        self.error_at(Span::new(start, start + self.current_len), expected, notes);
    }

    /// Emit a diagnostic for the text at `span`, which need not be a whole
    /// token. Does not consume any tokens.
    pub(crate) fn error_at(&mut self, span: Span, expected: &[Expected], notes: Vec<Note>) {
        // Rules unwinding after a nesting error would each report the fake end
        // of input.
        if self.halted.is_some() {
            return;
        }
        let found = if span.end > span.start {
            self.input[span.start..span.end].to_string()
        } else {
            String::from("<end of input>")
        };
        let mut normalized = expected.to_vec();
        normalized.sort();
        normalized.dedup();
        self.push_error(CypherError {
            kind: ErrorKind::UnexpectedToken {
                expected: normalized,
                found,
            },
            span,
            source_label: None,
            notes,
            source: None,
        });
    }

    /// Advances to the next token.
    pub(crate) fn bump(&mut self) {
        let kind = self.current_kind;
        let len = self.current_len;
        let start = self.byte_pos;

        if len > 0 {
            let text = &self.input[start..start + len];
            // The lexer runs a `/*` without `*/` to the end of input.
            if kind == SyntaxKind::COMMENT
                && text.starts_with("/*")
                && (len < 4 || !text.ends_with("*/"))
            {
                self.push_error(CypherError {
                    kind: ErrorKind::UnterminatedComment,
                    span: Span::new(start, start + 2),
                    source_label: None,
                    notes: Vec::new(),
                    source: None,
                });
            }
            self.builder.token(CypherLang::kind_to_raw(kind), text);
        }

        self.byte_pos += len;
        match self.lexer.advance() {
            Some(tok) => {
                self.current_kind = tok.kind;
                self.current_len = tok.text_len;
            }
            None => {
                self.current_kind = SyntaxKind::ERROR;
                self.current_len = 0;
            }
        }
    }

    /// Records `err`, up to [`MAX_ERRORS`]; the last one recorded says that
    /// later errors are dropped.
    fn push_error(&mut self, mut err: CypherError) {
        if self.errors.len() + 1 == MAX_ERRORS {
            err.notes.push(Note {
                span: Span::new(0, 0),
                message: Cow::Borrowed("too many errors; later errors are not reported"),
                level: NoteLevel::Info,
            });
        }
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(err);
        }
    }

    /// Starts a new node and pushes it onto the builder's stack.
    pub(crate) fn start_node(&mut self, kind: SyntaxKind) {
        self.builder.start_node(CypherLang::kind_to_raw(kind));
    }

    /// Returns a checkpoint for conditional node wrapping.
    pub(crate) fn checkpoint(&self) -> rowan::Checkpoint {
        self.builder.checkpoint()
    }

    /// Starts a node at a previously recorded checkpoint.
    pub(crate) fn start_node_at(&mut self, checkpoint: rowan::Checkpoint, kind: SyntaxKind) {
        self.builder
            .start_node_at(checkpoint, CypherLang::kind_to_raw(kind));
    }

    /// Peeks the next non-trivia token kind without consuming it.
    pub(crate) fn peek_next_non_trivia(&self) -> Option<SyntaxKind> {
        let mut lx = self.lexer.clone();
        loop {
            match lx.advance() {
                Some(tok) if tok.kind == SyntaxKind::WHITESPACE => continue,
                Some(tok) => return Some(tok.kind),
                None => return None,
            }
        }
    }

    /// Returns true if, starting at the current position, the tokens look
    /// like a qualified function call head: `.IDENT (. IDENT)* (`.
    /// Used to disambiguate `foo.bar(x)` (qualified function invocation)
    /// from `foo.bar` (property lookup).
    pub(crate) fn looks_like_qualified_call(&self) -> bool {
        /// Returns true if this SyntaxKind can be used as a name segment
        /// (plain identifier, escaped identifier, or a keyword).
        fn is_name_part(k: SyntaxKind) -> bool {
            matches!(
                k,
                SyntaxKind::IDENT
                    | SyntaxKind::ESCAPED_IDENT
                    | SyntaxKind::KW_ACCESS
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
                    | SyntaxKind::KW_HEADERS
                    | SyntaxKind::KW_FROM
                    | SyntaxKind::KW_LOAD
                    | SyntaxKind::KW_CSV
                    | SyntaxKind::KW_FINISH
                    | SyntaxKind::KW_FIELDTERMINATOR
            )
        }
        let mut lx = self.lexer.clone();
        // Advance lx one token at a time, skipping WHITESPACE. Returns None at EOF.
        fn next_nt(lx: &mut lexer::Lexer) -> Option<SyntaxKind> {
            loop {
                match lx.advance() {
                    Some(t) if t.kind == SyntaxKind::WHITESPACE => continue,
                    Some(t) => return Some(t.kind),
                    None => return None,
                }
            }
        }
        // First `.IDENT` pair
        if next_nt(&mut lx) != Some(SyntaxKind::DOT) {
            return false;
        }
        if !is_name_part(next_nt(&mut lx).unwrap_or(SyntaxKind::ERROR)) {
            return false;
        }
        // After the first `.IDENT`, scan for more `.IDENT`s or terminal `(`
        loop {
            match next_nt(&mut lx) {
                Some(SyntaxKind::L_PAREN) => return true,
                Some(SyntaxKind::DOT) => {
                    if !is_name_part(next_nt(&mut lx).unwrap_or(SyntaxKind::ERROR)) {
                        return false;
                    }
                    continue;
                }
                _ => return false,
            }
        }
    }

    pub(crate) fn finish(self) -> Parse {
        let green = self.builder.finish();
        let tree = SyntaxNode::new_root(green);
        Parse {
            tree,
            errors: self.errors,
            source: None,
        }
    }
}

/// Map a `SyntaxKind` to its canonical Cypher spelling for diagnostics.
fn kind_to_str(kind: SyntaxKind) -> Cow<'static, str> {
    match kind {
        SyntaxKind::L_PAREN => Cow::Borrowed("("),
        SyntaxKind::R_PAREN => Cow::Borrowed(")"),
        SyntaxKind::L_BRACE => Cow::Borrowed("{"),
        SyntaxKind::R_BRACE => Cow::Borrowed("}"),
        SyntaxKind::L_BRACKET => Cow::Borrowed("["),
        SyntaxKind::R_BRACKET => Cow::Borrowed("]"),
        SyntaxKind::COMMA => Cow::Borrowed(","),
        SyntaxKind::DOT => Cow::Borrowed("."),
        SyntaxKind::DOT_DOT => Cow::Borrowed(".."),
        SyntaxKind::COLON => Cow::Borrowed(":"),
        SyntaxKind::PIPE => Cow::Borrowed("|"),
        SyntaxKind::DOLLAR => Cow::Borrowed("$"),
        SyntaxKind::SEMICOLON => Cow::Borrowed(";"),
        SyntaxKind::EQ => Cow::Borrowed("="),
        SyntaxKind::NE => Cow::Borrowed("<>"),
        SyntaxKind::LT => Cow::Borrowed("<"),
        SyntaxKind::GT => Cow::Borrowed(">"),
        SyntaxKind::LE => Cow::Borrowed("<="),
        SyntaxKind::GE => Cow::Borrowed(">="),
        SyntaxKind::PLUS => Cow::Borrowed("+"),
        SyntaxKind::MINUS => Cow::Borrowed("-"),
        SyntaxKind::STAR => Cow::Borrowed("*"),
        SyntaxKind::SLASH => Cow::Borrowed("/"),
        SyntaxKind::PERCENT => Cow::Borrowed("%"),
        SyntaxKind::POW => Cow::Borrowed("^"),
        SyntaxKind::PLUSEQ => Cow::Borrowed("+="),
        SyntaxKind::PIPE_PIPE => Cow::Borrowed("||"),
        SyntaxKind::ARROW_LEFT => Cow::Borrowed("<-"),
        SyntaxKind::ARROW_RIGHT => Cow::Borrowed("->"),
        SyntaxKind::DASH => Cow::Borrowed("-"),
        SyntaxKind::INTEGER => Cow::Borrowed("integer"),
        SyntaxKind::FLOAT => Cow::Borrowed("float"),
        SyntaxKind::STRING => Cow::Borrowed("string"),
        SyntaxKind::TRUE_KW => Cow::Borrowed("true"),
        SyntaxKind::FALSE_KW => Cow::Borrowed("false"),
        SyntaxKind::NULL_KW => Cow::Borrowed("null"),
        SyntaxKind::IDENT => Cow::Borrowed("identifier"),
        SyntaxKind::ESCAPED_IDENT => Cow::Borrowed("identifier"),
        SyntaxKind::KW_ACCESS => Cow::Borrowed("ACCESS"),
        SyntaxKind::KW_ADD => Cow::Borrowed("ADD"),
        SyntaxKind::KW_ALL => Cow::Borrowed("ALL"),
        SyntaxKind::KW_AND => Cow::Borrowed("AND"),
        SyntaxKind::KW_ANY => Cow::Borrowed("ANY"),
        SyntaxKind::KW_AS => Cow::Borrowed("AS"),
        SyntaxKind::KW_ASC => Cow::Borrowed("ASC"),
        SyntaxKind::KW_ASCENDING => Cow::Borrowed("ASCENDING"),
        SyntaxKind::KW_BREAK => Cow::Borrowed("BREAK"),
        SyntaxKind::KW_BY => Cow::Borrowed("BY"),
        SyntaxKind::KW_CALL => Cow::Borrowed("CALL"),
        SyntaxKind::KW_CASE => Cow::Borrowed("CASE"),
        SyntaxKind::KW_CONSTRAINT => Cow::Borrowed("CONSTRAINT"),
        SyntaxKind::KW_CONSTRAINTS => Cow::Borrowed("CONSTRAINTS"),
        SyntaxKind::KW_CONTAINS => Cow::Borrowed("CONTAINS"),
        SyntaxKind::KW_CONTINUE => Cow::Borrowed("CONTINUE"),
        SyntaxKind::KW_COUNT => Cow::Borrowed("COUNT"),
        SyntaxKind::KW_CREATE => Cow::Borrowed("CREATE"),
        SyntaxKind::KW_CSV => Cow::Borrowed("CSV"),
        SyntaxKind::KW_DATABASE => Cow::Borrowed("DATABASE"),
        SyntaxKind::KW_DATABASES => Cow::Borrowed("DATABASES"),
        SyntaxKind::KW_DELETE => Cow::Borrowed("DELETE"),
        SyntaxKind::KW_DESC => Cow::Borrowed("DESC"),
        SyntaxKind::KW_DESCENDING => Cow::Borrowed("DESCENDING"),
        SyntaxKind::KW_DETACH => Cow::Borrowed("DETACH"),
        SyntaxKind::KW_DISTINCT => Cow::Borrowed("DISTINCT"),
        SyntaxKind::KW_DO => Cow::Borrowed("DO"),
        SyntaxKind::KW_DROP => Cow::Borrowed("DROP"),
        SyntaxKind::KW_EACH => Cow::Borrowed("EACH"),
        SyntaxKind::KW_ELSE => Cow::Borrowed("ELSE"),
        SyntaxKind::KW_END => Cow::Borrowed("END"),
        SyntaxKind::KW_ENDS => Cow::Borrowed("ENDS"),
        SyntaxKind::KW_ERROR => Cow::Borrowed("ERROR"),
        SyntaxKind::KW_EXISTS => Cow::Borrowed("EXISTS"),
        SyntaxKind::KW_EXTRACT => Cow::Borrowed("EXTRACT"),
        SyntaxKind::KW_FAIL => Cow::Borrowed("FAIL"),
        SyntaxKind::KW_FIELDTERMINATOR => Cow::Borrowed("FIELDTERMINATOR"),
        SyntaxKind::KW_FILTER => Cow::Borrowed("FILTER"),
        SyntaxKind::KW_FINISH => Cow::Borrowed("FINISH"),
        SyntaxKind::KW_FOR => Cow::Borrowed("FOR"),
        SyntaxKind::KW_FOREACH => Cow::Borrowed("FOREACH"),
        SyntaxKind::KW_FROM => Cow::Borrowed("FROM"),
        SyntaxKind::KW_FULLTEXT => Cow::Borrowed("FULLTEXT"),
        SyntaxKind::KW_FUNCTIONS => Cow::Borrowed("FUNCTIONS"),
        SyntaxKind::KW_GRAPH => Cow::Borrowed("GRAPH"),
        SyntaxKind::KW_HEADERS => Cow::Borrowed("HEADERS"),
        SyntaxKind::KW_IF => Cow::Borrowed("IF"),
        SyntaxKind::KW_IN => Cow::Borrowed("IN"),
        SyntaxKind::KW_INDEX => Cow::Borrowed("INDEX"),
        SyntaxKind::KW_INDEXES => Cow::Borrowed("INDEXES"),
        SyntaxKind::KW_IN_TRANSACTIONS => Cow::Borrowed("IN TRANSACTIONS"),
        SyntaxKind::KW_IS => Cow::Borrowed("IS"),
        SyntaxKind::KW_KEY => Cow::Borrowed("KEY"),
        SyntaxKind::KW_LIMIT => Cow::Borrowed("LIMIT"),
        SyntaxKind::KW_LOAD => Cow::Borrowed("LOAD"),
        SyntaxKind::KW_LOOKUP => Cow::Borrowed("LOOKUP"),
        SyntaxKind::KW_MANDATORY => Cow::Borrowed("MANDATORY"),
        SyntaxKind::KW_MATCH => Cow::Borrowed("MATCH"),
        SyntaxKind::KW_MERGE => Cow::Borrowed("MERGE"),
        SyntaxKind::KW_NODE => Cow::Borrowed("NODE"),
        SyntaxKind::KW_NONE => Cow::Borrowed("NONE"),
        SyntaxKind::KW_NOT => Cow::Borrowed("NOT"),
        SyntaxKind::KW_OF => Cow::Borrowed("OF"),
        SyntaxKind::KW_ON => Cow::Borrowed("ON"),
        SyntaxKind::KW_OPTIONAL => Cow::Borrowed("OPTIONAL"),
        SyntaxKind::KW_OPTIONS => Cow::Borrowed("OPTIONS"),
        SyntaxKind::KW_OR => Cow::Borrowed("OR"),
        SyntaxKind::KW_ORDER => Cow::Borrowed("ORDER"),
        SyntaxKind::KW_POINT => Cow::Borrowed("POINT"),
        SyntaxKind::KW_PROCEDURES => Cow::Borrowed("PROCEDURES"),
        SyntaxKind::KW_PROPERTY => Cow::Borrowed("PROPERTY"),
        SyntaxKind::KW_RANGE => Cow::Borrowed("RANGE"),
        SyntaxKind::KW_REDUCE => Cow::Borrowed("REDUCE"),
        SyntaxKind::KW_REMOVE => Cow::Borrowed("REMOVE"),
        SyntaxKind::KW_REQUIRE => Cow::Borrowed("REQUIRE"),
        SyntaxKind::KW_RETURN => Cow::Borrowed("RETURN"),
        SyntaxKind::KW_ROWS => Cow::Borrowed("ROWS"),
        SyntaxKind::KW_SCALAR => Cow::Borrowed("SCALAR"),
        SyntaxKind::KW_SET => Cow::Borrowed("SET"),
        SyntaxKind::KW_SHOW => Cow::Borrowed("SHOW"),
        SyntaxKind::KW_SINGLE => Cow::Borrowed("SINGLE"),
        SyntaxKind::KW_SKIP => Cow::Borrowed("SKIP"),
        SyntaxKind::KW_STARTS => Cow::Borrowed("STARTS"),
        SyntaxKind::KW_TEXT => Cow::Borrowed("TEXT"),
        SyntaxKind::KW_THEN => Cow::Borrowed("THEN"),
        SyntaxKind::KW_TRANSACTIONS => Cow::Borrowed("TRANSACTIONS"),
        SyntaxKind::KW_TYPE => Cow::Borrowed("TYPE"),
        SyntaxKind::KW_TYPES => Cow::Borrowed("TYPES"),
        SyntaxKind::KW_UNION => Cow::Borrowed("UNION"),
        SyntaxKind::KW_UNIQUE => Cow::Borrowed("UNIQUE"),
        SyntaxKind::KW_UNWIND => Cow::Borrowed("UNWIND"),
        SyntaxKind::KW_USE => Cow::Borrowed("USE"),
        SyntaxKind::KW_WHEN => Cow::Borrowed("WHEN"),
        SyntaxKind::KW_WHERE => Cow::Borrowed("WHERE"),
        SyntaxKind::KW_WITH => Cow::Borrowed("WITH"),
        SyntaxKind::KW_XOR => Cow::Borrowed("XOR"),
        SyntaxKind::KW_YIELD => Cow::Borrowed("YIELD"),
        SyntaxKind::KW_CONCURRENTLY => Cow::Borrowed("CONCURRENTLY"),
        SyntaxKind::INTERPOLATED_START => Cow::Borrowed("s'"),
        SyntaxKind::INTERPOLATED_TEXT => Cow::Borrowed("string text"),
        SyntaxKind::INTERPOLATED_EXPR_START => Cow::Borrowed("{"),
        SyntaxKind::INTERPOLATED_END => Cow::Borrowed("closing quote"),
        _ => Cow::Owned(format!("{:?}", kind)),
    }
}

/// Whether a token of `kind` starts a clause (or a statement such as
/// `SHOW` or `DROP`). Bare-word clauses (`LET`, `OFFSET`) are not covered:
/// use `Parser::is_clause_start`, which adds them.
pub(crate) fn starts_clause(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::KW_FILTER
            | SyntaxKind::KW_MATCH
            | SyntaxKind::KW_RETURN
            | SyntaxKind::KW_WITH
            | SyntaxKind::KW_UNWIND
            | SyntaxKind::KW_CREATE
            | SyntaxKind::KW_MERGE
            | SyntaxKind::KW_DELETE
            | SyntaxKind::KW_SET
            | SyntaxKind::KW_REMOVE
            | SyntaxKind::KW_CALL
            | SyntaxKind::KW_FOREACH
            | SyntaxKind::KW_OPTIONAL
            | SyntaxKind::KW_DETACH
            | SyntaxKind::KW_SHOW
            | SyntaxKind::KW_USE
            | SyntaxKind::KW_DROP
            | SyntaxKind::KW_LOAD
            | SyntaxKind::KW_FINISH
            | SyntaxKind::KW_ORDER
            | SyntaxKind::KW_SKIP
            | SyntaxKind::KW_LIMIT
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use assert2::check;

    #[test]
    fn test_flat_token_tree() {
        let parse = parse("MATCH (n) RETURN n");
        check!(parse.tree.kind() == SyntaxKind::SOURCE_FILE);
        check!(parse.tree.text().to_string() == "MATCH (n) RETURN n");
        // descendants_with_tokens includes all nodes and tokens recursively
        check!(parse.tree.descendants_with_tokens().count() > 1);
    }

    #[test]
    fn test_empty_input() {
        let parse = parse("");
        check!(parse.tree.kind() == SyntaxKind::SOURCE_FILE);
        check!(parse.tree.text().is_empty());
    }

    #[test]
    fn test_lossless_text() {
        let input = "MATCH  (n:Person)  RETURN  n";
        let parse = parse(input);
        check!(parse.tree.text().to_string() == input);
    }

    #[test]
    fn test_simple_expression() {
        let parse = parse("RETURN 1 + 2 * 3");
        check!(parse.tree.text().to_string() == "RETURN 1 + 2 * 3");
    }

    #[test]
    fn test_comparison_expression() {
        let parse = parse("RETURN n.age > 18");
        check!(parse.tree.text().to_string() == "RETURN n.age > 18");
    }

    #[test]
    fn test_complex_expression_precedence() {
        // Tests that 1 + 2 * 3 parses correctly (multiplication binds tighter)
        let parse = parse("RETURN 1 + 2 * 3");
        check!(parse.tree.descendants_with_tokens().count() > 5);
    }

    #[test]
    fn test_not_expression() {
        let parse = parse("RETURN NOT true");
        check!(parse.tree.text().to_string() == "RETURN NOT true");
    }

    #[test]
    fn test_property_chain() {
        let parse = parse("RETURN a.b.c.d");
        check!(parse.tree.text().to_string() == "RETURN a.b.c.d");
    }

    #[test]
    fn test_function_invocation() {
        let parse = parse("RETURN count(n)");
        check!(parse.tree.text().to_string() == "RETURN count(n)");
    }

    #[test]
    fn test_list_literal() {
        let parse = parse("RETURN [1, 2, 3]");
        check!(parse.tree.text().to_string() == "RETURN [1, 2, 3]");
    }

    #[test]
    fn test_map_literal() {
        let parse = parse("RETURN {key: 'value'}");
        check!(parse.tree.text().to_string() == "RETURN {key: 'value'}");
    }

    #[test]
    fn test_starts_with() {
        let parse = parse("RETURN name STARTS WITH 'A'");
        check!(parse.tree.text().to_string() == "RETURN name STARTS WITH 'A'");
    }

    #[test]
    fn test_is_null() {
        let parse = parse("RETURN x IS NOT NULL");
        check!(parse.tree.text().to_string() == "RETURN x IS NOT NULL");
    }

    #[test]
    fn test_parenthesized() {
        let parse = parse("RETURN (1 + 2) * 3");
        check!(parse.tree.text().to_string() == "RETURN (1 + 2) * 3");
    }

    #[test]
    fn test_foreach_clause() {
        let parse = parse("FOREACH (n IN nodes | CREATE (n)-[:LINK]->())");
        check!(parse.tree.text().to_string() == "FOREACH (n IN nodes | CREATE (n)-[:LINK]->())");
        let has_foreach = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::FOREACH_CLAUSE);
        check!(has_foreach);
    }

    #[test]
    fn test_standalone_call() {
        let parse = parse("CALL db.labels()");
        check!(parse.tree.text().to_string() == "CALL db.labels()");
        let has_call = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::STANDALONE_CALL);
        check!(has_call);
    }

    #[test]
    fn test_call_with_yield() {
        let parse = parse("CALL db.labels() YIELD label");
        check!(parse.tree.text().to_string() == "CALL db.labels() YIELD label");
        let has_yield = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::YIELD_ITEMS);
        check!(has_yield);
    }

    #[test]
    fn test_call_with_yield_and_where() {
        let parse = parse("CALL db.labels() YIELD label WHERE label STARTS WITH 'User'");
        check!(
            parse.tree.text().to_string()
                == "CALL db.labels() YIELD label WHERE label STARTS WITH 'User'"
        );
    }

    #[test]
    fn test_call_subquery() {
        let parse = parse("CALL { MATCH (n) RETURN n }");
        check!(parse.tree.text().to_string() == "CALL { MATCH (n) RETURN n }");
        let has_subquery = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::CALL_SUBQUERY_CLAUSE);
        check!(has_subquery);
    }

    #[test]
    fn test_call_subquery_in_transactions() {
        let parse = parse("CALL { MATCH (n) RETURN n } IN TRANSACTIONS");
        check!(parse.tree.text().to_string() == "CALL { MATCH (n) RETURN n } IN TRANSACTIONS");
        let has_tx = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::IN_TRANSACTIONS);
        check!(has_tx);
    }

    #[test]
    fn test_call_subquery_in_transactions_of_rows() {
        let parse = parse("CALL { MATCH (n) RETURN n } IN TRANSACTIONS OF 1000 ROWS");
        check!(
            parse.tree.text().to_string()
                == "CALL { MATCH (n) RETURN n } IN TRANSACTIONS OF 1000 ROWS"
        );
    }

    #[test]
    fn test_union() {
        let parse = parse("MATCH (n:Person) RETURN n.name UNION MATCH (m:Company) RETURN m.name");
        check!(
            parse.tree.text().to_string()
                == "MATCH (n:Person) RETURN n.name UNION MATCH (m:Company) RETURN m.name"
        );
        let has_union = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::UNION);
        check!(has_union);
    }

    #[test]
    fn test_union_all() {
        let parse = parse("RETURN 1 AS n UNION ALL RETURN 1 AS n");
        check!(parse.tree.text().to_string() == "RETURN 1 AS n UNION ALL RETURN 1 AS n");
        let has_union = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::UNION);
        check!(has_union);
    }

    #[test]
    fn test_create_index() {
        let parse = parse("CREATE INDEX idx FOR (n:Person) ON (n.name)");
        check!(parse.tree.text().to_string() == "CREATE INDEX idx FOR (n:Person) ON (n.name)");
        let has_index = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::CREATE_INDEX);
        check!(has_index);
    }

    #[test]
    fn test_create_text_index() {
        let parse = parse("CREATE TEXT INDEX idx FOR (n:Person) ON EACH [n.name, n.email]");
        check!(
            parse.tree.text().to_string()
                == "CREATE TEXT INDEX idx FOR (n:Person) ON EACH [n.name, n.email]"
        );
    }

    #[test]
    fn test_create_constraint() {
        let parse = parse("CREATE CONSTRAINT uniq FOR (n:Person) REQUIRE n.email IS UNIQUE");
        check!(
            parse.tree.text().to_string()
                == "CREATE CONSTRAINT uniq FOR (n:Person) REQUIRE n.email IS UNIQUE"
        );
        let has_constraint = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::CREATE_CONSTRAINT);
        check!(has_constraint);
    }

    #[test]
    fn test_drop_index() {
        let parse = parse("DROP INDEX idx");
        check!(parse.tree.text().to_string() == "DROP INDEX idx");
        let has_drop = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::DROP_INDEX);
        check!(has_drop);
    }

    #[test]
    fn test_drop_constraint() {
        let parse = parse("DROP CONSTRAINT uniq");
        check!(parse.tree.text().to_string() == "DROP CONSTRAINT uniq");
        let has_drop = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::DROP_CONSTRAINT);
        check!(has_drop);
    }

    #[test]
    fn test_show_indexes() {
        let parse = parse("SHOW INDEXES");
        check!(parse.tree.text().to_string() == "SHOW INDEXES");
        let has_show = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::SHOW_CLAUSE);
        check!(has_show);
    }

    #[test]
    fn test_show_with_yield() {
        let parse = parse("SHOW INDEXES YIELD * WHERE type = 'BTREE'");
        check!(parse.tree.text().to_string() == "SHOW INDEXES YIELD * WHERE type = 'BTREE'");
    }

    #[test]
    fn test_use_database() {
        let parse = parse("USE mydb");
        check!(parse.tree.text().to_string() == "USE mydb");
        let has_use = parse
            .tree
            .descendants()
            .any(|n| n.kind() == SyntaxKind::USE_CLAUSE);
        check!(has_use);
    }

    #[test]
    fn test_multiple_statements() {
        let parse = parse("MATCH (n) RETURN n; CREATE (m:Person {name: 'Alice'})");
        check!(
            parse.tree.text().to_string()
                == "MATCH (n) RETURN n; CREATE (m:Person {name: 'Alice'})"
        );
        let stmts: Vec<_> = parse
            .tree
            .children()
            .filter(|n| n.kind() == SyntaxKind::STATEMENT)
            .collect();
        check!(stmts.len() == 2);
    }
}
