use std::path::Path;

/// Open a package as the program of its presenter does.
pub(in crate::ops::linux) fn open(
    app: &super::super::api::App,
    plan: &exact_plan::Plan,
    worker: &Path,
) -> Result<(), String> {
    use super::super::api::{self, DataWindow, MotionWindow as Window, Provider::*};
    use sha2::{Digest, Sha256};
    let bytes = api::encode(app, plan)?;
    let provider = app.provider(plan);
    match provider {
        // Plain programs link no parser for gestures and none for a data provider.
        Plain | Commands | Transfer => api::decode_desktop::<false, false>(&bytes).map(drop),
        Motion | MotionWindow(Window::Commands) => {
            api::decode_desktop::<true, false>(&bytes).map(drop)
        }
        ScriptHttp | DataTransfer(DataWindow::ScriptHttp) => {
            api::script::decode_sending::<false>(&bytes, provider).map(drop)
        }
        ScriptActor => api::script::decode_actor(&bytes).map(drop),
        AppCode | AppCodeHttp => api::app_code::decode_window::<true>(&bytes, provider).map(drop),
        ScriptAppCode => {
            api::app_code::decode_script_window::<true>(&bytes, provider, false).map(drop)
        }
        ScriptAppCodeHttp => {
            api::app_code::decode_script_window::<true>(&bytes, provider, true).map(drop)
        }
        DataTransfer(DataWindow::Script) => {
            api::script::decode_window::<false>(&bytes, provider).map(drop)
        }
        Local | Reads | Sends | LocalCommands | ReadsCommands | SendsCommands | DataTransfer(_) => {
            api::decode_desktop::<false, true>(&bytes).map(drop)
        }
        MotionWindow(Window::Local | Window::Reads | Window::Sends) => {
            api::decode_desktop::<true, true>(&bytes).map(drop)
        }
        Script | Documents => api::script::decode_window::<false>(&bytes, provider).map(drop),
        MotionWindow(Window::Script | Window::Documents) => {
            api::script::decode_window::<true>(&bytes, provider).map(drop)
        }
        MotionWindow(Window::ScriptHttp) => {
            api::script::decode_sending::<true>(&bytes, provider).map(drop)
        }
        MotionWindow(Window::Origin) => api::origin::decode_moving(&bytes).map(drop),
        Origin | OriginCommands => api::origin::decode(&bytes).map(drop),
        OriginScript => api::origin::decode_script(&bytes).map(drop),
        OriginScriptHttp => api::origin::decode_sending(&bytes).map(drop),
        OriginScriptActor => api::origin::decode_actor(&bytes).map(drop),
        MotionWindow(Window::Account | Window::AccountScript) => {
            api::account::decode_with_plan::<true>(&bytes).map(drop)
        }
        Account | AccountCommands | AccountScript => api::account::decode(&bytes).map(drop),
        Providers if matches!(app.payload, Some(api::Payload::Account(_))) => {
            api::account::decode_with_plan::<true>(&bytes).map(drop)
        }
        Providers => api::providers::decode(&bytes, Sha256::digest(&bytes).into()).map(drop),
        Activities => api::activity::decode(&bytes).map(drop),
        ActivityQueries => api::activity::decode_queries(&bytes, worker).map(drop),
        DrawingActivities => {
            let checksum = bytes.first_chunk().unwrap();
            drawing().decode(&bytes, checksum, worker).map(drop)
        }
        Queries | TimedQueries | QueryCommands => {
            api::live::decode(&bytes, worker, provider).map(drop)
        }
        Facts | TimedFacts | TimedCommands => api::delivery::decode_for(&bytes, provider).map(drop),
        Live => api::delivery::decode_live(&bytes).map(drop),
        Regions => api::regions::decode(&bytes).map(drop),
        World(_) => api::decode(&bytes).map(drop),
    }
}

pub(in crate::ops::linux) fn drawing() -> super::super::api::activity::Drawing {
    super::super::api::activity::Drawing {
        drawers: vec![("chart".into(), 1)],
        projector: None,
        artwork: None,
    }
}
