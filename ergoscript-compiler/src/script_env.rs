//! Compilation environment

use std::collections::HashMap;

use ergotree_ir::mir::constant::Constant;

/// Constants substituted for identifiers during compilation.
///
/// Bindings are case-sensitive and take precedence over built-in identifiers
/// such as `HEIGHT`. The compiler uses the constant's type and value directly.
/// Arithmetic currently requires either two `Int` operands or two `Long` operands.
/// Literals and keywords cannot be overridden.
///
/// ```
/// use ergoscript_compiler::{compiler::compile_expr, script_env::ScriptEnv};
///
/// let mut env = ScriptEnv::new();
/// env.insert("delay", 10i32.into());
/// assert_eq!(
///     compile_expr("HEIGHT + delay", env).unwrap(),
///     compile_expr("HEIGHT + 10", ScriptEnv::new()).unwrap(),
/// );
/// ```
pub struct ScriptEnv(HashMap<String, Constant>);

impl Default for ScriptEnv {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptEnv {
    /// Empty environment
    pub fn new() -> Self {
        ScriptEnv(HashMap::new())
    }

    /// Binds an identifier, returning its previous constant if it was already bound.
    pub fn insert(&mut self, ident: impl Into<String>, value: Constant) -> Option<Constant> {
        self.0.insert(ident.into(), value)
    }

    /// Returns the [`Constant`] bound to this identifier, if any.
    pub fn get(&self, ident: &str) -> Option<&Constant> {
        self.0.get(ident)
    }
}
