//! Conformance tests for the bitwise and shift infix operators.
//!
//! The reference compiler (sigmastate, checked against the v6.0.8 node jar)
//! parses and types `&`, `|`, `^`, `~`, `<<`, `>>`, `>>>` but refuses to build
//! a tree from them: `Don't know how to buildNode(BitOp(...))`. Nodes cannot
//! evaluate a `BitOp` or `BitInversion` tree either, so a script compiled from
//! one could never be spent. The only form that compiles is `^` on two
//! Booleans, which becomes `BinXor`.
//!
//! This compiler does the same: every other use is a compile error, also in
//! a `val` that is never used.

use ergoscript_compiler::compiler::{compile, compile_expr, CompileError};
use ergoscript_compiler::script_env::ScriptEnv;
use ergotree_ir::mir::bin_op::{BinOpKind, LogicalOp};
use ergotree_ir::mir::expr::Expr;
use ergotree_ir::serialization::SigmaSerializable;

fn assert_refused(src: &str) {
    match compile_expr(src, ScriptEnv::new()) {
        Err(e) => {
            let msg = e.pretty_desc(src);
            assert!(msg.contains("is not supported here"), "{:?}: {}", src, msg);
        }
        Ok(e) => panic!("expected a compile error for {:?}, got {:?}", src, e),
    }
}

fn tree_hex(src: &str) -> String {
    let tree = compile(src, ScriptEnv::new())
        .unwrap_or_else(|e| panic!("compile failed for {:?}: {:?}", src, e));
    let bytes = tree
        .sigma_serialize_bytes()
        .unwrap_or_else(|e| panic!("serialize failed for {:?}: {:?}", src, e));
    base16::encode_lower(&bytes)
}

/// Sources that used to compile to `BitOp` / `BitInversion` trees.
#[test]
fn numeric_bitwise_and_shift_are_refused() {
    for src in [
        // &, |, ^
        "{ val a: Long = HEIGHT.toLong; val b: Long = 10L; a & b }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 10L; a | b }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 10L; a ^ b }",
        "{ val a: Int = HEIGHT; val b: Int = 10; a & b }",
        // ~
        "{ val a: Long = HEIGHT.toLong; ~a }",
        "{ val a: Int = HEIGHT; ~a }",
        "{ val a: Long = HEIGHT.toLong; ~~a }",
        // mixed with other operators
        "{ val a: Long = HEIGHT.toLong; val b: Long = 2L; val c: Long = 4L; a | b & c }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 2L; val c: Long = 4L; val d: Long = 8L; a | b ^ c & d }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 2L; a & b + a }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 2L; ~a & b }",
        // <<, >>, >>>
        "{ val a: Long = HEIGHT.toLong; val b: Long = 4L; a << b }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 4L; a >> b }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 4L; a >>> b }",
        "{ val a: Int = HEIGHT; val b: Int = 4; a << b }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = 2L; val c: Long = 5L; a << b > c }",
        "{ val a: Long = HEIGHT.toLong; val b: Long = HEIGHT.toLong; val c: Long = 2L; a << b + c }",
    ] {
        assert_refused(src);
    }
}

/// The sources run against the v6.0.8 reference compiler, which refused each.
#[test]
fn sources_the_reference_refuses_are_refused() {
    for src in [
        "{ val a = getVar[Int](1).get; val b = getVar[Int](2).get; sigmaProp((a & b) == 0) }",
        "{ val a = getVar[Int](1).get; val b = getVar[Int](2).get; sigmaProp((a | b) == 0) }",
        "{ val a = getVar[Int](1).get; val b = getVar[Int](2).get; sigmaProp((a ^ b) == 0) }",
        "{ val a = getVar[Int](1).get; sigmaProp(~a == 0) }",
        "{ val a = getVar[Int](1).get.toLong; sigmaProp((a & 3L) == 0L) }",
        "{ val a = getVar[Boolean](1).get; val b = getVar[Boolean](2).get; sigmaProp(a & b) }",
        "{ val a = getVar[Boolean](1).get; val b = getVar[Boolean](2).get; sigmaProp(a | b) }",
        "{ val a = getVar[Int](1).get; sigmaProp((a << 2) == 0) }",
        "{ val a = getVar[Int](1).get; sigmaProp((a >> 2) == 0) }",
        "{ val a = getVar[Int](1).get; sigmaProp((a >>> 2) == 0) }",
        // constant operands are refused too, not folded
        "{ sigmaProp(HEIGHT > (12 & 3)) }",
        "{ sigmaProp(HEIGHT > ~5) }",
        // an unused val is still refused
        "{ val x = HEIGHT & 1; sigmaProp(HEIGHT > 0) }",
        "{ val x = ~HEIGHT; sigmaProp(HEIGHT > 0) }",
        "{ val x = HEIGHT << 2; sigmaProp(HEIGHT > 0) }",
        // `^` with a SigmaProp operand
        "{ val p = getVar[SigmaProp](1).get; val a = getVar[Boolean](2).get; sigmaProp(p ^ a) }",
        "{ val p = getVar[SigmaProp](1).get; val a = getVar[Boolean](2).get; sigmaProp(a ^ p) }",
    ] {
        assert_refused(src);
    }
}

