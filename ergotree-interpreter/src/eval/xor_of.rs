use alloc::vec::Vec;
use ergotree_ir::ergo_tree::ErgoTreeVersion;
use ergotree_ir::mir::constant::TryExtractInto;
use ergotree_ir::mir::value::Value;

use crate::eval::env::Env;
use crate::eval::Context;
use crate::eval::EvalError;
use crate::eval::Evaluable;
use ergotree_ir::mir::xor_of::XorOf;

impl Evaluable for XorOf {
    fn eval<'ctx>(
        &self,
        env: &mut Env<'ctx>,
        ctx: &Context<'ctx>,
    ) -> Result<Value<'ctx>, EvalError> {
        let input_v = self.input.eval(env, ctx)?;
        let input_v_bools = input_v.try_extract_into::<Vec<bool>>()?;
        // sigmastate's `xorOf` (`sigma/data/CSigmaDslBuilder.scala:116-132`) takes its 4.x reading
        // while `VersionContext.isJitActivated` is false: below an ACTIVATED version of 2,
        // whatever the tree's version, it is `distinct.length == 2`, true when the collection
        // holds both a `true` and a `false`. From the activation on it is the exclusive or of
        // the items, also for a tree of version 0 or 1
        if ctx.activated_script_version() < ErgoTreeVersion::V2 {
            let mut has_true = false;
            let mut has_false = false;
            for b in input_v_bools {
                if b {
                    has_true = true;
                } else {
                    has_false = true;
                }
                if has_true && has_false {
                    break;
                }
            }
            return Ok((has_true && has_false).into());
        }
        Ok(input_v_bools.into_iter().fold(false, |a, b| a ^ b).into())
    }
}

#[allow(clippy::panic)]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::test_util::eval_out;
    use core::cell::Cell;
    use ergotree_ir::chain::context::Context;
    use ergotree_ir::mir::expr::Expr;
    use proptest::collection;
    use proptest::prelude::*;
    use sigma_test_util::force_any_val;

    /// A context at the given activated version (the block version is one more) and tree version
    fn ctx_at(activated: u8, tree: ErgoTreeVersion) -> Context<'static> {
        let mut ctx = force_any_val::<Context>();
        ctx.pre_header.version = activated + 1;
        Context {
            tree_version: Cell::new(tree),
            ..ctx
        }
    }

    proptest! {

        #[test]
        fn eval_from_the_activation_left_fold(bools in collection::vec(any::<bool>(), 0..=10)) {
            // from the activation on: the exclusive or (true iff an odd number of trues), also
            // for a tree of version 0
            let expr: Expr = XorOf {input: Expr::Const(bools.clone().into()).into()}.into();
            let ctx = ctx_at(3, ErgoTreeVersion::V0);
            let res = eval_out::<bool>(&expr, &ctx);
            let expected = bools.into_iter().filter(|x| *x).count() & 1 == 1;
            prop_assert_eq!(res, expected);
        }

        #[test]
        fn eval_below_the_activation_distinct_length(bools in collection::vec(any::<bool>(), 0..=10)) {
            // below the activation: the 4.x reading, true iff the collection holds BOTH true
            // and false (count and order independent)
            let expr: Expr = XorOf {input: Expr::Const(bools.clone().into()).into()}.into();
            let ctx = ctx_at(1, ErgoTreeVersion::V0);
            let res = eval_out::<bool>(&expr, &ctx);
            let has_true = bools.iter().any(|x| *x);
            let has_false = bools.iter().any(|x| !*x);
            prop_assert_eq!(res, has_true && has_false);
        }
    }

    /// `[true, true, false]` is true under the 4.x reading (both values present) and false as
    /// an exclusive or (an even number of trues): the activated version decides, not the tree's
    #[test]
    fn eval_below_the_activation_two_trues_one_false_is_true() {
        let bools = vec![true, true, false];
        let expr: Expr = XorOf {
            input: Expr::Const(bools.into()).into(),
        }
        .into();
        let ctx = ctx_at(1, ErgoTreeVersion::V1);
        assert!(eval_out::<bool>(&expr, &ctx));
    }

    #[test]
    fn eval_from_the_activation_two_trues_one_false_is_false() {
        let bools = vec![true, true, false];
        let expr: Expr = XorOf {
            input: Expr::Const(bools.into()).into(),
        }
        .into();
        let ctx = ctx_at(2, ErgoTreeVersion::V0);
        assert!(!eval_out::<bool>(&expr, &ctx));
    }
}

#[cfg(test)]
#[cfg(feature = "arbitrary")]
#[allow(clippy::unwrap_used)]
mod activation_rows {
    use crate::eval::test_util::{eval_body_at, shown};
    use ergotree_ir::ergo_tree::ErgoTreeVersion;

