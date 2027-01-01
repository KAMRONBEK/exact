//! `send shown = loadModel("world", "stage", url)` and `send shown = unloadModel("world", "stage")`
//! (LLP 1183.007 L6).

use super::{err, infer, Scope, Shapes, Ty, TypeError};
use contract_syntax::{Expr, File, Span};
use exact_plan::LOADED_MODEL;

const CLIP: &str = "ModelClip";

/// An app's own type keeps its name. Such an app hears only whether a model is shown.
pub(crate) fn declare(file: &File, shapes: &mut Shapes) {
    let own = |name: &str| {
        file.shapes.iter().any(|s| s.name == name) || file.enums.iter().any(|e| e.name == name)
    };
    if own(LOADED_MODEL) || own(CLIP) {
        return;
    }
    let clip = vec![("name".into(), Ty::String), ("duration".into(), Ty::Number)];
    shapes.map.insert(CLIP.into(), clip);
    let clips = Ty::List(Box::new(Ty::Record(CLIP.into())));
    let loaded = vec![("shown".into(), Ty::Bool), ("clips".into(), clips)];
    shapes.map.insert(LOADED_MODEL.into(), loaded);
}

/// Whether `result` is the built-in record and not a type of the app.
fn loaded(result: &Ty, shapes: &Shapes) -> bool {
    *result == Ty::Record(LOADED_MODEL.into()) && !shapes.declared.contains(LOADED_MODEL)
}

/// The parameter types of either send: the canvas whose game reserves the place, the place, and
/// for a load the URL of the converted model.
pub(crate) fn send(
    source: &str,
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    result: &Ty,
    span: Span,
) -> Result<Vec<Ty>, TypeError> {
    let usage = if source == exact_plan::LOAD_MODEL_SEND {
        "`loadModel` takes the name of the game's canvas as a literal, the name of a place and the URL of a converted model: `send shown = loadModel(\"world\", \"stage\", url)`"
    } else {
        "`unloadModel` takes the name of the game's canvas as a literal and the name of a place: `send shown = unloadModel(\"world\", \"stage\")`"
    };
    for arg in args {
        if matches!(arg, Expr::NamedArg(..)) || infer(arg, scope, shapes)? != Ty::String {
            return err("type-model-argument", usage, arg.span());
        }
    }
    if *result != Ty::Bool && !loaded(result, shapes) {
        return err(
            "type-model-argument",
            "`loadModel` answers `true` once the model is on the device, and `unloadModel` answers `false`: declare `mutation shown as shape bool`, or `mutation shown as shape LoadedModel` to hear the model's animations too, in an app with no type of its own of that name",
            span,
        );
    }
    Ok(vec![Ty::String; args.len()])
}
