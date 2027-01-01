/* Typed C11 suite program for `http_transfer` (LLP 1279 step 5b). */
#include "exact_types.h"

typedef struct {
    uint64_t wait_start_call;
    char found_state[32];
    size_t found_state_len;
} App;

static void on_transfer_event(exact_runtime *rt, const exact_transfer_event *ev, void *ud) {
    App *app = (App *)ud;
    if (app->wait_start_call && ev->kind == EXACT_TRANSFER_EVENT_COMPLETED
        && exact_str_eq_cstr(ev->id, "bg-1")) {
        exact_call *call = exact_call_by_id(rt, app->wait_start_call);
        app->wait_start_call = 0u;
        if (!call) return;
        exact_buf msg;
        exact_buf_init(&msg);
        exact_buf_append(&msg, (const uint8_t *)ev->id.data, ev->id.len);
        exact_buf_push(&msg, ':');
        exact_buf_fmt_u64(&msg, ev->has_status ? ev->status : 200u);
        exact_buf_push(&msg, ':');
        exact_buf_fmt_u64(&msg, ev->bytes_done);
        exact_answer_transferOp(call, exact_buf_as_str(&msg));
        exact_buf_free(&msg);
    }
}

static void on_start_reply(exact_call *call, const exact_transfer_reply *rep, void *ud) {
    App *app = (App *)ud;
    if (!rep->ok) {
        app->wait_start_call = 0u;
        exact_fail_str(call, rep->code, rep->message);
    }
}

static void on_found_read(exact_call *call, const exact_svc_reply *rep, void *ud) {
    App *app = (App *)ud;
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_buf msg;
    exact_buf_init(&msg);
    exact_buf_cstr(&msg, "found:");
    exact_buf_append(&msg, (const uint8_t *)app->found_state, app->found_state_len);
    exact_buf_push(&msg, ':');
    if (rep->has_data && rep->data.length) exact_buf_append(&msg, rep->data.data, rep->data.length);
    exact_answer_transferOp(call, exact_buf_as_str(&msg));
    exact_buf_free(&msg);
}

static void on_status_reply(exact_call *call, const exact_transfer_reply *rep, void *ud) {
    App *app = (App *)ud;
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    bool found = false;
    exact_transfer_info info;
    if (!exact_transfer_decode_opt_info(exact_call_runtime(call), rep->value, &found, &info)
        || !found) {
        exact_fail(call, "E_MISSING", "missing");
        return;
    }
    app->found_state_len = info.state.len < sizeof(app->found_state) ? info.state.len : 0u;
    if (app->found_state_len) memcpy(app->found_state, info.state.data, app->found_state_len);
    exact_file_send(
        call, EXACT_FILE_PRIVATE_READ, "archive.bin", NULL, 0u, NULL, 0u,
        on_found_read, NULL, app);
}

static void on_cancel_done(exact_call *call, const exact_transfer_reply *rep, void *ud) {
    (void)ud;
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_answer_transferOp(call, exact_str_lit("cancelled"));
}

static void on_cancel_started(exact_call *call, const exact_transfer_reply *rep, void *ud) {
    (void)ud;
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    exact_transfer_cancel(call, "bg-2", on_cancel_done, NULL, NULL);
}

static void app_open(App *app, exact_runtime *rt) {
    exact_transfer_on_event(rt, on_transfer_event, NULL, app);
}

static void transferOp(App *app, exact_call *call, exact_str op) {
    if (exact_str_eq_cstr(op, "start")) {
        app->wait_start_call = exact_call_id(call);
        const exact_transfer_opts opts = {
            .id = "bg-1",
            .url = "https://api.example.test/archive.bin",
            .file_path = "archive.bin",
        };
        exact_transfer_start(call, &opts, on_start_reply, NULL, app);
    } else if (exact_str_eq_cstr(op, "find")) {
        exact_transfer_status(call, "bg-1", on_status_reply, NULL, app);
    } else {
        const exact_transfer_opts opts = {
            .id = "bg-2",
            .url = "https://api.example.test/slow.bin",
            .file_path = "slow.bin",
        };
        exact_transfer_start(call, &opts, on_cancel_started, NULL, app);
    }
}

EXACT_EXPORT_APP(App, app_open, NULL, transferOp);