    /// A row: its name in the round's row set, the expression's bytes, the tree version, the activated
    /// version, and the value as `shown` prints it or `ERR` (the cost counter of the measurement is left out:
    /// this crate has no JIT costing)
    type Row = (&'static str, &'static str, u8, u8, &'static str);

    /// `xorOf` on sigma-state 6.0.7 at every pair of activated and tree version sigmastate can hold: below an
    /// activated version of 2 it is "the collection holds both values", from 2 on the exclusive or, whatever
    /// the tree's version (the round's `measure/jvm-act*.txt`, rows `gate|XorOf|*`)
    #[rustfmt::skip]
    const ROWS: &[Row] = &[
        ("gate|XorOf|tft|v0", "ff0d0305", 0, 0, "true"),
        ("gate|XorOf|tft|v1", "ff0d0305", 1, 0, "true"),
        ("gate|XorOf|tt|v0", "ff0d0203", 0, 0, "false"),
        ("gate|XorOf|tt|v1", "ff0d0203", 1, 0, "false"),
        ("gate|XorOf|tf|v0", "ff0d0201", 0, 0, "true"),
        ("gate|XorOf|tf|v1", "ff0d0201", 1, 0, "true"),
        ("gate|XorOf|ttf|v0", "ff0d0303", 0, 0, "true"),
        ("gate|XorOf|ttf|v1", "ff0d0303", 1, 0, "true"),
        ("gate|XorOf|ttt|v0", "ff0d0307", 0, 0, "false"),
        ("gate|XorOf|ttt|v1", "ff0d0307", 1, 0, "false"),
        ("gate|XorOf|ff|v0", "ff0d0200", 0, 0, "false"),
        ("gate|XorOf|ff|v1", "ff0d0200", 1, 0, "false"),
        ("gate|XorOf|t|v0", "ff0d0101", 0, 0, "false"),
        ("gate|XorOf|t|v1", "ff0d0101", 1, 0, "false"),
        ("gate|XorOf|f|v0", "ff0d0100", 0, 0, "false"),
        ("gate|XorOf|f|v1", "ff0d0100", 1, 0, "false"),
        ("gate|XorOf|empty|v0", "ff0d00", 0, 0, "false"),
        ("gate|XorOf|empty|v1", "ff0d00", 1, 0, "false"),
        ("gate|XorOf|tft|v0", "ff0d0305", 0, 1, "true"),
        ("gate|XorOf|tft|v1", "ff0d0305", 1, 1, "true"),
        ("gate|XorOf|tt|v0", "ff0d0203", 0, 1, "false"),
        ("gate|XorOf|tt|v1", "ff0d0203", 1, 1, "false"),
        ("gate|XorOf|tf|v0", "ff0d0201", 0, 1, "true"),
        ("gate|XorOf|tf|v1", "ff0d0201", 1, 1, "true"),
        ("gate|XorOf|ttf|v0", "ff0d0303", 0, 1, "true"),
        ("gate|XorOf|ttf|v1", "ff0d0303", 1, 1, "true"),
        ("gate|XorOf|ttt|v0", "ff0d0307", 0, 1, "false"),
        ("gate|XorOf|ttt|v1", "ff0d0307", 1, 1, "false"),
        ("gate|XorOf|ff|v0", "ff0d0200", 0, 1, "false"),
        ("gate|XorOf|ff|v1", "ff0d0200", 1, 1, "false"),
        ("gate|XorOf|t|v0", "ff0d0101", 0, 1, "false"),
        ("gate|XorOf|t|v1", "ff0d0101", 1, 1, "false"),
        ("gate|XorOf|f|v0", "ff0d0100", 0, 1, "false"),
        ("gate|XorOf|f|v1", "ff0d0100", 1, 1, "false"),
        ("gate|XorOf|empty|v0", "ff0d00", 0, 1, "false"),
        ("gate|XorOf|empty|v1", "ff0d00", 1, 1, "false"),
        ("gate|XorOf|tft|v0", "ff0d0305", 0, 2, "false"),
        ("gate|XorOf|tft|v1", "ff0d0305", 1, 2, "false"),
        ("gate|XorOf|tft|v2", "ff0d0305", 2, 2, "false"),
        ("gate|XorOf|tt|v0", "ff0d0203", 0, 2, "false"),
        ("gate|XorOf|tt|v1", "ff0d0203", 1, 2, "false"),
        ("gate|XorOf|tt|v2", "ff0d0203", 2, 2, "false"),
        ("gate|XorOf|tf|v0", "ff0d0201", 0, 2, "true"),
        ("gate|XorOf|tf|v1", "ff0d0201", 1, 2, "true"),
        ("gate|XorOf|tf|v2", "ff0d0201", 2, 2, "true"),
        ("gate|XorOf|ttf|v0", "ff0d0303", 0, 2, "false"),
        ("gate|XorOf|ttf|v1", "ff0d0303", 1, 2, "false"),
        ("gate|XorOf|ttf|v2", "ff0d0303", 2, 2, "false"),
        ("gate|XorOf|ttt|v0", "ff0d0307", 0, 2, "true"),
        ("gate|XorOf|ttt|v1", "ff0d0307", 1, 2, "true"),
        ("gate|XorOf|ttt|v2", "ff0d0307", 2, 2, "true"),
        ("gate|XorOf|ff|v0", "ff0d0200", 0, 2, "false"),
        ("gate|XorOf|ff|v1", "ff0d0200", 1, 2, "false"),
        ("gate|XorOf|ff|v2", "ff0d0200", 2, 2, "false"),
        ("gate|XorOf|t|v0", "ff0d0101", 0, 2, "true"),
        ("gate|XorOf|t|v1", "ff0d0101", 1, 2, "true"),
        ("gate|XorOf|t|v2", "ff0d0101", 2, 2, "true"),
        ("gate|XorOf|f|v0", "ff0d0100", 0, 2, "false"),
        ("gate|XorOf|f|v1", "ff0d0100", 1, 2, "false"),
        ("gate|XorOf|f|v2", "ff0d0100", 2, 2, "false"),
        ("gate|XorOf|empty|v0", "ff0d00", 0, 2, "false"),
        ("gate|XorOf|empty|v1", "ff0d00", 1, 2, "false"),
        ("gate|XorOf|empty|v2", "ff0d00", 2, 2, "false"),
        ("gate|XorOf|tft|v0", "ff0d0305", 0, 3, "false"),
        ("gate|XorOf|tft|v1", "ff0d0305", 1, 3, "false"),
        ("gate|XorOf|tft|v2", "ff0d0305", 2, 3, "false"),
        ("gate|XorOf|tft|v3", "ff0d0305", 3, 3, "false"),
        ("gate|XorOf|tt|v0", "ff0d0203", 0, 3, "false"),
        ("gate|XorOf|tt|v1", "ff0d0203", 1, 3, "false"),
        ("gate|XorOf|tt|v2", "ff0d0203", 2, 3, "false"),
        ("gate|XorOf|tt|v3", "ff0d0203", 3, 3, "false"),
        ("gate|XorOf|tf|v0", "ff0d0201", 0, 3, "true"),
        ("gate|XorOf|tf|v1", "ff0d0201", 1, 3, "true"),
        ("gate|XorOf|tf|v2", "ff0d0201", 2, 3, "true"),
        ("gate|XorOf|tf|v3", "ff0d0201", 3, 3, "true"),
        ("gate|XorOf|ttf|v0", "ff0d0303", 0, 3, "false"),
        ("gate|XorOf|ttf|v1", "ff0d0303", 1, 3, "false"),
        ("gate|XorOf|ttf|v2", "ff0d0303", 2, 3, "false"),
        ("gate|XorOf|ttf|v3", "ff0d0303", 3, 3, "false"),
        ("gate|XorOf|ttt|v0", "ff0d0307", 0, 3, "true"),
        ("gate|XorOf|ttt|v1", "ff0d0307", 1, 3, "true"),
        ("gate|XorOf|ttt|v2", "ff0d0307", 2, 3, "true"),
        ("gate|XorOf|ttt|v3", "ff0d0307", 3, 3, "true"),
        ("gate|XorOf|ff|v0", "ff0d0200", 0, 3, "false"),
        ("gate|XorOf|ff|v1", "ff0d0200", 1, 3, "false"),
        ("gate|XorOf|ff|v2", "ff0d0200", 2, 3, "false"),
        ("gate|XorOf|ff|v3", "ff0d0200", 3, 3, "false"),
        ("gate|XorOf|t|v0", "ff0d0101", 0, 3, "true"),
        ("gate|XorOf|t|v1", "ff0d0101", 1, 3, "true"),
        ("gate|XorOf|t|v2", "ff0d0101", 2, 3, "true"),
        ("gate|XorOf|t|v3", "ff0d0101", 3, 3, "true"),
        ("gate|XorOf|f|v0", "ff0d0100", 0, 3, "false"),
        ("gate|XorOf|f|v1", "ff0d0100", 1, 3, "false"),
        ("gate|XorOf|f|v2", "ff0d0100", 2, 3, "false"),
        ("gate|XorOf|f|v3", "ff0d0100", 3, 3, "false"),
        ("gate|XorOf|empty|v0", "ff0d00", 0, 3, "false"),
        ("gate|XorOf|empty|v1", "ff0d00", 1, 3, "false"),
        ("gate|XorOf|empty|v2", "ff0d00", 2, 3, "false"),
        ("gate|XorOf|empty|v3", "ff0d00", 3, 3, "false"),
    ];

    #[test]
    fn each_row_is_sigmastates() {
        let mut wrong = alloc::vec::Vec::new();
        for (name, body, version, activated, expected) in ROWS {
            let res = eval_body_at(body, ErgoTreeVersion::from(*version), *activated);
            let got = match &res {
                Ok(v) => shown(v),
                Err(_) => "ERR".into(),
            };
            if got != *expected {
                wrong.push(alloc::format!(
                    "{name} at activated {activated}: expected {expected}, got {got} ({res:?})"
                ));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {} rows:\n{}",
            wrong.len(),
            ROWS.len(),
            wrong.join("\n")
        );
    }
}
