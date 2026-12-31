//! The checks of a step's plan: for a body that Polars evaluates once for each element of a value
//! instead of once for each value, or gives one value of for the whole column instead of one for
//! each prefix, and for a `cumulative_eval` of a scalar in a group.
//!
//! Polars takes its elementwise path for a body that is elementwise, unless the body is a scalar
//! that reads a column of the table. On that path `list.agg` gives the value of a scalar body for
//! each element and not for each sub-list, so the rows are wrong, and in a group or a window they
//! come from memory that nothing wrote. `arr.agg` and `arr.eval` panic on such a body where an
//! array is not null.
//!
//! `cumulative_eval` evaluates its body on each prefix of the values as on a group. A body that
//! reads nothing of the prefix gives one value for the whole column there. At `min_samples=0`,
//! Polars takes that value as the whole result, so the rows are wrong, and on groups it takes the
//! lengths of the groups for those of the results and can read past the end of a buffer. At
//! `min_samples >= 1` it repeats the value over the rows that it selects.
//!
//! Polars rewrites a body in two places that this check reads. It converts the step to its plan,
//! where it simplifies the body and coerces its dtypes. Then it optimizes the plan, where the pass
//! for the order of rows goes into the body and takes out what only orders it, such as the scalar
//! keys of `sort_by`, so that `lit(1).sort_by(element().sum())` becomes the literal. That rewrite
//! reads its own node only, so no later step changes it. The pass does not reach the
//! expressions of a node to which the optimizer of the streaming engine moves a window, so a body
//! that stays in them keeps its form. It reaches what the optimizer computes below that node, such
//! as the input of a reduction or a key.
//! The pushdowns, the elimination of common subexpressions, the extraction of windows and the
//! lowering of the streaming engine were read to leave a body as it is. So the check reads the
//! converted plan first, then the plan optimized for the streaming engine and the one optimized
//! for the in-memory engine, with the two tests that Polars' planner asks. Thus it does not depend
//! on the engine that a collect takes. No plan is executed.
//!
//! The plan is optimized with the flags that the step carries, for the streaming engine and for the
//! in-memory engine, but for two passes: the pushdown of predicates and the elimination of common
//! subplans, which pushes predicates into the plans that it shares. Both move nodes and predicates
//! and rewrite no body. A predicate that they move into a scan of hive partitions is evaluated on
//! the partitions as the plan is optimized. Without them, optimizing evaluates no expression. A
//! recursive query runs both passes whatever the flags, and the engine builds none.
//!
//! Where a group, a window or a body evaluates `cumulative_eval` after a value that Polars plans as
//! a scalar, such as an aggregation or a literal, it computes a `List` for each group against the
//! planned dtype, and a call after it can read past the end of a buffer. In a struct body of a
//! struct of one value, a field is one value for each group in the run too, though Polars plans
//! it as no scalar. The second check finds such a call in the converted and the optimized plans,
//! for the walk may not tell the shape of a value. It carries the memory safety of the rule
//! `cumulative-eval-follows-no-scalar-in-a-group`.
//!
//! The first check carries the memory safety of the rule `aggregated-body-is-no-constant`. The
//! judge of the body as it is written, [`may_be_constant`](dageist_catalog::may_be_constant),
//! cannot follow each rewrite of Polars. It stays in the walk and at the start of the build, where
//! it refuses a step early and names the call.

use polars::prelude::{LazyFrame, PolarsResult};
use polars_plan::dsl::EvalVariant;
use polars_plan::plans::{AExpr, IR, IRPlan, is_elementwise_rec, is_scalar_ae};
use polars_plan::prelude::{Arena, Node};

use crate::execution::own_plan;