#[test]
fn refusal_names_the_operator() {
    let src = "{ val a: Int = HEIGHT; val b: Int = 10; a & b }";
    let err = compile_expr(src, ScriptEnv::new()).unwrap_err();
    let msg = err.pretty_desc(src);
    assert!(msg.contains("operator `&` is not supported"), "{}", msg);
}

#[test]
fn boolean_xor_is_logical_xor() {
    let e = compile_expr(
        "{ val a = getVar[Boolean](1).get; val b = getVar[Boolean](2).get; a ^ b }",
        ScriptEnv::new(),
    )
    .unwrap();
    match e {
        Expr::BinOp(bin) => assert_eq!(bin.expr.kind, BinOpKind::Logical(LogicalOp::Xor)),
        other => panic!("expected BinOp, got {:?}", other),
    }
}

/// Bytes from the v6.0.8 reference compiler, tree version 0.
#[test]
fn boolean_xor_matches_the_reference_bytes() {
    assert_eq!(
        tree_hex(
            "{ val a = getVar[Boolean](1).get; val b = getVar[Boolean](2).get; sigmaProp(a ^ b) }"
        ),
        "1000d1f4e4e30101e4e30201"
    );
    // two Boolean constants: the reference folds the `^`
    assert_eq!(
        tree_hex("{ sigmaProp((true ^ false) && HEIGHT > 0) }"),
        "100201010400d1ed730091a37301"
    );
    // an unused Boolean `^` compiles, as it does in the reference
    assert_eq!(
        tree_hex("{ val a = getVar[Boolean](1).get; val x = a ^ true; sigmaProp(HEIGHT > 0) }"),
        "10010400d191a37300"
    );
}

/// The reference rewrites `^` when an operand is a constant, a repeat or a
/// negation of the other. Bytes from the v6.0.8 reference compiler, tree
/// version 0.
#[test]
fn boolean_xor_rewrites_match_the_reference_bytes() {
    let a = "{ val a = getVar[Boolean](1).get; ";
    for (expr, reference) in [
        ("a ^ true", "1000d1efe4e30101"), // !a
        ("true ^ a", "1000d1efe4e30101"), // !a
        ("a ^ false", "1000d1e4e30101"),  // a
        ("false ^ a", "1000d1e4e30101"),  // a
        ("a ^ a", "10010100d17300"),      // false
        ("a ^ !a", "10010101d17300"),     // true
        ("!a ^ a", "10010101d17300"),     // true
        ("true ^ !a", "1000d1e4e30101"),  // !(!a) is a
        ("!a ^ true", "1000d1e4e30101"),  // a
    ] {
        let src = format!("{}sigmaProp({}) }}", a, expr);
        assert_eq!(tree_hex(&src), reference, "{}", expr);
    }
    assert_eq!(
        tree_hex("{ sigmaProp(getVar[Boolean](1).get ^ getVar[Boolean](1).get) }"),
        "10010100d17300"
    );
    // `^ true` on a comparison: the negation flips an ordering, and stays a
    // LogicalNot on `==` and `&&`
    for (src, reference) in [
        ("{ sigmaProp((HEIGHT > 5) ^ true) }", "1001040ad190a37300"),
        ("{ sigmaProp(true ^ (HEIGHT < 5)) }", "1001040ad192a37300"),
        ("{ sigmaProp((HEIGHT >= 5) ^ true) }", "1001040ad18fa37300"),
        ("{ sigmaProp((HEIGHT <= 5) ^ true) }", "1001040ad191a37300"),
        (
            "{ sigmaProp((HEIGHT == 5) ^ true) }",
            "1001040ad1ef93a37300",
        ),
        (
            "{ val a = getVar[Boolean](1).get; sigmaProp((a && HEIGHT > 5) ^ true) }",
            "1001040ad1efede4e3010191a37300",
        ),
    ] {
        assert_eq!(tree_hex(src), reference, "{}", src);
    }
}

/// `bitwiseOr` is a v6 method. `compile` emits a v0 tree, which cannot carry
/// it; the reference refuses the source at tree version 0. This used to come
/// back as a tree that no parser could read.
#[test]
fn v6_method_in_a_v0_tree_is_refused() {
    let src =
        "{ val a = getVar[Int](1).get; val b = getVar[Int](2).get; sigmaProp(a.bitwiseOr(b) == 0) }";
    match compile(src, ScriptEnv::new()) {
        Err(CompileError::ErgoTreeError(_)) => {}
        other => panic!("expected an ErgoTree error, got {:?}", other),
    }
}
