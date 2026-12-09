//! Static types: what operators, clauses and calls are given.
//!
//! Cypher is dynamically typed, so most types are only known at run time.
//! This pass tracks the types that are known statically: those of literals,
//! of pattern variables (`(n)` is a node, `-[r]-` a relationship, `-[r*]-` a
//! list of relationships, `p = …` a path) and of function results. It
//! reports:
//!
//! - a variable used as two kinds of entity (`MATCH (r)-->() MATCH ()-[r]-()`,
//!   `WITH 1 AS n MATCH (n)`);
//! - an operand, `WHERE` predicate or `DELETE` target of a type that cannot
//!   be used there (`NOT 'a'`, `1 IN 2`, `WHERE (n)`, `DELETE 1 + 1`);
//! - calls that do not match their [`Catalog`] signature (`labels(p)` on a
//!   path, `left('a')`), and, with a strict catalog, unknown functions and
//!   procedures.
//!
//! A value whose type is not known statically never conflicts.
//!
//! The pass follows Cypher's scoping without resolving names fully: `WITH`
//! and `RETURN` replace the visible variables with their columns, `UNION`
//! branches and `CALL { … }` bodies start empty, and subquery expressions see
//! the outer variables without changing them.

use std::borrow::Cow;
use std::collections::HashMap;

use super::Catalog;
use super::catalog::{Signature, qualified_name};
use super::structure::StructuralError;
use crate::ast::clause::*;
use crate::ast::expr::*;
use crate::ast::names::Variable;
use crate::ast::pattern::*;
use crate::ast::procedure::{
    InQueryCall, ProcedureInvocation, StandaloneCall, YieldItem, YieldSpec,
};
use crate::ast::query::*;
use crate::ast::visit::{
    Visit, walk_call_subquery, walk_create, walk_delete, walk_exists_inner, walk_expression,
    walk_filter_expression, walk_foreach, walk_in_query_call, walk_list_comprehension,
    walk_map_comprehension, walk_match, walk_merge, walk_node_pattern, walk_pattern_comprehension,
    walk_pattern_element, walk_reduce_expression, walk_relationship_detail,
    walk_relationship_pattern, walk_single_query, walk_standalone_call, walk_unwind,
};
use crate::error::{Span, ValueTypes, VariableKind};

/// What is known statically about a value: the types it can have and, for a
/// list, the types of its elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ty {
    top: ValueTypes,
    element: ValueTypes,
}

impl Ty {
    const ANY: Ty = Ty::of(ValueTypes::ANY);

    const fn of(top: ValueTypes) -> Ty {
        Ty {
            top,
            element: ValueTypes::ANY,
        }
    }

    const fn list_of(element: ValueTypes) -> Ty {
        Ty {
            top: ValueTypes::LIST,
            element,
        }
    }

    /// The type of an element, when this is a list.
    fn element(self) -> Ty {
        if self.top == ValueTypes::LIST {
            Ty::of(self.element)
        } else {
            Ty::ANY
        }
    }

    /// Whether every type this value can have is in `types`.
    fn within(self, types: ValueTypes) -> bool {
        self.top != ValueTypes::ANY && types.contains(self.top)
    }

    /// The entity kind, for conflict messages.
    fn kind(self) -> VariableKind {
        match self.top {
            ValueTypes::NODE => VariableKind::Node,
            ValueTypes::RELATIONSHIP => VariableKind::Relationship,
            ValueTypes::PATH => VariableKind::Path,
            ValueTypes::LIST if self.element == ValueTypes::RELATIONSHIP => {
                VariableKind::Relationships
            }
            ValueTypes::LIST => VariableKind::List,
            _ => VariableKind::Value,
        }
    }
}

const NODE: Ty = Ty::of(ValueTypes::NODE);
const RELATIONSHIP: Ty = Ty::of(ValueTypes::RELATIONSHIP);
const RELATIONSHIPS: Ty = Ty::list_of(ValueTypes::RELATIONSHIP);
const PATH: Ty = Ty::of(ValueTypes::PATH);

/// The types of the visible variables; a missing one is not known.
type Vars = HashMap<String, Ty>;

/// A local function or procedure (`DEFINE FUNCTION`, `DEFINE PROCEDURE`)
/// in scope, as its calls see it.
struct Local {
    /// The dot-joined name.
    name: String,
    /// The parameters and, for a function, the declared result type.
    signature: Signature,
    /// A procedure's output fields: the declared ones, or else the columns
    /// its body returns; `None` when they are not known.
    outputs: Option<Vec<String>>,
}

