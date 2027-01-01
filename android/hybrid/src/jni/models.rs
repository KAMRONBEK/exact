use super::*;
use exact_core_engine::ModelSend;

#[derive(Default)]
pub(crate) struct ModelRequests {
    next: i64,
    pending: std::collections::HashMap<i64, Box<ModelSend>>,
}

session_jni!(Java_exact_android_WorldModelNative_take(
    env, session: &mut Session
) -> JObjectArray, fallback(ptr::null_mut()) {
    let Some(send) = session.engine.pop_model_send() else {
        return ptr::null_mut();
    };
    let requests = &mut session.models;
    requests.next += 1;
    let id = requests.next;
    let mut fields = vec![id.to_string()];
    if let Some((node, generation)) = session.engine.model_target(&send) {
        fields.extend([(node as i32).to_string(), (generation as i32).to_string(), send.place.clone()]);
        fields.extend(send.url.iter().cloned());
    }
    requests.pending.insert(id, send);
    new_string_array(env, &fields)
});

session_jni!(Java_exact_android_WorldModelNative_answer(
    env, session: &mut Session, id: JLong, clips: JString, error: JString,
) -> (), fallback(()) {
    if let Some(send) = session.models.pending.remove(&id) {
        let result = if !error.is_null() {
            Err(read_jstring(env, error))
        } else if clips.is_null() {
            Ok(None)
        } else {
            serde_json::from_str(&read_jstring(env, clips))
                .map(Some)
                .map_err(|_| "The world returned invalid model animations.".to_owned())
        };
        session.engine.answer_model_with_clips(send, result);
    }
});
