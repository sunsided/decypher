use crate::syntax::{SyntaxKind, SyntaxNode, SyntaxToken};

use super::expressions::Expression;
use super::patterns::Pattern;
use super::projection::{LimitClause, OrderBy, ProjectionBody, SkipClause};
use super::support::{AstChildren, child, child_token, children};
use super::traits::AstNode;

#[derive(Clone, Debug)]
pub enum Clause {
    Match(MatchClause),
    Return(ReturnClause),
    With(WithClause),
    Unwind(UnwindClause),
    Create(CreateClause),
    Merge(MergeClause),
    Set(SetClause),
    Delete(DeleteClause),
    Remove(RemoveClause),
    Where(WhereClause),
    Foreach(ForeachClause),
    StandaloneCall(StandaloneCall),
    CallSubquery(CallSubqueryClause),
    Show(ShowClause),
    Use(UseClause),
    LoadCsv(LoadCsvClause),
    Finish(FinishClause),
    Annotation(AnnotationClause),
}

impl AstNode for Clause {
    fn can_cast(kind: SyntaxKind) -> bool {
        MatchClause::can_cast(kind)
            || ReturnClause::can_cast(kind)
            || WithClause::can_cast(kind)
            || UnwindClause::can_cast(kind)
            || CreateClause::can_cast(kind)
            || MergeClause::can_cast(kind)
            || SetClause::can_cast(kind)
            || DeleteClause::can_cast(kind)
            || RemoveClause::can_cast(kind)
            || WhereClause::can_cast(kind)
            || ForeachClause::can_cast(kind)
            || StandaloneCall::can_cast(kind)
            || CallSubqueryClause::can_cast(kind)
            || ShowClause::can_cast(kind)
            || UseClause::can_cast(kind)
            || LoadCsvClause::can_cast(kind)
            || FinishClause::can_cast(kind)
            || AnnotationClause::can_cast(kind)
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if MatchClause::can_cast(syntax.kind()) {
            return MatchClause::cast(syntax).map(Clause::Match);
        }
        if ReturnClause::can_cast(syntax.kind()) {
            return ReturnClause::cast(syntax).map(Clause::Return);
        }
        if WithClause::can_cast(syntax.kind()) {
            return WithClause::cast(syntax).map(Clause::With);
        }
        if UnwindClause::can_cast(syntax.kind()) {
            return UnwindClause::cast(syntax).map(Clause::Unwind);
        }
        if CreateClause::can_cast(syntax.kind()) {
            return CreateClause::cast(syntax).map(Clause::Create);
        }
        if MergeClause::can_cast(syntax.kind()) {
            return MergeClause::cast(syntax).map(Clause::Merge);
        }
        if SetClause::can_cast(syntax.kind()) {
            return SetClause::cast(syntax).map(Clause::Set);
        }
        if DeleteClause::can_cast(syntax.kind()) {
            return DeleteClause::cast(syntax).map(Clause::Delete);
        }
        if RemoveClause::can_cast(syntax.kind()) {
            return RemoveClause::cast(syntax).map(Clause::Remove);
        }
        if WhereClause::can_cast(syntax.kind()) {
            return WhereClause::cast(syntax).map(Clause::Where);
        }
        if ForeachClause::can_cast(syntax.kind()) {
            return ForeachClause::cast(syntax).map(Clause::Foreach);
        }
        if StandaloneCall::can_cast(syntax.kind()) {
            return StandaloneCall::cast(syntax).map(Clause::StandaloneCall);
        }
        if CallSubqueryClause::can_cast(syntax.kind()) {
            return CallSubqueryClause::cast(syntax).map(Clause::CallSubquery);
        }
        if ShowClause::can_cast(syntax.kind()) {
            return ShowClause::cast(syntax).map(Clause::Show);
        }
        if UseClause::can_cast(syntax.kind()) {
            return UseClause::cast(syntax).map(Clause::Use);
        }
        if LoadCsvClause::can_cast(syntax.kind()) {
            return LoadCsvClause::cast(syntax).map(Clause::LoadCsv);
        }
        if FinishClause::can_cast(syntax.kind()) {
            return FinishClause::cast(syntax).map(Clause::Finish);
        }
        if AnnotationClause::can_cast(syntax.kind()) {
            return AnnotationClause::cast(syntax).map(Clause::Annotation);
        }
        None
    }