impl Local {
    /// What calls to `definition`, named `name`, are checked against.
    fn new(name: String, definition: &LocalDefinition) -> Self {
        let parameters = definition.parameters();
        let types: Vec<_> = parameters
            .iter()
            .map(|p| {
                p.type_name
                    .as_deref()
                    .map_or(ValueTypes::ANY, |t| declared_type(t).top)
            })
            .collect();
        // Only trailing defaults make arguments optional.
        let optional = parameters
            .iter()
            .rev()
            .take_while(|p| p.default.is_some())
            .count();
        let mut signature = Signature::new(&types).optional(optional);
        let mut outputs = None;
        match definition {
            LocalDefinition::Function(f) => {
                let result = f.return_type.as_deref().map_or(Ty::ANY, declared_type);
                signature = match result.top {
                    ValueTypes::LIST => signature.returns_list_of(result.element),
                    top => signature.returns(top),
                };
            }
            LocalDefinition::Procedure(p) => {
                outputs = match &p.outputs {
                    Some(fields) => Some(fields.iter().map(|f| f.name.name.name.clone()).collect()),
                    // A body without a final `RETURN`, `RETURN *` and an
                    // unaliased expression have columns that are not known
                    // here.
                    None if p.body.final_return().is_none_or(|r| {
                        r.star
                            || r.items.iter().any(|item| {
                                item.alias.is_none()
                                    && !matches!(item.expression, Expression::Variable(_))
                            })
                    }) =>
                    {
                        None
                    }
                    None => Some(
                        p.body
                            .returned_columns()
                            .into_iter()
                            .map(|(column, _)| column)
                            .collect(),
                    ),
                };
            }
        }
        Local {
            name,
            signature,
            outputs,
        }
    }
}

/// The nearest local definition named `name` in `locals`, the innermost
/// last.
///
/// Unlike built-in names, local names match exactly, as in Neo4j
/// (`CallableName::fullNameEqual`).
fn find_local<'l>(locals: &'l [Local], name: &str) -> Option<&'l Local> {
    locals.iter().rev().find(|local| local.name == name)
}

