use rowan::TextRange;

use crate::error::pretty_error_desc;
use crate::hir;
use crate::hir::Expr;
use crate::hir::ExprKind;
use crate::hir::GlobalVars;
use crate::script_env::ScriptEnv;

#[derive(Debug, PartialEq, Eq)]
pub struct BinderError {
    msg: String,
    span: TextRange,
}

impl BinderError {
    pub fn new(msg: String, span: TextRange) -> Self {
        Self { msg, span }
    }

    pub fn pretty_desc(&self, source: &str) -> String {
        pretty_error_desc(source, self.span, &self.msg)
    }
}

pub struct Binder {
    env: ScriptEnv,
}

impl Binder {
    pub fn new(env: ScriptEnv) -> Self {
        Binder { env }
    }

    pub fn bind(&self, mut expr: Expr) -> Result<Expr, BinderError> {
        hir::rewrite(&mut expr, &|e| {
            let ExprKind::Ident(ident) = &e.kind else {
                return Ok(());
            };
            // The current lexer also emits Ident for these ErgoScript keywords
            // and literals. They must never resolve to environment constants.
            if matches!(
                ident.as_str(),
                "case"
                    | "else"
                    | "false"
                    | "function"
                    | "if"
                    | "match"
                    | "null"
                    | "return"
                    | "then"
                    | "true"
            ) {
                return Err(BinderError::new(
                    format!("Expected an identifier, found {ident}"),
                    e.span,
                ));
            }
            if let Some(value) = self.env.get(ident) {
                *e = Expr::constant(value.clone(), e.span);
            } else if ident == "HEIGHT" {
                let height = GlobalVars::Height;
                e.tpe = Some(height.tpe());
                e.kind = height.into();
            } else {
                return Err(BinderError::new(
                    format!("Unresolved identifier: {ident}"),
                    e.span,
                ));
            }
            Ok(())
        })?;
        Ok(expr)
    }
}
