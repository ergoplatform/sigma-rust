use super::Expr;
use super::ExprKind;

/// Visit each expression once, after its operands have been rewritten.
pub fn rewrite<E>(expr: &mut Expr, f: &impl Fn(&mut Expr) -> Result<(), E>) -> Result<(), E> {
    match &mut expr.kind {
        ExprKind::Binary(binary) => {
            rewrite(&mut binary.lhs, f)?;
            rewrite(&mut binary.rhs, f)?;
        }
        ExprKind::GlobalVars(_) | ExprKind::Literal(_) | ExprKind::Ident(_) => {}
    }
    f(expr)
}