/// The types a declared type (`INTEGER`, `LIST<STRING>`, `INTEGER | FLOAT`,
/// as normalised by the parser) admits; a type this checker does not model
/// (`ANY`, `VECTOR`, `PROPERTY VALUE`) admits any value.
fn declared_type(name: &str) -> Ty {
    use ValueTypes as T;
    let name = name.trim();
    let name = name
        .strip_suffix("NOT NULL")
        .or_else(|| name.strip_suffix('!'))
        .unwrap_or(name)
        .trim_end();
    // Split a union at its top level, outside `LIST<…>`.
    let (mut depth, mut start, mut members) = (0i32, 0, Vec::new());
    for (i, c) in name.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            '|' if depth == 0 => {
                members.push(&name[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    members.push(&name[start..]);
    if members.len() > 1 {
        let top = members.into_iter().map(|m| declared_type(m).top);
        return Ty::of(top.reduce(|all, t| all | t).unwrap_or(T::ANY));
    }
    let list = ["LIST<", "ARRAY<"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix)?.strip_suffix('>'));
    if let Some(element) = list {
        return Ty::list_of(declared_type(element).top);
    }
    Ty::of(match name {
        "BOOL" | "BOOLEAN" => T::BOOLEAN,
        "STRING" | "VARCHAR" => T::STRING,
        "INT" | "INTEGER" | "SIGNED INTEGER" | "INT64" | "INTEGER64" => T::INTEGER,
        // An integer argument is coerced to a float, as for procedures.
        "FLOAT" | "FLOAT64" => T::NUMBER,
        "DATE"
        | "LOCAL TIME"
        | "TIME WITHOUT TIME ZONE"
        | "TIME WITHOUT TIMEZONE"
        | "ZONED TIME"
        | "TIME WITH TIME ZONE"
        | "TIME WITH TIMEZONE"
        | "LOCAL DATETIME"
        | "TIMESTAMP WITHOUT TIME ZONE"
        | "TIMESTAMP WITHOUT TIMEZONE"
        | "ZONED DATETIME"
        | "TIMESTAMP WITH TIME ZONE"
        | "TIMESTAMP WITH TIMEZONE" => T::TEMPORAL,
        "DURATION" => T::DURATION,
        "POINT" => T::POINT,
        "NODE" | "ANY NODE" | "VERTEX" | "ANY VERTEX" => T::NODE,
        "RELATIONSHIP" | "ANY RELATIONSHIP" | "EDGE" | "ANY EDGE" => T::RELATIONSHIP,
        "PATH" | "ANY PATH" => T::PATH,
        "MAP" | "ANY MAP" => T::MAP,
        "LIST" | "ANY LIST" | "ARRAY" => T::LIST,
        _ => T::ANY,
    })
}

/// The type errors in `query`, checking calls against `catalog`.
pub(super) fn type_errors(query: &Query, catalog: &Catalog) -> Vec<StructuralError> {
    let mut checker = TypeChecker {
        catalog,
        vars: Vars::new(),
        next_start: Vars::new(),
        local_functions: Vec::new(),
        local_procedures: Vec::new(),
        defined: Vec::new(),
        in_foreach: false,
        errors: Vec::new(),
    };
    checker.visit_query(query);
    checker.errors
}

struct TypeChecker<'a> {
    catalog: &'a Catalog,
    /// The types of the visible variables.
    vars: Vars,
    /// The variables a nested query starts with: none for a `CALL { … }`
    /// body, the outer ones for `EXISTS`, `COUNT` and `COLLECT`.
    next_start: Vars,
    /// The qualified names of the local functions (`DEFINE FUNCTION`) in
    /// scope, which the catalog does not check.
    local_functions: Vec<Local>,
    /// The qualified names of the local procedures (`DEFINE PROCEDURE`) in
    /// scope, which the catalog does not check.
    local_procedures: Vec<Local>,
    /// Every local definition of the statement so far, as name and span,
    /// whatever its scope: Neo4j allows each name once per query, for
    /// functions and procedures alike.
    defined: Vec<(String, Span)>,
    /// Whether a `FOREACH` body is being checked, where a created entity
    /// shadows a bound name (#242).
    in_foreach: bool,
    errors: Vec<StructuralError>,
}

impl<'a> TypeChecker<'a> {
    /// Records that `var` is used as `used`, reporting a conflict with an
    /// earlier use.
    fn bind(&mut self, var: &Variable, used: Ty) {
        let name = &var.name.name;
        let bound = self.vars.get(name).copied().unwrap_or(Ty::ANY);
        let fits = bound.top.intersects(used.top)
            && (used.top != ValueTypes::LIST || bound.element.intersects(used.element));
        if !fits {
            self.errors.push(StructuralError::VariableTypeConflict {
                name: name.clone(),
                bound_as: bound.kind(),
                used_as: used.kind(),
                span: var.name.span,
            });
        } else if bound == Ty::ANY {
            // A known type stays: a list reused by `-[rs*]-` is still a list.
            self.vars.insert(name.clone(), used);
        }
    }

    fn bind_pattern(&mut self, pattern: &Pattern) {
        for part in &pattern.parts {
            self.bind_part(part);
        }
    }

    fn bind_part(&mut self, part: &PatternPart) {
        self.bind_element(&part.anonymous.element);
        // A path variable must be new; reusing one is a redeclaration.
        if let Some(var) = &part.variable {
            self.vars.entry(var.name.name.clone()).or_insert(PATH);
        }
    }

    fn bind_element(&mut self, element: &PatternElement) {
        match element {
            PatternElement::Path { start, chains } => {
                self.bind_node(start);
                for chain in chains {
                    self.bind_relationship(&chain.relationship);
                    self.bind_node(&chain.node);
                }
            }
            PatternElement::Parenthesized {
                variable,
                element: inner,
                ..
            } => {
                self.bind_element(inner);
                if let Some(var) = variable {
                    self.vars.entry(var.name.name.clone()).or_insert(PATH);
                }
            }
            // Outside the group, its variables are lists of what they bind
            // inside (see `visit_pattern_element`). A group cannot reuse an
            // outer variable, so its own are bound apart from those.
            PatternElement::Quantified { element: inner, .. } => {
                let outer = std::mem::take(&mut self.vars);
                self.bind_element(inner);
                let group = std::mem::replace(&mut self.vars, outer);
                for (name, ty) in group {
                    self.vars.insert(name, Ty::list_of(ty.top));
                }
            }
            PatternElement::Sequence(elements) => {
                for element in elements {
                    self.bind_element(element);
                }
            }
        }
    }

    /// In a `FOREACH` body, gives the path variable of `part` and the
    /// entities it re-creates new types: they shadow the bound names (#242).
    fn shadow_created_part(&mut self, part: &PatternPart) {
        if let Some(var) = &part.variable {
            self.shadow(var, PATH);
        }
        self.shadow_created(&part.anonymous.element);
    }

    /// In a `FOREACH` body, gives the entities that `element` re-creates
    /// new types: they shadow the bound names (#242).
    fn shadow_created(&mut self, element: &PatternElement) {
        match element {
            PatternElement::Path { start, chains } => {
                let nodes = std::iter::once((start, chains.is_empty()))
                    .chain(chains.iter().map(|chain| (&chain.node, false)));
                for (node, standalone) in nodes {
                    if let Some(var) = &node.variable
                        && (standalone || !node.labels.is_empty() || node.properties.is_some())
                    {
                        self.shadow(var, NODE);
                    }
                }
                for chain in chains {
                    if let Some(var) = chain
                        .relationship
                        .detail
                        .as_ref()
                        .and_then(|d| d.variable.as_ref())
                    {
                        self.shadow(var, RELATIONSHIP);
                    }
                }
            }
            PatternElement::Parenthesized { element: inner, .. } => self.shadow_created(inner),
            PatternElement::Sequence(elements) => {
                for element in elements {
                    self.shadow_created(element);
                }
            }
            PatternElement::Quantified { .. } => {}
        }
    }

    fn bind_relationships_pattern(&mut self, pattern: &RelationshipsPattern) {
        self.bind_node(&pattern.start);
        for chain in &pattern.chains {
            self.bind_relationship(&chain.relationship);
            self.bind_node(&chain.node);
        }
    }

    fn bind_node(&mut self, node: &NodePattern) {
        if let Some(var) = &node.variable {
            self.bind(var, NODE);
        }
    }

    fn bind_relationship(&mut self, rel: &RelationshipPattern) {
        let Some(detail) = &rel.detail else { return };
        let Some(var) = &detail.variable else { return };
        let ty = if detail.range.is_some() || rel.quantifier.is_some() {
            RELATIONSHIPS
        } else {
            RELATIONSHIP
        };
        self.bind(var, ty);
    }

    /// Runs `visit` with the current variables, discarding what it binds.
    fn nested(&mut self, visit: impl FnOnce(&mut Self)) {
        let outer = self.vars.clone();
        visit(self);
        self.vars = outer;
    }

    /// Replaces the visible variables with the columns of a projection.
    fn project(&mut self, star: bool, items: &[ProjectionItem]) {
        let mut projected = if star { self.vars.clone() } else { Vars::new() };
        for item in items {
            let name = match (&item.alias, &item.expression) {
                (Some(alias), _) => alias.name.name.clone(),
                (None, Expression::Variable(var)) => var.name.name.clone(),
                _ => continue,
            };
            projected.insert(name, self.type_of(&item.expression));
        }
        self.vars = projected;
    }

    /// Visits a `WITH` or `RETURN`. Its `ORDER BY` and `WHERE` see the
    /// columns, which hide the variables read before
    /// (`RETURN n.num AS n ORDER BY n + 2`), as well as those variables.
    fn visit_projection(
        &mut self,
        star: bool,
        items: &[ProjectionItem],
        order: Option<&Order>,
        skip_limit: [&Option<Expression>; 2],
        predicate: Option<&Expression>,
    ) {
        for item in items {
            self.visit_projection_item(item);
        }
        for expr in skip_limit.into_iter().flatten() {
            self.visit_expression(expr);
        }
        let before = self.vars.clone();
        self.project(star, items);
        let columns = std::mem::replace(&mut self.vars, before);
        self.vars.extend(columns.clone());
        if let Some(order) = order {
            self.visit_order(order);
        }
        if let Some(predicate) = predicate {
            self.expect_predicate(predicate, "WHERE");
            self.visit_expression(predicate);
        }
        self.vars = columns;
    }

    /// Binds `var` to `ty` in the current scope, hiding an outer variable.
    fn shadow(&mut self, var: &Variable, ty: Ty) {
        self.vars.insert(var.name.name.clone(), ty);
    }

    /// Reports `expr` unless it can have one of the `expected` types.
    fn expect(&mut self, expr: &Expression, expected: ValueTypes, context: Cow<'static, str>) {
        let found = self.type_of(expr).top;
        if !found.intersects(expected) {
            self.errors.push(StructuralError::InvalidArgumentType {
                context,
                expected,
                found,
                span: expr.span(),
            });
        }
    }

    fn expect_predicate(&mut self, expr: &Expression, context: &'static str) {
        self.expect(expr, ValueTypes::BOOLEAN, Cow::Borrowed(context));
    }

    /// Checks the arguments of a call to `display` against `signature`.
    fn check_arguments(
        &mut self,
        display: String,
        signature: &Signature,
        arguments: &[Expression],
        span: Span,
    ) {
        let found = arguments.len();
        let (min, max) = (signature.min_args(), signature.max_args());
        if found < min || max.is_some_and(|max| found > max) {
            let narrow = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
            self.errors.push(StructuralError::InvalidNumberOfArguments {
                name: display,
                min: narrow(min),
                max: max.map(narrow),
                found: narrow(found),
                span,
            });
            return;
        }
        for (index, argument) in arguments.iter().enumerate() {
            self.expect(
                argument,
                signature.param(index),
                Cow::Owned(format!("argument {} of `{display}`", index + 1)),
            );
        }
    }

    fn check_function_call(&mut self, call: &FunctionInvocation) {
        let name = qualified_name(call);
        if let Some(local) = find_local(&self.local_functions, &name) {
            let signature = local.signature.clone();
            self.check_arguments(format!("{name}()"), &signature, &call.arguments, call.span);
            return;
        }
        let catalog = self.catalog;
        match catalog.function(&name) {
            Some(signature) => {
                self.check_arguments(format!("{name}()"), signature, &call.arguments, call.span)
            }
            None if catalog.is_strict() => self.errors.push(StructuralError::UnknownFunction {
                name,
                span: call.span,
            }),
            None => {}
        }
    }

    /// Checks a procedure call's arguments, and, for a local procedure, its
    /// `YIELD`ed `fields`.
    fn check_procedure_call(&mut self, call: &ProcedureInvocation, fields: &[YieldItem]) {
        let name = qualified_name(&call.name);
        if let Some(local) = find_local(&self.local_procedures, &name) {
            let (signature, outputs) = (local.signature.clone(), local.outputs.clone());
            // shortcut: implicit arguments (`CALL p`) are not checked, as for
            // built-ins; check them against the declared parameters if needed.
            if !call.implicit_arguments {
                self.check_arguments(name.clone(), &signature, &call.name.arguments, call.span);
            }
            for field in fields.iter().map(|item| &item.procedure_field) {
                if outputs.as_ref().is_some_and(|o| !o.contains(&field.name)) {
                    self.errors.push(StructuralError::UnknownProcedureField {
                        field: field.name.clone(),
                        span: field.span,
                    });
                }
            }
            return;
        }
        let catalog = self.catalog;
        match catalog.procedure(&name) {
            // Implicit arguments come from parameters of the same names.
            Some(_) if call.implicit_arguments => {}
            Some(signature) => {
                self.check_arguments(name, signature, &call.name.arguments, call.span)
            }
            None if catalog.is_strict() => self.errors.push(StructuralError::ProcedureNotFound {
                name,
                span: call.span,
            }),
            None => {}
        }
    }

    /// The static type of `expr`.
    fn type_of(&self, expr: &Expression) -> Ty {
        use ValueTypes as T;
        match expr {
            Expression::Literal(literal) => match literal {
                Literal::Number {
                    value: NumberLiteral::Integer(_),
                    ..
                } => Ty::of(T::INTEGER),
                Literal::Number {
                    value: NumberLiteral::Float(_),
                    ..
                } => Ty::of(T::FLOAT),
                Literal::String(_) => Ty::of(T::STRING),
                Literal::Boolean { .. } => Ty::of(T::BOOLEAN),
                Literal::Null { .. } => Ty::ANY,
                Literal::List(list) => Ty::list_of(
                    list.elements
                        .iter()
                        .map(|e| self.type_of(e).top)
                        .reduce(|a, b| a | b)
                        .unwrap_or(T::ANY),
                ),
                Literal::Map(_) => Ty::of(T::MAP),
            },
            Expression::Variable(var) => self.vars.get(&var.name.name).copied().unwrap_or(Ty::ANY),
            Expression::Parenthesized {
                expression: inner, ..
            } => self.type_of(inner),
            Expression::BinaryOp { op, lhs, rhs, .. } => {
                let (lhs, rhs) = (self.type_of(lhs), self.type_of(rhs));
                match op {
                    BinaryOperator::And | BinaryOperator::Or | BinaryOperator::Xor => {
                        Ty::of(T::BOOLEAN)
                    }
                    BinaryOperator::Concat if lhs.within(T::STRING) && rhs.within(T::STRING) => {
                        Ty::of(T::STRING)
                    }
                    BinaryOperator::Concat if lhs.within(T::LIST) && rhs.within(T::LIST) => {
                        Ty::list_of(lhs.element | rhs.element)
                    }
                    BinaryOperator::Concat => Ty::ANY,
                    _ if lhs.within(T::INTEGER) && rhs.within(T::INTEGER) => {
                        Ty::of(if *op == BinaryOperator::Power {
                            T::FLOAT
                        } else {
                            T::INTEGER
                        })
                    }
                    _ if lhs.within(T::NUMBER) && rhs.within(T::NUMBER) => Ty::of(T::NUMBER),
                    BinaryOperator::Add if lhs.within(T::STRING) && rhs.within(T::STRING) => {
                        Ty::of(T::STRING)
                    }
                    _ => Ty::ANY,
                }
            }
            Expression::UnaryOp { op, operand, .. } => match op {
                UnaryOperator::Not => Ty::of(T::BOOLEAN),
                UnaryOperator::Negate | UnaryOperator::Plus => {
                    let operand = self.type_of(operand);
                    if operand.within(T::NUMBER | T::DURATION) {
                        operand
                    } else {
                        Ty::ANY
                    }
                }
            },
            Expression::NodeLabels { .. }
            | Expression::Comparison { .. }
            | Expression::In { .. }
            | Expression::IsNull { .. }
            | Expression::IsNormalized { .. }
            | Expression::IsTyped { .. }
            | Expression::Chronological { .. }
            | Expression::All(_)
            | Expression::Any(_)
            | Expression::None(_)
            | Expression::Single(_)
            | Expression::Pattern(_)
            | Expression::Exists(_) => Ty::of(T::BOOLEAN),
            Expression::ListIndex { list, .. } => self.type_of(list).element(),
            Expression::ListSlice { list, .. } => {
                let list = self.type_of(list);
                if list.top == T::LIST { list } else { Ty::ANY }
            }
            Expression::FunctionCall(call) => self.result_of(call),
            Expression::Trim { .. }
            | Expression::Normalize { .. }
            | Expression::InterpolatedString(_) => Ty::of(T::STRING),
            Expression::CountStar { .. } | Expression::CountSubquery(_) => Ty::of(T::INTEGER),
            Expression::ListComprehension(lc) if lc.map.is_none() => {
                Ty::list_of(self.type_of(&lc.collection).element().top)
            }
            Expression::ListComprehension(_)
            | Expression::PatternComprehension(_)
            | Expression::CollectSubquery(_) => Ty::list_of(T::ANY),
            Expression::MapProjection(_) | Expression::MapComprehension(_) => Ty::of(T::MAP),
            Expression::Parameter(_)
            | Expression::PropertyLookup { .. }
            | Expression::CaseOperand { .. }
            | Expression::Case(_) => Ty::ANY,
            Expression::Reduce(r) if r.predicate.is_some() => Ty::of(T::BOOLEAN),
            Expression::Reduce(_) => Ty::ANY,
        }
    }

    /// The static result type of a function call.
    fn result_of(&self, call: &FunctionInvocation) -> Ty {
        let name = qualified_name(call);
        // A local function hides a built-in of the same name.
        if let Some(local) = find_local(&self.local_functions, &name) {
            return Ty {
                top: local.signature.result(),
                element: local.signature.result_element(),
            };
        }
        let Some(signature) = self.catalog.function(&name) else {
            return Ty::ANY;
        };
        let argument = || {
            call.arguments
                .first()
                .map_or(Ty::ANY, |argument| self.type_of(argument))
        };
        match name.to_ascii_lowercase().as_str() {
            "head" | "last" => argument().element(),
            "tail" => match argument() {
                list if list.top == ValueTypes::LIST => list,
                _ => Ty::of(ValueTypes::LIST),
            },
            "collect" => Ty::list_of(argument().top),
            _ => Ty {
                top: signature.result(),
                element: signature.result_element(),
            },
        }
    }

    /// `+` adds numbers, temporal values and durations, concatenates
    /// strings and lists, and appends to or prepends to a list, so only
    /// operands that are never addable are reported, unless the other side
    /// may be a list (`[1] + true`).
    fn check_addition(&mut self, lhs: &Expression, rhs: &Expression) {
        use ValueTypes as T;
        let never_addable = T::BOOLEAN | T::MAP | T::NODE | T::RELATIONSHIP | T::PATH | T::POINT;
        let addable = T::NUMBER | T::STRING | T::LIST | T::TEMPORAL | T::DURATION;
        let (lhs_ty, rhs_ty) = (self.type_of(lhs), self.type_of(rhs));
        for (operand, ty, other) in [(lhs, lhs_ty, rhs_ty), (rhs, rhs_ty, lhs_ty)] {
            if ty.within(never_addable) && !other.top.intersects(T::LIST) {
                self.errors.push(StructuralError::InvalidArgumentType {
                    context: Cow::Borrowed("+"),
                    expected: addable,
                    found: ty.top,
                    span: operand.span(),
                });
            }
        }
    }

    /// Reports operands of a type their operator does not accept.
    fn check_operands(&mut self, expr: &Expression) {
        use ValueTypes as T;
        let arithmetic = T::NUMBER | T::TEMPORAL | T::DURATION;
        match expr {
            Expression::BinaryOp { op, lhs, rhs, .. } => {
                let (expected, symbol) = match op {
                    BinaryOperator::And => (T::BOOLEAN, "AND"),
                    BinaryOperator::Or => (T::BOOLEAN, "OR"),
                    BinaryOperator::Xor => (T::BOOLEAN, "XOR"),
                    BinaryOperator::Modulo => (T::NUMBER, "%"),
                    BinaryOperator::Power => (T::NUMBER, "^"),
                    BinaryOperator::Subtract => (arithmetic, "-"),
                    BinaryOperator::Multiply => (arithmetic, "*"),
                    BinaryOperator::Divide => (arithmetic, "/"),
                    BinaryOperator::Add => return self.check_addition(lhs, rhs),
                    BinaryOperator::Concat => (T::STRING | T::LIST, "||"),
                };
                self.expect(lhs, expected, Cow::Borrowed(symbol));
                self.expect(rhs, expected, Cow::Borrowed(symbol));
            }
            Expression::UnaryOp { op, operand, .. } => match op {
                UnaryOperator::Not => self.expect(operand, T::BOOLEAN, Cow::Borrowed("NOT")),
                UnaryOperator::Negate => {
                    self.expect(operand, T::NUMBER | T::DURATION, Cow::Borrowed("unary -"))
                }
                UnaryOperator::Plus => {}
            },
            Expression::In { rhs, .. } => self.expect(rhs, T::LIST, Cow::Borrowed("IN")),
            Expression::PropertyLookup { base, .. } => self.expect(
                base,
                T::NODE | T::RELATIONSHIP | T::MAP | T::POINT | T::TEMPORAL | T::DURATION,
                Cow::Borrowed("property access"),
            ),
            Expression::ListIndex { list, .. } => self.expect(
                list,
                T::LIST | T::MAP | T::NODE | T::RELATIONSHIP,
                Cow::Borrowed("indexing"),
            ),
            Expression::FunctionCall(call) => self.check_function_call(call),
            Expression::Trim {
                character, source, ..
            } => {
                for operand in character.iter().chain([source]) {
                    self.expect(operand, T::STRING, Cow::Borrowed("trim()"));
                }
            }
            Expression::Normalize { source, .. } => {
                self.expect(source, T::STRING, Cow::Borrowed("normalize()"));
            }
            // Each value goes through `toString()`, which rejects maps,
            // lists, nodes, relationships and paths.
            Expression::InterpolatedString(s) => {
                for part in &s.parts {
                    if let InterpolatedPart::Expression(e) = part {
                        self.expect(
                            e,
                            T::BOOLEAN
                                | T::NUMBER
                                | T::STRING
                                | T::POINT
                                | T::TEMPORAL
                                | T::DURATION,
                            Cow::Borrowed("string interpolation"),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

impl<'ast> Visit<'ast> for TypeChecker<'_> {
    fn visit_query(&mut self, node: &'ast Query) {
        for stmt in &node.statements {
            self.vars.clear();
            self.next_start.clear();
            self.defined.clear();
            match &stmt.body {
                QueryBody::SingleQuery(sq) => self.visit_single_query(sq),
                QueryBody::Composite(ns) => self.visit_next_statement(ns),
                QueryBody::Standalone(call) => self.visit_standalone_call(call),
                _ => {}
            }
        }
    }

    fn visit_next_statement(&mut self, node: &'ast NextStatement) {
        let start = std::mem::take(&mut self.next_start);
        let outer = std::mem::replace(&mut self.vars, start);
        let locals = (self.local_functions.len(), self.local_procedures.len());
        for definition in &node.definitions {
            self.visit_local_definition(definition);
        }
        for (i, part) in node.parts.iter().enumerate() {
            // `NEXT` passes on the columns of a `RETURN`, else nothing.
            if i > 0 && node.parts[i - 1].final_return().is_none() {
                self.vars.clear();
            }
            self.visit_regular_query(part);
        }
        // The final columns, for `CALL { … }` and braced queries.
        self.next_start = std::mem::replace(&mut self.vars, outer);
        self.local_functions.truncate(locals.0);
        self.local_procedures.truncate(locals.1);
    }

    fn visit_local_definition(&mut self, node: &'ast LocalDefinition) {
        // Defaults are evaluated where the definition stands.
        for default in node.parameters().iter().filter_map(|p| p.default.as_ref()) {
            self.visit_expression(default);
        }
        // Only trailing parameters may have a default, as calls leave out
        // arguments from the end.
        let mut seen_default = false;
        for parameter in node.parameters() {
            if parameter.default.is_some() {
                seen_default = true;
            } else if seen_default {
                self.errors
                    .push(StructuralError::RequiredParameterAfterDefault {
                        name: parameter.name.name.name.clone(),
                        span: parameter.span,
                    });
            }
        }
        // The name is known from here on, in its own body too, so a
        // recursive call is not reported.
        let name = node
            .name()
            .iter()
            .map(|part| part.name.as_str())
            .collect::<Vec<_>>()
            .join(".");
        if let Some((_, first_span)) = self.defined.iter().find(|(defined, _)| *defined == name) {
            self.errors.push(StructuralError::DuplicateLocalDefinition {
                name: name.clone(),
                first_span: *first_span,
                span: node.span(),
            });
        } else {
            self.defined.push((name.clone(), node.span()));
        }
        let local = Local::new(name, node);
        match node {
            LocalDefinition::Function(_) => self.local_functions.push(local),
            LocalDefinition::Procedure(_) => self.local_procedures.push(local),
        }
        // The body sees only the parameters.
        let outer_start = std::mem::take(&mut self.next_start);
        self.nested(|this| {
            this.vars = node
                .parameters()
                .iter()
                .map(|p| (p.name.name.name.clone(), Ty::ANY))
                .collect();
            match node {
                LocalDefinition::Function(LocalFunction {
                    body: LocalFunctionBody::Expression(e),
                    ..
                }) => this.visit_expression(e),
                _ => {
                    if let Some(body) = node.query_body() {
                        this.next_start = this.vars.clone();
                        this.visit_next_statement(body);
                    }
                }
            }
        });
        self.next_start = outer_start;
    }

    fn visit_regular_query(&mut self, node: &'ast RegularQuery) {
        // Every branch starts from the same variables; the columns of the
        // first one remain.
        let start = self.vars.clone();
        if let RegularQuery::When(when) = node {
            for branch in &when.branches {
                self.expect_predicate(&branch.condition, "WHEN");
                self.visit_expression(&branch.condition);
            }
        }
        let mut columns = None;
        for branch in node.branches() {
            self.vars = start.clone();
            self.visit_single_query(branch);
            columns.get_or_insert_with(|| std::mem::take(&mut self.vars));
        }
        self.vars = columns.unwrap_or_default();
    }

    fn visit_single_query(&mut self, node: &'ast SingleQuery) {
        match &node.kind {
            // A braced query starts from the incoming variables and leaves
            // its columns.
            SingleQueryKind::Block(block) => {
                self.next_start = self.vars.clone();
                self.visit_next_statement(block);
                self.vars = std::mem::take(&mut self.next_start);
            }
            _ => walk_single_query(self, node),
        }
    }

    fn visit_node_pattern(&mut self, node: &'ast NodePattern) {
        if let Some(predicate) = &node.where_clause {
            self.expect_predicate(predicate, "WHERE");
        }
        walk_node_pattern(self, node);
    }

    fn visit_relationship_pattern(&mut self, node: &'ast RelationshipPattern) {
        // Inside a quantified relationship, the variable is one relationship
        // per hop; outside, it is the list of them.
        let per_hop = node
            .quantifier
            .as_ref()
            .and(node.detail.as_ref())
            .and_then(|d| d.variable.as_ref());
        let Some(var) = per_hop else {
            walk_relationship_pattern(self, node);
            return;
        };
        let outer = self.vars.get(&var.name.name).copied();
        self.shadow(var, RELATIONSHIP);
        walk_relationship_pattern(self, node);
        match outer {
            Some(ty) => self.shadow(var, ty),
            None => {
                self.vars.remove(&var.name.name);
            }
        }
    }

    fn visit_pattern_element(&mut self, node: &'ast PatternElement) {
        // Inside a quantified group, its variables are single nodes and
        // relationships; outside, the lists that `bind_element` binds.
        if let PatternElement::Quantified { element, .. } = node {
            self.nested(|this| {
                for var in super::resolve::element_variables(element) {
                    this.vars.remove(&var.name.name);
                }
                // `bind_pattern` already reported the group's conflicts.
                let reported = this.errors.len();
                this.bind_element(element);
                this.errors.truncate(reported);
                walk_pattern_element(this, node);
            });
        } else {
            walk_pattern_element(self, node);
        }
    }

    fn visit_relationship_detail(&mut self, node: &'ast RelationshipDetail) {
        if let Some(predicate) = &node.where_clause {
            self.expect_predicate(predicate, "WHERE");
        }
        walk_relationship_detail(self, node);
    }

    fn visit_match(&mut self, node: &'ast Match) {
        self.bind_pattern(&node.pattern);
        if let Some(predicate) = &node.where_clause {
            self.expect_predicate(predicate, "WHERE");
        }
        walk_match(self, node);
    }

    fn visit_create(&mut self, node: &'ast Create) {
        if self.in_foreach {
            for part in &node.pattern.parts {
                self.shadow_created_part(part);
            }
        }
        self.bind_pattern(&node.pattern);
        walk_create(self, node);
    }

    fn visit_merge(&mut self, node: &'ast Merge) {
        if self.in_foreach {
            self.shadow_created_part(&node.pattern);
        }
        self.bind_part(&node.pattern);
        walk_merge(self, node);
    }

    fn visit_delete(&mut self, node: &'ast Delete) {
        for target in &node.targets {
            // `DELETE n:Label` is reported as an invalid target already.
            if !matches!(target, Expression::NodeLabels { .. }) {
                self.expect(
                    target,
                    ValueTypes::NODE
                        | ValueTypes::RELATIONSHIP
                        | ValueTypes::PATH
                        | ValueTypes::LIST,
                    Cow::Borrowed("DELETE"),
                );
            }
        }
        walk_delete(self, node);
    }

    fn visit_unwind(&mut self, node: &'ast Unwind) {
        walk_unwind(self, node);
        let element = self.type_of(&node.expression).element();
        self.shadow(&node.variable, element);
    }

    fn visit_with(&mut self, node: &'ast With) {
        self.visit_projection(
            node.star,
            &node.items,
            node.order.as_ref(),
            [&node.skip, &node.limit],
            node.where_clause.as_ref(),
        );
    }

    fn visit_return(&mut self, node: &'ast Return) {
        self.visit_projection(
            node.star,
            &node.items,
            node.order.as_ref(),
            [&node.skip, &node.limit],
            None,
        );
    }

    fn visit_in_query_call(&mut self, node: &'ast InQueryCall) {
        let fields = node.yield_items.as_ref().map(|y| y.items.as_slice());
        self.check_procedure_call(&node.call, fields.unwrap_or_default());
        walk_in_query_call(self, node);
    }

    fn visit_standalone_call(&mut self, node: &'ast StandaloneCall) {
        let fields = match &node.yield_items {
            Some(YieldSpec::Items(y)) => y.items.as_slice(),
            _ => &[],
        };
        self.check_procedure_call(&node.call, fields);
        walk_standalone_call(self, node);
    }

    fn visit_call_subquery(&mut self, node: &'ast CallSubquery) {
        self.next_start = Vars::new();
        walk_call_subquery(self, node);
        let columns = std::mem::take(&mut self.next_start);
        if node.query.final_return().is_some() {
            self.vars.extend(columns);
        }
    }

    fn visit_exists_inner(&mut self, node: &'ast ExistsInner) {
        self.nested(|this| {
            match node {
                ExistsInner::Pattern(pattern, _) => this.bind_pattern(pattern),
                ExistsInner::Query(_) => this.next_start = this.vars.clone(),
            }
            walk_exists_inner(this, node);
        });
    }

    fn visit_collect_subquery_expression(&mut self, node: &'ast CollectSubqueryExpression) {
        self.nested(|this| {
            this.next_start = this.vars.clone();
            this.visit_next_statement(&node.query);
        });
    }

    fn visit_expression(&mut self, node: &'ast Expression) {
        self.check_operands(node);
        if let Expression::Pattern(pattern) = node {
            self.nested(|this| this.bind_relationships_pattern(pattern));
        }
        walk_expression(self, node);
    }

    fn visit_pattern_comprehension(&mut self, node: &'ast PatternComprehension) {
        self.nested(|this| {
            this.bind_relationships_pattern(&node.pattern);
            if let Some(var) = &node.variable {
                this.vars.entry(var.name.name.clone()).or_insert(PATH);
            }
            if let Some(predicate) = &node.where_clause {
                this.expect_predicate(predicate, "WHERE");
            }
            walk_pattern_comprehension(this, node);
        });
    }

    fn visit_list_comprehension(&mut self, node: &'ast ListComprehension) {
        let element = self.type_of(&node.collection).element();
        self.nested(|this| {
            this.shadow(&node.variable, element);
            if let Some(predicate) = &node.filter {
                this.expect_predicate(predicate, "WHERE");
            }
            walk_list_comprehension(this, node);
        });
    }

    fn visit_map_comprehension(&mut self, node: &'ast MapComprehension) {
        // The map form binds an entry's key and value, the list form an element.
        let element = match &node.key_variable {
            Some(_) => Ty::ANY,
            None => self.type_of(&node.source).element(),
        };
        self.nested(|this| {
            if let Some(key_variable) = &node.key_variable {
                this.shadow(key_variable, Ty::of(ValueTypes::STRING));
            }
            this.shadow(&node.variable, element);
            if let Some(predicate) = &node.filter {
                this.expect_predicate(predicate, "WHERE");
            }
            walk_map_comprehension(this, node);
        });
    }

    fn visit_filter_expression(&mut self, node: &'ast FilterExpression) {
        let element = self.type_of(&node.collection).element();
        self.nested(|this| {
            this.shadow(&node.variable, element);
            if let Some(predicate) = &node.predicate {
                this.expect_predicate(predicate, "WHERE");
            }
            walk_filter_expression(this, node);
        });
    }

    fn visit_reduce_expression(&mut self, node: &'ast ReduceExpression) {
        let element = self.type_of(&node.list).element();
        self.nested(|this| {
            this.shadow(&node.accumulator, Ty::ANY);
            this.shadow(&node.variable, element);
            walk_reduce_expression(this, node);
        });
    }

    fn visit_foreach(&mut self, node: &'ast Foreach) {
        let element = self.type_of(&node.list).element();
        let outer = std::mem::replace(&mut self.in_foreach, true);
        self.nested(|this| {
            this.shadow(&node.variable, element);
            walk_foreach(this, node);
        });
        self.in_foreach = outer;
    }
}