    fn syntax(&self) -> &SyntaxNode {
        match self {
            Clause::Match(it) => it.syntax(),
            Clause::Return(it) => it.syntax(),
            Clause::With(it) => it.syntax(),
            Clause::Unwind(it) => it.syntax(),
            Clause::Create(it) => it.syntax(),
            Clause::Merge(it) => it.syntax(),
            Clause::Set(it) => it.syntax(),
            Clause::Delete(it) => it.syntax(),
            Clause::Remove(it) => it.syntax(),
            Clause::Where(it) => it.syntax(),
            Clause::Foreach(it) => it.syntax(),
            Clause::StandaloneCall(it) => it.syntax(),
            Clause::CallSubquery(it) => it.syntax(),
            Clause::Show(it) => it.syntax(),
            Clause::Use(it) => it.syntax(),
            Clause::LoadCsv(it) => it.syntax(),
            Clause::Finish(it) => it.syntax(),
            Clause::Annotation(it) => it.syntax(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MatchClause(SyntaxNode);

impl AstNode for MatchClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::MATCH_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(MatchClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl MatchClause {
    pub fn optional_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::KW_OPTIONAL)
    }

    pub fn pattern(&self) -> Option<Pattern> {
        child(&self.0)
    }

    pub fn where_clause(&self) -> Option<WhereClause> {
        child(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct ReturnClause(SyntaxNode);

impl AstNode for ReturnClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::RETURN_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(ReturnClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl ReturnClause {
    pub fn projection_body(&self) -> Option<ProjectionBody> {
        child(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct WithClause(SyntaxNode);

impl AstNode for WithClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::WITH_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(WithClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl WithClause {
    pub fn projection_body(&self) -> Option<ProjectionBody> {
        child(&self.0)
    }

    pub fn where_clause(&self) -> Option<WhereClause> {
        child(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct UnwindClause(SyntaxNode);

impl AstNode for UnwindClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::UNWIND_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(UnwindClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl UnwindClause {
    /// The list expression before `AS`. For a flat chain such as `a.b[0]`
    /// the last expression node is the composed one.
    pub fn expr(&self) -> Option<Expression> {
        if self.is_for() {
            // `FOR name IN list`: the list after `IN`.
            return self
                .0
                .children_with_tokens()
                .skip_while(|c| c.kind() != SyntaxKind::KW_IN)
                .filter_map(|c| c.into_node())
                .filter_map(Expression::cast)
                .last();
        }
        self.0
            .children_with_tokens()
            .take_while(|c| c.kind() != SyntaxKind::KW_AS)
            .filter_map(|c| c.into_node())
            .filter_map(Expression::cast)
            .last()
    }

    /// The variable introduced after `AS` (or before `IN` in `FOR`).
    pub fn as_name(&self) -> Option<super::expressions::Variable> {
        if self.is_for() {
            return self
                .0
                .children()
                .find_map(super::expressions::Variable::cast);
        }
        self.0
            .children_with_tokens()
            .skip_while(|c| c.kind() != SyntaxKind::KW_AS)
            .filter_map(|c| c.into_node())
            .find_map(super::expressions::Variable::cast)
    }

    /// Whether this is Cypher 25's `FOR name IN list` form.
    fn is_for(&self) -> bool {
        self.0
            .first_token()
            .is_some_and(|t| t.kind() == SyntaxKind::KW_FOR)
    }
}

#[derive(Clone, Debug)]
pub struct CreateClause(SyntaxNode);

impl AstNode for CreateClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::CREATE_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(CreateClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl CreateClause {
    pub fn pattern(&self) -> Option<Pattern> {
        child(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct MergeClause(SyntaxNode);

impl AstNode for MergeClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::MERGE_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(MergeClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl MergeClause {
    pub fn pattern(&self) -> Option<super::patterns::PatternPart> {
        child(&self.0)
    }

    pub fn actions(&self) -> AstChildren<MergeAction> {
        children(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct MergeAction(SyntaxNode);

impl AstNode for MergeAction {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::MERGE_ACTION
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(MergeAction(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl MergeAction {
    pub fn on_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::KW_ON)
    }

    pub fn match_or_create_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::KW_MATCH)
            .or_else(|| child_token(&self.0, SyntaxKind::KW_CREATE))
    }

    pub fn set_items(&self) -> AstChildren<SetItem> {
        children(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct SetClause(SyntaxNode);

impl AstNode for SetClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::SET_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(SetClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl SetClause {
    pub fn items(&self) -> AstChildren<SetItem> {
        children(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct SetItem(SyntaxNode);

impl AstNode for SetItem {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::SET_ITEM
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(SetItem(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl SetItem {
    pub fn property_expr(&self) -> Option<Expression> {
        // In the flat CST, the property expression is the LAST expression-like
        // child BEFORE the `=` / `+=` operator. e.g. SET n.name = 'Bob' produces:
        //   SET_ITEM
        //     └── VARIABLE (n)
        //     └── PROPERTY_LOOKUP (.name)  ← this is the root
        //     └── EQ
        //     └── STRING_LITERAL
        // We must not consume nodes after the operator: the RHS can also
        // contain VARIABLE nodes (e.g. `timestamp` in `timestamp()`).
        let mut last: Option<Expression> = None;
        for child in self.0.children_with_tokens() {
            if let Some(tok) = child.as_token() {
                if matches!(tok.kind(), SyntaxKind::EQ | SyntaxKind::PLUSEQ) {
                    break;
                }
                continue;
            }
            if let Some(node) = child.as_node()
                && matches!(
                    node.kind(),
                    SyntaxKind::VARIABLE
                        | SyntaxKind::PROPERTY_LOOKUP
                        | SyntaxKind::PROPERTY_OR_LABELS_EXPR
                )
                && let Some(e) = Expression::cast(node.clone())
            {
                last = Some(e);
            }
        }
        last
    }

    pub fn eq_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::EQ)
    }

    pub fn plus_eq_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::PLUSEQ)
    }

    pub fn value_expr(&self) -> Option<Expression> {
        // The value expression appears AFTER the `=` / `+=` operator.
        // Return the LAST Expression-castable node after that operator so
        // that flat chains like `VARIABLE timestamp` + `FUNCTION_INVOCATION ()`
        // resolve to the composite FunctionInvocation via prev_sibling.
        let mut seen_op = false;
        let mut last: Option<Expression> = None;
        for child in self.0.children_with_tokens() {
            if let Some(tok) = child.as_token() {
                if matches!(tok.kind(), SyntaxKind::EQ | SyntaxKind::PLUSEQ) {
                    seen_op = true;
                }
                continue;
            }
            if seen_op
                && let Some(node) = child.as_node()
                && let Some(e) = Expression::cast(node.clone())
            {
                last = Some(e);
            }
        }
        last
    }

    pub fn node_labels(&self) -> Option<super::patterns::NodeLabels> {
        child(&self.0)
    }

    /// Returns the dynamic key expression for `variable[$key]` SET targets.
    ///
    /// When `n[$key] = $value` is parsed, the `DYNAMIC_PROPERTY` node wraps
    /// the key expression. This method returns that key expression.
    pub fn dynamic_key_expr(&self) -> Option<Expression> {
        for child in self.0.children_with_tokens() {
            if let Some(tok) = child.as_token() {
                if matches!(tok.kind(), SyntaxKind::EQ | SyntaxKind::PLUSEQ) {
                    break;
                }
                continue;
            }
            if let Some(node) = child.as_node()
                && node.kind() == SyntaxKind::DYNAMIC_PROPERTY
            {
                // Flat chain: the last expression node is the composed one.
                return node.children().filter_map(Expression::cast).last();
            }
        }
        None
    }
}

#[derive(Clone, Debug)]
pub struct DeleteClause(SyntaxNode);

impl AstNode for DeleteClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::DELETE_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(DeleteClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl DeleteClause {
    pub fn detach_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::KW_DETACH)
    }

    pub fn exprs(&self) -> impl Iterator<Item = Expression> {
        super::expressions::comma_separated_exprs(&self.0).into_iter()
    }
}

#[derive(Clone, Debug)]
pub struct RemoveClause(SyntaxNode);

impl AstNode for RemoveClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::REMOVE_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(RemoveClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl RemoveClause {
    pub fn items(&self) -> AstChildren<RemoveItem> {
        children(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct RemoveItem(SyntaxNode);

impl AstNode for RemoveItem {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::REMOVE_ITEM
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(RemoveItem(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl RemoveItem {
    pub fn property_expr(&self) -> Option<Expression> {
        // In the flat CST, the property expression is the LAST expression-like child.
        // e.g. REMOVE n.name produces:
        //   REMOVE_ITEM
        //     └── VARIABLE (n)
        //     └── PROPERTY_LOOKUP (.name)  ← this is the root
        self.0
            .children()
            .filter(|n| matches!(n.kind(), SyntaxKind::VARIABLE | SyntaxKind::PROPERTY_LOOKUP))
            .last()
            .and_then(Expression::cast)
    }

    pub fn node_labels(&self) -> Option<super::patterns::NodeLabels> {
        child(&self.0)
    }

    /// The key of `REMOVE n[key]`.
    pub fn dynamic_key_expr(&self) -> Option<Expression> {
        self.0
            .children()
            .find(|n| n.kind() == SyntaxKind::DYNAMIC_PROPERTY)
            .and_then(|n| n.children().filter_map(Expression::cast).last())
    }
}

#[derive(Clone, Debug)]
pub struct WhereClause(SyntaxNode);

impl AstNode for WhereClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::WHERE_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(WhereClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl WhereClause {
    pub fn expr(&self) -> Option<Expression> {
        // In the Pratt parser, the top-level operator is the LAST expression child.
        // e.g. WHERE n.name = 'Alice' produces:
        //   WHERE_CLAUSE
        //     └── VARIABLE (n)
        //     └── PROPERTY_LOOKUP (.name)
        //     └── COMPARISON_EXPR (= 'Alice')  ← this is the root
        self.0.children().filter_map(Expression::cast).last()
    }
}

// ============================================================
// ForeachClause
// ============================================================

#[derive(Clone, Debug)]
pub struct ForeachClause(SyntaxNode);

impl AstNode for ForeachClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::FOREACH_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(ForeachClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl ForeachClause {
    pub fn variable(&self) -> Option<super::expressions::Variable> {
        child(&self.0)
    }

    pub fn list(&self) -> Option<Expression> {
        // The list expression sits between `IN` and `|`. As with other flat
        // binary chains, the last expression node is the composed one.
        self.0
            .children_with_tokens()
            .skip_while(|c| c.kind() != SyntaxKind::KW_IN)
            .take_while(|c| c.kind() != SyntaxKind::PIPE)
            .filter_map(|c| c.into_node())
            .filter_map(Expression::cast)
            .last()
    }

    pub fn clauses(&self) -> AstChildren<Clause> {
        children(&self.0)
    }
}

// ============================================================
// StandaloneCall — CALL proc() [YIELD ...]
// ============================================================

#[derive(Clone, Debug)]
pub struct StandaloneCall(SyntaxNode);

impl AstNode for StandaloneCall {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::STANDALONE_CALL
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(StandaloneCall(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl StandaloneCall {
    pub fn explicit_invocation(&self) -> Option<super::expressions::ExplicitProcedureInvocation> {
        self.0.children().find_map(|n| {
            if n.kind() == SyntaxKind::EXPLICIT_PROCEDURE_INVOCATION {
                super::expressions::ExplicitProcedureInvocation::cast(n)
            } else {
                None
            }
        })
    }

    pub fn implicit_invocation(&self) -> Option<super::expressions::ImplicitProcedureInvocation> {
        self.0.children().find_map(|n| {
            if n.kind() == SyntaxKind::IMPLICIT_PROCEDURE_INVOCATION {
                super::expressions::ImplicitProcedureInvocation::cast(n)
            } else {
                None
            }
        })
    }

    pub fn yield_items(&self) -> Option<YieldItems> {
        child(&self.0)
    }
}

// ============================================================
// YieldItems — YIELD * or YIELD field1, field2 [WHERE ...]
// ============================================================

#[derive(Clone, Debug)]
pub struct YieldItems(SyntaxNode);

impl AstNode for YieldItems {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::YIELD_ITEMS
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(YieldItems(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl YieldItems {
    pub fn star_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::STAR)
    }

    pub fn items(&self) -> AstChildren<YieldItem> {
        children(&self.0)
    }

    pub fn where_expr(&self) -> Option<Expression> {
        where_expr_after_keyword(&self.0)
    }
}

/// The expression after the `WHERE` token among the children of `node`.
/// The chain after `WHERE` is flat, so the last expression node is the
/// composed one.
fn where_expr_after_keyword(node: &SyntaxNode) -> Option<Expression> {
    node.children_with_tokens()
        .skip_while(|el| !matches!(el.as_token().map(|t| t.kind()), Some(SyntaxKind::KW_WHERE)))
        .filter_map(|el| el.into_node())
        .filter_map(Expression::cast)
        .last()
}

// ============================================================
// YieldItem — a single yield field [AS alias]
// ============================================================

#[derive(Clone, Debug)]
pub struct YieldItem(SyntaxNode);

impl AstNode for YieldItem {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::YIELD_ITEM
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(YieldItem(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl YieldItem {
    pub fn field_name(&self) -> Option<ProcedureResultField> {
        child(&self.0)
    }

    pub fn alias(&self) -> Option<super::expressions::Variable> {
        child(&self.0)
    }
}

#[derive(Clone, Debug)]
pub struct ProcedureResultField(SyntaxNode);

impl AstNode for ProcedureResultField {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::PROCEDURE_RESULT_FIELD
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(ProcedureResultField(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl ProcedureResultField {
    pub fn symbolic_name(&self) -> Option<super::top_level::SymbolicName> {
        child(&self.0)
    }
}

// ============================================================
// CallSubqueryClause — CALL { ... } [IN TRANSACTIONS ...]
// ============================================================

#[derive(Clone, Debug)]
pub struct CallSubqueryClause(SyntaxNode);

impl AstNode for CallSubqueryClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::CALL_SUBQUERY_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(CallSubqueryClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl CallSubqueryClause {
    pub fn in_transactions(&self) -> Option<InTransactions> {
        child(&self.0)
    }

    pub fn inner_clauses(&self) -> impl Iterator<Item = Clause> {
        self.0.children().filter_map(Clause::cast)
    }

    pub fn inner_unions(&self) -> AstChildren<super::top_level::Union> {
        children(&self.0)
    }
}

// ============================================================
// InTransactions — IN TRANSACTIONS [OF n ROWS] [ON ERROR ...]
// ============================================================

#[derive(Clone, Debug)]
pub struct InTransactions(SyntaxNode);

impl AstNode for InTransactions {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::IN_TRANSACTIONS
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(InTransactions(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl InTransactions {
    pub fn rows_expr(&self) -> Option<super::expressions::NumberLiteral> {
        child(&self.0)
    }

    pub fn on_error_action(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::KW_CONTINUE)
            .or_else(|| child_token(&self.0, SyntaxKind::KW_BREAK))
            .or_else(|| child_token(&self.0, SyntaxKind::KW_FAIL))
    }
}

// ============================================================
// ShowClause — SHOW <kind> [YIELD ...] [RETURN ...]
// ============================================================

#[derive(Clone, Debug)]
pub struct ShowClause(SyntaxNode);

impl AstNode for ShowClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::SHOW_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(ShowClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl ShowClause {
    pub fn kind(&self) -> Option<ShowKind> {
        child(&self.0)
    }

    pub fn show_return(&self) -> Option<ShowReturn> {
        child(&self.0)
    }

    pub fn return_clause(&self) -> Option<ReturnClause> {
        child(&self.0)
    }

    /// The filter of `SHOW kind WHERE expr`, written without `YIELD`. The
    /// filter after `YIELD` is [`ShowReturn::where_expr`].
    pub fn where_expr(&self) -> Option<Expression> {
        where_expr_after_keyword(&self.0)
    }
}

// ============================================================
// ShowKind — wraps the SHOW target keyword
// ============================================================

#[derive(Clone, Debug)]
pub struct ShowKind(SyntaxNode);

impl AstNode for ShowKind {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::SHOW_KIND
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(ShowKind(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

// ============================================================
// ShowReturn — SHOW's YIELD section (star or fields + optional WHERE)
// ============================================================

#[derive(Clone, Debug)]
pub struct ShowReturn(SyntaxNode);

impl AstNode for ShowReturn {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::SHOW_RETURN
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(ShowReturn(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl ShowReturn {
    pub fn star_token(&self) -> Option<SyntaxToken> {
        child_token(&self.0, SyntaxKind::STAR)
    }

    pub fn yield_items(&self) -> AstChildren<YieldItem> {
        children(&self.0)
    }

    /// The `ORDER BY` after the `YIELD` items.
    pub fn order_by(&self) -> Option<OrderBy> {
        child(&self.0)
    }

    /// The `SKIP` or `OFFSET` after the `YIELD` items.
    pub fn skip(&self) -> Option<SkipClause> {
        child(&self.0)
    }

    /// The `LIMIT` after the `YIELD` items.
    pub fn limit(&self) -> Option<LimitClause> {
        child(&self.0)
    }

    pub fn where_expr(&self) -> Option<Expression> {
        where_expr_after_keyword(&self.0)
    }
}

// ============================================================
// UseClause — USE <graph_name>
// ============================================================

#[derive(Clone, Debug)]
pub struct UseClause(SyntaxNode);

impl AstNode for UseClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::USE_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(UseClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl UseClause {
    /// The graph reference: a name (`db`, `composite.part`) or a graph
    /// function call (`graph.byName('g')`). For a flat chain the last
    /// expression node is the composed one.
    pub fn expr(&self) -> Option<Expression> {
        self.0.children().filter_map(Expression::cast).last()
    }
}

// ============================================================
// LoadCsvClause
// ============================================================

#[derive(Clone, Debug)]
pub struct LoadCsvClause(SyntaxNode);

impl AstNode for LoadCsvClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::LOAD_CSV_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(LoadCsvClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl LoadCsvClause {
    /// The string literal after `FIELDTERMINATOR`, if present.
    pub fn field_terminator(&self) -> Option<super::expressions::StringLiteral> {
        self.0
            .children_with_tokens()
            .skip_while(|c| c.kind() != SyntaxKind::KW_FIELDTERMINATOR)
            .filter_map(|c| c.into_node())
            .find_map(super::expressions::StringLiteral::cast)
    }

    pub fn with_headers(&self) -> bool {
        self.0
            .children_with_tokens()
            .any(|t| t.kind() == SyntaxKind::KW_WITH)
    }

    /// The source expression between `FROM` and `AS`. For a flat chain such
    /// as `$base + 'x.csv'` the last expression node is the composed one.
    pub fn source(&self) -> Option<Expression> {
        self.0
            .children_with_tokens()
            .skip_while(|c| c.kind() != SyntaxKind::KW_FROM)
            .take_while(|c| c.kind() != SyntaxKind::KW_AS)
            .filter_map(|c| c.into_node())
            .filter_map(Expression::cast)
            .last()
    }

    /// The row variable introduced after `AS`.
    pub fn variable(&self) -> Option<super::expressions::Variable> {
        self.0
            .children_with_tokens()
            .skip_while(|c| c.kind() != SyntaxKind::KW_AS)
            .filter_map(|c| c.into_node())
            .find_map(super::expressions::Variable::cast)
    }
}

// ============================================================
// FinishClause
// ============================================================

#[derive(Clone, Debug)]
pub struct FinishClause(SyntaxNode);

impl AstNode for FinishClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::FINISH_CLAUSE
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(FinishClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

/// A query annotation, `@Name([argument, …])` (Neo4j 2026.12), standing
/// before the clause it describes.
#[derive(Clone, Debug)]
pub struct AnnotationClause(SyntaxNode);

impl AstNode for AnnotationClause {
    fn can_cast(kind: SyntaxKind) -> bool {
        kind == SyntaxKind::ANNOTATION
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        if Self::can_cast(syntax.kind()) {
            Some(AnnotationClause(syntax))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        &self.0
    }
}

impl AnnotationClause {
    /// The annotation's name, after `@`.
    pub fn name(&self) -> Option<super::top_level::SymbolicName> {
        child(&self.0)
    }

    /// The `ANNOTATION_ARGUMENT` nodes, in order.
    pub fn arguments(&self) -> impl Iterator<Item = SyntaxNode> {
        self.0
            .children()
            .filter(|n| n.kind() == SyntaxKind::ANNOTATION_ARGUMENT)
    }
}
