//! ErgoScript compiler

use super::binder::BinderError;
use super::hir::HirLoweringError;
use crate::ast;
use crate::binder::Binder;
use crate::hir;
use crate::mir;
use crate::parser::parse_error::ParseError;
use crate::script_env::ScriptEnv;
use crate::type_infer::assign_type;
use crate::type_infer::TypeInferenceError;
use std::convert::TryInto;

extern crate derive_more;
use derive_more::From;
use ergotree_ir::ergo_tree::ErgoTree;
use ergotree_ir::ergo_tree::ErgoTreeError;
use ergotree_ir::type_check::TypeCheckError;
use mir::lower::MirLoweringError;

/// Compilation errors
#[derive(Debug, PartialEq, Eq, From)]
pub enum CompileError {
    /// Parser error
    ParseError(Vec<ParseError>),
    /// Error on AST to HIR lowering
    HirLoweringError(HirLoweringError),
    /// Error on binder pass
    BinderError(BinderError),
    /// Error on type inference pass
    TypeInferenceError(TypeInferenceError),
    /// Error on HIT to MIR lowering
    MirLoweringError(MirLoweringError),
    /// Error on type checking
    TypeCheckError(TypeCheckError),
    /// ErgoTree error
    ErgoTreeError(ErgoTreeError),
}

impl CompileError {
    /// Pretty formatted error with CST/AST/IR, etc.
    pub fn pretty_desc(&self, source: &str) -> String {
        match self {
            CompileError::ParseError(errors) => {
                errors.iter().map(|e| e.pretty_desc(source)).collect()
            }
            CompileError::HirLoweringError(e) => e.pretty_desc(source),
            CompileError::BinderError(e) => e.pretty_desc(source),
            CompileError::TypeInferenceError(e) => e.pretty_desc(source),
            CompileError::MirLoweringError(e) => e.pretty_desc(source),
            CompileError::TypeCheckError(e) => e.pretty_desc(),
            CompileError::ErgoTreeError(e) => format!("{:?}", e),
        }
    }
}

/// Compiles given source code to [`ergotree_ir::mir::expr::Expr`], or returns an error
pub fn compile_expr(
    source: &str,
    env: ScriptEnv,
) -> Result<ergotree_ir::mir::expr::Expr, CompileError> {
    let hir = compile_hir(source)?;
    let binder = Binder::new(env);
    let bind = binder.bind(hir)?;
    let typed = assign_type(bind)?;
    let mir = mir::lower::lower(typed)?;
    let res = ergotree_ir::type_check::type_check(mir)?;
    Ok(res)
}

/// Compiles given source code to [`ErgoTree`], or returns an error
pub fn compile(source: &str, env: ScriptEnv) -> Result<ErgoTree, CompileError> {
    let expr = compile_expr(source, env)?;
    Ok(expr.try_into()?)
}

pub(crate) fn compile_hir(source: &str) -> Result<hir::Expr, CompileError> {
    let parse = super::parser::parse(source);
    if !parse.errors.is_empty() {
        return Err(CompileError::ParseError(parse.errors));
    }
    let syntax = parse.syntax();
    let root = ast::Root::cast(syntax).unwrap();
    let hir = hir::lower(root)?;
    Ok(hir)
}

