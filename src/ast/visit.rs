//! AST visitor traits for Cypher query trees.
//!
//! This module provides two traits for traversing the AST:
//! - [`Visit`] — immutable read-only traversal
//! - [`VisitMut`] — mutable traversal for rewriting
//!
//! Each trait has one method per AST node type (`visit_foo`), with a default
//! implementation that delegates to a free `walk_foo` function. Override only
//! the methods you care about; call the walk function from your override to
//! continue traversal.
//!
//! # Example: counting labels
//! ```
//! use decypher::parse;
//! use decypher::ast::visit::{Visit, walk_node_pattern};
//! use decypher::ast::pattern::NodePattern;
//!
//! struct LabelCounter { count: usize }
//!
//! impl<'ast> Visit<'ast> for LabelCounter {
//!     fn visit_node_pattern(&mut self, node: &'ast NodePattern) {
//!         self.count += node.labels.len();
//!         walk_node_pattern(self, node);
//!     }
//! }
//! ```

use crate::ast::clause::*;
use crate::ast::expr::*;
use crate::ast::names::*;
use crate::ast::pattern::*;
use crate::ast::procedure::*;
use crate::ast::query::*;
use crate::ast::schema::*;

/// Immutable AST visitor trait.
///
/// Default implementations delegate to free `walk_*` functions for
/// structural traversal. Override only the methods you need.
pub trait Visit<'ast> {
    fn visit_query(&mut self, node: &'ast Query)
    where
        Self: Sized,
    {
        walk_query(self, node)
    }
    fn visit_single_query(&mut self, node: &'ast SingleQuery)
    where
        Self: Sized,
    {
        walk_single_query(self, node)
    }
    /// Visits the queries joined by `NEXT`, in order.
    fn visit_next_statement(&mut self, node: &'ast NextStatement)
    where
        Self: Sized,
    {
        walk_next_statement(self, node)
    }
    fn visit_regular_query(&mut self, node: &'ast RegularQuery)
    where
        Self: Sized,
    {
        walk_regular_query(self, node)
    }
    /// Visits a single query and its `UNION` branches.
    fn visit_union_query(&mut self, node: &'ast UnionQuery)
    where
        Self: Sized,
    {
        walk_union_query(self, node)
    }
    /// Visits a `DEFINE FUNCTION` or `DEFINE PROCEDURE`: its name, each
    /// parameter's name and default, the output fields, then the body.
    fn visit_local_definition(&mut self, node: &'ast LocalDefinition)
    where
        Self: Sized,
    {
        walk_local_definition(self, node)
    }
    /// Visits each `WHEN` condition and branch query, then the `ELSE` query.
    fn visit_when(&mut self, node: &'ast When)
    where
        Self: Sized,
    {
        walk_when(self, node)
    }
    fn visit_union(&mut self, node: &'ast Union)
    where
        Self: Sized,
    {
        walk_union(self, node)
    }
    fn visit_match(&mut self, node: &'ast Match)
    where
        Self: Sized,
    {
        walk_match(self, node)
    }
    fn visit_create(&mut self, node: &'ast Create)
    where
        Self: Sized,
    {
        walk_create(self, node)
    }
    fn visit_merge(&mut self, node: &'ast Merge)
    where
        Self: Sized,
    {
        walk_merge(self, node)
    }
    fn visit_merge_action(&mut self, node: &'ast MergeAction)
    where
        Self: Sized,
    {
        walk_merge_action(self, node)
    }
    fn visit_delete(&mut self, node: &'ast Delete)
    where
        Self: Sized,
    {
        walk_delete(self, node)
    }
    fn visit_set(&mut self, node: &'ast Set)
    where
        Self: Sized,
    {
        walk_set(self, node)
    }
    fn visit_set_item(&mut self, node: &'ast SetItem)
    where
        Self: Sized,
    {
        walk_set_item(self, node)
    }
    fn visit_remove(&mut self, node: &'ast Remove)
    where
        Self: Sized,
    {
        walk_remove(self, node)
    }
    fn visit_remove_item(&mut self, node: &'ast RemoveItem)
    where
        Self: Sized,
    {
        walk_remove_item(self, node)
    }
    fn visit_with(&mut self, node: &'ast With)
    where
        Self: Sized,
    {
        walk_with(self, node)
    }
    fn visit_return(&mut self, node: &'ast Return)
    where
        Self: Sized,
    {
        walk_return(self, node)
    }
    fn visit_projection_item(&mut self, node: &'ast ProjectionItem)
    where
        Self: Sized,
    {
        walk_projection_item(self, node)
    }
    fn visit_order(&mut self, node: &'ast Order)
    where
        Self: Sized,
    {
        walk_order(self, node)
    }
    fn visit_sort_item(&mut self, node: &'ast SortItem)
    where
        Self: Sized,
    {
        walk_sort_item(self, node)
    }
    fn visit_unwind(&mut self, node: &'ast Unwind)
    where
        Self: Sized,
    {
        walk_unwind(self, node)
    }
    fn visit_standalone_call(&mut self, node: &'ast StandaloneCall)
    where
        Self: Sized,
    {
        walk_standalone_call(self, node)
    }
    fn visit_in_query_call(&mut self, node: &'ast InQueryCall)
    where
        Self: Sized,
    {
        walk_in_query_call(self, node)
    }
    fn visit_procedure_invocation(&mut self, node: &'ast ProcedureInvocation)
    where
        Self: Sized,
    {
        walk_procedure_invocation(self, node)
    }
    fn visit_yield_items(&mut self, node: &'ast YieldItems)
    where
        Self: Sized,
    {
        walk_yield_items(self, node)
    }
    fn visit_yield_item(&mut self, node: &'ast YieldItem)
    where
        Self: Sized,
    {
        walk_yield_item(self, node)
    }
    fn visit_pattern(&mut self, node: &'ast Pattern)
    where
        Self: Sized,
    {
        walk_pattern(self, node)
    }
    fn visit_pattern_part(&mut self, node: &'ast PatternPart)
    where
        Self: Sized,
    {
        walk_pattern_part(self, node)
    }
    fn visit_anonymous_pattern_part(&mut self, node: &'ast AnonymousPatternPart)
    where
        Self: Sized,
    {
        walk_anonymous_pattern_part(self, node)
    }
    fn visit_pattern_element(&mut self, node: &'ast PatternElement)
    where
        Self: Sized,
    {
        walk_pattern_element(self, node)
    }
    fn visit_node_pattern(&mut self, node: &'ast NodePattern)
    where
        Self: Sized,
    {
        walk_node_pattern(self, node)
    }
    fn visit_pattern_element_chain(&mut self, node: &'ast PatternElementChain)
    where
        Self: Sized,
    {
        walk_pattern_element_chain(self, node)
    }
    fn visit_relationship_pattern(&mut self, node: &'ast RelationshipPattern)
    where
        Self: Sized,
    {
        walk_relationship_pattern(self, node)
    }
    fn visit_relationship_detail(&mut self, node: &'ast RelationshipDetail)
    where
        Self: Sized,
    {
        walk_relationship_detail(self, node)
    }
    fn visit_range_literal(&mut self, node: &'ast RangeLiteral)
    where
        Self: Sized,
    {
        walk_range_literal(self, node)
    }
    fn visit_quantifier(&mut self, node: &'ast Quantifier)
    where
        Self: Sized,
    {
        walk_quantifier(self, node)
    }
    fn visit_label_expression(&mut self, node: &'ast LabelExpression)
    where
        Self: Sized,
    {
        walk_label_expression(self, node)
    }
    fn visit_relationships_pattern(&mut self, node: &'ast RelationshipsPattern)
    where
        Self: Sized,
    {
        walk_relationships_pattern(self, node)
    }
    fn visit_expression(&mut self, node: &'ast Expression)
    where
        Self: Sized,
    {
        walk_expression(self, node)
    }
    fn visit_literal(&mut self, node: &'ast Literal)
    where
        Self: Sized,
    {
        walk_literal(self, node)
    }
    fn visit_number_literal(&mut self, node: &'ast NumberLiteral)
    where
        Self: Sized,
    {
        walk_number_literal(self, node)
    }
    fn visit_string_literal(&mut self, node: &'ast StringLiteral)
    where
        Self: Sized,
    {
        walk_string_literal(self, node)
    }
    fn visit_list_literal(&mut self, node: &'ast ListLiteral)
    where
        Self: Sized,
    {
        walk_list_literal(self, node)
    }
    fn visit_map_literal(&mut self, node: &'ast MapLiteral)
    where
        Self: Sized,
    {
        walk_map_literal(self, node)
    }
    fn visit_parameter(&mut self, node: &'ast Parameter)
    where
        Self: Sized,
    {
        walk_parameter(self, node)
    }
    fn visit_function_invocation_expr(&mut self, node: &'ast FunctionInvocation)
    where
        Self: Sized,
    {
        walk_function_invocation_expr(self, node)
    }
    fn visit_case_expression(&mut self, node: &'ast CaseExpression)
    where
        Self: Sized,
    {
        walk_case_expression(self, node)
    }
    fn visit_case_alternative(&mut self, node: &'ast CaseAlternative)
    where
        Self: Sized,
    {
        walk_case_alternative(self, node)
    }
    fn visit_list_comprehension(&mut self, node: &'ast ListComprehension)
    where
        Self: Sized,
    {
        walk_list_comprehension(self, node)
    }
    /// Visits a map comprehension; the default walks its children.
    fn visit_map_comprehension(&mut self, node: &'ast MapComprehension)
    where
        Self: Sized,
    {
        walk_map_comprehension(self, node)
    }
    fn visit_pattern_comprehension(&mut self, node: &'ast PatternComprehension)
    where
        Self: Sized,
    {
        walk_pattern_comprehension(self, node)
    }
    fn visit_filter_expression(&mut self, node: &'ast FilterExpression)
    where
        Self: Sized,
    {
        walk_filter_expression(self, node)
    }
    fn visit_reduce_expression(&mut self, node: &'ast ReduceExpression)
    where
        Self: Sized,
    {
        walk_reduce_expression(self, node)
    }
    fn visit_exists_expression(&mut self, node: &'ast ExistsExpression)
    where
        Self: Sized,
    {
        walk_exists_expression(self, node)
    }
    fn visit_count_subquery_expression(&mut self, node: &'ast CountSubqueryExpression)
    where
        Self: Sized,
    {
        walk_count_subquery_expression(self, node)
    }
    fn visit_collect_subquery_expression(&mut self, node: &'ast CollectSubqueryExpression)
    where
        Self: Sized,
    {
        walk_collect_subquery_expression(self, node)
    }
    fn visit_exists_inner(&mut self, node: &'ast ExistsInner)
    where
        Self: Sized,
    {
        walk_exists_inner(self, node)
    }
    fn visit_variable(&mut self, node: &'ast Variable)
    where
        Self: Sized,
    {
        walk_variable(self, node)
    }
    fn visit_symbolic_name(&mut self, node: &'ast SymbolicName)
    where
        Self: Sized,
    {
        walk_symbolic_name(self, node)
    }
    fn visit_properties(&mut self, node: &'ast Properties)
    where
        Self: Sized,
    {
        walk_properties(self, node)
    }
    fn visit_set_operator(&mut self, _node: &'ast SetOperator) {}
    fn visit_sort_direction(&mut self, _node: &'ast SortDirection) {}
    fn visit_relationship_direction(&mut self, _node: &'ast RelationshipDirection) {}
    fn visit_binary_operator(&mut self, _node: &'ast BinaryOperator) {}
    fn visit_unary_operator(&mut self, _node: &'ast UnaryOperator) {}
    fn visit_comparison_operator(&mut self, _node: &'ast ComparisonOperator) {}
    fn visit_rel_type_name(&mut self, node: &'ast RelTypeName)
    where
        Self: Sized,
    {
        walk_rel_type_name(self, node)
    }
    fn visit_property_key_name(&mut self, node: &'ast PropertyKeyName)
    where
        Self: Sized,
    {
        walk_property_key_name(self, node)
    }
    // New visit methods for Parsing 1.0 nodes
    fn visit_foreach(&mut self, node: &'ast Foreach)
    where
        Self: Sized,
    {
        walk_foreach(self, node)
    }
    fn visit_foreach_update(&mut self, node: &'ast ForeachUpdate)
    where
        Self: Sized,
    {
        walk_foreach_update(self, node)
    }
    fn visit_call_subquery(&mut self, node: &'ast CallSubquery)
    where
        Self: Sized,
    {
        walk_call_subquery(self, node)
    }
    fn visit_in_transactions(&mut self, node: &'ast InTransactions)
    where
        Self: Sized,
    {
        walk_in_transactions(self, node)
    }
    fn visit_on_error_behavior(&mut self, _node: &'ast OnErrorBehavior) {}
    fn visit_schema_command(&mut self, node: &'ast SchemaCommand)
    where
        Self: Sized,
    {
        walk_schema_command(self, node)
    }
    fn visit_create_index(&mut self, node: &'ast CreateIndex)
    where
        Self: Sized,
    {
        walk_create_index(self, node)
    }
    fn visit_drop_index(&mut self, node: &'ast DropIndex)
    where
        Self: Sized,
    {
        walk_drop_index(self, node)
    }
    fn visit_create_constraint(&mut self, node: &'ast CreateConstraint)
    where
        Self: Sized,
    {
        walk_create_constraint(self, node)
    }
    fn visit_drop_constraint(&mut self, node: &'ast DropConstraint)
    where
        Self: Sized,
    {
        walk_drop_constraint(self, node)
    }
    fn visit_index_kind(&mut self, _node: &'ast IndexKind) {}
    fn visit_constraint_kind(&mut self, _node: &'ast ConstraintKind) {}
    fn visit_show(&mut self, node: &'ast Show)
    where
        Self: Sized,
    {
        walk_show(self, node)
    }
    fn visit_show_kind(&mut self, node: &'ast ShowKind)
    where
        Self: Sized,
    {
        walk_show_kind(self, node)
    }
    fn visit_return_body(&mut self, node: &'ast ReturnBody)
    where
        Self: Sized,
    {
        walk_return_body(self, node)
    }
    fn visit_use(&mut self, node: &'ast Use)
    where
        Self: Sized,
    {
        walk_use(self, node)
    }
    fn visit_load_csv(&mut self, node: &'ast LoadCsv)
    where
        Self: Sized,
    {
        walk_load_csv(self, node)
    }
    fn visit_finish(&mut self, _node: &'ast Finish) {}
    fn visit_show_yield_spec(&mut self, node: &'ast ShowYieldSpec)
    where
        Self: Sized,
    {
        walk_show_yield_spec(self, node)
    }
    fn visit_show_yield_item(&mut self, node: &'ast ShowYieldItem)
    where
        Self: Sized,
    {
        walk_show_yield_item(self, node)
    }
    fn visit_map_projection(&mut self, node: &'ast MapProjection)
    where
        Self: Sized,
    {
        walk_map_projection(self, node)
    }
    fn visit_map_projection_item(&mut self, node: &'ast MapProjectionItem)
    where
        Self: Sized,
    {
        walk_map_projection_item(self, node)
    }
}

/// Mutable AST visitor trait for rewriting.
pub trait VisitMut {
    fn visit_query(&mut self, node: &mut Query)
    where
        Self: Sized,
    {
        walk_query_mut(self, node)
    }
    fn visit_single_query(&mut self, node: &mut SingleQuery)
    where
        Self: Sized,
    {
        walk_single_query_mut(self, node)
    }
    /// Visits the queries joined by `NEXT`, in order (mutable).
    fn visit_next_statement(&mut self, node: &mut NextStatement)
    where
        Self: Sized,
    {
        walk_next_statement_mut(self, node)
    }
    fn visit_regular_query(&mut self, node: &mut RegularQuery)
    where
        Self: Sized,
    {
        walk_regular_query_mut(self, node)
    }
    /// Visits a single query and its `UNION` branches (mutable).
    fn visit_union_query(&mut self, node: &mut UnionQuery)
    where
        Self: Sized,
    {
        walk_union_query_mut(self, node)
    }
    /// Visits a `DEFINE FUNCTION` or `DEFINE PROCEDURE`: its name, each
    /// parameter's name and default, the output fields, then the body
    /// (mutable).
    fn visit_local_definition(&mut self, node: &mut LocalDefinition)
    where
        Self: Sized,
    {
        walk_local_definition_mut(self, node)
    }
    /// Visits each `WHEN` condition and branch query, then the `ELSE` query
    /// (mutable).
    fn visit_when(&mut self, node: &mut When)
    where
        Self: Sized,
    {
        walk_when_mut(self, node)
    }
    fn visit_union(&mut self, node: &mut Union)
    where
        Self: Sized,
    {
        walk_union_mut(self, node)
    }
    fn visit_match(&mut self, node: &mut Match)
    where
        Self: Sized,
    {
        walk_match_mut(self, node)
    }
    fn visit_create(&mut self, node: &mut Create)
    where
        Self: Sized,
    {
        walk_create_mut(self, node)
    }
    fn visit_merge(&mut self, node: &mut Merge)
    where
        Self: Sized,
    {
        walk_merge_mut(self, node)
    }
    fn visit_merge_action(&mut self, node: &mut MergeAction)
    where
        Self: Sized,
    {
        walk_merge_action_mut(self, node)
    }
    fn visit_delete(&mut self, node: &mut Delete)
    where
        Self: Sized,
    {
        walk_delete_mut(self, node)
    }
    fn visit_set(&mut self, node: &mut Set)
    where
        Self: Sized,
    {
        walk_set_mut(self, node)
    }
    fn visit_set_item(&mut self, node: &mut SetItem)
    where
        Self: Sized,
    {
        walk_set_item_mut(self, node)
    }
    fn visit_remove(&mut self, node: &mut Remove)
    where
        Self: Sized,
    {
        walk_remove_mut(self, node)
    }
    fn visit_remove_item(&mut self, node: &mut RemoveItem)
    where
        Self: Sized,
    {
        walk_remove_item_mut(self, node)
    }
    fn visit_with(&mut self, node: &mut With)
    where
        Self: Sized,
    {
        walk_with_mut(self, node)
    }
    fn visit_return(&mut self, node: &mut Return)
    where
        Self: Sized,
    {
        walk_return_mut(self, node)
    }
    fn visit_projection_item(&mut self, node: &mut ProjectionItem)
    where
        Self: Sized,
    {
        walk_projection_item_mut(self, node)
    }
    fn visit_order(&mut self, node: &mut Order)
    where
        Self: Sized,
    {
        walk_order_mut(self, node)
    }
    fn visit_sort_item(&mut self, node: &mut SortItem)
    where
        Self: Sized,
    {
        walk_sort_item_mut(self, node)
    }
    fn visit_unwind(&mut self, node: &mut Unwind)
    where
        Self: Sized,
    {
        walk_unwind_mut(self, node)
    }
    fn visit_standalone_call(&mut self, node: &mut StandaloneCall)
    where
        Self: Sized,
    {
        walk_standalone_call_mut(self, node)
    }
    fn visit_in_query_call(&mut self, node: &mut InQueryCall)
    where
        Self: Sized,
    {
        walk_in_query_call_mut(self, node)
    }
    fn visit_procedure_invocation(&mut self, node: &mut ProcedureInvocation)
    where
        Self: Sized,
    {
        walk_procedure_invocation_mut(self, node)
    }
    fn visit_yield_items(&mut self, node: &mut YieldItems)
    where
        Self: Sized,
    {
        walk_yield_items_mut(self, node)
    }
    fn visit_yield_item(&mut self, node: &mut YieldItem)
    where
        Self: Sized,
    {
        walk_yield_item_mut(self, node)
    }
    fn visit_pattern(&mut self, node: &mut Pattern)
    where
        Self: Sized,
    {
        walk_pattern_mut(self, node)
    }
    fn visit_pattern_part(&mut self, node: &mut PatternPart)
    where
        Self: Sized,
    {
        walk_pattern_part_mut(self, node)
    }
    fn visit_anonymous_pattern_part(&mut self, node: &mut AnonymousPatternPart)
    where
        Self: Sized,
    {
        walk_anonymous_pattern_part_mut(self, node)
    }
    fn visit_pattern_element(&mut self, node: &mut PatternElement)
    where
        Self: Sized,
    {
        walk_pattern_element_mut(self, node)
    }
    fn visit_node_pattern(&mut self, node: &mut NodePattern)
    where
        Self: Sized,
    {
        walk_node_pattern_mut(self, node)
    }
    fn visit_pattern_element_chain(&mut self, node: &mut PatternElementChain)
    where
        Self: Sized,
    {
        walk_pattern_element_chain_mut(self, node)
    }
    fn visit_relationship_pattern(&mut self, node: &mut RelationshipPattern)
    where
        Self: Sized,
    {
        walk_relationship_pattern_mut(self, node)
    }
    fn visit_relationship_detail(&mut self, node: &mut RelationshipDetail)
    where
        Self: Sized,
    {
        walk_relationship_detail_mut(self, node)
    }
    fn visit_range_literal(&mut self, node: &mut RangeLiteral)
    where
        Self: Sized,
    {
        walk_range_literal_mut(self, node)
    }
    fn visit_quantifier(&mut self, node: &mut Quantifier)
    where
        Self: Sized,
    {
        walk_quantifier_mut(self, node)
    }
    fn visit_label_expression(&mut self, node: &mut LabelExpression)
    where
        Self: Sized,
    {
        walk_label_expression_mut(self, node)
    }
    fn visit_relationships_pattern(&mut self, node: &mut RelationshipsPattern)
    where
        Self: Sized,
    {
        walk_relationships_pattern_mut(self, node)
    }
    fn visit_expression(&mut self, node: &mut Expression)
    where
        Self: Sized,
    {
        walk_expression_mut(self, node)
    }
    fn visit_literal(&mut self, node: &mut Literal)
    where
        Self: Sized,
    {
        walk_literal_mut(self, node)
    }
    fn visit_number_literal(&mut self, node: &mut NumberLiteral)
    where
        Self: Sized,
    {
        walk_number_literal_mut(self, node)
    }
    fn visit_string_literal(&mut self, node: &mut StringLiteral)
    where
        Self: Sized,
    {
        walk_string_literal_mut(self, node)
    }
    fn visit_list_literal(&mut self, node: &mut ListLiteral)
    where
        Self: Sized,
    {
        walk_list_literal_mut(self, node)
    }
    fn visit_map_literal(&mut self, node: &mut MapLiteral)
    where
        Self: Sized,
    {
        walk_map_literal_mut(self, node)
    }
    fn visit_parameter(&mut self, node: &mut Parameter)
    where
        Self: Sized,
    {
        walk_parameter_mut(self, node)
    }
    fn visit_function_invocation_expr(&mut self, node: &mut FunctionInvocation)
    where
        Self: Sized,
    {
        walk_function_invocation_expr_mut(self, node)
    }
    fn visit_case_expression(&mut self, node: &mut CaseExpression)
    where
        Self: Sized,
    {
        walk_case_expression_mut(self, node)
    }
    fn visit_case_alternative(&mut self, node: &mut CaseAlternative)
    where
        Self: Sized,
    {
        walk_case_alternative_mut(self, node)
    }
    fn visit_list_comprehension(&mut self, node: &mut ListComprehension)
    where
        Self: Sized,
    {
        walk_list_comprehension_mut(self, node)
    }
    /// Visits a map comprehension; the default walks its children.
    fn visit_map_comprehension(&mut self, node: &mut MapComprehension)
    where
        Self: Sized,
    {
        walk_map_comprehension_mut(self, node)
    }
    fn visit_pattern_comprehension(&mut self, node: &mut PatternComprehension)
    where
        Self: Sized,
    {
        walk_pattern_comprehension_mut(self, node)
    }
    fn visit_filter_expression(&mut self, node: &mut FilterExpression)
    where
        Self: Sized,
    {
        walk_filter_expression_mut(self, node)
    }
    fn visit_reduce_expression(&mut self, node: &mut ReduceExpression)
    where
        Self: Sized,
    {
        walk_reduce_expression_mut(self, node)
    }
    fn visit_exists_expression(&mut self, node: &mut ExistsExpression)
    where
        Self: Sized,
    {
        walk_exists_expression_mut(self, node)
    }
    fn visit_count_subquery_expression(&mut self, node: &mut CountSubqueryExpression)
    where
        Self: Sized,
    {
        walk_count_subquery_expression_mut(self, node)
    }
    fn visit_collect_subquery_expression(&mut self, node: &mut CollectSubqueryExpression)
    where
        Self: Sized,
    {
        walk_collect_subquery_expression_mut(self, node)
    }
    fn visit_exists_inner(&mut self, node: &mut ExistsInner)
    where
        Self: Sized,
    {
        walk_exists_inner_mut(self, node)
    }
    fn visit_variable(&mut self, node: &mut Variable)
    where
        Self: Sized,
    {
        walk_variable_mut(self, node)
    }
    fn visit_symbolic_name(&mut self, node: &mut SymbolicName)
    where
        Self: Sized,
    {
        walk_symbolic_name_mut(self, node)
    }
    fn visit_properties(&mut self, node: &mut Properties)
    where
        Self: Sized,
    {
        walk_properties_mut(self, node)
    }
    fn visit_rel_type_name(&mut self, node: &mut RelTypeName)
    where
        Self: Sized,
    {
        walk_rel_type_name_mut(self, node)
    }
    fn visit_property_key_name(&mut self, node: &mut PropertyKeyName)
    where
        Self: Sized,
    {
        walk_property_key_name_mut(self, node)
    }
    // New visit mut methods for Parsing 1.0 nodes
    fn visit_foreach_mut(&mut self, node: &mut Foreach)
    where
        Self: Sized,
    {
        walk_foreach_mut(self, node)
    }
    fn visit_foreach_update_mut(&mut self, node: &mut ForeachUpdate)
    where
        Self: Sized,
    {
        walk_foreach_update_mut(self, node)
    }
    fn visit_call_subquery_mut(&mut self, node: &mut CallSubquery)
    where
        Self: Sized,
    {
        walk_call_subquery_mut(self, node)
    }
    fn visit_in_transactions_mut(&mut self, node: &mut InTransactions)
    where
        Self: Sized,
    {
        walk_in_transactions_mut(self, node)
    }
    fn visit_on_error_behavior_mut(&mut self, _node: &mut OnErrorBehavior) {}
    fn visit_schema_command_mut(&mut self, node: &mut SchemaCommand)
    where
        Self: Sized,
    {
        walk_schema_command_mut(self, node)
    }
    fn visit_create_index_mut(&mut self, node: &mut CreateIndex)
    where
        Self: Sized,
    {
        walk_create_index_mut(self, node)
    }
    fn visit_drop_index_mut(&mut self, node: &mut DropIndex)
    where
        Self: Sized,
    {
        walk_drop_index_mut(self, node)
    }
    fn visit_create_constraint_mut(&mut self, node: &mut CreateConstraint)
    where
        Self: Sized,
    {
        walk_create_constraint_mut(self, node)
    }
    fn visit_drop_constraint_mut(&mut self, node: &mut DropConstraint)
    where
        Self: Sized,
    {
        walk_drop_constraint_mut(self, node)
    }
    fn visit_show_mut(&mut self, node: &mut Show)
    where
        Self: Sized,
    {
        walk_show_mut(self, node)
    }
    fn visit_return_body_mut(&mut self, node: &mut ReturnBody)
    where
        Self: Sized,
    {
        walk_return_body_mut(self, node)
    }
    fn visit_use_mut(&mut self, node: &mut Use)
    where
        Self: Sized,
    {
        walk_use_mut(self, node)
    }
    fn visit_load_csv_mut(&mut self, node: &mut LoadCsv)
    where
        Self: Sized,
    {
        walk_load_csv_mut(self, node)
    }
    fn visit_finish_mut(&mut self, _node: &mut Finish) {}
    fn visit_show_yield_spec_mut(&mut self, node: &mut ShowYieldSpec)
    where
        Self: Sized,
    {
        walk_show_yield_spec_mut(self, node)
    }
    fn visit_show_yield_item_mut(&mut self, node: &mut ShowYieldItem)
    where
        Self: Sized,
    {
        walk_show_yield_item_mut(self, node)
    }
    fn visit_map_projection_mut(&mut self, node: &mut MapProjection)
    where
        Self: Sized,
    {
        walk_map_projection_mut(self, node)
    }
    fn visit_map_projection_item_mut(&mut self, node: &mut MapProjectionItem)
    where
        Self: Sized,
    {
        walk_map_projection_item_mut(self, node)
    }
}

// ── Free walk functions (immutable) ─────────────────────────────────

pub fn walk_query<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Query) {
    for stmt in &node.statements {
        match &stmt.body {
            QueryBody::SingleQuery(sq) => v.visit_single_query(sq),
            QueryBody::Composite(ns) => v.visit_next_statement(ns),
            QueryBody::Standalone(sc) => v.visit_standalone_call(sc),
            QueryBody::SchemaCommand(sc) => v.visit_schema_command(sc),
            QueryBody::Show(s) => v.visit_show(s),
            QueryBody::Use(u) => v.visit_use(u),
        }
    }
}

/// Visits the updating clauses before a `FINISH`, in order.
pub(crate) fn walk_updating_clauses<'ast, V: Visit<'ast>>(
    v: &mut V,
    updating: &'ast [UpdatingClause],
) {
    for uc in updating {
        match uc {
            UpdatingClause::Create(c) => v.visit_create(c),
            UpdatingClause::Merge(m) => v.visit_merge(m),
            UpdatingClause::Delete(d) => v.visit_delete(d),
            UpdatingClause::Set(s) => v.visit_set(s),
            UpdatingClause::Remove(r) => v.visit_remove(r),
            UpdatingClause::Foreach(f) => v.visit_foreach(f),
        }
    }
}

/// Visits the updating clauses before a `FINISH`, in order (mutable).
fn walk_updating_clauses_mut<V: VisitMut>(v: &mut V, updating: &mut [UpdatingClause]) {
    for uc in updating {
        match uc {
            UpdatingClause::Create(c) => v.visit_create(c),
            UpdatingClause::Merge(m) => v.visit_merge(m),
            UpdatingClause::Delete(d) => v.visit_delete(d),
            UpdatingClause::Set(s) => v.visit_set(s),
            UpdatingClause::Remove(r) => v.visit_remove(r),
            UpdatingClause::Foreach(f) => v.visit_foreach_mut(f),
        }
    }
}

pub fn walk_single_query<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast SingleQuery) {
    if let Some(use_clause) = &node.use_clause {
        v.visit_use(use_clause);
    }
    match &node.kind {
        SingleQueryKind::SinglePart(sp) => {
            for rc in &sp.reading_clauses {
                match rc {
                    ReadingClause::Match(m) => v.visit_match(m),
                    ReadingClause::Unwind(u) => v.visit_unwind(u),
                    ReadingClause::InQueryCall(i) => v.visit_in_query_call(i),
                    ReadingClause::CallSubquery(c) => v.visit_call_subquery(c),
                    ReadingClause::LoadCsv(l) => v.visit_load_csv(l),
                }
            }
            match &sp.body {
                SinglePartBody::Return(ret) => v.visit_return(ret),
                SinglePartBody::Updating {
                    updating,
                    return_clause,
                } => {
                    for uc in updating {
                        match uc {
                            UpdatingClause::Create(c) => v.visit_create(c),
                            UpdatingClause::Merge(m) => v.visit_merge(m),
                            UpdatingClause::Delete(d) => v.visit_delete(d),
                            UpdatingClause::Set(s) => v.visit_set(s),
                            UpdatingClause::Remove(r) => v.visit_remove(r),
                            UpdatingClause::Foreach(f) => v.visit_foreach(f),
                        }
                    }
                    if let Some(ret) = return_clause {
                        v.visit_return(ret);
                    }
                }
                SinglePartBody::Finish { updating, finish } => {
                    walk_updating_clauses(v, updating);
                    v.visit_finish(finish);
                }
            }
        }
        SingleQueryKind::MultiPart(mp) => {
            for part in &mp.parts {
                for rc in &part.reading_clauses {
                    match rc {
                        ReadingClause::Match(m) => v.visit_match(m),
                        ReadingClause::Unwind(u) => v.visit_unwind(u),
                        ReadingClause::InQueryCall(i) => v.visit_in_query_call(i),
                        ReadingClause::CallSubquery(c) => v.visit_call_subquery(c),
                        ReadingClause::LoadCsv(l) => v.visit_load_csv(l),
                    }
                }
                for uc in &part.updating_clauses {
                    match uc {
                        UpdatingClause::Create(c) => v.visit_create(c),
                        UpdatingClause::Merge(m) => v.visit_merge(m),
                        UpdatingClause::Delete(d) => v.visit_delete(d),
                        UpdatingClause::Set(s) => v.visit_set(s),
                        UpdatingClause::Remove(r) => v.visit_remove(r),
                        UpdatingClause::Foreach(f) => v.visit_foreach(f),
                    }
                }
                v.visit_with(&part.with);
            }
            // Visit the final_part's reading clauses and body directly
            for rc in &mp.final_part.reading_clauses {
                match rc {
                    ReadingClause::Match(m) => v.visit_match(m),
                    ReadingClause::Unwind(u) => v.visit_unwind(u),
                    ReadingClause::InQueryCall(i) => v.visit_in_query_call(i),
                    ReadingClause::CallSubquery(c) => v.visit_call_subquery(c),
                    ReadingClause::LoadCsv(l) => v.visit_load_csv(l),
                }
            }
            match &mp.final_part.body {
                SinglePartBody::Return(ret) => v.visit_return(ret),
                SinglePartBody::Updating {
                    updating,
                    return_clause,
                } => {
                    for uc in updating {
                        match uc {
                            UpdatingClause::Create(c) => v.visit_create(c),
                            UpdatingClause::Merge(m) => v.visit_merge(m),
                            UpdatingClause::Delete(d) => v.visit_delete(d),
                            UpdatingClause::Set(s) => v.visit_set(s),
                            UpdatingClause::Remove(r) => v.visit_remove(r),
                            UpdatingClause::Foreach(f) => v.visit_foreach(f),
                        }
                    }
                    if let Some(ret) = return_clause {
                        v.visit_return(ret);
                    }
                }
                SinglePartBody::Finish { updating, finish } => {
                    walk_updating_clauses(v, updating);
                    v.visit_finish(finish);
                }
            }
        }
        SingleQueryKind::Block(block) => v.visit_next_statement(block),
    }
}

/// Visits each local definition of a [`NextStatement`], then each query,
/// in order.
pub fn walk_next_statement<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast NextStatement) {
    for definition in &node.definitions {
        v.visit_local_definition(definition);
    }
    for part in &node.parts {
        v.visit_regular_query(part);
    }
}

/// Visits the name, each parameter's name and default, the output fields
/// and the body of a [`LocalDefinition`].
pub fn walk_local_definition<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast LocalDefinition) {
    for part in node.name() {
        v.visit_symbolic_name(part);
    }
    let outputs = match node {
        LocalDefinition::Procedure(p) => p.outputs.as_deref().unwrap_or_default(),
        LocalDefinition::Function(_) => &[],
    };
    for field in node.parameters().iter().chain(outputs) {
        v.visit_variable(&field.name);
        if let Some(default) = &field.default {
            v.visit_expression(default);
        }
    }
    match node {
        LocalDefinition::Function(f) => match &f.body {
            LocalFunctionBody::Expression(e) => v.visit_expression(e),
            LocalFunctionBody::Query(q) => v.visit_next_statement(q),
        },
        LocalDefinition::Procedure(p) => v.visit_next_statement(&p.body),
    }
}

/// Visits the `UNION` or `WHEN` query a [`RegularQuery`] holds.
pub fn walk_regular_query<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast RegularQuery) {
    match node {
        RegularQuery::Union(u) => v.visit_union_query(u),
        RegularQuery::When(w) => v.visit_when(w),
    }
}

/// Visits the first query of a [`UnionQuery`], then its `UNION` branches.
pub fn walk_union_query<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast UnionQuery) {
    v.visit_single_query(&node.single_query);
    for u in &node.unions {
        v.visit_union(u);
    }
}

/// Visits each condition and query of a [`When`], then its `ELSE` query.
pub fn walk_when<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast When) {
    for branch in &node.branches {
        v.visit_expression(&branch.condition);
        v.visit_single_query(&branch.query);
    }
    if let Some(else_branch) = &node.else_branch {
        v.visit_single_query(else_branch);
    }
}

pub fn walk_union<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Union) {
    v.visit_single_query(&node.single_query);
}

pub fn walk_match<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Match) {
    v.visit_pattern(&node.pattern);
    for hint in &node.hints {
        for variable in hint_variables(hint) {
            v.visit_variable(variable);
        }
    }
    if let Some(expr) = &node.where_clause {
        v.visit_expression(expr);
    }
    if let Some(search) = &node.search {
        v.visit_variable(&search.variable);
        if let SearchIndex::Parameter(parameter) = &search.index {
            v.visit_expression(parameter);
        }
        v.visit_expression(&search.query);
        for expr in [&search.analyzer, &search.where_clause, &search.skip]
            .into_iter()
            .flatten()
        {
            v.visit_expression(expr);
        }
        v.visit_expression(&search.limit);
        if let Some(score) = &search.score {
            v.visit_variable(score);
        }
    }
}

/// The variables a planner hint names.
fn hint_variables(hint: &Hint) -> Vec<&Variable> {
    match hint {
        Hint::Index { variable, .. } | Hint::Scan { variable, .. } => vec![variable],
        Hint::Join { variables } => variables.iter().collect(),
        Hint::Expand { steps } => steps
            .iter()
            .flat_map(|s| [&s.from, &s.to, &s.via])
            .flatten()
            .collect(),
    }
}

pub fn walk_create<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Create) {
    v.visit_pattern(&node.pattern);
}

pub fn walk_merge<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Merge) {
    v.visit_pattern_part(&node.pattern);
    for a in &node.actions {
        v.visit_merge_action(a);
    }
}

pub fn walk_merge_action<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast MergeAction) {
    for s in &node.set_items {
        v.visit_set_item(s);
    }
}

pub fn walk_delete<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Delete) {
    for t in &node.targets {
        v.visit_expression(t);
    }
}

pub fn walk_set<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Set) {
    for s in &node.items {
        v.visit_set_item(s);
    }
}

pub fn walk_set_item<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast SetItem) {
    match node {
        SetItem::DynamicProperty {
            property,
            key,
            value,
            operator,
        } => {
            v.visit_expression(property);
            v.visit_expression(key);
            v.visit_expression(value);
            v.visit_set_operator(operator);
        }
        SetItem::Property {
            property,
            value,
            operator,
        } => {
            v.visit_expression(property);
            v.visit_expression(value);
            v.visit_set_operator(operator);
        }
        SetItem::Variable {
            variable,
            value,
            operator,
        } => {
            v.visit_variable(variable);
            v.visit_expression(value);
            v.visit_set_operator(operator);
        }
        SetItem::Labels { variable, labels } => {
            v.visit_variable(variable);
            for l in labels {
                v.visit_label_expression(l);
            }
        }
    }
}

pub fn walk_remove<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Remove) {
    for r in &node.items {
        v.visit_remove_item(r);
    }
}

pub fn walk_remove_item<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast RemoveItem) {
    match node {
        RemoveItem::Labels { variable, labels } => {
            v.visit_variable(variable);
            for l in labels {
                v.visit_label_expression(l);
            }
        }
        RemoveItem::Property(expr) => v.visit_expression(expr),
        RemoveItem::DynamicProperty { property, key } => {
            v.visit_expression(property);
            v.visit_expression(key);
        }
    }
}

pub fn walk_with<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast With) {
    for p in &node.items {
        v.visit_projection_item(p);
    }
    if let Some(o) = &node.order {
        v.visit_order(o);
    }
    if let Some(e) = &node.skip {
        v.visit_expression(e);
    }
    if let Some(e) = &node.limit {
        v.visit_expression(e);
    }
    if let Some(e) = &node.where_clause {
        v.visit_expression(e);
    }
}

pub fn walk_return<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Return) {
    for p in &node.items {
        v.visit_projection_item(p);
    }
    if let Some(o) = &node.order {
        v.visit_order(o);
    }
    if let Some(e) = &node.skip {
        v.visit_expression(e);
    }
    if let Some(e) = &node.limit {
        v.visit_expression(e);
    }
}

pub fn walk_projection_item<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ProjectionItem) {
    v.visit_expression(&node.expression);
    if let Some(var) = &node.alias {
        v.visit_variable(var);
    }
}

pub fn walk_order<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Order) {
    for s in &node.items {
        v.visit_sort_item(s);
    }
}

pub fn walk_sort_item<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast SortItem) {
    v.visit_expression(&node.expression);
    if let Some(d) = &node.direction {
        v.visit_sort_direction(d);
    }
}

pub fn walk_unwind<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Unwind) {
    v.visit_expression(&node.expression);
    v.visit_variable(&node.variable);
}

pub fn walk_standalone_call<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast StandaloneCall) {
    v.visit_procedure_invocation(&node.call);
    if let Some(y) = &node.yield_items {
        match y {
            YieldSpec::Star { .. } => {}
            YieldSpec::Items(yi) => v.visit_yield_items(yi),
        }
    }
}

pub fn walk_in_query_call<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast InQueryCall) {
    v.visit_procedure_invocation(&node.call);
    if let Some(y) = &node.yield_items {
        v.visit_yield_items(y);
    }
}

pub fn walk_procedure_invocation<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ProcedureInvocation) {
    v.visit_function_invocation_expr(&node.name);
}

pub fn walk_yield_items<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast YieldItems) {
    for y in &node.items {
        v.visit_yield_item(y);
    }
    if let Some(e) = &node.where_clause {
        v.visit_expression(e);
    }
}

pub fn walk_yield_item<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast YieldItem) {
    v.visit_symbolic_name(&node.procedure_field);
    if let Some(var) = &node.alias {
        v.visit_variable(var);
    }
}

pub fn walk_pattern<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Pattern) {
    for p in &node.parts {
        v.visit_pattern_part(p);
    }
}

pub fn walk_pattern_part<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast PatternPart) {
    if let Some(var) = &node.variable {
        v.visit_variable(var);
    }
    v.visit_anonymous_pattern_part(&node.anonymous);
}

pub fn walk_anonymous_pattern_part<'ast, V: Visit<'ast>>(
    v: &mut V,
    node: &'ast AnonymousPatternPart,
) {
    v.visit_pattern_element(&node.element);
}

pub fn walk_pattern_element<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast PatternElement) {
    match node {
        PatternElement::Path { start, chains } => {
            v.visit_node_pattern(start);
            for c in chains {
                v.visit_pattern_element_chain(c);
            }
        }
        PatternElement::Parenthesized {
            element,
            where_clause,
        } => {
            v.visit_pattern_element(element);
            if let Some(predicate) = where_clause {
                v.visit_expression(predicate);
            }
        }
        PatternElement::Quantified {
            element,
            quantifier,
            ..
        } => {
            v.visit_pattern_element(element);
            v.visit_quantifier(quantifier);
        }
        PatternElement::Sequence(elements) => {
            for element in elements {
                v.visit_pattern_element(element);
            }
        }
    }
}

pub fn walk_node_pattern<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast NodePattern) {
    if let Some(var) = &node.variable {
        v.visit_variable(var);
    }
    for l in &node.labels {
        v.visit_label_expression(l);
    }
    if let Some(props) = &node.properties {
        v.visit_properties(props);
    }
    if let Some(predicate) = &node.where_clause {
        v.visit_expression(predicate);
    }
}

pub fn walk_pattern_element_chain<'ast, V: Visit<'ast>>(
    v: &mut V,
    node: &'ast PatternElementChain,
) {
    v.visit_relationship_pattern(&node.relationship);
    v.visit_node_pattern(&node.node);
}

pub fn walk_relationship_pattern<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast RelationshipPattern) {
    v.visit_relationship_direction(&node.direction);
    if let Some(d) = &node.detail {
        v.visit_relationship_detail(d);
    }
    if let Some(q) = &node.quantifier {
        v.visit_quantifier(q);
    }
}

pub fn walk_relationship_detail<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast RelationshipDetail) {
    if let Some(var) = &node.variable {
        v.visit_variable(var);
    }
    if let Some(t) = &node.types {
        v.visit_label_expression(t);
    }
    if let Some(r) = &node.range {
        v.visit_range_literal(r);
    }
    if let Some(props) = &node.properties {
        v.visit_properties(props);
    }
    if let Some(predicate) = &node.where_clause {
        v.visit_expression(predicate);
    }
}

pub fn walk_range_literal<'ast, V: Visit<'ast>>(_v: &mut V, _node: &'ast RangeLiteral) {}

pub fn walk_quantifier<'ast, V: Visit<'ast>>(_v: &mut V, _node: &'ast Quantifier) {}

pub fn walk_label_expression<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast LabelExpression) {
    match node {
        LabelExpression::Static(sym) => v.visit_symbolic_name(sym),
        LabelExpression::Wildcard { .. } => {}
        LabelExpression::Dynamic { expression, .. } => v.visit_expression(expression),
        LabelExpression::Or { lhs, rhs, .. } | LabelExpression::And { lhs, rhs, .. } => {
            v.visit_label_expression(lhs);
            v.visit_label_expression(rhs);
        }
        LabelExpression::Not { inner, .. } | LabelExpression::Group { inner, .. } => {
            v.visit_label_expression(inner);
        }
    }
}

pub fn walk_relationships_pattern<'ast, V: Visit<'ast>>(
    v: &mut V,
    node: &'ast RelationshipsPattern,
) {
    v.visit_node_pattern(&node.start);
    for c in &node.chains {
        v.visit_pattern_element_chain(c);
    }
}

pub fn walk_expression<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Expression) {
    match node {
        Expression::Literal(l) => v.visit_literal(l),
        Expression::Variable(var) => v.visit_variable(var),
        Expression::Parameter(p) => v.visit_parameter(p),
        Expression::PropertyLookup { base, property, .. } => {
            v.visit_expression(base);
            v.visit_property_key_name(property);
        }
        Expression::NodeLabels { base, labels, .. } => {
            v.visit_expression(base);
            for l in labels {
                v.visit_label_expression(l);
            }
        }
        Expression::BinaryOp { op, lhs, rhs, .. } => {
            v.visit_binary_operator(op);
            v.visit_expression(lhs);
            v.visit_expression(rhs);
        }
        Expression::UnaryOp { op, operand, .. } => {
            v.visit_unary_operator(op);
            v.visit_expression(operand);
        }
        Expression::Comparison { lhs, operators, .. } => {
            v.visit_expression(lhs);
            for (op, rhs) in operators {
                v.visit_comparison_operator(op);
                v.visit_expression(rhs);
            }
        }
        Expression::ListIndex { list, index, .. } => {
            v.visit_expression(list);
            v.visit_expression(index);
        }
        Expression::ListSlice {
            list, start, end, ..
        } => {
            v.visit_expression(list);
            if let Some(s) = start {
                v.visit_expression(s);
            }
            if let Some(e) = end {
                v.visit_expression(e);
            }
        }
        Expression::In { lhs, rhs, .. } => {
            v.visit_expression(lhs);
            v.visit_expression(rhs);
        }
        Expression::IsNull { operand, .. }
        | Expression::IsNormalized { operand, .. }
        | Expression::IsTyped { operand, .. } => {
            v.visit_expression(operand);
        }
        Expression::FunctionCall(func) => v.visit_function_invocation_expr(func),
        Expression::Trim {
            character, source, ..
        } => {
            if let Some(c) = character {
                v.visit_expression(c);
            }
            v.visit_expression(source);
        }
        Expression::Normalize { source, .. } => v.visit_expression(source),
        Expression::CountStar { .. } | Expression::CaseOperand { .. } => {}
        Expression::Case(case) => v.visit_case_expression(case),
        Expression::ListComprehension(lc) => v.visit_list_comprehension(lc),
        Expression::MapComprehension(mc) => v.visit_map_comprehension(mc),
        Expression::PatternComprehension(pc) => v.visit_pattern_comprehension(pc),
        Expression::All(fe)
        | Expression::Any(fe)
        | Expression::None(fe)
        | Expression::Single(fe) => v.visit_filter_expression(fe),
        Expression::Reduce(r) => v.visit_reduce_expression(r),
        Expression::Parenthesized {
            expression: inner, ..
        } => v.visit_expression(inner),
        Expression::Pattern(rp) => v.visit_relationships_pattern(rp),
        Expression::Exists(exists) => v.visit_exists_expression(exists),
        Expression::CountSubquery(count) => v.visit_count_subquery_expression(count),
        Expression::CollectSubquery(collect) => v.visit_collect_subquery_expression(collect),
        Expression::MapProjection(mp) => v.visit_map_projection(mp),
        Expression::InterpolatedString(s) => {
            for part in &s.parts {
                if let InterpolatedPart::Expression(e) = part {
                    v.visit_expression(e);
                }
            }
        }
    }
}

pub fn walk_literal<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Literal) {
    match node {
        Literal::Number { value: n, .. } => v.visit_number_literal(n),
        Literal::String(s) => v.visit_string_literal(s),
        Literal::Boolean { .. } => {}
        Literal::Null { .. } => {}
        Literal::List(l) => v.visit_list_literal(l),
        Literal::Map(m) => v.visit_map_literal(m),
    }
}

pub fn walk_number_literal<'ast, V: Visit<'ast>>(_v: &mut V, _node: &'ast NumberLiteral) {}

pub fn walk_string_literal<'ast, V: Visit<'ast>>(_v: &mut V, node: &'ast StringLiteral) {
    let _ = node.value.as_str();
}

pub fn walk_list_literal<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ListLiteral) {
    for e in &node.elements {
        v.visit_expression(e);
    }
}

pub fn walk_map_literal<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast MapLiteral) {
    for (key, val) in &node.entries {
        v.visit_property_key_name(key);
        v.visit_expression(val);
    }
}

pub fn walk_parameter<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Parameter) {
    v.visit_symbolic_name(&node.name);
}

pub fn walk_function_invocation_expr<'ast, V: Visit<'ast>>(
    v: &mut V,
    node: &'ast FunctionInvocation,
) {
    for n in &node.name {
        v.visit_symbolic_name(n);
    }
    for a in &node.arguments {
        v.visit_expression(a);
    }
}

pub fn walk_case_expression<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast CaseExpression) {
    if let Some(s) = &node.scrutinee {
        v.visit_expression(s);
    }
    for a in &node.alternatives {
        v.visit_case_alternative(a);
    }
    if let Some(d) = &node.default {
        v.visit_expression(d);
    }
}

pub fn walk_case_alternative<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast CaseAlternative) {
    v.visit_expression(&node.when);
    v.visit_expression(&node.then);
}

pub fn walk_list_comprehension<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ListComprehension) {
    v.visit_variable(&node.variable);
    v.visit_expression(&node.collection);
    if let Some(f) = &node.filter {
        v.visit_expression(f);
    }
    if let Some(m) = &node.map {
        v.visit_expression(m);
    }
}

/// Walks the children of a map comprehension in source order.
pub fn walk_map_comprehension<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast MapComprehension) {
    if let Some(k) = &node.key_variable {
        v.visit_variable(k);
    }
    v.visit_variable(&node.variable);
    v.visit_expression(&node.source);
    if let Some(f) = &node.filter {
        v.visit_expression(f);
    }
    v.visit_expression(&node.key);
    v.visit_expression(&node.value);
}

pub fn walk_pattern_comprehension<'ast, V: Visit<'ast>>(
    v: &mut V,
    node: &'ast PatternComprehension,
) {
    if let Some(var) = &node.variable {
        v.visit_variable(var);
    }
    v.visit_relationships_pattern(&node.pattern);
    if let Some(w) = &node.where_clause {
        v.visit_expression(w);
    }
    v.visit_expression(&node.map);
}

pub fn walk_filter_expression<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast FilterExpression) {
    v.visit_variable(&node.variable);
    v.visit_expression(&node.collection);
    if let Some(p) = &node.predicate {
        v.visit_expression(p);
    }
}

pub fn walk_reduce_expression<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ReduceExpression) {
    v.visit_variable(&node.accumulator);
    v.visit_expression(&node.init);
    v.visit_variable(&node.variable);
    v.visit_expression(&node.list);
    v.visit_expression(&node.expression);
    if let Some(predicate) = &node.predicate {
        v.visit_expression(predicate);
    }
}

pub fn walk_exists_expression<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ExistsExpression) {
    v.visit_exists_inner(&node.inner);
}

pub fn walk_count_subquery_expression<'ast, V: Visit<'ast>>(
    v: &mut V,
    node: &'ast CountSubqueryExpression,
) {
    v.visit_exists_inner(&node.inner);
}

pub fn walk_collect_subquery_expression<'ast, V: Visit<'ast>>(
    v: &mut V,
    node: &'ast CollectSubqueryExpression,
) {
    v.visit_next_statement(&node.query);
}

pub fn walk_exists_inner<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ExistsInner) {
    match node {
        ExistsInner::Pattern(p, where_clause) => {
            v.visit_pattern(p);
            if let Some(w) = where_clause {
                v.visit_expression(w);
            }
        }
        ExistsInner::Query(q) => v.visit_next_statement(q),
    }
}

pub fn walk_variable<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Variable) {
    v.visit_symbolic_name(&node.name);
}

pub fn walk_symbolic_name<'ast, V: Visit<'ast>>(_v: &mut V, _node: &'ast SymbolicName) {}

pub fn walk_properties<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Properties) {
    match node {
        Properties::Map(m) => v.visit_map_literal(m),
        Properties::Parameter(p) => v.visit_parameter(p),
    }
}

pub fn walk_rel_type_name<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast RelTypeName) {
    v.visit_symbolic_name(&node.name);
}

pub fn walk_property_key_name<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast PropertyKeyName) {
    v.visit_symbolic_name(&node.name);
}

// ── Free walk functions (mutable) ────────────────────────────────────

pub fn walk_query_mut<V: VisitMut>(v: &mut V, node: &mut Query) {
    for stmt in &mut node.statements {
        match &mut stmt.body {
            QueryBody::SingleQuery(sq) => v.visit_single_query(sq),
            QueryBody::Composite(ns) => v.visit_next_statement(ns),
            QueryBody::Standalone(sc) => v.visit_standalone_call(sc),
            QueryBody::SchemaCommand(sc) => v.visit_schema_command_mut(sc),
            QueryBody::Show(s) => v.visit_show_mut(s),
            QueryBody::Use(u) => v.visit_use_mut(u),
        }
    }
}

pub fn walk_single_query_mut<V: VisitMut>(v: &mut V, node: &mut SingleQuery) {
    if let Some(use_clause) = &mut node.use_clause {
        v.visit_use_mut(use_clause);
    }
    match &mut node.kind {
        SingleQueryKind::SinglePart(sp) => {
            for rc in &mut sp.reading_clauses {
                match rc {
                    ReadingClause::Match(m) => v.visit_match(m),
                    ReadingClause::Unwind(u) => v.visit_unwind(u),
                    ReadingClause::InQueryCall(i) => v.visit_in_query_call(i),
                    ReadingClause::CallSubquery(c) => v.visit_call_subquery_mut(c),
                    ReadingClause::LoadCsv(l) => v.visit_load_csv_mut(l),
                }
            }
            match &mut sp.body {
                SinglePartBody::Return(ret) => v.visit_return(ret),
                SinglePartBody::Updating {
                    updating,
                    return_clause,
                } => {
                    for uc in updating {
                        match uc {
                            UpdatingClause::Create(c) => v.visit_create(c),
                            UpdatingClause::Merge(m) => v.visit_merge(m),
                            UpdatingClause::Delete(d) => v.visit_delete(d),
                            UpdatingClause::Set(s) => v.visit_set(s),
                            UpdatingClause::Remove(r) => v.visit_remove(r),
                            UpdatingClause::Foreach(f) => v.visit_foreach_mut(f),
                        }
                    }
                    if let Some(ret) = return_clause {
                        v.visit_return(ret);
                    }
                }
                SinglePartBody::Finish { updating, finish } => {
                    walk_updating_clauses_mut(v, updating);
                    v.visit_finish_mut(finish);
                }
            }
        }
        SingleQueryKind::MultiPart(mp) => {
            for part in &mut mp.parts {
                for rc in &mut part.reading_clauses {
                    match rc {
                        ReadingClause::Match(m) => v.visit_match(m),
                        ReadingClause::Unwind(u) => v.visit_unwind(u),
                        ReadingClause::InQueryCall(i) => v.visit_in_query_call(i),
                        ReadingClause::CallSubquery(c) => v.visit_call_subquery_mut(c),
                        ReadingClause::LoadCsv(l) => v.visit_load_csv_mut(l),
                    }
                }
                for uc in &mut part.updating_clauses {
                    match uc {
                        UpdatingClause::Create(c) => v.visit_create(c),
                        UpdatingClause::Merge(m) => v.visit_merge(m),
                        UpdatingClause::Delete(d) => v.visit_delete(d),
                        UpdatingClause::Set(s) => v.visit_set(s),
                        UpdatingClause::Remove(r) => v.visit_remove(r),
                        UpdatingClause::Foreach(f) => v.visit_foreach_mut(f),
                    }
                }
                v.visit_with(&mut part.with);
            }
            let mut final_sp = SingleQuery {
                use_clause: None,
                kind: SingleQueryKind::SinglePart(mp.final_part.clone()),
            };
            v.visit_single_query(&mut final_sp);
            // The visitor changed the copy; keep its changes.
            if let SingleQueryKind::SinglePart(final_part) = final_sp.kind {
                mp.final_part = final_part;
            }
        }
        SingleQueryKind::Block(block) => v.visit_next_statement(block),
    }
}

/// Visits each local definition of a [`NextStatement`], then each query,
/// in order (mutable).
pub fn walk_next_statement_mut<V: VisitMut>(v: &mut V, node: &mut NextStatement) {
    for definition in &mut node.definitions {
        v.visit_local_definition(definition);
    }
    for part in &mut node.parts {
        v.visit_regular_query(part);
    }
}

/// Visits the name, each parameter's name and default, the output fields
/// and the body of a [`LocalDefinition`] (mutable).
pub fn walk_local_definition_mut<V: VisitMut>(v: &mut V, node: &mut LocalDefinition) {
    let (name, parameters, outputs) = match node {
        LocalDefinition::Function(f) => (&mut f.name, &mut f.parameters, None),
        LocalDefinition::Procedure(p) => (&mut p.name, &mut p.parameters, p.outputs.as_mut()),
    };
    for part in name {
        v.visit_symbolic_name(part);
    }
    for field in parameters.iter_mut().chain(outputs.into_iter().flatten()) {
        v.visit_variable(&mut field.name);
        if let Some(default) = &mut field.default {
            v.visit_expression(default);
        }
    }
    match node {
        LocalDefinition::Function(f) => match &mut f.body {
            LocalFunctionBody::Expression(e) => v.visit_expression(e),
            LocalFunctionBody::Query(q) => v.visit_next_statement(q),
        },
        LocalDefinition::Procedure(p) => v.visit_next_statement(&mut p.body),
    }
}

/// Visits the `UNION` or `WHEN` query a [`RegularQuery`] holds (mutable).
pub fn walk_regular_query_mut<V: VisitMut>(v: &mut V, node: &mut RegularQuery) {
    match node {
        RegularQuery::Union(u) => v.visit_union_query(u),
        RegularQuery::When(w) => v.visit_when(w),
    }
}

/// Visits the first query of a [`UnionQuery`], then its `UNION` branches
/// (mutable).
pub fn walk_union_query_mut<V: VisitMut>(v: &mut V, node: &mut UnionQuery) {
    v.visit_single_query(&mut node.single_query);
    for u in &mut node.unions {
        v.visit_union(u);
    }
}

/// Visits each condition and query of a [`When`], then its `ELSE` query
/// (mutable).
pub fn walk_when_mut<V: VisitMut>(v: &mut V, node: &mut When) {
    for branch in &mut node.branches {
        v.visit_expression(&mut branch.condition);
        v.visit_single_query(&mut branch.query);
    }
    if let Some(else_branch) = &mut node.else_branch {
        v.visit_single_query(else_branch);
    }
}

pub fn walk_union_mut<V: VisitMut>(v: &mut V, node: &mut Union) {
    v.visit_single_query(&mut node.single_query);
}

pub fn walk_match_mut<V: VisitMut>(v: &mut V, node: &mut Match) {
    v.visit_pattern(&mut node.pattern);
    for hint in &mut node.hints {
        match hint {
            Hint::Index { variable, .. } | Hint::Scan { variable, .. } => {
                v.visit_variable(variable)
            }
            Hint::Join { variables } => variables.iter_mut().for_each(|var| v.visit_variable(var)),
            Hint::Expand { steps } => {
                for step in steps {
                    for var in [&mut step.from, &mut step.to, &mut step.via]
                        .into_iter()
                        .flatten()
                    {
                        v.visit_variable(var);
                    }
                }
            }
        }
    }
    if let Some(expr) = &mut node.where_clause {
        v.visit_expression(expr);
    }
    if let Some(search) = &mut node.search {
        v.visit_variable(&mut search.variable);
        if let SearchIndex::Parameter(parameter) = &mut search.index {
            v.visit_expression(parameter);
        }
        v.visit_expression(&mut search.query);
        for expr in [
            &mut search.analyzer,
            &mut search.where_clause,
            &mut search.skip,
        ]
        .into_iter()
        .flatten()
        {
            v.visit_expression(expr);
        }
        v.visit_expression(&mut search.limit);
        if let Some(score) = &mut search.score {
            v.visit_variable(score);
        }
    }
}

pub fn walk_create_mut<V: VisitMut>(v: &mut V, node: &mut Create) {
    v.visit_pattern(&mut node.pattern);
}

pub fn walk_merge_mut<V: VisitMut>(v: &mut V, node: &mut Merge) {
    v.visit_pattern_part(&mut node.pattern);
    for a in &mut node.actions {
        v.visit_merge_action(a);
    }
}

pub fn walk_merge_action_mut<V: VisitMut>(v: &mut V, node: &mut MergeAction) {
    for s in &mut node.set_items {
        v.visit_set_item(s);
    }
}

pub fn walk_delete_mut<V: VisitMut>(v: &mut V, node: &mut Delete) {
    for t in &mut node.targets {
        v.visit_expression(t);
    }
}

pub fn walk_set_mut<V: VisitMut>(v: &mut V, node: &mut Set) {
    for s in &mut node.items {
        v.visit_set_item(s);
    }
}

pub fn walk_set_item_mut<V: VisitMut>(v: &mut V, node: &mut SetItem) {
    match node {
        SetItem::DynamicProperty {
            property,
            key,
            value,
            ..
        } => {
            v.visit_expression(property);
            v.visit_expression(key);
            v.visit_expression(value);
        }
        SetItem::Property {
            property, value, ..
        } => {
            v.visit_expression(property);
            v.visit_expression(value);
        }
        SetItem::Variable {
            variable, value, ..
        } => {
            v.visit_variable(variable);
            v.visit_expression(value);
        }
        SetItem::Labels { variable, labels } => {
            v.visit_variable(variable);
            for l in labels {
                v.visit_label_expression(l);
            }
        }
    }
}

pub fn walk_remove_mut<V: VisitMut>(v: &mut V, node: &mut Remove) {
    for r in &mut node.items {
        v.visit_remove_item(r);
    }
}

pub fn walk_remove_item_mut<V: VisitMut>(v: &mut V, node: &mut RemoveItem) {
    match node {
        RemoveItem::Labels { variable, labels } => {
            v.visit_variable(variable);
            for l in labels {
                v.visit_label_expression(l);
            }
        }
        RemoveItem::Property(expr) => v.visit_expression(expr),
        RemoveItem::DynamicProperty { property, key } => {
            v.visit_expression(property);
            v.visit_expression(key);
        }
    }
}

pub fn walk_with_mut<V: VisitMut>(v: &mut V, node: &mut With) {
    for p in &mut node.items {
        v.visit_projection_item(p);
    }
    if let Some(o) = &mut node.order {
        v.visit_order(o);
    }
    if let Some(e) = &mut node.skip {
        v.visit_expression(e);
    }
    if let Some(e) = &mut node.limit {
        v.visit_expression(e);
    }
    if let Some(e) = &mut node.where_clause {
        v.visit_expression(e);
    }
}

pub fn walk_return_mut<V: VisitMut>(v: &mut V, node: &mut Return) {
    for p in &mut node.items {
        v.visit_projection_item(p);
    }
    if let Some(o) = &mut node.order {
        v.visit_order(o);
    }
    if let Some(e) = &mut node.skip {
        v.visit_expression(e);
    }
    if let Some(e) = &mut node.limit {
        v.visit_expression(e);
    }
}

pub fn walk_projection_item_mut<V: VisitMut>(v: &mut V, node: &mut ProjectionItem) {
    v.visit_expression(&mut node.expression);
    if let Some(var) = &mut node.alias {
        v.visit_variable(var);
    }
}

pub fn walk_order_mut<V: VisitMut>(v: &mut V, node: &mut Order) {
    for s in &mut node.items {
        v.visit_sort_item(s);
    }
}

pub fn walk_sort_item_mut<V: VisitMut>(v: &mut V, node: &mut SortItem) {
    v.visit_expression(&mut node.expression);
}

pub fn walk_unwind_mut<V: VisitMut>(v: &mut V, node: &mut Unwind) {
    v.visit_expression(&mut node.expression);
    v.visit_variable(&mut node.variable);
}

pub fn walk_standalone_call_mut<V: VisitMut>(v: &mut V, node: &mut StandaloneCall) {
    v.visit_procedure_invocation(&mut node.call);
    if let Some(y) = &mut node.yield_items {
        match y {
            YieldSpec::Star { .. } => {}
            YieldSpec::Items(yi) => v.visit_yield_items(yi),
        }
    }
}

pub fn walk_in_query_call_mut<V: VisitMut>(v: &mut V, node: &mut InQueryCall) {
    v.visit_procedure_invocation(&mut node.call);
    if let Some(y) = &mut node.yield_items {
        v.visit_yield_items(y);
    }
}

pub fn walk_procedure_invocation_mut<V: VisitMut>(v: &mut V, node: &mut ProcedureInvocation) {
    v.visit_function_invocation_expr(&mut node.name);
}

pub fn walk_yield_items_mut<V: VisitMut>(v: &mut V, node: &mut YieldItems) {
    for y in &mut node.items {
        v.visit_yield_item(y);
    }
    if let Some(e) = &mut node.where_clause {
        v.visit_expression(e);
    }
}

pub fn walk_yield_item_mut<V: VisitMut>(v: &mut V, node: &mut YieldItem) {
    v.visit_symbolic_name(&mut node.procedure_field);
    if let Some(var) = &mut node.alias {
        v.visit_variable(var);
    }
}

pub fn walk_pattern_mut<V: VisitMut>(v: &mut V, node: &mut Pattern) {
    for p in &mut node.parts {
        v.visit_pattern_part(p);
    }
}

pub fn walk_pattern_part_mut<V: VisitMut>(v: &mut V, node: &mut PatternPart) {
    if let Some(var) = &mut node.variable {
        v.visit_variable(var);
    }
    v.visit_anonymous_pattern_part(&mut node.anonymous);
}

pub fn walk_anonymous_pattern_part_mut<V: VisitMut>(v: &mut V, node: &mut AnonymousPatternPart) {
    v.visit_pattern_element(&mut node.element);
}

pub fn walk_pattern_element_mut<V: VisitMut>(v: &mut V, node: &mut PatternElement) {
    match node {
        PatternElement::Path { start, chains } => {
            v.visit_node_pattern(start);
            for c in chains {
                v.visit_pattern_element_chain(c);
            }
        }
        PatternElement::Parenthesized {
            element,
            where_clause,
        } => {
            v.visit_pattern_element(element);
            if let Some(predicate) = where_clause {
                v.visit_expression(predicate);
            }
        }
        PatternElement::Quantified {
            element,
            quantifier,
            ..
        } => {
            v.visit_pattern_element(element);
            v.visit_quantifier(quantifier);
        }
        PatternElement::Sequence(elements) => {
            for element in elements {
                v.visit_pattern_element(element);
            }
        }
    }
}

pub fn walk_node_pattern_mut<V: VisitMut>(v: &mut V, node: &mut NodePattern) {
    if let Some(var) = &mut node.variable {
        v.visit_variable(var);
    }
    for l in &mut node.labels {
        v.visit_label_expression(l);
    }
    if let Some(props) = &mut node.properties {
        v.visit_properties(props);
    }
    if let Some(predicate) = &mut node.where_clause {
        v.visit_expression(predicate);
    }
}

pub fn walk_pattern_element_chain_mut<V: VisitMut>(v: &mut V, node: &mut PatternElementChain) {
    v.visit_relationship_pattern(&mut node.relationship);
    v.visit_node_pattern(&mut node.node);
}

pub fn walk_relationship_pattern_mut<V: VisitMut>(v: &mut V, node: &mut RelationshipPattern) {
    if let Some(d) = &mut node.detail {
        v.visit_relationship_detail(d);
    }
    if let Some(q) = &mut node.quantifier {
        v.visit_quantifier(q);
    }
}

pub fn walk_relationship_detail_mut<V: VisitMut>(v: &mut V, node: &mut RelationshipDetail) {
    if let Some(var) = &mut node.variable {
        v.visit_variable(var);
    }
    if let Some(t) = &mut node.types {
        v.visit_label_expression(t);
    }
    if let Some(r) = &mut node.range {
        v.visit_range_literal(r);
    }
    if let Some(props) = &mut node.properties {
        v.visit_properties(props);
    }
    if let Some(predicate) = &mut node.where_clause {
        v.visit_expression(predicate);
    }
}

pub fn walk_range_literal_mut<V: VisitMut>(_v: &mut V, _node: &mut RangeLiteral) {}

pub fn walk_quantifier_mut<V: VisitMut>(_v: &mut V, _node: &mut Quantifier) {}

pub fn walk_label_expression_mut<V: VisitMut>(v: &mut V, node: &mut LabelExpression) {
    match node {
        LabelExpression::Static(sym) => v.visit_symbolic_name(sym),
        LabelExpression::Wildcard { .. } => {}
        LabelExpression::Dynamic { expression, .. } => v.visit_expression(expression),
        LabelExpression::Or { lhs, rhs, .. } | LabelExpression::And { lhs, rhs, .. } => {
            v.visit_label_expression(lhs);
            v.visit_label_expression(rhs);
        }
        LabelExpression::Not { inner, .. } | LabelExpression::Group { inner, .. } => {
            v.visit_label_expression(inner);
        }
    }
}

pub fn walk_relationships_pattern_mut<V: VisitMut>(v: &mut V, node: &mut RelationshipsPattern) {
    v.visit_node_pattern(&mut node.start);
    for c in &mut node.chains {
        v.visit_pattern_element_chain(c);
    }
}

pub fn walk_expression_mut<V: VisitMut>(v: &mut V, node: &mut Expression) {
    match node {
        Expression::Literal(l) => v.visit_literal(l),
        Expression::Variable(var) => v.visit_variable(var),
        Expression::Parameter(p) => v.visit_parameter(p),
        Expression::PropertyLookup { base, property, .. } => {
            v.visit_expression(base);
            v.visit_property_key_name(property);
        }
        Expression::NodeLabels { base, labels, .. } => {
            v.visit_expression(base);
            for l in labels {
                v.visit_label_expression(l);
            }
        }
        Expression::BinaryOp { lhs, rhs, .. } => {
            v.visit_expression(lhs);
            v.visit_expression(rhs);
        }
        Expression::UnaryOp { operand, .. } => {
            v.visit_expression(operand);
        }
        Expression::Comparison { lhs, operators, .. } => {
            v.visit_expression(lhs);
            for (_, rhs) in operators {
                v.visit_expression(rhs);
            }
        }
        Expression::ListIndex { list, index, .. } => {
            v.visit_expression(list);
            v.visit_expression(index);
        }
        Expression::ListSlice {
            list, start, end, ..
        } => {
            v.visit_expression(list);
            if let Some(s) = start {
                v.visit_expression(s);
            }
            if let Some(e) = end {
                v.visit_expression(e);
            }
        }
        Expression::In { lhs, rhs, .. } => {
            v.visit_expression(lhs);
            v.visit_expression(rhs);
        }
        Expression::IsNull { operand, .. }
        | Expression::IsNormalized { operand, .. }
        | Expression::IsTyped { operand, .. } => {
            v.visit_expression(operand);
        }
        Expression::FunctionCall(func) => v.visit_function_invocation_expr(func),
        Expression::Trim {
            character, source, ..
        } => {
            if let Some(c) = character {
                v.visit_expression(c);
            }
            v.visit_expression(source);
        }
        Expression::Normalize { source, .. } => v.visit_expression(source),
        Expression::CountStar { .. } | Expression::CaseOperand { .. } => {}
        Expression::Case(case) => v.visit_case_expression(case),
        Expression::ListComprehension(lc) => v.visit_list_comprehension(lc),
        Expression::MapComprehension(mc) => v.visit_map_comprehension(mc),
        Expression::PatternComprehension(pc) => v.visit_pattern_comprehension(pc),
        Expression::All(fe)
        | Expression::Any(fe)
        | Expression::None(fe)
        | Expression::Single(fe) => v.visit_filter_expression(fe),
        Expression::Reduce(r) => v.visit_reduce_expression(r),
        Expression::Parenthesized {
            expression: inner, ..
        } => v.visit_expression(inner),
        Expression::Pattern(rp) => v.visit_relationships_pattern(rp),
        Expression::Exists(exists) => v.visit_exists_expression(exists),
        Expression::CountSubquery(count) => v.visit_count_subquery_expression(count),
        Expression::CollectSubquery(collect) => v.visit_collect_subquery_expression(collect),
        Expression::MapProjection(mp) => v.visit_map_projection_mut(mp),
        Expression::InterpolatedString(s) => {
            for part in &mut s.parts {
                if let InterpolatedPart::Expression(e) = part {
                    v.visit_expression(e);
                }
            }
        }
    }
}

pub fn walk_literal_mut<V: VisitMut>(v: &mut V, node: &mut Literal) {
    match node {
        Literal::Number { value: n, .. } => v.visit_number_literal(n),
        Literal::String(s) => v.visit_string_literal(s),
        Literal::Boolean { .. } => {}
        Literal::Null { .. } => {}
        Literal::List(l) => v.visit_list_literal(l),
        Literal::Map(m) => v.visit_map_literal(m),
    }
}

pub fn walk_number_literal_mut<V: VisitMut>(_v: &mut V, _node: &mut NumberLiteral) {}

pub fn walk_string_literal_mut<V: VisitMut>(_v: &mut V, _node: &mut StringLiteral) {}

pub fn walk_list_literal_mut<V: VisitMut>(v: &mut V, node: &mut ListLiteral) {
    for e in &mut node.elements {
        v.visit_expression(e);
    }
}

pub fn walk_map_literal_mut<V: VisitMut>(v: &mut V, node: &mut MapLiteral) {
    for (key, val) in &mut node.entries {
        v.visit_property_key_name(key);
        v.visit_expression(val);
    }
}

pub fn walk_parameter_mut<V: VisitMut>(v: &mut V, node: &mut Parameter) {
    v.visit_symbolic_name(&mut node.name);
}

pub fn walk_function_invocation_expr_mut<V: VisitMut>(v: &mut V, node: &mut FunctionInvocation) {
    for n in &mut node.name {
        v.visit_symbolic_name(n);
    }
    for a in &mut node.arguments {
        v.visit_expression(a);
    }
}

pub fn walk_case_expression_mut<V: VisitMut>(v: &mut V, node: &mut CaseExpression) {
    if let Some(s) = &mut node.scrutinee {
        v.visit_expression(s);
    }
    for a in &mut node.alternatives {
        v.visit_case_alternative(a);
    }
    if let Some(d) = &mut node.default {
        v.visit_expression(d);
    }
}

pub fn walk_case_alternative_mut<V: VisitMut>(v: &mut V, node: &mut CaseAlternative) {
    v.visit_expression(&mut node.when);
    v.visit_expression(&mut node.then);
}

pub fn walk_list_comprehension_mut<V: VisitMut>(v: &mut V, node: &mut ListComprehension) {
    v.visit_variable(&mut node.variable);
    v.visit_expression(&mut node.collection);
    if let Some(f) = &mut node.filter {
        v.visit_expression(f);
    }
    if let Some(m) = &mut node.map {
        v.visit_expression(m);
    }
}

/// Walks the children of a map comprehension in source order.
pub fn walk_map_comprehension_mut<V: VisitMut>(v: &mut V, node: &mut MapComprehension) {
    if let Some(k) = &mut node.key_variable {
        v.visit_variable(k);
    }
    v.visit_variable(&mut node.variable);
    v.visit_expression(&mut node.source);
    if let Some(f) = &mut node.filter {
        v.visit_expression(f);
    }
    v.visit_expression(&mut node.key);
    v.visit_expression(&mut node.value);
}

pub fn walk_pattern_comprehension_mut<V: VisitMut>(v: &mut V, node: &mut PatternComprehension) {
    if let Some(var) = &mut node.variable {
        v.visit_variable(var);
    }
    v.visit_relationships_pattern(&mut node.pattern);
    if let Some(w) = &mut node.where_clause {
        v.visit_expression(w);
    }
    v.visit_expression(&mut node.map);
}

pub fn walk_filter_expression_mut<V: VisitMut>(v: &mut V, node: &mut FilterExpression) {
    v.visit_variable(&mut node.variable);
    v.visit_expression(&mut node.collection);
    if let Some(p) = &mut node.predicate {
        v.visit_expression(p);
    }
}

pub fn walk_reduce_expression_mut<V: VisitMut>(v: &mut V, node: &mut ReduceExpression) {
    v.visit_variable(&mut node.accumulator);
    v.visit_expression(&mut node.init);
    v.visit_variable(&mut node.variable);
    v.visit_expression(&mut node.list);
    v.visit_expression(&mut node.expression);
    if let Some(predicate) = &mut node.predicate {
        v.visit_expression(predicate);
    }
}

pub fn walk_exists_expression_mut<V: VisitMut>(v: &mut V, node: &mut ExistsExpression) {
    v.visit_exists_inner(&mut node.inner);
}

pub fn walk_count_subquery_expression_mut<V: VisitMut>(
    v: &mut V,
    node: &mut CountSubqueryExpression,
) {
    v.visit_exists_inner(&mut node.inner);
}

pub fn walk_collect_subquery_expression_mut<V: VisitMut>(
    v: &mut V,
    node: &mut CollectSubqueryExpression,
) {
    v.visit_next_statement(&mut node.query);
}

pub fn walk_exists_inner_mut<V: VisitMut>(v: &mut V, node: &mut ExistsInner) {
    match node {
        ExistsInner::Pattern(p, where_clause) => {
            v.visit_pattern(p);
            if let Some(w) = where_clause {
                v.visit_expression(w);
            }
        }
        ExistsInner::Query(q) => v.visit_next_statement(q),
    }
}

pub fn walk_variable_mut<V: VisitMut>(v: &mut V, node: &mut Variable) {
    v.visit_symbolic_name(&mut node.name);
}

pub fn walk_symbolic_name_mut<V: VisitMut>(_v: &mut V, _node: &mut SymbolicName) {}

pub fn walk_properties_mut<V: VisitMut>(v: &mut V, node: &mut Properties) {
    match node {
        Properties::Map(m) => v.visit_map_literal(m),
        Properties::Parameter(p) => v.visit_parameter(p),
    }
}

pub fn walk_rel_type_name_mut<V: VisitMut>(v: &mut V, node: &mut RelTypeName) {
    v.visit_symbolic_name(&mut node.name);
}

pub fn walk_property_key_name_mut<V: VisitMut>(v: &mut V, node: &mut PropertyKeyName) {
    v.visit_symbolic_name(&mut node.name);
}

// ── New walk functions for Parsing 1.0 (immutable) ──────────────────

pub fn walk_foreach<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Foreach) {
    v.visit_variable(&node.variable);
    v.visit_expression(&node.list);
    for u in &node.updates {
        v.visit_foreach_update(u);
    }
}

pub fn walk_foreach_update<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ForeachUpdate) {
    match node {
        ForeachUpdate::Create(c) => v.visit_create(c),
        ForeachUpdate::Merge(m) => v.visit_merge(m),
        ForeachUpdate::Delete(d) => v.visit_delete(d),
        ForeachUpdate::Set(s) => v.visit_set(s),
        ForeachUpdate::Remove(r) => v.visit_remove(r),
        ForeachUpdate::Foreach(f) => v.visit_foreach(f),
    }
}

pub fn walk_call_subquery<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast CallSubquery) {
    if let Some(SubqueryScope::Variables(vars)) = &node.scope {
        for var in vars {
            v.visit_variable(var);
        }
    }
    v.visit_next_statement(&node.query);
    if let Some(it) = &node.in_transactions {
        v.visit_in_transactions(it);
    }
}

pub fn walk_in_transactions<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast InTransactions) {
    if let Some(Some(n)) = &node.concurrency {
        v.visit_expression(n);
    }
    if let Some(of_rows) = &node.of_rows {
        v.visit_expression(of_rows);
    }
    if let Some(Some(duration)) = &node.retry {
        v.visit_expression(duration);
    }
    if let Some(DisjointBy::Expressions(exprs)) = &node.disjoint_by {
        for e in exprs {
            v.visit_expression(e);
        }
    }
    if let Some(status) = &node.report_status {
        v.visit_variable(status);
    }
    if let Some(on_err) = &node.on_error {
        v.visit_on_error_behavior(on_err);
    }
}

pub fn walk_schema_command<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast SchemaCommand) {
    match node {
        SchemaCommand::CreateIndex(ci) => v.visit_create_index(ci),
        SchemaCommand::DropIndex(di) => v.visit_drop_index(di),
        SchemaCommand::CreateConstraint(cc) => v.visit_create_constraint(cc),
        SchemaCommand::DropConstraint(dc) => v.visit_drop_constraint(dc),
        // Kept as text: nothing inside to visit.
        SchemaCommand::Administration(_) => {}
    }
}

pub fn walk_create_index<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast CreateIndex) {
    if let Some(kind) = &node.kind {
        v.visit_index_kind(kind);
    }
    if let Some(name) = &node.name {
        walk_command_name(v, name);
    }
    walk_schema_pattern(v, &node.pattern);
    for property in &node.properties {
        v.visit_expression(property);
    }
    if let Some(opts) = &node.options {
        v.visit_expression(opts);
    }
}

/// Visits the name of an index or constraint: the symbolic name, or the
/// parameter that holds it.
fn walk_command_name<'ast, V: Visit<'ast>>(v: &mut V, name: &'ast CommandName) {
    match name {
        CommandName::Name(name) => v.visit_symbolic_name(name),
        CommandName::Parameter(param) => v.visit_parameter(param),
    }
}

/// Visits the variable and the labels or types of an index or constraint
/// pattern.
fn walk_schema_pattern<'ast, V: Visit<'ast>>(v: &mut V, pattern: &'ast SchemaPattern) {
    v.visit_variable(&pattern.variable);
    for label in &pattern.labels {
        v.visit_symbolic_name(label);
    }
}

pub fn walk_drop_index<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast DropIndex) {
    walk_command_name(v, &node.name);
}

pub fn walk_create_constraint<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast CreateConstraint) {
    if let Some(name) = &node.name {
        walk_command_name(v, name);
    }
    walk_schema_pattern(v, &node.pattern);
    for property in &node.properties {
        v.visit_expression(property);
    }
    v.visit_constraint_kind(&node.kind);
    if let Some(opts) = &node.options {
        v.visit_expression(opts);
    }
}

pub fn walk_drop_constraint<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast DropConstraint) {
    walk_command_name(v, &node.name);
}

/// Visits the database name of `SHOW DATABASE name`, if one is written.
pub fn walk_show_kind<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ShowKind) {
    if let ShowKind::Database(Some(name)) = node {
        walk_command_name(v, name);
    }
}

pub fn walk_show<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Show) {
    v.visit_show_kind(&node.kind);
    if let Some(ys) = &node.yield_items {
        v.visit_show_yield_spec(ys);
    }
    if let Some(wc) = &node.where_clause {
        v.visit_expression(wc);
    }
    if let Some(ret) = &node.return_clause {
        v.visit_return_body(ret);
    }
}

pub fn walk_return_body<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ReturnBody) {
    for item in &node.items {
        v.visit_projection_item(item);
    }
    if let Some(order) = &node.order {
        v.visit_order(order);
    }
    if let Some(skip) = &node.skip {
        v.visit_expression(skip);
    }
    if let Some(limit) = &node.limit {
        v.visit_expression(limit);
    }
}

pub fn walk_use<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast Use) {
    match &node.graph {
        GraphReference::Name(parts) => {
            for part in parts {
                v.visit_symbolic_name(part);
            }
        }
        GraphReference::Function(call) => v.visit_function_invocation_expr(call),
    }
}

pub fn walk_load_csv<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast LoadCsv) {
    v.visit_expression(&node.source);
    v.visit_variable(&node.variable);
}

pub fn walk_finish<'ast, V: Visit<'ast>>(_v: &mut V, _node: &'ast Finish) {}

pub fn walk_show_yield_spec<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ShowYieldSpec) {
    match node {
        ShowYieldSpec::Star { .. } => {}
        ShowYieldSpec::Items(items) => {
            for item in items {
                v.visit_show_yield_item(item);
            }
        }
    }
}

pub fn walk_show_yield_item<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast ShowYieldItem) {
    v.visit_symbolic_name(&node.procedure_field);
    if let Some(alias) = &node.alias {
        v.visit_variable(alias);
    }
}

pub fn walk_map_projection<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast MapProjection) {
    v.visit_variable(&node.base);
    for item in &node.items {
        v.visit_map_projection_item(item);
    }
}

pub fn walk_map_projection_item<'ast, V: Visit<'ast>>(v: &mut V, node: &'ast MapProjectionItem) {
    match node {
        MapProjectionItem::AllProperties { .. } => {}
        MapProjectionItem::PropertyLookup { property } => {
            v.visit_property_key_name(property);
        }
        MapProjectionItem::Literal { key, value } => {
            v.visit_property_key_name(key);
            v.visit_expression(value);
        }
        MapProjectionItem::Variable { variable } => v.visit_variable(variable),
    }
}

// ── New walk functions for Parsing 1.0 (mutable) ────────────────────

pub fn walk_foreach_mut<V: VisitMut>(v: &mut V, node: &mut Foreach) {
    v.visit_variable(&mut node.variable);
    v.visit_expression(&mut node.list);
    for u in &mut node.updates {
        v.visit_foreach_update_mut(u);
    }
}

pub fn walk_foreach_update_mut<V: VisitMut>(v: &mut V, node: &mut ForeachUpdate) {
    match node {
        ForeachUpdate::Create(c) => v.visit_create(c),
        ForeachUpdate::Merge(m) => v.visit_merge(m),
        ForeachUpdate::Delete(d) => v.visit_delete(d),
        ForeachUpdate::Set(s) => v.visit_set(s),
        ForeachUpdate::Remove(r) => v.visit_remove(r),
        ForeachUpdate::Foreach(f) => v.visit_foreach_mut(f),
    }
}

pub fn walk_call_subquery_mut<V: VisitMut>(v: &mut V, node: &mut CallSubquery) {
    if let Some(SubqueryScope::Variables(vars)) = &mut node.scope {
        for var in vars {
            v.visit_variable(var);
        }
    }
    v.visit_next_statement(&mut node.query);
    if let Some(it) = &mut node.in_transactions {
        v.visit_in_transactions_mut(it);
    }
}

pub fn walk_in_transactions_mut<V: VisitMut>(v: &mut V, node: &mut InTransactions) {
    if let Some(Some(n)) = &mut node.concurrency {
        v.visit_expression(n);
    }
    if let Some(of_rows) = &mut node.of_rows {
        v.visit_expression(of_rows);
    }
    if let Some(Some(duration)) = &mut node.retry {
        v.visit_expression(duration);
    }
    if let Some(DisjointBy::Expressions(exprs)) = &mut node.disjoint_by {
        for e in exprs {
            v.visit_expression(e);
        }
    }
    if let Some(status) = &mut node.report_status {
        v.visit_variable(status);
    }
    if let Some(on_err) = &mut node.on_error {
        v.visit_on_error_behavior_mut(on_err);
    }
}

pub fn walk_schema_command_mut<V: VisitMut>(v: &mut V, node: &mut SchemaCommand) {
    match node {
        SchemaCommand::CreateIndex(ci) => v.visit_create_index_mut(ci),
        SchemaCommand::DropIndex(di) => v.visit_drop_index_mut(di),
        SchemaCommand::CreateConstraint(cc) => v.visit_create_constraint_mut(cc),
        SchemaCommand::DropConstraint(dc) => v.visit_drop_constraint_mut(dc),
        SchemaCommand::Administration(_) => {}
    }
}

pub fn walk_create_index_mut<V: VisitMut>(v: &mut V, node: &mut CreateIndex) {
    if let Some(name) = &mut node.name {
        walk_command_name_mut(v, name);
    }
    walk_schema_pattern_mut(v, &mut node.pattern);
    for property in &mut node.properties {
        v.visit_expression(property);
    }
    if let Some(opts) = &mut node.options {
        v.visit_expression(opts);
    }
}

/// Visits the name of an index or constraint: the symbolic name, or the
/// parameter that holds it (mutable).
fn walk_command_name_mut<V: VisitMut>(v: &mut V, name: &mut CommandName) {
    match name {
        CommandName::Name(name) => v.visit_symbolic_name(name),
        CommandName::Parameter(param) => v.visit_parameter(param),
    }
}

/// Visits the variable and the labels or types of an index or constraint
/// pattern (mutable).
fn walk_schema_pattern_mut<V: VisitMut>(v: &mut V, pattern: &mut SchemaPattern) {
    v.visit_variable(&mut pattern.variable);
    for label in &mut pattern.labels {
        v.visit_symbolic_name(label);
    }
}

pub fn walk_drop_index_mut<V: VisitMut>(v: &mut V, node: &mut DropIndex) {
    walk_command_name_mut(v, &mut node.name);
}

pub fn walk_create_constraint_mut<V: VisitMut>(v: &mut V, node: &mut CreateConstraint) {
    if let Some(name) = &mut node.name {
        walk_command_name_mut(v, name);
    }
    walk_schema_pattern_mut(v, &mut node.pattern);
    for property in &mut node.properties {
        v.visit_expression(property);
    }
    if let Some(opts) = &mut node.options {
        v.visit_expression(opts);
    }
}

pub fn walk_drop_constraint_mut<V: VisitMut>(v: &mut V, node: &mut DropConstraint) {
    walk_command_name_mut(v, &mut node.name);
}

pub fn walk_show_mut<V: VisitMut>(v: &mut V, node: &mut Show) {
    if let ShowKind::Database(Some(name)) = &mut node.kind {
        walk_command_name_mut(v, name);
    }
    if let Some(ys) = &mut node.yield_items {
        v.visit_show_yield_spec_mut(ys);
    }
    if let Some(wc) = &mut node.where_clause {
        v.visit_expression(wc);
    }
    if let Some(ret) = &mut node.return_clause {
        v.visit_return_body_mut(ret);
    }
}

pub fn walk_return_body_mut<V: VisitMut>(v: &mut V, node: &mut ReturnBody) {
    for item in &mut node.items {
        v.visit_projection_item(item);
    }
    if let Some(order) = &mut node.order {
        v.visit_order(order);
    }
    if let Some(skip) = &mut node.skip {
        v.visit_expression(skip);
    }
    if let Some(limit) = &mut node.limit {
        v.visit_expression(limit);
    }
}

pub fn walk_use_mut<V: VisitMut>(v: &mut V, node: &mut Use) {
    match &mut node.graph {
        GraphReference::Name(parts) => {
            for part in parts {
                v.visit_symbolic_name(part);
            }
        }
        GraphReference::Function(call) => v.visit_function_invocation_expr(call),
    }
}

pub fn walk_load_csv_mut<V: VisitMut>(v: &mut V, node: &mut LoadCsv) {
    v.visit_expression(&mut node.source);
    v.visit_variable(&mut node.variable);
}

pub fn walk_finish_mut<V: VisitMut>(_v: &mut V, _node: &mut Finish) {}

pub fn walk_show_yield_spec_mut<V: VisitMut>(v: &mut V, node: &mut ShowYieldSpec) {
    match node {
        ShowYieldSpec::Star { .. } => {}
        ShowYieldSpec::Items(items) => {
            for item in items {
                v.visit_show_yield_item_mut(item);
            }
        }
    }
}

pub fn walk_show_yield_item_mut<V: VisitMut>(v: &mut V, node: &mut ShowYieldItem) {
    v.visit_symbolic_name(&mut node.procedure_field);
    if let Some(alias) = &mut node.alias {
        v.visit_variable(alias);
    }
}

pub fn walk_map_projection_mut<V: VisitMut>(v: &mut V, node: &mut MapProjection) {
    v.visit_variable(&mut node.base);
    for item in &mut node.items {
        v.visit_map_projection_item_mut(item);
    }
}

pub fn walk_map_projection_item_mut<V: VisitMut>(v: &mut V, node: &mut MapProjectionItem) {
    match node {
        MapProjectionItem::AllProperties { .. } => {}
        MapProjectionItem::PropertyLookup { property } => {
            v.visit_property_key_name(property);
        }
        MapProjectionItem::Literal { key, value } => {
            v.visit_property_key_name(key);
            v.visit_expression(value);
        }
        MapProjectionItem::Variable { variable } => v.visit_variable(variable),
    }
}
