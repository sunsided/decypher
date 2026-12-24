# Changelog

All notable changes to `decypher` are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate adheres
to [Semantic Versioning](https://semver.org/). While the version is `0.x` /
pre-release, minor and pre-release bumps may contain breaking changes; they
are marked **Breaking** below.

## [Unreleased]

## [0.7.1] - 2026-12-24

String escapes now decode as in Neo4j 5.26 and 2026.10. A surrogate pair
(`'\uD83D\uDE00'`) is one character instead of an error. `\U` and the
uppercase `\B \F \N \R \T` are no escapes and stay as written, which changes
the value of literals that use them. No API changes.

### Changed

- `\U` is no longer an escape, and the uppercase `\B \F \N \R \T` no longer
  decode, as in Neo4j 5.26 and 2026.10: they stay as written, like `\q`.
  `'\U0001F600'` is the ten characters `\U0001F600` (it decoded to `😀`),
  `'\U0041'` is `\U0041` (it was an `InvalidEscape` error), and `'\N'` is a
  backslash and an `N` (it was a line break). The 0.6.1 entry that said `\U`
  takes exactly 8 hex digits, as in Neo4j, was wrong (#290).
- A `\u` escape for a high surrogate followed by `\u` and a low surrogate is
  one character, as in Neo4j: `'\uD83D\uDE00'` is `😀`. It was an
  `InvalidEscape` error. A lone or reversed surrogate stays an error, as a
  Rust `String` cannot hold one (#290).

## [0.7.0] - 2026-12-21

`shortestPath(…)` and `allShortestPaths(…)` are now told apart from
`SHORTEST 1` and `ALL SHORTEST` in the HIR, since Neo4j selects different
paths for them. This is a breaking change to the HIR: `PathPattern` has a
new field, and a path `WHERE` under a selective selector stays in the
pattern. Several queries that 0.6.1 accepted are now errors, as in
Neo4j 5.26 and 2026.10: relationships with a missing dash (`(a)-(b)`,
`(a)->(b)`), a missing alias, `YIELD` field or `DISTINCT` argument, and path
patterns that break the rules for shortest paths, selective selectors and
path modes. Rendering an error far into a long line no longer panics.

### Added

- **Breaking:** the HIR `PathPattern` has a new field, `shortest_function`.
  It is `true` when the selector is written as `shortestPath(…)` or
  `allShortestPaths(…)`. These forms select different paths than
  `SHORTEST 1` and `ALL SHORTEST`, which lower to the same `PathSelector`:
  they keep the shortest paths of the matches that satisfy the clause
  `WHERE`, while the other selectors select first and filter after.

### Fixed

- A relationship needs a dash on both sides of its detail. `(a)>(b)`, `(a)<(b)`, `(a)->(b)`, `(a)<-(b)`, `(a)-(b)`, `(a)-[r]>(b)` and the other shapes with a missing dash parsed as a relationship; they are now syntax errors at the place where the dash is missing, with a help note that shows `-->`, `-[:T]->` and `<-[:T]-`. Neo4j 5.26 and 2026.10 reject every one of them.
- `RETURN 1 AS`, `CALL foo() YIELD`, `CALL foo() YIELD a AS` and
  `count(DISTINCT)` are syntax errors; they parsed and produced empty names.
- Rendering an error whose column is above 65535 (a very long single-line
  query) no longer panics with `Formatting argument out of range`.
- As in Neo4j, `shortestPath(…)` and `allShortestPaths(…)` must hold a
  single relationship with a minimum length of 0 or 1, and no quantified
  path pattern.
- As in Neo4j, a path pattern with a selective selector (`ANY`, `SHORTEST`
  and their forms) must be the only path pattern of its `MATCH`.
- As in Neo4j, an explicit path mode (`WALK`, `TRAIL`, `ACYCLIC`) cannot be
  used with a variable-length relationship (`-[*]->`). Under
  `REPEATABLE ELEMENTS`, every quantifier needs an upper bound, and the
  path modes `TRAIL` and `ACYCLIC` are errors.

### Changed

- **Breaking:** under a selective path selector, the `WHERE` of a
  parenthesized path (`SHORTEST 1 ((a)-->+(b) WHERE …)`) stays in
  `GraphPattern::predicates` instead of moving to `MatchOp::predicates`. It
  filters the matches before the selection, while the clause `WHERE`
  filters the selected paths, as in Neo4j.

## [0.6.1] - 2026-12-15

Parameter names that start with a digit, such as `$0hello`, now parse as in
Neo4j 2026.x. Two forms that 0.6.0 accepted are now errors, as in Neo4j:
`$0x1F`, and `$1AS x` without a space before `AS`. No API changes.

### Fixed

- A parameter name may start with a digit and go on with letters, as in
  `RETURN $0hello`, which Neo4j 2026.x and GQL accept. It prints as
  `` $`0hello` ``, which Neo4j 5 also accepts, except in a `RETURN` item
  without an alias, which keeps its text. As in Neo4j, text that reads as a
  float (`$1e5`) is still not a name. The name ends only where its letters
  and digits do, so `$1AS x` now needs a space before `AS` (#286).
- A hexadecimal integer after `$` (`$0x1F`) is reported, as in Neo4j;
  `` $`0x1F` `` is the name. A parameter name of digits with a leading zero
  prints in backticks (`` $`017` ``), since Neo4j 5 rejects `$017` (#286).

## [0.6.0] - 2026-12-10

Closes the parser gaps found by running the Cypher 25 listings of the Neo4j
manual through `decypher`. It adds vector index filter properties (`WITH
[n.p]`), the chronological comparisons `IS [NOT] BEFORE`, `AFTER`, `SAME
INSTANT` and `SAME REPRESENTATION`, query annotations (`@Name(…)`), subpath
variables and selectors in parenthesized paths, and composable `SHOW`: `SHOW
… YIELD` as a clause inside a query or a subquery body, after `USE`, with
`WHERE`, `EXECUTABLE BY` and `ORDER BY` / `SKIP` / `LIMIT`. Names such as
`order`, `skip`, `limit` and `all` now read as variables where Neo4j reads
them so. Bounds and integer literals follow Neo4j: a leading zero (`017`) is
an error, and quantifier bounds and path counts reach `i64::MAX`. Scoping
follows Neo4j 2026.x for `LET`, `FOREACH`, `LOAD CSV` and an importing `WITH
*` in `CALL { … }`. The Neo4j oracle now also checks the `analyze` tests and
test queries written with escapes.

The chronological comparisons and query annotations are taken from the
manual (Neo4j 2026.11 and 2026.12); no released server accepts them yet.

New AST and HIR variants and fields are marked **Breaking** below; the
largest are `ReadingClause::Show`, `QueryClause::Annotation`,
`Expression::Chronological`, the `PatternElement::Parenthesized` fields and
the `u64` bounds in the HIR.

### Added

- `CREATE VECTOR INDEX … ON n.e WITH [n.p, …]` parses the additional filter
  properties of a Cypher 25 vector index, as Neo4j 2026.x accepts them; on
  any other index kind `WITH` is reported (#257).
- Query annotations, `@Description("…") MATCH …`, which the Neo4j manual
  documents for Neo4j 2026.12: `@Name(…)` before any clause of a query, with
  no argument, one bare or several named literal arguments. Malformed
  values, repeated or missing argument names, and an annotation that no
  query clause follows are reported (#257).
- Cypher 25's chronological comparisons `a IS [NOT] BEFORE b`, `IS [NOT]
  AFTER`, `IS [NOT] SAME INSTANT` and `IS [NOT] SAME REPRESENTATION`, also in
  an extended `WHEN`. They bind like `STARTS WITH`, with an additive right
  operand. Without an operand, `n IS BEFORE` stays a label predicate (#257).
- A parenthesized path may name its path with a subpath variable,
  `MATCH SHORTEST 1 (p = (a)--+(b) WHERE length(p) > 1)`, as in Cypher 25
  and GQL. As in Neo4j, `analyze` accepts it only around the whole path of a
  selector other than `ALL`, and the `WHERE` inside the parentheses sees
  it (#257).
- Cypher 25's composable `SHOW`: a `SHOW … YIELD …` command is a clause of
  a query, so `UNION`, `NEXT`, `WITH`, `MATCH`, another `SHOW` and
  `CALL { … }` combine with it (`SHOW PROCEDURES YIELD name RETURN name
  UNION SHOW FUNCTIONS YIELD name RETURN name`), as Neo4j 2026.x accepts.
  As in Neo4j, it needs `YIELD` with named columns there, and a query cannot
  end with it. `sema::analyze` and `analyze` bind the yielded columns for
  the clauses after it. Before, such a query was `Unsupported` (#272).
- More `SHOW` forms that Neo4j accepts. A lone `SHOW` is the standalone
  command as the body of an unscoped `CALL { … }` or of `COUNT`, `EXISTS`
  and `COLLECT { … }`, so it needs no `YIELD` there (`CALL { SHOW FUNCTIONS
  } RETURN 1`, `CALL { SHOW FUNCTIONS YIELD name } RETURN name`); in `CALL
  () { … }` it stays a clause. A standalone `SHOW` may start with `USE`
  (`USE neo4j SHOW FUNCTIONS`). Inside a query, Cypher 25's other
  composable kinds (`SHOW RANGE INDEXES`, `SHOW NODE KEY CONSTRAINTS`, `SHOW
  BUILT IN FUNCTIONS`, `SHOW CURRENT USER`, `SHOW TRANSACTIONS`, `SHOW
  SETTINGS`, `SHOW HOME DATABASE`, …) and `TERMINATE TRANSACTIONS` are
  clauses, kept as written. At the start of a statement they stay
  administration commands (#279).

### Changed

- **Breaking:** `ast::query::ReadingClause` has a new `Show` variant, a
  `SHOW` command inside a query; `QueryBody::Show` stays the standalone
  `SHOW …` and `SHOW … YIELD … RETURN …`. `hir::Operation` has a new `Show`
  variant holding the new `hir::ops::ShowOp`. The CST's `SHOW_CLAUSE` no
  longer holds the `RETURN` after `YIELD`, which is a clause of its own, and
  `ShowClause::return_clause` is gone (#272).
- **Breaking:** `ast::schema::Show` has a new `use_clause` field, the `USE`
  of a standalone `USE g SHOW …`, and `ast::schema::ShowKind` has the new
  `Other` and `Terminate` variants, kinds kept as text. A
  `ReadingClause::Show` may now lack `YIELD` or have `YIELD *` when it is
  the lone clause of an unscoped `CALL { … }` or subquery-expression body
  (#279).

- **Breaking:** new `Expression::Chronological` with the
  `ast::expr::ChronologicalOperator` enum, `hir::ExprKind::Chronological`
  and `SyntaxKind::CHRONOLOGICAL_PREDICATE_EXPR` for the chronological
  comparisons (#257).
- **Breaking:** `ast::CreateIndex` has a new `with_properties` field, the
  filter properties after `WITH` of a vector index (#257).
- **Breaking:** `ast::query::QueryClause` has a new `Annotation` variant,
  holding the new `ast::clause::Annotation`; `SyntaxKind` has the new `AT`,
  `ANNOTATION` and `ANNOTATION_ARGUMENT` (#257).
- **Breaking:** `ast::pattern::PatternElement::Parenthesized` has a new
  `variable` field for the subpath variable, and is kept when it has one;
  `hir::pattern::PathPattern` has a new `subpath_binding` field (#257).
- **Breaking:** `ast::pattern::PatternElement::Parenthesized` has a new
  `selector` field, a path selector or path mode inside the parentheses.
  Plain parentheses now stay in the AST around a juxtaposed element and
  around a group with a subpath variable, where Neo4j tells them apart
  (#273).
- **Breaking:** `ast::With` has a new `let_clause` field, `true` for a
  Cypher 25 `LET` (#240).
- **Breaking:** the HIR keeps quantifier bounds, variable-length bounds and
  path counts as `u64`: `hir::pattern::QuantifiedPattern::{min, max}` and
  `RelationshipLength::Variable { min, max }` are `u64`, and
  `PathCount::Fixed` holds a `NonZeroU64` (#246).
- **Breaking:** `ast::schema::Show` has new `order`, `skip` and `limit`
  fields, the `ORDER BY`, `SKIP` and `LIMIT` after the `YIELD` items (#257).
- **Breaking:** `ast::schema::ShowKind::Functions` and `Procedures` hold an
  `Option<ShowExecutable>`, the `EXECUTABLE [BY …]` filter (#257).

### Fixed

- `analyze` lowers a standalone `SHOW` command, so it rejects `SHOW
  FUNCTIONS YIELD name RETURN signature` as `sema::analyze` does (#279).
- A `SKIP` or `LIMIT` after a `SHOW`'s `YIELD` that is not an integer
  literal (`SKIP $p`, `LIMIT 1 + 1`) is rejected unless a clause follows the
  command and no `WHERE` follows the value; Neo4j 5 takes only a literal
  there, and Neo4j 2026.x reads any other value as a clause of its own
  (#279).

- `sema::analyze` resolves the `WHERE`, `ORDER BY` and `RETURN` of a
  standalone `SHOW … YIELD name …` against the yielded columns, and allows
  aggregates in its `RETURN` (`SHOW FUNCTIONS YIELD name RETURN count(*)`).
  Before, it reported the columns as unresolved. Each statement of a script
  now starts with nothing bound, so `CALL db.labels() YIELD label; CALL
  db.labels() YIELD label` no longer reports `label` redeclared (#272).
- A parenthesized path may hold juxtaposed elements, `MATCH SHORTEST 1
  (p = (a) (()--())+ (b))`, as in Neo4j. A path selector or path mode inside
  the parentheses (`(SHORTEST 1 (a)--+(b))`) now parses, as in Neo4j's
  grammar, and `analyze` reports it. `analyze` also reports plain
  parentheses around a subpath variable (`SHORTEST 1 ((p = …))`) and a
  parenthesized path juxtaposed with a node (`(x) (((a)--(b))+)`), as Neo4j
  does (#273).
- `order`, `skip` and `limit` can be the first projection item
  (`WITH 1 AS order RETURN order`), as in Neo4j. Before, `RETURN order` read
  `ORDER` as the start of `ORDER BY` (#257).
- A hexadecimal, octal or leading-zero quantifier bound (`{0x2}`, `{017}`)
  or path count (`ANY 0x2`) is a syntax error, as in Neo4j 5.26 and 2026.x.
  A variable-length bound rejects a leading zero (`[*017]`) and a separator
  in a `0x`/`0o` bound, but keeps `0x` and `0o` bounds (`[*0x10]`), which
  openCypher's `RangeLiteral` takes and Neo4j rejects (#251).
- A legacy leading-zero octal integer literal (`RETURN 017`, `00`, `0_1`)
  is a syntax error with a hint to write `0o17`, as in Neo4j 5.26 and 2026.x
  and openCypher. `0`, `0o17` and floats such as `01.5` stay valid (#270).
- Quantifier bounds (`{4294967296}`) and path counts (`ANY 4294967296`) are
  accepted up to `9223372036854775807`, as in Neo4j 5.26 and 2026.x, instead
  of stopping at `4294967295` (#246).
- A variable-length bound above `4294967295` (`[*1..4294967296]`) no longer
  wraps around in the HIR, and one above `9223372036854775807` is reported as
  a number that is too large instead of being dropped, which made the bound
  unlimited (#246).
- `analyze` and `sema::analyze` report a negative quantifier or
  variable-length bound in a hand-built AST instead of lowering it to `0`
  (#246).
- `LET x = …` reports a redeclared variable when `x` is already visible
  (`MATCH (n) LET n = 1`, `LET a = 1 LET a = 2`), and an aggregate in a `LET`
  item is not allowed, as in Neo4j 2026.x (#240).
- In `WITH *, 1 AS n` and `RETURN *, 1 AS n` the item replaces the visible
  `n`: the HIR projects and returns one column `n` instead of two (#240).
- The Neo4j oracle also checks the queries of the `analyze` and
  `sema::analyze` tests, and records a Neo4j internal error as `unknown`
  instead of failing (#240).
- The Neo4j oracle also checks the test query literals that contain an
  escape or a `\` line continuation, decoded as rustc does, instead of
  skipping them (#271).
- A `FOREACH` variable may shadow a visible name, and a `CREATE` / `MERGE`
  in a `FOREACH` body may re-create a bound node, relationship or path
  (`MATCH (a) FOREACH (x IN [1] | CREATE (a))`), which then gets a binding of
  its own, as in Neo4j; re-creating the loop variable stays an error (#242).
- An importing `WITH *` in `CALL { … }` imports every outer variable, alone
  or followed by plain references (`CALL { WITH *, n … }`), and `n AS n`
  counts as a plain reference, as in Neo4j 5.26 and 2026.x. `WITH *` with
  `DISTINCT`, `WHERE`, `ORDER BY`, `SKIP`, `LIMIT` or an aliased item is
  still an invalid importing `WITH` (#244).
- `LOAD CSV … AS row` may replace a visible `row` of the same query
  (`MATCH (row) LOAD CSV FROM 'f' AS row RETURN row`), as in Neo4j 2026.x;
  later clauses see the row. A variable a subquery imports with `CALL (row)`
  or `CALL (*)`, or sees from `EXISTS`, `COUNT` or `COLLECT`, is still
  reported as redeclared (#243).
- A keyword used as a variable, such as `node`, can take a map projection:
  `RETURN node{.*, embedding: null}` was rejected with `expected clause`
  (#254).
- A quoted string may contain a line break, as in Neo4j: `RETURN 'a` and a new
  line and `b'` was rejected as an unterminated string (#255).
- `count(ALL x)` and other calls with `ALL` before the arguments were rejected;
  `ALL` is the default of `DISTINCT`. As in Neo4j, it is the modifier also
  before a sign: `count(all + 1)` counts `+1`. A variable named `all` is
  printed with backticks, so that `f(all)` does not read back as `f()` (#256).
- `SHOW … YIELD` takes `ORDER BY`, `SKIP` / `OFFSET` and `LIMIT` after its
  items, before `WHERE` (`SHOW CONSTRAINTS YIELD name ORDER BY name`), as in
  Neo4j; it failed with `expected RETURN after WITH` (#257).
- `SHOW FUNCTIONS` and `SHOW PROCEDURES` take `EXECUTABLE`,
  `EXECUTABLE BY CURRENT USER` and `EXECUTABLE BY name`, as in Neo4j (#257).
- `SHOW INDEXES`, `CONSTRAINTS`, `FUNCTIONS`, `PROCEDURES`, `DATABASES` and
  `DATABASE` take a `WHERE` filter without `YIELD`
  (`SHOW INDEXES WHERE name = 'x'`), as in Neo4j. A `RETURN` without `YIELD`
  (`SHOW INDEXES RETURN name`) is rejected, as in Neo4j (#257).

## [0.5.0] - 2026-12-01

The Cypher 25 / GQL release, checked against real Neo4j servers. `decypher`
now parses the Cypher 25 query language: `FILTER`, `LET`, `FOR`,
`GROUP BY`, `NEXT`, `WHEN … THEN … ELSE`, braced queries, `SEARCH`, map
comprehensions, `allReduce`, interpolated strings, `DEFINE FUNCTION` and
`DEFINE PROCEDURE`, plus the remaining Neo4j 5 gaps: planner hints, match
and path modes, `OFFSET`, `INSERT`, `USE GRAPH`, keyword names, digit
separators and administration commands. A whole-repository audit fixed
crashes, quadratic parsing, dropped `EXPLAIN`/`PROFILE` prefixes, clause
reordering, `CALL { }` imports, `FOREACH` lowering, `VisitMut`, printer
quoting and precedence, and the npm release workflow. A new opt-in oracle
(`task test:neo4j`) compares decypher with Neo4j 5.26 and 2026.10 on about
5,000 queries; `decypher` accepts whatever openCypher or Neo4j accepts.

Many AST, HIR and error types changed; every such change is marked
**Breaking** below. Notably, a query is now `Statement { options, body }`,
each query part holds one ordered `clauses` list, schema command names are
`CommandName`, and the serde/npm JSON follows these shapes.

### Added

- **Breaking:** planner hints after a `MATCH` pattern (Neo4j's `hint`):
  `USING [TEXT | RANGE | POINT | BTREE] INDEX [SEEK] n:A(x, …)`,
  `USING JOIN ON n, …` and `USING SCAN n:A` (`USING EXPAND …` is a syntax
  error, as Neo4j rejects it). `Match`
  gains `hints: Vec<Hint>`; the HIR leaves them out, as they do not change
  the result, but reports a hint on an unknown variable (#172).
- An opt-in oracle test, `tests/neo4j_oracle.rs`, checks with `EXPLAIN`
  that real Neo4j 5.26 and 2026.x servers (from `docker-compose.yml`) agree
  with `parse` and `analyze` on every test query, and accept the printed
  form. Known disagreements are kept in `tests/neo4j_oracle_baseline.txt`;
  `task test:neo4j` runs it, and so does CI.
- `js-safe-integers` feature: with `serde`, AST integers beyond
  ±(2^53 − 1) serialise as decimal strings. The wasm bindings enable it.
- **Breaking:** Cypher 25's interpolated strings, `s'Hello {name}!'` and
  `S"sum: {1 + 2}"`, with nesting and `\{` / `\}` escapes; `s` right before
  a quote starts one, so `s + 'x'` stays a variable. The lexer gains modes
  for them. New variants: `SyntaxKind::INTERPOLATED_*` and `INTERPOLATION`,
  `Expression::InterpolatedString` (with `InterpolatedPart` text or
  expression parts, printed as written) and the HIR's
  `ExprKind::InterpolatedString`, typed `STRING`. A map, list, node,
  relationship or path inside `{…}` is a type error, as `toString()` does
  not take one (#183).
- **Breaking:** Cypher 25's map comprehension, in its list form
  `{x IN list [WHERE p] | key: value}` and its map form
  `{k: v IN map [WHERE p] | key: value}`. `{k: v IN xs}` stays a map literal;
  only a `|` after the source makes it a comprehension. The key is an
  additive-level expression, so `{x IN l | x.name: x.age}` keys on `x.name`.
  New `Expression::MapComprehension`, `ExprKind::MapComprehension`,
  `SyntaxKind::MAP_COMPREHENSION` and `Visit::visit_map_comprehension`; the
  result types as `MAP`, and aggregates inside are rejected (#183).
- **Breaking:** Cypher 25's `SEARCH x IN ((VECTOR | FULLTEXT) INDEX name
  FOR query [WITH ANALYZER a] [WHERE p] [SKIP n] LIMIT m) [SCORE AS s]` in
  a `MATCH`, before or after its `WHERE`. `Match` gains
  `search: Option<Box<Search>>`. The HIR has no operation for it and reports it
  as unsupported (#183).
- **Breaking:** Cypher 25's `allReduce(acc = init, x IN list | step,
  predicate)`: a `ReduceExpression` with the new `predicate` field, and an
  HIR `ExprKind::Reduce` with `predicate: Option<ExprId>`. `allReduce` with
  other arguments stays an ordinary call (#183).
- Cypher 25's `n IS [NOT] [LABELED] A` (printed as `n:A` or `NOT n:A`), and
  node and relationship patterns that start with `WHERE`: `(WHERE n.x > 1)`
  and `-[WHERE r.w > 0]->`. A variable named `where` still works where
  nothing but the rest of a pattern follows it (#183).
- **Breaking:** Cypher 25's `FILTER [WHERE] e`, `LET x = e, …`,
  `FOR x IN list`, `RETURN ALL`/`WITH ALL` and `GROUP BY ()`/`ALL`/`e, …`.
  `FILTER` and `LET` become a `With` with `star` set (they keep every
  variable), `FOR` an `Unwind`; `With` and `Return` gain
  `group_by: Option<GroupBy>`. The HIR accepts `GROUP BY` keys that are
  the non-aggregating items (without an aggregate, the projection is
  `DISTINCT`), reports a non-aggregating item that is no key, and reports
  keys that are not projected, or items computed from the keys, as
  unsupported (#183).
- `OFFSET` as Cypher 25's spelling of `SKIP` (printed as `SKIP`), and
  `ORDER BY` / `SKIP` / `LIMIT` as a clause of their own (Neo4j's
  `orderBySkipLimitClause`): `MATCH (n) ORDER BY n.x LIMIT 5 RETURN n`. Such
  a clause is a `With` with `star` set, printed as `WITH * ORDER BY …`
  (#173).
- Cypher 25's types in type predicates and constraints:
  `TIMESTAMP WITH[OUT] TIMEZONE`, `TIME WITH TIMEZONE` (also
  `… TIME ZONE`), `UUID`, and `VECTOR`, `VECTOR(n)`, `VECTOR<T>(n)` and
  `VECTOR(n, T)`. `IS :: TIMESTAMP WITH TIMEZONE` used to fail with
  "expected RETURN after `WITH`" (#174; the bare `x :: T` came with #166).
- **Breaking:** match modes, path modes and more path selector forms:
  `MATCH REPEATABLE ELEMENTS …` / `DIFFERENT RELATIONSHIPS` (also the
  singular `… BINDINGS` forms), Cypher 25's path modes `WALK`, `TRAIL` and
  `ACYCLIC` (alone or after a selector), `SHORTEST k PATH GROUP`, and a
  parameter as the count (`SHORTEST $k`, `ANY $k`). In the AST, `Match`
  gains `mode`, `PathSelector` gains `mode`, `PathSelectorKind` gains
  `Unspecified` and its counts are `SelectorCount`; in the HIR, `MatchOp`
  gains `mode`, `PathPattern` gains `mode`, and the counts of
  `PathSelector` are `PathCount` (fixed or a parameter) (#175).
- **Breaking:** the dynamic labels and types `$any(…)` and `$all(…)`
  (Neo4j's `dynamicAnyAllExpression`), on nodes, relationships and in label
  predicates. `LabelExpression::Dynamic` gains `quantifier`; in the HIR,
  `$any(…)` is the new `LabelExpr::DynamicAny`, and `$all(…)` is
  `LabelExpr::Dynamic`, like `$(…)` (#176).
- `SET n IS A` and `REMOVE n IS A` (Neo4j's `SetLabelsIs` /
  `RemoveLabelsIs`), the same as `SET n:A` / `REMOVE n:A`, and printed that
  way (#177).
- `USE GRAPH name` (Neo4j's `useClause`), the same as `USE name` and
  printed that way (#178).
- Underscore digit separators in number literals: `1_000`, `1_000.5`,
  `0xFF_FF`, `0o7_7`; a `_` counts only between two digits. Values print
  without them (#179).
- Every keyword, `TRUE`, `FALSE`, `NULL` and `WHERE` included, as a
  property key, label or relationship type (Neo4j's `symbolicNameString`):
  `n.null`, `(n:Where)`, `[r:NULL]`, `WHERE n:Null`, `SET n:Null`. Such
  names print escaped (`` n.`null` ``) (#180).
- **Breaking:** GQL's `INSERT pattern` (Neo4j's `insertClause`), parsed and
  lowered as `CREATE` and printed as written (`Create` gains `insert`), and
  `NODETACH DELETE`, a plain `DELETE` (#181).
- **Breaking:** administration commands that decypher has no AST for are
  kept as written in the new `SchemaCommand::Administration { text, span }`:
  users, roles, privileges (`GRANT`/`DENY`/`REVOKE`), databases (`CREATE`,
  `DROP`, `ALTER`, `START`, `STOP`), aliases, servers, `TERMINATE
  TRANSACTIONS`, and `SHOW` kinds other than the plain `INDEXES`,
  `CONSTRAINTS`, `FUNCTIONS`, `PROCEDURES` and `DATABASES` (`SHOW
  TRANSACTIONS`, `SHOW RANGE INDEXES`, …). They print back unchanged. Before,
  most were syntax errors, `SHOW TRANSACTIONS` & co. were `Unsupported`, and
  `CREATE DATABASE foo` failed with "empty input" (#188).
- **Breaking:** extended `WHEN` in a simple `CASE` (Neo4j's
  `extendedCaseAlternative`): `CASE x WHEN > 0 THEN …`, `WHEN 1, 2`,
  `WHEN IS [NOT] NULL`, `WHEN STARTS WITH 'a'`, `WHEN :: INTEGER`,
  `WHEN IS NORMALIZED`, and Cypher 25's `WHEN IN [1]` (Cypher 5 read `IN`
  there as a variable). The tested operand is the new
  `Expression::CaseOperand`, printed as nothing; a comma list becomes one
  alternative per operand. In the HIR such a `CASE` is a searched one whose
  `WHEN`s test the operand (#166).
- The bare type predicate `x :: INTEGER`, which prints as `x IS :: INTEGER`
  (part of #174).
- **Breaking:** the subquery scope `CALL (a, b) { … }`, `CALL (*) { … }`
  and `CALL () { … }` (Neo4j's `subqueryScope`), also inside `EXISTS`,
  `COUNT` and `COLLECT`. `CallSubquery` has a new `scope:
  Option<SubqueryScope>`; name resolution and the HIR import only the
  listed variables (all for `*`, none for `()`), and an unknown one is an
  unresolved variable (#167).
- A query may end with a unit subquery, a `CALL { … }` that returns
  nothing (`… CALL { WITH row CREATE … } IN TRANSACTIONS`); its body is an
  empty `SinglePartBody::Updating`, lowered with a `Finish` operation as a
  query that ends in updates is. `FINISH` may end a subquery body (#168).
- **Breaking:** all `IN TRANSACTIONS` parameters of Neo4j's
  `subqueryInTransactionsParameters`, in any order: `OF expr ROW[S]` (any
  expression, not only an integer), `IN [n] CONCURRENT TRANSACTIONS`,
  `ON ERROR RETRY [FOR d SECONDS] [THEN CONTINUE | BREAK | FAIL]`,
  `REPORT STATUS AS s` (binding `s` in the outer query) and Cypher 25's
  `DISJOINT BY AUTO | NONE | (exprs)`. `InTransactions` (AST and HIR) gains
  `concurrency`, `retry`, `report_status` and `disjoint_by` (#169).
- **Breaking:** `OPTIONAL CALL` for procedures and subqueries (Neo4j's
  `callClause` and `subqueryClause`). `StandaloneCall`, `InQueryCall` and
  `CallSubquery` gain `optional`, and so do the HIR's `CallProcedureOp` and
  `CallSubqueryOp`: a row whose call yields nothing is kept, with `null`s
  (#170).
- **Breaking:** `WHERE` inside a parenthesized path (Neo4j's
  `parenthesizedPath`): `((a)-[:R]->(b) WHERE a.v < b.v)+` and
  `((a)-->(b) WHERE …)`. `PatternElement::Parenthesized` is now
  `{ element, where_clause }` and is kept only when it has a `WHERE`; the
  HIR's `GraphPattern` gains `predicates`, which hold per repetition in the
  inner pattern of a quantified group, and which a `MATCH` moves into its
  own `predicates` otherwise (#171).
- **Breaking:** Cypher 25's query composition: `q1 NEXT q2` (`q2` sees the
  columns `q1` returns), `WHEN cond THEN q … [ELSE q]`, and braced queries
  `{ … }` and `USE g { … }`, also in `UNION`s and in `CALL`, `EXISTS`,
  `COUNT` and `COLLECT` bodies. `USE g { … }` used to fail with "unexpected
  token `(`, expected `}`". In the AST, `QueryBody::Regular` is now
  `QueryBody::Composite(NextStatement)`, a list of `RegularQuery`s joined by
  `NEXT`; `RegularQuery` is an enum of `Union(UnionQuery)` (the former
  struct) and `When(When)`; `SingleQueryKind` gains `Block`; subquery bodies
  (`CallSubquery::query`, `CollectSubqueryExpression::query`, and
  `ExistsInner::Query`, formerly `ExistsInner::RegularQuery`) are
  `NextStatement`s. The HIR lowers `NEXT` as if the `RETURN` before it were
  a `WITH`; it reports `WHEN` as unsupported, after checking that its
  branches return the same columns. Braced queries nest at most 15 levels,
  like `CALL { … }` (#183).
- **Breaking:** Cypher 25's local definitions before a query, at the top
  level and in braced queries and `CALL`, `EXISTS`, `COUNT` and `COLLECT`
  bodies: `DEFINE FUNCTION name(params) [:: type] (= expr | { query })` and
  `DEFINE PROCEDURE name(params) [:: (fields)] { query }`, with namespaced
  names and parameters of the form `name [[:: | TYPED] type] [= default]`.
  `define` stays usable as a variable. `NextStatement` gains
  `definitions: Vec<LocalDefinition>` (an enum of `LocalFunction` and
  `LocalProcedure`, with `LocalField` parameters and output fields and a
  `LocalFunctionBody`); a top-level query with definitions is a
  `QueryBody::Composite`. New CST kinds `LOCAL_DEFINITION`,
  `LOCAL_FUNCTION`, `LOCAL_PROCEDURE`, `LOCAL_FIELDS` and `LOCAL_FIELD`, a
  new `SymbolKind::Parameter`, and `Visit::visit_local_definition`.
  Analysis resolves a body against its parameters only and defaults in the
  enclosing scope; the names are known to the query after them (and to
  later definitions), so a strict catalog does not report their calls. The
  HIR has no definitions: it reports them as unsupported, after checking
  their bodies and defaults. An empty braced query, `{ }`, is now a syntax
  error instead of an internal error (#183).

### Changed

- **Breaking:** `Query::statements` holds the new `ast::Statement`, a
  `body: QueryBody` with the `options: Vec<QueryOption>` written before it
  (`QueryOption::Explain`, `Profile`, `Cypher(settings)`); read
  `statement.body` where you matched a `QueryBody`. The CST wraps each
  option in the new `SyntaxKind::QUERY_OPTION`. `analyze` ignores the
  options, as they change how Neo4j runs a statement, not what it reads or
  writes. Options with no statement after them (`EXPLAIN;`) are a syntax
  error.
- **Breaking:** a query part keeps its reading and updating clauses in
  source order, as Cypher 25 allows them in any order: `CREATE (a) MATCH (b)
  RETURN b` printed as `MATCH (b) CREATE (a) RETURN b`, and lowered its
  operations in that order, too. `SinglePartQuery` and `MultiPartQueryPart`
  now have one `clauses: Vec<QueryClause>` (new enum, `Reading` or
  `Updating`) instead of `reading_clauses` and `updating_clauses`/the
  updating clauses of the body; `SinglePartBody` is `Return`, `Finish` or
  `None` (the part ends after its last clause). The serialised JSON of the
  wasm/npm package changes the same way. A part without `RETURN` must now
  end with an updating clause, a unit `CALL { … }`, or a procedure call
  after an update: `CREATE (a) MATCH (b)` is an error.

- **Breaking:** the built-in function catalog follows the Neo4j 5 and
  Cypher 25 function lists (checked against the Cypher 25 manual):
  - Cypher 25's aggregate names `collect_list`, `percentile_cont`,
    `percentile_disc`, `stdev_samp` and `stdev_pop` are aggregates, so they
    group and nest like `collect` & co.
  - New: `coll.*`, `string.indexOf`/`join`/`regexReplace`, `ln`,
    `ceiling`, `cardinality`, `path_length`, `uuid`, `uuid.*Bits`,
    `duration_between`, `format`, `zoned_datetime`, `local_datetime`,
    `local_time`, `zoned_time`, `vector`, `vector_distance`, `vector_norm`,
    `vector_dimension_count`, `property_exists`.
  - `<temporal>.truncate` takes 1 to 3 arguments (`date.truncate('day')`).
  - Removed, as neither manual has them: `distance` (use `point.distance`),
    `var`, `varP`, and `length` of a string or list (use `size`).
  - The keyword argument of `vector(v, n, INT8)`, `vector_distance(…,
    EUCLIDEAN)` and `vector_norm(…, EUCLIDEAN)`, and the key of
    `property_exists(n, key)`, are strings that print as written; they were
    read as variables (#182).
- **Breaking:** removed syntax kinds the parser never produced, so the
  raw `u16` value (`SyntaxKind::into_u16`) of most kinds changes:
  `BACKTICK`, `KW_CALL_SUBQUERY`, `QUERY`, `REGULAR_QUERY`, `SINGLE_QUERY`,
  `SINGLE_PART_QUERY`, `MULTI_PART_QUERY`, `READING_CLAUSE`,
  `UPDATING_CLAUSE`, `STRING_LIST_NULL_EXPR`, `ATOM`, `LITERAL`,
  `NAMESPACE`, `PROPERTY_EXPRESSION`, `PARTIAL_COMPARISON` and
  `ESCAPED_CHAR`. With them go the typed CST wrappers `cst::InQueryCall`
  (and `cst::Clause::InQueryCall`), `cst::Namespace`,
  `cst::PropertyExpression`, and `FunctionName::namespace` and
  `ProcedureName::namespace`. An in-query `CALL` is a `STANDALONE_CALL`
  node.
- **Breaking:** removed error variants that nothing constructed:
  `ErrorKind::UnexpectedEof`, `UnterminatedString`, `InvalidAssignment`,
  `DistinctNotAllowed` and `InvalidReference`, and
  `SemaError::DistinctNotAllowed` and `InvalidReference`.
- Floats print through `Debug` instead of `ryu`, which is no longer a
  dependency: `1.5e-5` prints as `1.5e-5`, not `0.000015`. Both parse to
  the same value.
- **Breaking:** an index, constraint or database name in a command may be a
  keyword or a parameter, as Neo4j's `commandNameExpression` allows:
  `DROP INDEX node`, `DROP CONSTRAINT $c IF EXISTS`, `CREATE INDEX $n FOR …`,
  `CREATE CONSTRAINT $c …`. `SHOW DATABASE` takes an optional name
  (`SHOW DATABASE`, `SHOW DATABASE neo4j`, `SHOW DATABASE $db`); without
  one it failed with an internal error. The new `CommandName` enum
  (`Name(SymbolicName)` or `Parameter(Parameter)`) is the type of
  `DropIndex::name` and `DropConstraint::name`, and of `CreateIndex::name`
  and `CreateConstraint::name` inside their `Option`. `ShowKind::Database`
  holds an `Option<CommandName>`, which the visitors walk
  (`walk_show_kind`). `FOREACH (node IN …)` accepts a keyword as its
  variable.
- **Breaking:** `FINISH` keeps the updating clauses before it. Before,
  `MATCH (n) SET n.x = 1 FINISH` printed as `MATCH (n) FINISH`, and the HIR
  had no `Set`; the same for `CREATE`, `MERGE`, `DELETE`, `REMOVE` and
  `FOREACH`. `SinglePartBody::Finish` is now a struct variant with
  `updating` and `finish`, and the HIR lowers the updates before its
  `Finish` operation. A clause after `FINISH` (`MATCH (n) FINISH RETURN n`)
  is an `InvalidClauseComposition` error; it used to be dropped (#163).
- **Breaking:** the normal form of `normalize(source, NFKD)` is a keyword:
  the new `Expression::Normalize { source, form, span }` prints it without
  backticks and lowers to `normalize(source, 'NFKD')` in the HIR. Before, it
  was read as a variable and printed as `` `NFKD` ``. The one-argument
  `normalize(source)` stays a function call, and `` `NFKD` `` a variable
  (#165).
- **Breaking:** `CREATE INDEX` and `CREATE CONSTRAINT` keep what they say.
  Before, `CREATE INDEX idx FOR (n:A) ON (n.x)` printed as
  `CREATE INDEX idx FOR n`, constraints lost their label and property and
  printed invalid Cypher (`NODE KEY IS UNIQUE (…)`, `PROPERTY TYPE IS (…)`),
  and `IS NOT NULL` became `IS UNIQUE` after one round trip. Both now hold a
  `SchemaPattern` (node or relationship, variable, labels or types), the
  properties as expressions, `IF NOT EXISTS` and `OPTIONS` (a map or a
  parameter); `ConstraintKind` is `Unique`, `Key` (each with an optional
  `NODE`/`RELATIONSHIP`), `NotNull` and `PropertyType { type_name }`.
  `IndexKind` gains `Vector` and `Btree`. The parser follows Neo4j's rules:
  composite `ON (n.a, n.b)`, `ON EACH [...]` for full-text and
  `ON EACH labels(n)` / `type(r)` for lookup indexes, arrows in
  relationship patterns, the name before `IF NOT EXISTS` (after it is still
  read and prints first), `::`, `IS ::` and
  `IS TYPED` type constraints, and `ON` as the older spelling of `FOR`
  (#164).
- **Breaking:** `RETURN *` after `SHOW … YIELD` keeps its star; it was
  dropped, so `RETURN *, name AS n` printed as `RETURN name AS n`.
  `schema::ReturnBody` gains `star: bool` (#204).

### Fixed

- `parse` rejects Cypher that neither openCypher nor Neo4j (5.26 and
  2026.x) accepts, as the Neo4j oracle found: an operator that binds
  tighter than the predicate before it (`x IS NULL + 1`, `x :: INT + 1`,
  `1 IS :: INT:A`) or than a `NOT` after it (`a + NOT b`, `a = NOT b`); a
  label predicate on a label predicate (`n:A IS B`, `n IS A IS B`); `IS`
  mixed with `:` (`n IS A:B`, `(n IS A:B)`, `(n:A IS B)`, `SET n IS A:B`,
  `REMOVE n IS A:B`); a bare
  `CALL` or `SHOW`; an index or constraint name after `IF NOT EXISTS`;
  `CREATE BTREE INDEX` and `CREATE CONSTRAINT … ON …`, removed in Neo4j 5;
  `NEXT`, `WHEN` or a braced query directly in `CALL { … }` without a
  scope (`CALL () { … }` takes them); a named path in `INSERT`; and
  `USING EXPAND` hints. The printer adds the parentheses these now need
  (`(x IS NULL) + 1`, `a + (NOT b)`, `(n:A):B`).
- `analyze` and `sema::analyze` no longer reject queries that the Neo4j
  oracle showed Neo4j accepts:
  - a relationship variable used twice in one `MATCH` pattern
    (`MATCH (a)-[r]->()-[r]->(a) RETURN r`), which matches nothing;
    `CREATE` and `MERGE` still may not re-bind one;
  - a dynamic relationship type `$(…)` or `$all(…)` in `CREATE` and `MERGE`,
    which is one type (`$any(…)`, `A|B` and no type are still errors);
  - in an aggregating projection, an `ORDER BY` that adds an aggregate to a
    projected expression (`RETURN me.age + you.age, count(*) ORDER BY
    me.age + you.age + count(*)`), which reads that item's column;
  - in an aggregating projection, an `ORDER BY` aggregate that is no item,
    whose arguments read the incoming variables (`WITH a.x % 3 AS m,
    min(a.y) AS lo ORDER BY sum(a.y)`), as Neo4j 2026.x accepts. The HIR's
    `Aggregate` operation computes it into a hidden binding for the `Sort`.
- `to_cypher` prints an extended `WHEN` type test of a simple `CASE` as
  `WHEN :: T`, or `WHEN IS NOT TYPED T` when negated, which Cypher 5 and
  Cypher 25 both accept. It printed `WHEN IS :: T`, which Cypher 5 reads as
  a cast of a variable `IS`.
- The oracle's Neo4j 5 server is pinned to `neo4j:5.26.34-community`, so its
  answers do not move with patch releases.
- `EXPLAIN`, `PROFILE` and `CYPHER …` before a statement are kept and
  printed. They were dropped, so a printed `EXPLAIN MATCH (n) DETACH DELETE
  n` deleted for real.
- `to_cypher` puts backticks on a name exactly where the bare name would
  not read back as the same name in that position. ``WITH 1 AS `inf` ``
  printed `inf`, which reads back as a float, and ``RETURN `index`(1)``,
  ``RETURN `node`.f(1)``, index and constraint names `for` and `if`, and
  ``DROP INDEX `concurrently` `` printed bare and failed to parse. The rule
  per position follows the parser: labels, relationship types, property
  and map keys stay bare except `TRUE`, `FALSE`, `NULL` and `WHERE`;
  variables stay bare except the keywords that start a clause, continue or
  shape an expression (`ORDER`, `IS`, `CASE`, `NOT`, `DISTINCT`, …), the
  float words and the normal forms (`NFC`, …); a call name, the variable of
  a map projection and a command name have their own, stricter lists.
- A `RETURN` item without an alias prints as written when that text still
  parses to the same expression, so its result column keeps its name:
  `RETURN count(*)` printed `COUNT(*)`, `aVg(    n.aGe     )` lost its
  spaces and `null OR [null]` became `NULL OR [NULL]`, which renamed the
  column (65 TCK and suite queries). An item whose expression a rewrite
  changed prints from the AST; aliased items print as before. The TCK test
  now checks column names after printing.
- Schema commands print in source order among the other statements; they
  printed first (`RETURN 1 AS a; CREATE INDEX …` swapped).
- `to_cypher` puts parentheses where an AST built or rewritten in code
  needs them: `Not(Or(a, b))` prints `NOT (a OR b)`, not `NOT a OR b`, and
  likewise for operands of arithmetic, `^`, comparisons, `IN`, the `IS`
  predicates and postfix bases (`(-x)[0]`, `(-9223372036854775808)[0]`).
  The rules follow the parser's precedence levels, so a parsed query prints
  exactly as before.
- `CASE x WHEN IS A THEN …` prints its label check as `WHEN IS A`; it
  printed `WHEN :A`, which does not parse.
- `filter(x IN list WHERE …)` and `extract(x IN list | …)`, removed in
  Neo4j 5, are syntax errors with a hint to the list comprehension. They
  parsed into a call that had lost its arguments (``` `filter`(x) ```). A
  user function named `filter`, escaped or in a namespace, still parses.
- A string literal without a source form (`raw: None`) prints control
  characters escaped (`\n`, `\r`, `\t`, `\b`, `\f`, others as
  `\uXXXX`); a line break printed as is and did not parse. A string
  literal, or a text run of an interpolated string, whose `raw` no longer
  decodes to its `value` prints from `value`, so a rewrite of `value` alone
  is no longer lost.
- A `\u` escape in a string takes exactly four hex digits, as the lexer
  reads them: `'\u0041BC'` is `ABC`. It read up to eight digits, so `\u`
  before a hex digit failed with `InvalidEscape`.
- An empty `CALL { }` or `COLLECT { }` body is a syntax error ("expected
  subquery clause"); it was an internal error, "query is missing clauses".
- The wasm `parse()` threw "can't be represented as a JavaScript number" on
  valid queries with an integer beyond ±(2^53 − 1), such as
  `RETURN 9223372036854775807`. Such integers are now decimal strings in the
  AST; others stay numbers. A result that still cannot be converted comes
  back as `{ ok: false, errors }` instead of an exception.
- **Breaking:** `CALL { … }` without a scope clause sees only the outer
  variables its leading importing `WITH` names, as the Cypher 25 and
  Cypher 5 manuals require ("Variables from the outer scope must be
  explicitly imported"); it used to see all of them. `MATCH (a) CALL {
  RETURN a.x AS z } RETURN z` is now an unresolved-variable error, and in
  `MATCH (a) CALL { MATCH (a)-->(b) RETURN b } RETURN b` the inner `a` is a
  new variable. Each `UNION` branch imports on its own; `WITH *` imports
  nothing. An importing `WITH` that mixes in other items (`WITH n, 1 AS x`)
  or has `DISTINCT`, `ORDER BY`, `WHERE`, `SKIP` or `LIMIT` is an
  `InvalidClauseComposition` error. `EXISTS`, `COUNT` and `COLLECT`
  subqueries still see outer variables. New variant:
  `sema::SemaError::InvalidClauseComposition`.
- A clause after `RETURN` (`MATCH (n) RETURN n CREATE (m)`) is an
  `InvalidClauseComposition` error; it used to be moved before the `RETURN`.
- A nested `FOREACH` is lowered into the `FOREACH` around it instead of
  ahead of it, and a `MERGE` inside `FOREACH` keeps its `ON CREATE` and
  `ON MATCH` actions (#231).
- The variable of a `FOREACH`, and the variables its updates bind, are no
  longer visible after it (`FOREACH (x IN l | …) RETURN x` is an error) (#231).
- An aggregating item built from a grouping key (`RETURN n.a, n.a + count(*)`)
  reads the key's column instead of a variable gone after aggregation (#231).
- A standalone `CALL proc() YIELD x [WHERE …]` lowers its yields and its
  filter; unknown variables in that `WHERE` are reported (#231).
- `+=` on a property (`SET n.p += {…}`, `SET n[$k] += {…}`) is a syntax
  error: it takes a variable only. The HIR no longer emits a placeholder
  binding for it (#231).
- The variables of a quantified path pattern are typed as lists outside the
  group, so `((x)-->(y))+ RETURN x.name` or a later `MATCH (x)` is an error (#231).
- `sema::analyze` binds the row variable of `LOAD CSV` (#231).
- `count(DISTINCT *)` is a syntax error instead of being read as `count(*)` (#231).
- `SKIP` and `LIMIT` reject string, boolean and `null` literals
  (`LIMIT 'a'`), as they already rejected floats (#231).
- Every "does a clause start here" check now uses the one top-level list,
  bare-word clauses included. `CALL { LOAD CSV … }` parses; after
  `USE graph`, `FILTER`, `LET`, `FOR`, `OFFSET` and `WHEN` are no longer read
  as the graph name, and `USE graph INSERT (n)` and `USE graph NEXT …` are
  no longer misread as a graph function call or a graph named `NEXT`;
  `RETURN all NEXT RETURN …` reads `all` as a name, as before `UNION`.
- A keyword usable as a name is now a variable in `REMOVE from:L`, in a
  named path (`MATCH from = (a)-->(b)`), in a pattern comprehension
  (`[from = (a)-->() | from]`) and after `USE`, as everywhere else.
- `reduce(= 0, …)` without an accumulator name reports "expected variable"
  instead of parsing an empty name.
- **Breaking:** a local function or procedure name may be defined only once
  per query, as in Neo4j: a second `DEFINE FUNCTION` or `DEFINE PROCEDURE`
  of the same name is a `DuplicateLocalDefinition` error, also in a nested
  or sibling query body, and also when one is a function and the other a
  procedure. A local definition may still shadow a built-in. Local names
  are case-sensitive, so a call `F()` no longer resolves to a local `f`.
  New variants: `ErrorKind::DuplicateLocalDefinition` and
  `hir::HirDiagnostic::DuplicateLocalDefinition` (#224).
- **Breaking:** calls to local functions and procedures are checked against
  their definitions, as calls to built-ins are: the argument count
  (`InvalidNumberOfArguments`; parameters with a default are optional),
  arguments against declared parameter types (`InvalidArgumentType`), and
  `YIELD` fields against the declared outputs, or else the columns of the
  body's `RETURN` (the new `ErrorKind::UnknownProcedureField` and
  `hir::HirDiagnostic::UnknownProcedureField`). A declared result type is
  the type of the call. A parameter without a default after one with a
  default is reported (the new `ErrorKind::RequiredParameterAfterDefault`
  and `hir::HirDiagnostic::RequiredParameterAfterDefault`) (#223).
- A conditional query whose branches do not all return, such as
  `WHEN $p THEN RETURN 1 AS x ELSE CREATE ()`, is a `UnionColumnMismatch`, as
  Neo4j requires the same number and names of columns in every `WHEN`/`ELSE`
  part; it was accepted (#222).
- Incomplete input is a syntax error, not an internal error: a `SET` item
  without a target or operator (`SET = 1`, `SET n.x`, `SET :A`), `UNWIND …
  AS`, `LOAD CSV … AS` and `FOREACH (IN …)` without a variable, `FOREACH`
  without `(`, a `$` without a name, `.key` or `.*` in a map literal
  (`{.name}`; they belong to map projections), a map projection element
  that is not `key: expr`, `.key`, `variable` or `.*` (`p {id(p)}`), and
  `DROP INDEX` or `DROP CONSTRAINT` without a name. The removed
  `DROP INDEX ON :A(x)` form gets a help note.
- **Breaking:** `Inf`, `Infinity` and `NaN` (in any case) are float
  literals, as in Neo4j's grammar, where they come before a variable. Before,
  `RETURN Inf` read a variable and failed with `unresolved variable`, and the
  printer's `Infinity` and `NaN` did not parse back as numbers. A variable
  of that name now needs backticks; `nan(…)` and `inf.x` read as before
  (#165).
- `SHOW TRANSACTIONS`, `SETTINGS`, `USERS`, `ROLES`, `SERVERS` and other
  `SHOW` commands without an AST are `Unsupported`; they used to parse as
  `SHOW INDEXES` (#164).
- A list slice without bounds (`l[..]`) is the whole list; it was an
  internal error, "missing rhs". An empty index (`l[]`) is a syntax error
  (#213).
- The removed parameter syntax `{name}` is a syntax error (expected `:`)
  with a hint to write `$name`; it was an internal error, "missing value".
  A map entry without `:` is the same syntax error (#184).
- `VisitMut` keeps edits to the final part of a multi-part query: a rename
  of `n` turned `MATCH (n) WITH n RETURN n` into
  `MATCH (renamed) WITH renamed RETURN n`, as the walker visited a copy of
  that part. `visit_single_query` no longer fires a second time on that
  copy.
- The statement loop no longer skips the rest of a schema command up to the
  next `;`: an unparsed tail (`DROP INDEX idx garbage`) is a syntax error
  (#188).
- Displaying the diagnostics of `parse_all` panicked when a second error
  followed the first ("end byte index 17 is out of bounds" for
  `RETURN ); RETURN )`): later errors kept the re-parsed rest as their
  source. They now carry the whole input, their notes move with them, and
  `Span::snippet_line` clamps a span that does not fit its source.
- Parsing was quadratic on input that opens many `{`s
  (`{k: v IN {k: v IN …`, `{x IN [1] | 1 {x IN …`): deciding whether a map
  comprehension follows scanned to the end of input at every `{`. The
  answers now come from one pass.
- A block comment without `*/` is an `UnterminatedComment` error at the
  `/*`; `RETURN 1 /* MATCH (n) DELETE n` parsed as `RETURN 1`.
- `\u` escapes take exactly 4 hex digits, as in Neo4j: `'\u000A0041'` is a
  newline then `0041`, not U+A0041. Fewer digits are an `InvalidEscape`
  error. (This entry first said that `\U` takes exactly 8 hex digits, as in
  Neo4j. Neo4j has no `\U` escape; see Unreleased.)
- Nested `reduce(…)` and quantified path groups (`((a)-->(b)){1,2}`)
  overflowed a 2 MB stack in debug builds about 90 levels deep, below the
  nesting limit. Their AST builders now keep the frames on the recursive
  path small, so the deepest accepted input fits again (about 1.3 MB).
- Multi-error recovery (`parse_all`) resynchronised at a `;` inside a
  backtick-quoted name or an interpolated string, and at a clause keyword
  inside a string; it also missed lower-case keywords. It now uses the
  lexer.
- The parser records at most 64 errors per parse, the last with a note that
  later errors are dropped; garbage input made one error every few tokens.

## [0.4.2] - 2026-11-30

One parser fix found by arqlet while supporting `trim(… FROM …)`: the trim
specification is recognised before any operand of the `FROM` form, and
`trim(FROM source)` parses. Every `trim` call that parsed in 0.4.1 reads the
same, except a specification followed by a comment, which 0.4.1 read as a
variable. No API changes.

### Fixed

- `trim(BOTH | LEADING | TRAILING … FROM source)` parses with a character such
  as `null` or `CASE … END` and with a comment after the specification.
  `trim(FROM source)`, with neither specification nor character, parses too. A
  character that starts with `(` or `[` is still read as a call or an index of
  `BOTH`, `LEADING` or `TRAILING`, as before (#159, #160, #161).

## [0.4.1] - 2026-11-27

Three fixes found by arqlet while moving to 0.4.0: column names of items
without `AS`, the order of a `WITH`'s `WHERE` against its `ORDER BY`, `SKIP`
and `LIMIT`, and comprehension variables after a narrowing projection. No
API changes; consumers that run a part's operations in order now get the
`WITH ... WHERE` result right without reordering them.

### Fixed

- A projection item without `AS` is named by its text up to its last token.
  Before, whitespace and comments that followed an expression became part of
  the name (`RETURN 1 + 1 LIMIT 1` named the column `1 + 1 `), and two items
  that differed only in them were not reported as duplicate columns (#154).
- The HIR puts the `Filter` of a `WITH ... WHERE` after the `Sort`, `Skip`
  and `Limit` of the same clause, the order in which they apply. Before, it
  came first, so a consumer running the operations in order filtered before
  sorting and cutting (#155).
- In the `WHERE` and `ORDER BY` of a `DISTINCT` or aggregating projection,
  text that reads like a projected item is no longer replaced by that item's
  column where it names a variable bound by a list or pattern comprehension,
  a quantifier (`all`, `any`, `none`, `single`) or `reduce` around it.
  Before, `WITH x, count(*) AS c WHERE [x IN [7] | x][0] = 7` read the column
  `x` inside the comprehension (#156).

## [0.4.0] - 2026-11-25

More of Cypher 5, Cypher 25 and GQL parses: `||` concatenation,
`trim(BOTH 'x' FROM s)`, and dynamic labels in `SET` and `REMOVE`. The HIR
records the `RETURN` column order, so consumers no longer read it from the
CST, and `range()` leaves wrongly typed arguments to runtime, as the
openCypher TCK expects. The new AST and HIR variants and the changed label
and `ReturnOp` fields are breaking changes, hence 0.4.0.

### Added

- The Cypher 25 hyperbolic functions `cosh`, `coth`, `sinh` and `tanh` in
  the function catalog (#138, #147).
- **Breaking:** the `||` concatenation operator (GQL, Cypher 5) for strings
  and lists, with the precedence of `+`: `SyntaxKind::PIPE_PIPE`,
  `ast::BinaryOperator::Concat` and `hir::BinaryOp::Concat`. Operands that
  can never be a string or list are reported as `InvalidArgumentType`
  (#136, #150).
- **Breaking:** `trim([BOTH | LEADING | TRAILING] [character] FROM source)`
  parses, as `ast::Expression::Trim` with a `TrimSpec` (CST: a `TRIM_SPEC`
  node and a `FROM` token in the `FUNCTION_INVOCATION`). The HIR lowers it
  to a call of `btrim`, `ltrim` or `rtrim` (source, then character), so
  consumers need no new node. `BOTH`, `LEADING` and `TRAILING` stay usable as
  variable names (#137, #151).
- **Breaking:** dynamic labels in `SET n:$(expr)` and `REMOVE n:$(expr)`,
  also mixed with static ones (`SET n:A:$(x)`), and `REMOVE n[key]`. The
  label lists of `ast::SetItem::Labels` / `ast::RemoveItem::Labels` are now
  `Vec<LabelExpression>`, and those of `hir::ops::SetItem::SetLabels` /
  `hir::ops::RemoveItem::Labels` `Vec<LabelExpr>` (`Name` or `Dynamic`).
  New `ast::RemoveItem::DynamicProperty` and
  `hir::ops::RemoveItem::DynamicProperty` (#135, #152).

### Changed

- **Breaking:** `range()` accepts arguments of any type during analysis. The
  TCK expects wrongly typed ones (`range(0, 1, 1.1)`) to fail at runtime
  with `InvalidArgumentType`, so a consumer now reports them when it
  evaluates the call. The argument count is still checked (#139, #148).
- **Breaking:** `ReturnOp::items`, which lowering always left empty, is
  replaced by `ReturnOp::columns: Vec<BindingId>`: the result columns in
  output order, the `RETURN *` variables (sorted by name) first, then the
  written items. Consumers no longer need the CST to order a result table
  (#140, #149).

### Fixed

- A composed expression in a dynamic label or type lost everything after
  its first operand: `MATCH (m:$(n.kind))` became `$(n)`, and
  `[r:$('A' + 'B')]` became `$('A')` (#152).

## [0.3.0] - 2026-11-25

Patterns keep everything they say: inline `WHERE`, path selectors such as
`shortestPath` and `SHORTEST k`, and quantified path patterns used to be
parsed and then dropped or flattened, so a consumer ran a different query
without an error. They now reach the AST and the HIR. The new HIR fields
and the reworked `GraphPattern` are breaking changes, hence 0.3.0.

### Added

- **Breaking:** `ErrorKind::InvalidPattern { reason }` and
  `HirDiagnostic::InvalidPattern`: a pattern that its clause cannot use, such
  as a `CREATE` or `MERGE` pattern with an inline `WHERE` (#132, #141).
- Kani proofs (`task verify`, and a CI job) for the integer literal parser
  (#145). They cover every ASCII input up to 6 bytes:
  - `parse_integer_magnitude` does not panic, and short decimal literals
    print back as written.
  - `parse_integer` is never negative.

### Changed

- The crate has no `unsafe` code any more and is `#![forbid(unsafe_code)]`.
  `SyntaxKind::from` used a `transmute`; it now looks the kind up in a table
  that is generated from the same list as the enum (#145).
- The crate and the npm package name the project site as their `homepage`
  (#142).

### Fixed

- **Breaking:** an inline `WHERE` in a node or relationship pattern
  (`MATCH (n:Person WHERE n.age > 25)`, `-[r:KNOWS WHERE r.since > 2020]->`)
  is no longer dropped silently. The AST keeps it in the new `where_clause`
  field of `NodePattern` and `RelationshipDetail`. The HIR keeps it in the new
  `predicate` field of `hir::pattern::NodePattern` and `RelationshipPattern`.
  The predicate can use every variable of its pattern. Name resolution, the
  aggregate check and the boolean type check apply to it like to a clause
  `WHERE` (#132, #141).
- **Breaking:** `shortestPath(…)` and `allShortestPaths(…)` are no longer
  dropped silently, and the GQL path selectors parse: `ALL`, `ANY [k]`,
  `ANY SHORTEST`, `ALL SHORTEST`, `SHORTEST k`, `SHORTEST [k] GROUPS`, each
  with an optional `PATH`/`PATHS`. The AST keeps the spelling in the new
  `PatternPart::selector` (`PathSelector`, `PathSelectorKind`). In the HIR,
  `GraphPattern::path_bindings` (`PathBinding`) is replaced by
  `GraphPattern::paths` (`PathPattern`): one entry per pattern part, with an
  optional path variable and a `PathSelector` (`All`, `Any(k)`,
  `Shortest(k)`, `ShortestGroups(k)`). `shortestPath` and `ANY SHORTEST`
  lower to `Shortest(1)`; `allShortestPaths` and `ALL SHORTEST` to
  `ShortestGroups(1)`. A path count of 0 or above 4294967295, and a selector
  in `CREATE` or `MERGE`, are `InvalidPattern` errors. The typed CST has a
  new `PATH_SELECTOR` node (#133, #143).
- **Breaking:** quantified path patterns keep their quantifier and their
  place in the path. `MATCH (a) ((x)-[:KNOWS]->(y)){1,2} (c)` used to lower
  the group once, as a third, unconnected pattern part. Now juxtaposed
  elements are one pattern part: the AST has the new
  `PatternElement::Sequence`, and in the typed CST they share one
  `ANONYMOUS_PATTERN_PART`. The HIR has the new `GraphPattern::quantified`
  (`QuantifiedPattern`: one repetition as an inner `GraphPattern`, `min`,
  `max`, the outer nodes `left` and `right`, and the `GroupVariable`s that
  map each singleton inside the group to its list outside), and
  `PathPattern::quantified`. Quantified relationships (`-[:R]->{1,3}`) are no
  longer lowered as one hop; they lower to a group of one relationship.
  `+` and `*` now parse as quantifiers of groups and relationships. A group
  variable that is bound already, a group without a relationship, a
  quantifier with bounds in the wrong order, an upper bound of 0 or a bound
  above 4294967295, a quantified pattern in `CREATE` or `MERGE`, and two
  plain paths next to each other without a group between them are errors
  (#134, #144).
- The quantifier `{,m}` meant `{m,}` (at least `m` instead of at most `m`)
  (#134, #144).
- `sema::resolve_names` skipped the patterns of pattern comprehensions and
  `EXISTS { pattern }`: an unknown variable in a property map there
  (`[(a)-->(b {x: nope}) | b]`) was not reported (#141).

## [0.2.0] - 2026-11-13

The first stable release of the 0.2 line: the public API follows semantic
versioning from here on, so there are no breaking changes within 0.2.x
(except in the unstable typed CST; see the README's Stability section).

### Added

- `ErrorKind::NestingTooDeep { limit }`: input nested deeper than the parser
  accepts. Brackets, function calls, `NOT`, patterns and list comprehensions
  nest at most 127 levels (`FOREACH` 126), `CALL { … }` subqueries 15,
  `EXISTS { … }` 14 and label expressions 30; operator chains such as
  `1 + 1 + …` or `a.b.c…` hold at most 255 operators and label alternatives
  such as `:A|B|…` or `[:A|B|…]` 256 (#128).

### Changed

- **Breaking:** a query or subquery that ends with `WITH`
  (`MATCH (n) WITH n`, `EXISTS { MATCH (n)-->(m) WITH m WHERE m.x > 1 }`) is
  a syntax error, ``expected RETURN after `WITH` ``. It used to be rebuilt
  as if it ended with `RETURN`, which changed what the query means and
  dropped a `WHERE` on that `WITH` (#130).
- **Breaking:** `YIELD` only follows `CALL` (and `SHOW`). A `YIELD` anywhere
  else (`RETURN f() YIELD x`) was parsed as a procedure call without a
  procedure; it is now a syntax error, and the CST no longer produces
  `IN_QUERY_CALL` nodes for it (#130).
- **Breaking:** every expression has a span covering all of it.
  `Literal::Number`, `Literal::Boolean` and `Literal::Null` are struct
  variants with a `span` (`Number { value, span }`, `Boolean { value, span }`,
  `Null { span }`), and `Expression::Parenthesized` is
  `Parenthesized { expression, span }` with the span including the
  parentheses; before, all of these reported `0..0` (#127).
- **Breaking:** infix and postfix expressions span from their left operand
  on: `a.b + 1` covers all of `a.b + 1`, not just `+ 1`, and `n.name` covers
  `n.name`, not `.name`. Diagnostics that point at such expressions now start
  at the expression (#127).
- **Breaking:** no AST span starts or ends in whitespace or a comment;
  before, nodes such as `NOT x` followed by a line break included it (#127).
- `Expression::span()` is public (#127).

### Removed

- The unused `thiserror` dependency (#129).

### Fixed

- `SET n:` and `REMOVE n:` without a label were accepted and printed as
  `SET n` / `REMOVE n`; they now report ``expected label name`` (#130).
- `REMOVE n` without a label or property was accepted; it now reports
  ``expected `.`, `:` `` (#130).
- `MERGE … ON MATCH` / `ON CREATE` without `SET` was accepted and printed as
  `ON MATCH SET` followed by nothing, and `ON` without `MATCH` / `CREATE` was
  accepted too; both are now syntax errors, each reported once (#130).
- `ToCypher` printed the GQL label predicate `x IS A` as `x:A`, which binds
  more tightly: `-x IS A` came back as `-(x:A)`, and `n:A IS B` merged into
  `n:A:B`. Label checks now print as `:` or `IS`, whichever parses back to
  the same tree. Identifiers named `NORMALIZED`, `NFC`, `NFD`, `NFKC`,
  `NFKD` or `TYPED` are printed in backticks, since after `IS` they would
  start a normalization or type predicate (#130).
- `ToCypher` printed `DROP INDEX name IF EXISTS` and
  `DROP CONSTRAINT name IF EXISTS` as `DROP INDEX IF EXISTS name`, which does
  not parse; `IF EXISTS` now follows the name (#130).
- The TCK test treats the number literals the TCK expects to overflow at
  compile time (`9223372036854775808`, `1.34E999`, …) as rejections; the
  vendored projection labels them `accept`, which made decypher's correct
  `InvalidNumber` errors show up as known failures. The known-failures list
  is now empty (#127).
- Deeply nested input crashed the process with a stack overflow, which a
  library cannot catch: 10 000 nested parentheses (20 KB) were enough, and
  every recursive construct was affected, as were long operator chains and
  wide label alternatives. The parser now stops descending at the nesting
  limit and reports `NestingTooDeep` (the CST still reproduces the input, the
  rest kept in an error node), and the AST builder bounds expression depth the
  same way. The builder also keeps less stack per level, so parsing and
  analysing anything within the limits fits a 2 MB thread stack in debug
  builds (#128).
- Parsing was quadratic in how deeply parentheses nest: deciding whether
  `(` starts a pattern (`(a)-->(b)`) scanned to its matching `)` every time.
  The parser now decides this for all parentheses in one pass (#128).

## [0.2.0-alpha.10] - 2026-11-12

### Added

- WebAssembly bindings: `analyze(source)` returns every variable with its
  definition and all its uses (as UTF-16 ranges, following `WITH`/`RETURN`
  and subquery imports), plus each `MATCH`/`OPTIONAL MATCH`/`CREATE`/`MERGE`
  pattern flattened into nodes and relationships (#123).
- The browser playground is interactive: a linked AST explorer (hover a node
  to highlight its source, move the caret to reveal its node), a Symbols tab
  with find-all-uses and rename, a Parameters tab that fills in a
  `neo4j-driver` snippet, a pattern graph, and a picker of example queries
  (recommendations, subqueries, an import with `MERGE`, paths, and two error
  cases) (#123).

### Changed

- **Breaking:** operator precedence follows openCypher. `^` is
  left-associative (`2 ^ 3 ^ 2` is `(2 ^ 3) ^ 2`), and `IN`, `STARTS WITH` /
  `ENDS WITH` / `CONTAINS` and the `IS …` predicates bind looser than
  arithmetic but tighter than comparison: `[1] + 2 IN [3] + 4` is
  `([1] + 2) IN ([3] + 4)`, not `[1] + (2 IN [3]) + 4` (#124).
- **Breaking:** a chain of relational operators (`1 < n.num < 3`) is one
  `Expression::Comparison` / `ExprKind::Comparison` with several operators,
  as the type already allowed, instead of a comparison nested in another.
  `(1 < n.num) < 3` keeps its parentheses and stays nested, so the two are
  distinguishable in the HIR (#124).
- **Breaking:** HIR lowering turns `UNION` / `UNION ALL` into one
  `Operation::Union`, whose `branches` are separate `HirQuery`s with their
  own arenas, instead of concatenating the branches' parts. `distinct` is
  `true` for `UNION`; its doc comment had it backwards (#124).
- **Breaking:** an unaliased `RETURN` / `WITH` item names its column by the
  expression as written (`n.name`, `coUnt( dIstInct p )`), as openCypher
  does, instead of a guess like `name` or `expr`. `ProjectionItem` has the
  new fields `expression_text` and `expression_span`, and
  `ProjectionItem::column()` is public (#124).

### Fixed

- HIR lowering: relationships in the second and later comma-separated parts
  of a pattern (`MATCH (a)-->(b), (c)-->(d)`) pointed at the first part's
  nodes; `RelationshipPattern::left`/`right` now index the whole pattern's
  `nodes` as documented (#123).
- HIR lowering: the pattern forms of `EXISTS { (a)-->(b) }` and
  `COUNT { (a)-->(b) }` produced a nested `HirQuery` with empty arenas while
  its binding IDs pointed into the outer query's, so resolving them panicked
  or found the wrong binding. They now get their own arenas and list their
  `imported_bindings`, like the `EXISTS { MATCH … }` form (#123).
- A property lookup without a key (`RETURN m.;`, `SET n. = 1`) is reported
  as ``unexpected token `;`, expected property name`` instead of
  `internal error: missing property key`. `REMOVE` now accepts escaped and
  keyword property keys (``REMOVE n.`x y` ``, `REMOVE n.count`) like every
  other lookup (#123).
- Input that does not start with a clause is a syntax error at its first
  token (``unexpected token `THIS`, expected clause``) instead of
  `internal error: empty source file`, and junk after a valid statement
  (`RETURN 1; FOO BAR`) is reported instead of dropped silently. Input of
  only comments or `;` reports `EmptyInput`. The unparsed tail of a schema
  command (`IF NOT EXISTS`, `OPTIONS`) is still skipped, now only up to the
  next `;` instead of dropping every statement after it (#124).

## [0.2.0-alpha.9] - 2026-10-19

### Added

- WebAssembly bindings in `bindings/wasm`, packaged as the npm package
  `@sunsided/decypher` for Node.js and browsers: `parse` (typed AST as JSON),
  `validate` (syntax errors and unresolved or out-of-scope variables),
  `format`, and `cst` (lossless syntax tree), with TypeScript types and
  runnable Node.js and browser examples (#100). Releases publish it to this
  repository's GitHub Packages npm registry under the `alpha` dist-tag
  (`npm install @sunsided/decypher@alpha` with
  `@sunsided:registry=https://npm.pkg.github.com`).
- The `serde` feature now derives `Serialize` for every AST node and for
  `Span` / `Spanned`; previously it was declared but had no effect.
- `sema::check_aggregation_with`, `sema::analyze_with` and
  `sema::resolve_names_with` take a `sema::Catalog` (see below), so
  user-defined aggregates count as aggregates in semantic analysis too (#97,
  #105).
- `sema::Catalog` and `sema::Signature` (re-exported from `hir`): the
  functions and procedures analysis knows, seeded with the built-in
  functions of Neo4j 5 and GQL. Plugin functions, aggregates and procedures
  are registered by the caller (`register_function`, `register_aggregate`,
  `register_procedure`). Both analyzers check calls of known functions and
  procedures against their signatures: `ErrorKind::InvalidNumberOfArguments`
  (`left('a')`) and `ErrorKind::InvalidArgumentType` (`labels(p)` on a path).
  Unknown functions and procedures pass unless the catalog is strict
  (`set_strict(true)`), which reports `ErrorKind::UnknownFunction` and
  `ErrorKind::ProcedureNotFound` (#115).
- Static type checks in both analyzers, reported as
  `ErrorKind::InvalidArgumentType` with the new public `ValueTypes`: operands
  of `NOT` / `AND` / `OR` / `XOR`, `IN`, arithmetic and property access,
  `WHERE` predicates and `DELETE` targets whose type is known from literals,
  pattern variables, list elements or function results (`NOT 'a'`,
  `1 IN 2`, `WHERE (n)`, `DELETE 1 + 1`, `WITH 'a' AS s RETURN s.x`,
  `any(x IN ['a'] WHERE x % 2 = 0)`). Values whose type is not known
  statically are never reported (#115).
- `ErrorKind::AggregateNotAllowed` (with `hir::HirDiagnostic` and
  `sema::SemaError` variants): both analyzers report aggregates outside
  projection items and the `WHERE` / `ORDER BY` of an aggregating projection,
  such as `MATCH (a) WHERE count(a) > 10`, `[x IN l | count(*)]`,
  `CALL p(count(n))` and `count(count(*))` (#103).
- The TCK gate also checks that `sema::analyze` accepts every query the TCK
  expects to compile, and that both analyzers reject queries the TCK expects
  to fail with an undefined variable, an invalid, nested or ambiguous
  aggregation, a column name conflict, a redeclared variable, or one of the
  structural errors below.
- The pattern form of `COUNT { … }`: `COUNT { (n)-->() WHERE … }`, as in
  Neo4j 5 (#107).
- Structural checks in both analyzers, with new `ErrorKind`s (#109):
  `UnionColumnMismatch` (`RETURN 1 AS a UNION RETURN 2 AS b`),
  `InvalidClauseComposition` (`UNION` mixed with `UNION ALL`, updates inside
  `EXISTS` / `COUNT` / `COLLECT`), `InvalidRelationshipPattern` (relationships
  created by `CREATE` / `MERGE` without exactly one type or with a variable
  length, undirected ones in `CREATE`, a relationship matched twice),
  `InvalidDeleteTarget` (`DELETE n:Person`), `MissingAlias`
  (`WITH a, count(*)`) and `NoVariablesInScope` (`MATCH () RETURN *`).
- Checks that need no type or function catalog, in both analyzers (#110):
  `InvalidSkipLimit` (`SKIP n.count`, `LIMIT -1`, `LIMIT 1.5`),
  `InvalidParameterUse` (`MATCH (n $param)`; `CREATE` still allows it),
  `NonDeterministicAggregate` (`count(rand())`) and `VariableTypeConflict`
  with the new `VariableKind` (`MATCH (r) MATCH ()-[r]-()`,
  `WITH 1 AS n MATCH (n)`).

### Changed

- **Breaking:** `ast::CountSubqueryExpression` holds an
  `inner: Box<ExistsInner>` instead of `query`, so it can carry the pattern
  form (#107).
- **Breaking:** `hir::HirDiagnostic::InvalidRelationshipPattern` gains a
  `reason`; new variants `InvalidClauseComposition`, `MissingAlias` and
  `NoVariablesInScope`; the never-reported `VariableOutOfScope` and
  `InvalidMergePattern` are removed (#109).
- **Breaking:** `USE` targets are an `ast::GraphReference`: a dotted graph
  name (`USE composite.part`) or a graph function call
  (`USE graph.byName('g')`); `ast::Use::graph` was a single `SymbolicName`.
  A `USE` before a query is kept in the new `ast::SingleQuery::use_clause`,
  so it is also allowed in each `UNION` branch and in `CALL { … }`. A `USE`
  target that is neither is reported as `ErrorKind::InvalidGraphReference`
  (#117).
- **Breaking:** `sema::Catalog` replaces `AggregateRegistry` (formerly
  `hir::AggregateRegistry`): `register(name)` is `register_aggregate(name)`,
  `contains(name)` is `is_aggregate(name)`, and `hir::LowerConfig::aggregates`
  is `hir::LowerConfig::catalog`. `HirDiagnostic::UnknownFunction` is now
  reported, and there are new `ProcedureNotFound`, `InvalidArgumentType` and
  `InvalidNumberOfArguments` variants (#115).
- **Breaking:** new `hir::HirDiagnostic` variants `InvalidSkipLimit`,
  `InvalidParameterUse`, `NonDeterministicAggregate` and
  `VariableTypeConflict` (#110), and `PatternExpressionOutsidePredicate`
  (#111).
- **Breaking:** both analyzers report
  `ErrorKind::PatternExpressionOutsidePredicate` for a pattern expression used
  as a value (`RETURN size((n)-->())`, `WITH (n)-->() AS x`), as Neo4j 5 and
  the openCypher TCK do; use `COUNT { … }` or a pattern comprehension
  instead. Pattern expressions stay valid as predicates: in `WHERE`, under
  `NOT` / `AND` / `OR` / `XOR`, in `exists(…)` and as `CASE WHEN`
  conditions. The parser still accepts both (#111).
- Both analyzers report redeclared path variables (`WITH 1 AS p MATCH p =
  …`, `MATCH p = (p)-->()`) and `CREATE` / `MERGE` patterns that re-create a
  bound node or relationship (`MATCH (a) CREATE (a)`,
  `MATCH ()-[r]->() CREATE ()-[r:T]->()`) (#108).
- **Breaking:** `analyze` scopes variables per query part: after a `WITH`
  only its columns are visible (`MATCH (p)-->(m) WITH p RETURN m` is
  rejected), and `WITH n.name` without alias no longer binds `name`. The
  `WHERE` and `ORDER BY` of a `WITH` still see the variables it read unless
  it aggregates (or, for `ORDER BY`, is `DISTINCT`), as the openCypher TCK
  requires. `RETURN … ORDER BY` follows the same rule. Each
  `hir::QueryPart::output_scope` is now the scope holding the part's columns
  (#96).
- **Breaking:** `analyze` reports `ErrorKind::AggregationMix` for an
  aggregating projection item that uses variables or properties which are
  not grouping keys (`RETURN n.x + count(n)`), consulting the
  aggregates of the `LowerConfig`'s catalog. `hir::HirDiagnostic::InvalidAggregation`
  gains a `non_grouping` field (#98).
- `sema::check_aggregation` follows the same grouping rule: every
  non-aggregate item is a grouping key, whatever its expression, so
  `WITH toUpper(n.name) AS k, count(*) AS c` is accepted, while
  `RETURN n.a + n.b, n.a + n.b + count(*)` is rejected as in Neo4j (#97).
- Both analyzers apply the grouping rule to the aggregating `ORDER BY`
  items of an aggregating projection too, so
  `RETURN a + b, count(*) ORDER BY a + b + count(*)`-style queries are
  rejected (#103).
- `analyze` reports a redeclaration when `UNWIND`, `YIELD`, `LOAD CSV`,
  `FOREACH` or a `CALL { … }` column rebinds a visible name.
- **Breaking:** `hir::HirDiagnostic` gains `AggregateNotAllowed`.
- `sema::analyze` lets the `WHERE` and `ORDER BY` of a `WITH` (and the
  `ORDER BY` of a `RETURN`) see the variables the projection read, matching
  `analyze` and the TCK; it rejected 43 valid TCK queries before (#105).
- `analyze` reports unbound variables in pattern predicates
  (`WHERE (n)-[r]->(a)`), which it bound silently and leaked into later
  clauses (#104).
- The wasm `validate()` relies on HIR lowering alone and now also reports
  invalid aggregations.

### Fixed

- `RETURN *, n.x AS x` dropped the explicit items in HIR.
- Variables passed through by `WITH *` / `RETURN *` are grouping keys: the
  `Aggregate` of `RETURN DISTINCT *, count(*)` grouped by nothing, and
  `WITH *, n.x + count(*)` was rejected.
- `task wasm:test` ran no Node.js tests (#106).
- `UNION` chains inside subqueries: `CALL { … }` kept only the first and
  last of three or more branches, and `EXISTS` / `COUNT` / `COLLECT` bodies
  with `UNION` failed to parse. The printer no longer writes a double space
  after a subquery part that ends without `RETURN`
  (`EXISTS { MATCH (n)-->(m) }`).
- A `USE` clause before a query was dropped from the AST
  (`USE db MATCH (n) RETURN n` printed as `MATCH (n) RETURN n`), and
  `USE db.part …` and `USE graph.byName(…) …` failed with an internal error
  (#117).
- `graph` can be used as a variable name (`WITH 1 AS graph`) (#118).
- `SHOW INDEXES` and other `SHOW` commands failed with an internal error.
- Tokens that cannot start a clause inside `CALL { … }`, `EXISTS { … }` and
  `COLLECT { … }` bodies were dropped silently
  (`CALL { foo MATCH (n) RETURN n }`), and so was an unknown `DROP` command;
  both are syntax errors now.
- `point(…)` and `graph.names()` / `graph.byName(…)` failed to parse, since
  `point` and `graph` are also keywords (#115).
- The printer wrote relationships without a detail block as `-[]->`, so the
  reparsed AST differed, and printed `<-->` / `<-[…]->` as undirected
  `-[…]-`. Bare relationships now print as `-->`, `<--`, `--` and `<-->`,
  and every direction keeps its arrowheads (#113).

## [0.2.0-alpha.8] - 2026-10-18

### Added

- GQL / Neo4j 5 syntax: `UNION DISTINCT`, and `IS` label predicates in
  expressions and patterns (`WHERE n IS Person`, `(n IS Person)`,
  `[r IS KNOWS]`) (#90, #69).
- The GQL wildcard label `%` in label and relationship-type expressions
  (`(n:%)`, `(n:!%)`, `[r:%]`, `n IS %`) (#94, #91).
- Label expressions beyond static labels in HIR: new `hir::LabelExpr`, used
  by `ExprKind::LabelCheck`, `NodePattern::label_expression` and
  `RelationshipPattern::type_expression`. `n:A|B`, `(n:!A)`, `[r:!T]` and
  `$(…)` labels no longer fail `analyze` as unsupported; `(n:A&B)` lowers to
  two required labels (#94, #89).
- GQL numeric type names in type predicates (`UNSIGNED INTEGER`,
  `INT8`…`UINT256`, `BIGINT`, `DECIMAL`, `REAL`, `DOUBLE PRECISION`) (#93).
- openCypher TCK conformance gate (`tests/tck.rs`): every query of the
  openCypher 2024.3 TCK syntax projection is checked for accept/reject,
  print/re-parse stability, lossless printing and, where the TCK expects no
  error, semantic analysis. Known gaps are listed in
  `tests/tck/known_failures.txt`, which may only shrink (#75).
- Projection items can wrap aggregates in larger expressions:
  `RETURN abs(sum(n.x))`, `RETURN count(n) + 1`,
  `RETURN reduce(s = 0, x IN collect(n.v) | s + x)`. HIR computes the
  aggregate calls in `Aggregate` and builds the surrounding expression in a
  following `Project` (#85, #68).
- Parsing of octal (`0o17`), leading-dot floats (`.5`) and
  `-9223372036854775808` (#81, #63); lists starting with `-` or `(`
  (`[-1, -2]`, `[(1 + 2) * 3]`) (#81).
- Non-reserved keywords as names in expressions (`rows`, `node`, `types`,
  `match`, `key`), and `null`/`true`/`false` as map keys (#82, #64).
- Pattern property parameters (`(n $props)`, `[r:T $props]`), legacy
  relationship-type alternation (`[:A|:B]`), parenthesised SET targets
  (`SET (n).name = …`) and keyword labels in label predicates
  (`RETURN m:TYPE`) (#82, #65).
- Pattern expressions in expression position (`WHERE (a)-->(b)`,
  `size((a)-->())`) and real pattern comprehensions (#76, #61, #62).
- `CALL { … }` subqueries see the enclosing variables through their
  importing `WITH` and export their returned columns; new
  `hir::ops::CallSubqueryOp::exported_bindings` (#83, #67).

### Changed

- **Breaking:** new `ast::Expression::IsNormalized` / `IsTyped` (with
  `ast::expr::NormalForm`), `ast::LabelExpression::Wildcard`, and
  `hir::ExprKind::IsNormalized` / `IsTyped` / `LabelCheck`; new fields
  `hir::NodePattern::label_expression` and
  `hir::RelationshipPattern::type_expression` (#92, #94).
- **Breaking:** `ast::ProcedureInvocation` gains `implicit_arguments`;
  `ast::MapProjectionItem` gains a `Variable` variant; `ast::LoadCsv` and
  `hir::ops::LoadCsvOp` gain `field_terminator`;
  `hir::ops::CallSubqueryOp` gains `exported_bindings` (#73, #80, #83).
- **Breaking:** an escaped parameter such as `` $`odd param` `` is now named
  `odd param`, without backticks (#80).
- **Breaking:** HIR reuses the existing binding when a pattern mentions an
  already bound variable, instead of allocating a new one per occurrence
  (#83, #79).
- In-query procedure calls require an explicit argument list and named
  `YIELD` items; `CALL p YIELD x RETURN x` and `… YIELD * RETURN …` are
  rejected as openCypher requires (#73).
- Aliases are no longer visible to other items of the same `WITH`/`RETURN`;
  `WITH 1 AS a, a + 1 AS b` is rejected by both `analyze` and
  `sema::analyze` (#85).
- Overflowing and malformed number literals report
  `ErrorKind::InvalidNumber` instead of an internal error; a missing `RETURN`
  reports `ErrorKind::MissingClause` (#81, #54).

### Fixed

- `IS [NOT] [NFC|NFD|NFKC|NFKD] NORMALIZED` and `IS [NOT] :: <type>` /
  `IS TYPED <type>` were rebuilt as `IS NULL`, silently changing the query;
  they are now kept as their own predicates (#92, #88).
- Queries that parsed but silently changed meaning: map values truncated to
  their first operand, list elements and `DELETE` targets duplicated from
  flat expression chains, `UNWIND` binding the wrong variable, parenthesised
  function arguments dropped, in-query `CALL … YIELD` dropped,
  `SKIP`/`LIMIT`/`LOAD CSV`/map-projection expressions truncated
  (#73, #56–#60).
- `SET n:A:B` / `REMOVE n:A` losing their variable and extra labels,
  `exists { pattern WHERE … }` printing empty, map projection variable
  selectors turning into property selectors, `FIELDTERMINATOR` dropped
  (#80, #74, #77, #78).
- Printer: missing `CALL`/`YIELD` keywords, doubled backticks on escaped
  parameters and identifiers, `$1` printed as `` $`1` `` (#73, #80, #66).
- `MERGE p = …` path variables bound (#83, #67).
- Subquery bodies (`CALL`, `EXISTS`, `COUNT`, `COLLECT`) are analysed with the
  enclosing scope and report their errors instead of silently lowering to an
  empty query (#83, #67).
- `sema::analyze`: CREATE/MERGE patterns bound, repeated pattern variables and
  self-loops (`MATCH (a)-[r]->(a)`) accepted, UNION branches and `RETURN`
  aliases scoped correctly (#83, #85).
- Duplicate projection columns (`RETURN 1 AS a, 2 AS a`,
  `RETURN count(*), count(*)`) reported by both `analyze` and
  `sema::analyze` (#85, #84).

## [0.2.0-alpha.7] - 2026-10-16

### Added

- `reduce(acc = init, x IN list | expr)` as `ast::Expression::Reduce` /
  `hir::ExprKind::Reduce`, with `acc` and `x` scoped to the expression (#54).
- `all`/`any`/`none`/`single(x IN list WHERE …)` build the quantifier
  expressions instead of plain function calls (#54).

### Changed

- **Breaking:** `ast::ListComprehension` gains `collection` (the source list
  was previously dropped); `ast::Expression` and `hir::ExprKind` gain
  `Reduce` (#54).
- A second `RETURN` in one query part is rejected with
  `ErrorKind::DuplicateClause` (#54).
- `rowan` updated to 0.17 (#50).

### Fixed

- Variable references dropped as function arguments, list comprehension
  collections and `FOREACH` lists (`abs(x)` → `abs()`) (#54).
- List comprehension `WHERE` filters, and `IN` inside them (#54).
- `WITH … CREATE … RETURN` losing its updating clauses (#54).
- `range` usable as a function name (#49).
- Broken `ToCypher` intra-doc link (#55).

## Earlier versions

See the [GitHub releases](https://github.com/sunsided/decypher/releases) for
0.2.0-alpha.6 and earlier.

[Unreleased]: https://github.com/sunsided/decypher/compare/v0.7.1...HEAD
[0.7.1]: https://github.com/sunsided/decypher/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/sunsided/decypher/compare/v0.6.1...v0.7.0
[0.6.1]: https://github.com/sunsided/decypher/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/sunsided/decypher/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/sunsided/decypher/compare/v0.4.2...v0.5.0
[0.4.2]: https://github.com/sunsided/decypher/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/sunsided/decypher/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/sunsided/decypher/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/sunsided/decypher/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/sunsided/decypher/compare/v0.2.0-alpha.10...v0.2.0
[0.2.0-alpha.10]: https://github.com/sunsided/decypher/compare/v0.2.0-alpha.9...v0.2.0-alpha.10
[0.2.0-alpha.9]: https://github.com/sunsided/decypher/compare/v0.2.0-alpha.8...v0.2.0-alpha.9
[0.2.0-alpha.8]: https://github.com/sunsided/decypher/compare/v0.2.0-alpha.7...v0.2.0-alpha.8
[0.2.0-alpha.7]: https://github.com/sunsided/decypher/compare/v0.2.0-alpha.6...v0.2.0-alpha.7
