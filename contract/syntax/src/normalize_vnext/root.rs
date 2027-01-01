//! The root that `app` names.

use crate::ast::File;
use crate::parser::SyntaxError;

/// Move the component that `app Root uses [...]` names to index 0.
pub(crate) fn root_first(file: &mut File) -> Result<(), SyntaxError> {
    let Some(app) = file.names.vnext().and_then(|v| v.app.clone()) else {
        return Ok(());
    };
    let root = (file.components.iter()).position(|c| c.name == app.root && !c.stores.declared);
    let Some(root) = root else {
        return Err(SyntaxError {
            id: "syntax-app-unknown-root",
            message: format!(
                "`app {}` names no component declared in this file",
                app.root
            ),
            span: app.span,
        });
    };
    file.components[..=root].rotate_right(1);
    Ok(())
}