#[cfg(test)]
fn check(input: &str, expected_tree: expect_test::Expect) {
    let res = compile_expr(input, ScriptEnv::new());

    let expected_out = res
        .map(|tree| tree.debug_tree())
        .unwrap_or_else(|e| e.pretty_desc(input));
    expected_tree.assert_eq(&expected_out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ergotree_ir::mir::{constant::Constant, expr::Expr};
    use ergotree_ir::serialization::SigmaSerializable;
    use ergotree_ir::sigma_protocol::sigma_boolean::SigmaBoolean;
    use expect_test::expect;

    fn with_binding(name: &str, value: Constant) -> ScriptEnv {
        let mut env = ScriptEnv::new();
        env.insert(name, value);
        env
    }

    #[test]
    fn environment_preserves_constant_types_and_values() {
        for value in [
            Constant::from(i8::MIN),
            i16::MAX.into(),
            i32::MIN.into(),
            i64::MAX.into(),
            false.into(),
            vec![0u8, 128, 255].into(),
            (42i32, true).into(),
        ] {
            let expr = compile_expr("x", with_binding("x", value.clone())).unwrap();
            assert_eq!(expr, Expr::Const(value));
        }
    }

    #[test]
    fn bound_expressions_match_scala() {
        // sigma-state 6.0.10, VersionContext.withVersions(0, 0)
        // ValueSerializer.serialize(compiler.compile(Map("x" -> 123), "HEIGHT + x").buildTree)
        let expr = compile_expr("HEIGHT + x", with_binding("x", 123i32.into())).unwrap();
        assert_eq!(
            expr.sigma_serialize_bytes().unwrap(),
            [0x9a, 0xa3, 0x04, 0xf6, 0x01]
        );

        // ErgoTree.fromProposition for policy = CSigmaProp(TrivialProp(flag)).
        for (flag, opcode) in [(false, 0xd2), (true, 0xd3)] {
            let value = Constant::from(SigmaBoolean::TrivialProp(flag));
            let tree = compile("policy", with_binding("policy", value.clone())).unwrap();
            let bytes = tree.sigma_serialize_bytes().unwrap();
            assert_eq!(bytes, [0x00, 0x08, opcode]);
            let parsed = ErgoTree::sigma_parse_bytes(&bytes).unwrap();
            assert_eq!(parsed.proposition().unwrap(), Expr::Const(value));
        }
    }

    #[test]
    fn latest_binding_precedes_builtins_and_is_case_sensitive() {
        let mut env = ScriptEnv::new();
        assert_eq!(env.insert("HEIGHT", 1i32.into()), None);
        assert_eq!(env.insert("HEIGHT", 2i64.into()), Some(1i32.into()));
        assert_eq!(env.get("HEIGHT"), Some(&2i64.into()));
        assert_eq!(env.get("height"), None);
        assert_eq!(
            compile_expr("HEIGHT", env).unwrap(),
            Expr::Const(2i64.into())
        );
        assert!(compile_expr("height", with_binding("HEIGHT", 1i32.into())).is_err());
    }

    #[test]
    fn nested_operands_bind_just_like_source_literals() {
        let mut env = with_binding("x", 2i32.into());
        env.insert("y", 3i32.into());
        assert_eq!(
            compile_expr("x + HEIGHT - x * y / x", env).unwrap(),
            compile_expr("2 + HEIGHT - 2 * 3 / 2", ScriptEnv::new()).unwrap(),
        );
        assert_eq!(
            compile_expr("amount + 1L", with_binding("amount", 7i64.into())).unwrap(),
            compile_expr("7L + 1L", ScriptEnv::new()).unwrap(),
        );
    }

    #[test]
    fn unsupported_bound_arithmetic_is_rejected_even_below_the_root() {
        for (source, value) in [
            ("x + x", true.into()),
            ("x * x", vec![1u8, 2].into()),
            ("HEIGHT + x + HEIGHT", 1i64.into()),
            ("1 + 2 / x", false.into()),
        ] {
            assert!(matches!(
                compile_expr(source, with_binding("x", value)),
                Err(CompileError::TypeInferenceError(_))
            ));
        }
        assert!(matches!(
            compile_expr("x + missing + 1", with_binding("x", 1i32.into())),
            Err(CompileError::BinderError(_))
        ));
    }

    #[test]
    fn bindings_cannot_turn_unsupported_syntax_into_identifiers() {
        for source in ["x(1)", "val x = 1\nx", "x val y = 1", "-x x"] {
            assert!(
                compile_expr(source, with_binding("x", 1i32.into())).is_err(),
                "{source}"
            );
        }
        for name in ["true", "false", "null", "if", "else"] {
            assert!(
                compile_expr(name, with_binding(name, 1i32.into())).is_err(),
                "{name}"
            );
        }
    }

    #[test]
    fn test_height() {
        check(
            "HEIGHT",
            expect![[r#"
                GlobalVars(
                    Height,
                )"#]],
        );
    }

    #[test]
    fn test_parser_error() {
        check(
            "HSB.HEIGHT",
            expect![[r#"
                error: expected ‘+’, ‘-’, ‘*’, ‘/’, ‘val’, number, number, identifier, ‘-’ or ‘(’, but found an unrecognized token
                line: 1
                HSB.HEIGHT
                  ^^"#]],
        );
    }
}