test_util_pub! {
    /// Whether the plan of `frame`, converted, or optimized for the streaming engine or for the
    /// in-memory engine, holds at any depth a call of one of the variants `variants` whose body Polars
    /// evaluates once for each element, a scalar that is elementwise and reads no column of the
    /// table, or, for `cumulative_eval`, a body whose value reads nothing of the prefix. No row is
    /// read.
    ///
    /// # Errors
    ///
    /// When Polars cannot convert or optimize the plan of `frame`.
    fn evaluates_a_body_for_each_element(
        frame: &LazyFrame,
        variants: &[EvalVariant],
    ) -> PolarsResult<bool> {
        if converted_plan_evaluates_a_body_for_each_element(frame, variants)? {
            return Ok(true);
        }
        for streaming in [true, false] {
            if holds(&optimized(frame, streaming)?, variants) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

test_util_pub! {
    /// [`evaluates_a_body_for_each_element`] of the converted plan alone, before Polars optimizes
    /// it. The engine asks it first: a body that it refuses is optimized by no pass.
    ///
    /// # Errors
    ///
    /// When Polars cannot convert `frame` to its plan.
    fn converted_plan_evaluates_a_body_for_each_element(
        frame: &LazyFrame,
        variants: &[EvalVariant],
    ) -> PolarsResult<bool> {
        Ok(holds(&own_plan(frame.clone()).to_alp()?, variants))
    }
}

test_util_pub! {
    /// Whether the plan of `frame`, converted, or optimized for the streaming engine or for the
    /// in-memory engine, evaluates `cumulative_eval` in a group, a window or a body after a value
    /// that Polars plans as a scalar. No row is read.
    ///
    /// # Errors
    ///
    /// When Polars cannot convert or optimize the plan of `frame`.
    fn accumulates_a_scalar_in_a_group(frame: &LazyFrame) -> PolarsResult<bool> {
        if holds_a_scalar_receiver(&own_plan(frame.clone()).to_alp()?) {
            return Ok(true);
        }
        for streaming in [true, false] {
            if holds_a_scalar_receiver(&optimized(frame, streaming)?) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Whether `plan` evaluates `cumulative_eval` after a scalar where the values are grouped: in the
/// aggregates of a grouping, in a window, in `rolling` and in the body of another call.
fn holds_a_scalar_receiver(plan: &IRPlan) -> bool {
    let mut nodes = vec![plan.lp_top];
    // Each node, whether the values are grouped there, and whether the struct around it, in a
    // struct body, is one value.
    let mut expressions: Vec<(Node, bool, bool)> = Vec::new();
    while let Some(node) = nodes.pop() {
        let ir = plan.lp_arena.get(node);
        nodes.extend(ir.inputs());
        match ir {
            IR::GroupBy { keys, aggs, .. } => {
                expressions.extend(keys.iter().map(|key| (key.node(), false, false)));
                expressions.extend(aggs.iter().map(|aggregate| (aggregate.node(), true, false)));
            }
            _ => expressions.extend(ir.exprs().map(|expr| (expr.node(), false, false))),
        }
    }
    while let Some((node, grouped, of_one)) = expressions.pop() {
        let expression = plan.expr_arena.get(node);
        let mut inputs: Vec<Node> = Vec::new();
        expression.inputs(&mut inputs);
        match expression {
            AExpr::Eval {
                expr,
                evaluation,
                variant,
                ..
            } => {
                if grouped
                    && matches!(variant, EvalVariant::Cumulative { .. })
                    && is_one_value(*expr, of_one, &plan.expr_arena)
                {
                    return true;
                }
                // The body of an `Eval` is none of its inputs, and reads no field.
                expressions.push((*evaluation, true, false));
                expressions.extend(inputs.into_iter().map(|input| (input, grouped, of_one)));
            }
            AExpr::StructEval {
                expr, evaluation, ..
            } => {
                expressions.push((*expr, grouped, of_one));
                let of_this = is_one_value(*expr, of_one, &plan.expr_arena);
                expressions.extend(
                    evaluation
                        .iter()
                        .map(|item| (item.node(), grouped, of_this)),
                );
            }
            // The function of a window is evaluated on groups, and its keys on the rows.
            AExpr::Over { function, .. } | AExpr::Rolling { function, .. } => {
                expressions.extend(
                    inputs
                        .into_iter()
                        .map(|input| (input, grouped || input == *function, of_one)),
                );
            }
            _ => expressions.extend(inputs.into_iter().map(|input| (input, grouped, of_one))),
        }
    }
    false
}

/// Whether the value at `node` is one value, or one for each group, in the run: Polars plans it
/// as a scalar, or it is made of a field of a struct around it that is one value, `of_one`.
fn is_one_value(node: Node, of_one: bool, arena: &Arena<AExpr>) -> bool {
    is_scalar_ae(node, arena) || of_one && reads_a_field(node, arena)
}

/// Whether the value at `node` reads a field of a struct, at any depth.
fn reads_a_field(node: Node, arena: &Arena<AExpr>) -> bool {
    let mut parts = vec![node];
    while let Some(node) = parts.pop() {
        let expression = arena.get(node);
        if matches!(expression, AExpr::StructField(_)) {
            return true;
        }
        expression.inputs(&mut parts);
    }
    false
}

/// The plan of `frame` as Polars optimizes it for a collect in the streaming engine, or in the
/// in-memory engine, but for the passes that push predicates down, so that no expression is
/// evaluated: Polars evaluates a predicate that it moves into a scan of hive partitions on the
/// partitions. The two differ in a window: the optimizer of the streaming engine moves it to a
/// node of its own, which the pass for the order of rows does not reach.
fn optimized(frame: &LazyFrame, streaming: bool) -> PolarsResult<IRPlan> {
    own_plan(frame.clone())
        .with_streaming(streaming)
        .with_predicate_pushdown(false)
        .with_comm_subplan_elim(false)
        .to_alp_optimized()
}

/// Whether the value of the body at `node` reads the prefix that `cumulative_eval` evaluates it on:
/// the element, the number of values or a column. What a call reads and takes no value from, such
/// as the keys of a sort, the partitions of a window, the index of a `rolling` and what an
/// aggregation is given beside the values it aggregates, is no part of the value: Polars can give
/// one value for the whole column whatever these read.
fn reads_the_prefix(node: Node, arena: &Arena<AExpr>) -> bool {
    let mut parts = vec![node];
    while let Some(node) = parts.pop() {
        let expression = arena.get(node);
        let takes_values_of_its_first_input_alone = match expression {
            AExpr::Element | AExpr::Len | AExpr::Column(_) | AExpr::EvalColumn(_) => return true,
            AExpr::Agg(_) | AExpr::SortBy { .. } | AExpr::Over { .. } | AExpr::Rolling { .. } => {
                true
            }
            _ => false,
        };
        let mut inputs: Vec<Node> = Vec::new();
        expression.inputs(&mut inputs);
        if takes_values_of_its_first_input_alone {
            inputs.truncate(1);
        }
        parts.append(&mut inputs);
    }
    false
}

/// Whether `plan` holds at any depth a call of one of `variants` whose body Polars evaluates once
/// for each element, or once for the whole column.
fn holds(plan: &IRPlan, variants: &[EvalVariant]) -> bool {
    let mut nodes = vec![plan.lp_top];
    let mut expressions: Vec<Node> = Vec::new();
    while let Some(node) = nodes.pop() {
        let ir = plan.lp_arena.get(node);
        nodes.extend(ir.inputs());
        expressions.extend(ir.exprs().map(|expr| expr.node()));
    }
    while let Some(node) = expressions.pop() {
        let expression = plan.expr_arena.get(node);
        // The body of an `Eval` is none of its inputs.
        if let AExpr::Eval {
            evaluation,
            variant: of,
            columns,
            ..
        } = expression
        {
            let constant = || match of {
                EvalVariant::Cumulative { .. } => !reads_the_prefix(*evaluation, &plan.expr_arena),
                _ => {
                    columns.is_empty()
                        && is_elementwise_rec(*evaluation, &plan.expr_arena)
                        && is_scalar_ae(*evaluation, &plan.expr_arena)
                }
            };
            if variants.contains(of) && constant() {
                return true;
            }
            expressions.push(*evaluation);
        }
        expression.inputs(&mut expressions);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::{
        DataFrame, DataType, Expr, IntoLazy, JoinArgs, JoinType, ParquetWriter, PlRefPath,
        ScanArgsParquet, Series, col, element, len, lit,
    };
    use polars::prelude::{
        NamedFrom, PlSmallStr, SortMultipleOptions, SortOptions, WindowMapping, as_struct,
    };

    /// Two rows: the lists `l` and the column `a`.
    fn table() -> LazyFrame {
        DataFrame::new(
            2,
            vec![
                Series::new(
                    "l".into(),
                    vec![
                        Series::new("".into(), [1_i64, 2]),
                        Series::new("".into(), [3_i64]),
                    ],
                )
                .into(),
                Series::new("a".into(), [1_i64, 2]).into(),
            ],
        )
        .expect("two columns of two rows")
        .lazy()
    }

    fn held(frame: &LazyFrame) -> bool {
        evaluates_a_body_for_each_element(frame, &[EvalVariant::ListAgg]).expect("a plan")
    }

    #[test]
    fn a_scalar_body_of_list_agg_is_found_in_each_part_of_a_plan() {
        let constant = || col("l").list().agg(lit(1));
        let options = SortMultipleOptions::default;
        let frames = [
            ("select", table().select([constant()])),
            (
                "with_columns",
                table().with_columns([constant().alias("x")]),
            ),
            ("filter", table().filter(constant().is_null())),
            ("sort", table().sort_by_exprs([constant()], options())),
            (
                "a key",
                table().group_by([constant().alias("k")]).agg([len()]),
            ),
            (
                "an aggregate",
                table().group_by([col("a")]).agg([constant()]),
            ),
            (
                "a window",
                table().select([constant().over([col("a")]).expect("a window")]),
            ),
            (
                "a join key",
                table().left_join(table(), constant(), constant()),
            ),
            (
                "a step before the last",
                table().select([constant()]).select([col("l")]),
            ),
            (
                "the input of a join",
                table().left_join(table().with_columns([constant()]), col("a"), col("a")),
            ),
            (
                "in a body of list.eval",
                table().select([col("l")
                    .list()
                    .eval(element().implode(false).list().agg(lit(1)))]),
            ),
            (
                "in a body of list.agg that is none itself",
                table().select([col("l")
                    .list()
                    .agg(element().implode(false).list().agg(lit(1)).sum())]),
            ),
        ];
        for (name, frame) in frames {
            assert!(held(&frame), "{name}");
        }
    }

    /// Two rows of `v`, an `Array` of `Int64` of width 2, and of the column `a`.
    fn arrays() -> LazyFrame {
        table().select([
            col("l")
                .cast(DataType::Array(Box::new(DataType::Int64), 2))
                .alias("v"),
            col("a"),
        ])
    }

    const ARRAY_VARIANTS: [EvalVariant; 3] = [
        EvalVariant::ArrayAgg,
        EvalVariant::Array { as_list: false },
        EvalVariant::Array { as_list: true },
    ];

    #[test]
    fn a_scalar_body_of_an_array_method_is_found_and_one_of_the_elements_is_not() {
        let held = |frame: &LazyFrame| {
            evaluates_a_body_for_each_element(frame, &ARRAY_VARIANTS).expect("a plan")
        };
        let sorted = lit(1).sort_by([element().sum()], SortMultipleOptions::default());
        for body in [lit(1), sorted] {
            for constant in [
                col("v").arr().agg(body.clone()),
                col("v").arr().eval(body.clone(), true),
            ] {
                let frames = [
                    arrays().select([constant.clone()]),
                    arrays().group_by([col("a")]).agg([constant.clone()]),
                    arrays().select([constant.clone().over([col("a")]).expect("a window")]),
                ];
                for frame in frames {
                    assert!(held(&frame), "{constant:?}");
                }
            }
        }
        for body in [element(), element().sum(), lit(1) + col("a")] {
            for given in [
                col("v").arr().agg(body.clone()),
                col("v").arr().eval(body.clone(), true),
            ] {
                assert!(!held(&arrays().select([given.clone()])), "{given:?}");
            }
        }
        // A body that Polars takes for a column, without `as_list`.
        let taken = arrays().select([col("v").arr().eval(element() + lit(1), false)]);
        assert!(!held(&taken));
    }

    #[test]
    fn a_body_that_polars_evaluates_for_each_list_is_not_found() {
        let bodies = [
            ("the element", element()),
            ("an aggregation", element().sum()),
            ("the count of the rows", len()),
            ("a column beside a literal", lit(1) + col("a")),
        ];
        for (name, body) in bodies {
            let frame = table().select([col("l").list().agg(body)]);
            assert!(!held(&frame), "{name}");
        }
        // The variant is the one asked for.
        let listed = table().select([col("l").list().eval(lit(1))]);
        assert!(!held(&listed));
        assert!(evaluates_a_body_for_each_element(&listed, &[EvalVariant::List]).expect("a plan"));
    }

    const AT_NO_SAMPLE: [EvalVariant; 1] = [EvalVariant::Cumulative { min_samples: 0 }];

    #[test]
    fn a_body_of_cumulative_eval_that_reads_nothing_of_the_prefix_is_found_at_min_samples_0() {
        let held = |frame: &LazyFrame| {
            evaluates_a_body_for_each_element(frame, &AT_NO_SAMPLE).expect("a plan")
        };
        let constants = [
            ("a literal", lit(1)),
            ("a sum of a literal", lit(1).sum()),
            ("the first of a literal", lit(1).first()),
            ("a literal plus its sum", lit(1) + lit(1).sum()),
            (
                "a literal sorted by a sum",
                lit(1).sort_by([element().sum()], SortMultipleOptions::default()),
            ),
            ("a bound of the element", element().sum().upper_bound()),
        ];
        for (name, body) in constants {
            let constant = col("a").cumulative_eval(body.clone(), 0).alias("r");
            let frames = [
                ("select", table().select([constant.clone()])),
                (
                    "an aggregate",
                    table().group_by([col("a")]).agg([constant.clone()]),
                ),
                (
                    "a window",
                    table().select([constant.clone().over([col("a")]).expect("a window")]),
                ),
                (
                    "a body of list.eval",
                    table().select([col("l")
                        .list()
                        .eval(element().cumulative_eval(body.clone(), 0))]),
                ),
            ];
            for (place, frame) in frames {
                assert!(held(&frame), "{name} in {place}");
            }
            // Polars repeats the value over the rows that it selects.
            let repeated = table().select([col("a").cumulative_eval(body, 1)]);
            assert!(!held(&repeated), "{name} at min_samples 1");
        }
        let reading = [
            ("the element", element().first()),
            ("a sum of the element", element().sum()),
            ("the count of the rows", len()),
            ("a column", col("a").first()),
            ("a literal plus a sum", lit(1) + element().sum()),
        ];
        for (name, body) in reading {
            let given = col("a").cumulative_eval(body, 0).alias("r");
            for frame in [
                table().select([given.clone()]),
                table().group_by([col("a")]).agg([given.clone()]),
            ] {
                assert!(!held(&frame), "{name}");
            }
        }
        // The variant is the one asked for.
        let listed = table().select([col("l").list().eval(lit(1))]);
        assert!(!held(&listed));
    }

    #[test]
    fn cumulative_eval_after_a_scalar_is_found_in_each_group_and_nowhere_else() {
        let found = |frame: &LazyFrame| accumulates_a_scalar_in_a_group(frame).expect("a plan");
        let summed = |receiver: Expr| receiver.cumulative_eval(element().sum(), 1).alias("r");
        let scalars = [
            ("the first", col("a").first()),
            ("a sum", col("a").sum()),
            ("the count of the rows", len()),
            ("a literal", lit(5)),
            ("the first plus a literal", col("a").first() + lit(1)),
        ];
        for (name, receiver) in scalars {
            let held = summed(receiver);
            let grouped = [
                ("agg", table().group_by([col("a")]).agg([held.clone()])),
                (
                    "over",
                    table().select([held.clone().over([col("a")]).expect("a window")]),
                ),
                (
                    "a body",
                    table().select([col("l").list().eval(summed(element().first()))]),
                ),
            ];
            for (place, frame) in grouped {
                assert!(found(&frame), "{name} in {place}");
            }
            assert!(!found(&table().select([held])), "{name} in select");
        }
        for receiver in [
            col("a"),
            col("a").cum_sum(false),
            col("a").first() + col("a"),
        ] {
            let held = summed(receiver.clone());
            for frame in [
                table().group_by([col("a").alias("k")]).agg([held.clone()]),
                table().select([held.clone().over([col("a")]).expect("a window")]),
            ] {
                assert!(!found(&frame), "{receiver:?}");
            }
        }
    }

    /// Polars computes this form wrongly, so no frame here is collected: the check reads the
    /// plans alone.
    #[test]
    fn cumulative_eval_after_a_field_of_a_struct_of_one_value_is_found_in_each_group() {
        let found = |frame: &LazyFrame| accumulates_a_scalar_in_a_group(frame).expect("a plan");
        let structs = || as_struct(vec![col("a").alias("x")]);
        let field = || Expr::Field([PlSmallStr::from_static("x")].into());
        let summed = |receiver: Expr| receiver.cumulative_eval(element().sum(), 1).alias("r");
        let nested = |receiver: Expr| {
            as_struct(vec![field().first().alias("x")])
                .struct_()
                .with_fields(vec![summed(receiver)])
        };
        let of_one = [
            structs().first().struct_().eval(vec![summed(field())]),
            structs()
                .first()
                .struct_()
                .with_fields(vec![summed(field() + lit(1))]),
            // Polars types a struct body in a struct body against the struct that the outer one
            // gives, so the outer one keeps the field that the inner one reads.
            structs()
                .first()
                .struct_()
                .with_fields(vec![nested(field()).alias("n")]),
        ];
        for held in of_one {
            let grouped = [
                table().group_by([col("a").alias("k")]).agg([held.clone()]),
                table().select([held.clone().over([col("a")]).expect("a window")]),
            ];
            for frame in grouped {
                assert!(found(&frame), "{held:?}");
            }
            assert!(!found(&table().select([held])), "in select");
        }
        // After the first struct, a call that Polars plans as one value keeps the field one value
        // in the run. A slice of one value is planned as no scalar, and Polars holds it as a list
        // of each group (`slice.rs`), so the field is no scalar there.
        let other = || as_struct(vec![col("a").alias("x")]).last();
        let in_agg = |receiver: Expr| {
            let held = receiver.struct_().eval(vec![summed(field())]);
            table().group_by([col("a").alias("k")]).agg([held])
        };
        let sorted = structs()
            .first()
            .sort_by([lit(1)], SortMultipleOptions::default());
        assert!(found(&in_agg(sorted)), "sort_by after first");
        let filled = structs().first().fill_null(other());
        assert!(found(&in_agg(filled)), "fill_null after first");
        let sliced = structs().first().head(Some(1));
        assert!(!found(&in_agg(sliced)), "head after first");
        let of_rows = structs().struct_().eval(vec![summed(field())]);
        for frame in [
            table()
                .group_by([col("a").alias("k")])
                .agg([of_rows.clone()]),
            table().select([of_rows.clone().over([col("a")]).expect("a window")]),
        ] {
            assert!(!found(&frame), "{of_rows:?}");
        }
    }

    /// A key of one value only orders a value, and Polars takes it out as it optimizes the plan:
    /// the literal that is left is a constant, which the converted plan does not hold.
    #[test]
    fn a_body_that_is_a_constant_once_optimized_is_found() {
        let sorted = |key: Expr| lit(1).sort_by([key], SortMultipleOptions::default());
        let bodies = [
            ("a key that aggregates", sorted(element().sum())),
            ("the count of the rows as a key", sorted(len())),
            ("a literal key", sorted(lit(2))),
            (
                "an ordered sort by the first element",
                lit(1).sort_by(
                    [element().first()],
                    SortMultipleOptions::default().with_maintain_order(true),
                ),
            ),
        ];
        for (name, body) in bodies {
            let constant = col("l").list().agg(body);
            let frames = [
                ("select", table().select([constant.clone()])),
                (
                    "an aggregate",
                    table().group_by([col("a")]).agg([constant.clone()]),
                ),
                ("with_columns", table().with_columns([constant.alias("x")])),
            ];
            for (place, frame) in frames {
                assert!(
                    !converted_plan_evaluates_a_body_for_each_element(
                        &frame,
                        &[EvalVariant::ListAgg]
                    )
                    .expect("a converted plan"),
                    "{name} in {place}"
                );
                assert!(held(&frame), "{name} in {place}");
            }
        }
    }

    /// The optimizer of the streaming engine moves a window to a node of its own, whose
    /// expressions the pass for the order of rows does not reach. So the body is a constant in
    /// the plan that is optimized for the in-memory engine alone.
    #[test]
    fn a_constant_body_in_a_window_is_found_in_the_plan_of_the_in_memory_engine() {
        let body = lit(1).sort_by([element().sum()], SortMultipleOptions::default());
        let window = col("l")
            .list()
            .agg(body)
            .over([col("a")])
            .expect("a window");
        let frame = table().select([window]);
        assert!(
            !converted_plan_evaluates_a_body_for_each_element(&frame, &[EvalVariant::ListAgg])
                .expect("a converted plan")
        );
        for (streaming, found) in [(true, false), (false, true)] {
            let plan = optimized(&frame, streaming).expect("an optimized plan");
            assert_eq!(
                holds(&plan, &[EvalVariant::ListAgg]),
                found,
                "streaming {streaming}"
            );
        }
        assert!(held(&frame));
    }

    /// The other calls that order by an expression keep their node, a slice, an aggregation or a
    /// window, which Polars evaluates for each list. `arg_sort_by` gives the positions of its
    /// keys, which are its value.
    #[test]
    fn a_call_that_keeps_its_node_after_its_keys_is_evaluated_for_each_list() {
        let ordered = |key: Expr| {
            lit(1)
                .over_with_options(
                    Some([lit(1)]),
                    Some(([key], SortOptions::default())),
                    WindowMapping::default(),
                )
                .expect("a window")
        };
        let bodies = [
            (
                "top_k_by",
                lit(1).top_k_by(lit(1), [element().sum()], vec![false]),
            ),
            (
                "bottom_k_by",
                lit(1).bottom_k_by(lit(1), [element().sum()], vec![false]),
            ),
            ("min_by", lit(1).min_by(element().sum())),
            ("max_by", lit(1).max_by(element().sum())),
            ("over with an order", ordered(element().sum())),
            (
                "arg_sort_by",
                polars::prelude::arg_sort_by(
                    [element().sum().alias("key")],
                    SortMultipleOptions::default(),
                ),
            ),
            (
                "a sort by the elements",
                lit(1).sort_by([element()], SortMultipleOptions::default()),
            ),
        ];
        for (name, body) in bodies {
            let constant = col("l").list().agg(body);
            for frame in [
                table().select([constant.clone()]),
                table().group_by([col("a")]).agg([constant.clone()]),
            ] {
                assert!(!held(&frame), "{name}");
            }
        }
    }

    /// Polars evaluates a predicate on the partitions of a scan of hive partitions as it pushes
    /// the predicate into the scan, and skips the files of the partitions that it refuses. The
    /// check optimizes without that pushdown, so its plan reads each file: no predicate was
    /// evaluated. A filtered scan that is joined with itself is one that the elimination of
    /// common subplans shares.
    #[test]
    fn optimizing_a_plan_for_the_check_evaluates_no_predicate_of_a_scan_of_partitions() {
        let folder =
            std::env::temp_dir().join(format!("dageist-plan-check-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("p=x")).expect("a partition folder");
        let mut rows =
            DataFrame::new(1, vec![Series::new("a".into(), [1_i64]).into()]).expect("one row");
        let file = std::fs::File::create(folder.join("p=x/rows.parquet")).expect("a file");
        ParquetWriter::new(file)
            .finish(&mut rows)
            .expect("a parquet file");
        let path = PlRefPath::try_from_path(&folder).expect("a path");
        let scanned = LazyFrame::scan_parquet(path, ScanArgsParquet::default()).expect("a scan");
        // No partition passes this predicate.
        let filtered = scanned.filter(col("p").eq(lit("y")));
        let shared = filtered
            .clone()
            .join(
                filtered.clone(),
                [col("a")],
                [col("a")],
                JoinArgs::new(JoinType::Inner),
            )
            .expect("a join");
        let described = [filtered, shared].map(|frame| {
            [true, false].map(|streaming| optimized(&frame, streaming).map(|plan| plan.describe()))
        });
        std::fs::remove_dir_all(&folder).expect("the folder removed");
        for plan in described.into_iter().flatten() {
            let plan = plan.expect("an optimized plan");
            assert!(plan.contains("rows.parquet"), "{plan}");
        }
    }
}
