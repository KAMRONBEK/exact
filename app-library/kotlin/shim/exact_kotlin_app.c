/* Shared JNI shim core for Kotlin app libraries on Android ART and HotSpot JVM
 * (LLP 1279 D1, D2, D6).
 *
 * Compiled directly for production `app.kt` (exporting `exact_library_kotlin`), and included under
 * `EXACT_KOTLIN_SHIM_CORE_ONLY` by `exact_kotlin_jni.c` for fixture tests.
 *
 * Threading: each native thread attaches to the JVM/ART once as a daemon and detaches only in its
 * pthread TLS exit destructor, never in `close`, so concurrent openings on one thread never detach
 * each other and Java-owned threads are never detached. */
#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#include "exact_library.h"

#include <jni.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <io.h>
#else
#include <unistd.h>
#endif

#define OUT_SHRINK_THRESHOLD 262144

/* Process-level fallback VM (used on desktop JVM where `exact_platform.java_vm` is null). */
static _Atomic(JavaVM *) g_loaded_vm = NULL;

#ifdef EXACT_KOTLIN_SHIM_CORE_ONLY
/* Tracks per-opening and direct-TLS global refs in fixture tests. */
static _Atomic(int64_t) g_open_global_refs = 0;
static _Atomic(int32_t) g_last_mid_open_closed = -1;
#define TRACK_GLOBAL_REF_ADD() atomic_fetch_add_explicit(&g_open_global_refs, 1, memory_order_relaxed)
#define TRACK_GLOBAL_REF_SUB() atomic_fetch_sub_explicit(&g_open_global_refs, 1, memory_order_relaxed)
#else
#define TRACK_GLOBAL_REF_ADD() ((void)0)
#define TRACK_GLOBAL_REF_SUB() ((void)0)
#endif

static pthread_once_t g_attach_key_once = PTHREAD_ONCE_INIT;
static pthread_key_t g_attach_key;
static bool g_attach_key_ready = false;

static void detach_on_thread_exit(void *raw) {
    JavaVM *vm = (JavaVM *)raw;
    if (vm != NULL) {
        (*vm)->DetachCurrentThread(vm);
    }
}

static void init_attach_key(void) {
    g_attach_key_ready = (pthread_key_create(&g_attach_key, detach_on_thread_exit) == 0);
}

static jint attach_as_daemon(JavaVM *vm, JNIEnv **env) {
#ifdef __ANDROID__
    return (*vm)->AttachCurrentThreadAsDaemon(vm, env, NULL);
#else
    void *raw = NULL;
    jint rc = (*vm)->AttachCurrentThreadAsDaemon(vm, &raw, NULL);
    *env = (JNIEnv *)raw;
    return rc;
#endif
}

static JNIEnv *ensure_thread_attached(JavaVM *vm) {
    if (vm == NULL) return NULL;
    void *raw = NULL;
    jint rc = (*vm)->GetEnv(vm, &raw, JNI_VERSION_1_6);
    if (rc == JNI_OK) return (JNIEnv *)raw;
    if (rc != JNI_EDETACHED) return NULL;

    pthread_once(&g_attach_key_once, init_attach_key);
    if (!g_attach_key_ready) return NULL;

    JNIEnv *env = NULL;
    if (attach_as_daemon(vm, &env) != JNI_OK || env == NULL) return NULL;
    if (pthread_setspecific(g_attach_key, (void *)vm) != 0) {
        (*vm)->DetachCurrentThread(vm);
        return NULL;
    }
    return env;
}

static JavaVM *get_default_vm(void) {
    JavaVM *vm = atomic_load_explicit(&g_loaded_vm, memory_order_acquire);
    if (vm != NULL) return vm;
#if !defined(__ANDROID__) && !defined(EXACT_KOTLIN_HOSTLESS_DLOPEN)
    jsize count = 0;
    if (JNI_GetCreatedJavaVMs(&vm, 1, &count) == JNI_OK && count > 0 && vm != NULL) {
        return vm;
    }
#endif
    return NULL;
}

static bool clear_if_exception(JNIEnv *env) {
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        return true;
    }
    return false;
}

static jmethodID get_method_id(JNIEnv *env, jclass cls, const char *name, const char *sig) {
    if (cls == NULL) return NULL;
    jmethodID mid = (*env)->GetMethodID(env, cls, name, sig);
    return clear_if_exception(env) ? NULL : mid;
}

static jmethodID get_static_method_id(JNIEnv *env, jclass cls, const char *name, const char *sig) {
    if (cls == NULL) return NULL;
    jmethodID mid = (*env)->GetStaticMethodID(env, cls, name, sig);
    return clear_if_exception(env) ? NULL : mid;
}

/* Reference-counted 8-byte-aligned IBSL v1 slab allocated for `EXACT_ANSWER_VIEW` and direct
 * `Table<R>` returns, allowing zero-copy passback and O(1) `drop_view`. */
typedef struct {
    _Atomic(size_t) refs;
    size_t length;
    _Alignas(8) uint8_t data[];
} exact_kt_slab_t;

static exact_kt_slab_t *exact_kt_slab_alloc(const uint8_t *src, size_t len) {
    exact_kt_slab_t *s = NULL;
    size_t total = offsetof(exact_kt_slab_t, data) + (len ? len : 1u);
    if (posix_memalign((void **)&s, 8, total) != 0 || s == NULL) return NULL;
    atomic_init(&s->refs, 1);
    s->length = len;
    if (len > 0 && src != NULL) memcpy(s->data, src, len);
    return s;
}

static inline void exact_kt_slab_retain(exact_kt_slab_t *s) {
    if (s != NULL) atomic_fetch_add_explicit(&s->refs, 1, memory_order_relaxed);
}

static void kotlin_drop_view(uint64_t handle) {
    exact_kt_slab_t *s = (exact_kt_slab_t *)(uintptr_t)handle;
    if (s == NULL) return;
    if (atomic_fetch_sub_explicit(&s->refs, 1, memory_order_acq_rel) == 1) {
        free(s);
    }
}

static void JNICALL jni_native_wake(
    JNIEnv *env, jclass cls, jlong wake_fn, jlong ctx, jlong opening
) {
    (void)env;
    (void)cls;
    void (*fn)(void *, uint64_t) = (void (*)(void *, uint64_t))(uintptr_t)wake_fn;
    if (fn) {
        fn((void *)(uintptr_t)ctx, (uint64_t)opening);
    }
}

static void JNICALL jni_native_close_fd(JNIEnv *env, jclass cls, jint fd) {
    (void)env;
    (void)cls;
    if (fd >= 0) {
#ifdef _WIN32
        _close((int)fd);
#else
        close((int)fd);
#endif
    }
}

static void JNICALL jni_native_retain_view(JNIEnv *env, jclass cls, jlong handle) {
    (void)env;
    (void)cls;
    exact_kt_slab_retain((exact_kt_slab_t *)(uintptr_t)(uint64_t)handle);
}

static void JNICALL jni_native_drop_view(JNIEnv *env, jclass cls, jlong handle) {
    (void)env;
    (void)cls;
    kotlin_drop_view((uint64_t)handle);
}

/* Per-library platform state holding this library's own GlobalRef to its ClassLoader. */
typedef struct {
    pthread_mutex_t lock;
    JavaVM *vm;
    jobject class_loader;
    bool bound;
} kotlin_library_slot_t;

#define KOTLIN_LIBRARY_SLOT_INIT {PTHREAD_MUTEX_INITIALIZER, NULL, NULL, false}

static bool same_loader(JNIEnv *env, jobject a, jobject b) {
    if (a == NULL && b == NULL) return true;
    if (a == NULL || b == NULL) return false;
    return env != NULL && !(*env)->ExceptionCheck(env) && (*env)->IsSameObject(env, a, b);
}

static void slot_record_vm(kotlin_library_slot_t *slot, const exact_platform *platform) {
    if (platform == NULL || platform->java_vm == NULL) return;
    if (slot->vm == NULL) slot->vm = (JavaVM *)platform->java_vm;
    JavaVM *expected = NULL;
    atomic_compare_exchange_strong_explicit(
        &g_loaded_vm, &expected, (JavaVM *)platform->java_vm, memory_order_release,
        memory_order_relaxed
    );
}

static bool slot_bind_loader(kotlin_library_slot_t *slot, JNIEnv *env, jobject incoming) {
    if (incoming == NULL) return true;
    if (env == NULL || (*env)->ExceptionCheck(env)) return false;
    jobject ref = (*env)->NewGlobalRef(env, incoming);
    if (clear_if_exception(env) || ref == NULL) return false;
    slot->class_loader = ref;
    return true;
}

#ifdef EXACT_KOTLIN_SHIM_CORE_ONLY
/* Fixture libraries take the first non-null class loader and refuse any different one. */
static bool kotlin_slot_take_platform(kotlin_library_slot_t *slot, const exact_platform *platform) {
    if (slot == NULL || platform == NULL) return true;
    bool ok = true;
    pthread_mutex_lock(&slot->lock);
    slot_record_vm(slot, platform);
    if (platform->class_loader != NULL) {
        JavaVM *vm = slot->vm != NULL ? slot->vm : get_default_vm();
        JNIEnv *env = ensure_thread_attached(vm);
        jobject incoming = (jobject)platform->class_loader;
        ok = (slot->class_loader != NULL)
            ? same_loader(env, slot->class_loader, incoming)
            : slot_bind_loader(slot, env, incoming);
    }
    pthread_mutex_unlock(&slot->lock);
    return ok;
}
#endif

static JavaVM *kotlin_slot_vm(kotlin_library_slot_t *slot) {
    JavaVM *vm = NULL;
    if (slot != NULL) {
        pthread_mutex_lock(&slot->lock);
        vm = slot->vm;
        pthread_mutex_unlock(&slot->lock);
    }
    return vm != NULL ? vm : get_default_vm();
}

/* Copies the slot's GlobalRef ClassLoader into a local ref in the caller's frame. */
static jobject kotlin_slot_local_loader(kotlin_library_slot_t *slot, JNIEnv *env) {
    if (slot == NULL) return NULL;
    jobject local = NULL;
    pthread_mutex_lock(&slot->lock);
    if (slot->class_loader != NULL) {
        local = (*env)->NewLocalRef(env, slot->class_loader);
        if (clear_if_exception(env)) local = NULL;
    }
    pthread_mutex_unlock(&slot->lock);
    return local;
}

/* On a thread without a Java frame, Android's `FindClass` sees only the system's classes, so the
 * library's own loader finds the app's classes. */
static jclass find_app_class(
    JNIEnv *env, jobject loader, const char *slash_name, const char *dot_name
) {
    if (loader == NULL) {
        jclass cls = (*env)->FindClass(env, slash_name);
        return clear_if_exception(env) ? NULL : cls;
    }
    jclass loader_cls = (*env)->GetObjectClass(env, loader);
    if (clear_if_exception(env) || loader_cls == NULL) return NULL;
    jmethodID load = get_method_id(
        env, loader_cls, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;"
    );
    if (load == NULL) return NULL;
    jstring name = (*env)->NewStringUTF(env, dot_name);
    if (clear_if_exception(env) || name == NULL) return NULL;
    jobject loaded = (*env)->CallObjectMethod(env, loader, load, name);
    return clear_if_exception(env) ? NULL : (jclass)loaded;
}

static bool register_bridge_natives(JNIEnv *env, jclass bridge_cls) {
    static const JNINativeMethod methods[4] = {
        {"nativeWake", "(JJJ)V", (void *)jni_native_wake},
        {"nativeCloseFd", "(I)V", (void *)jni_native_close_fd},
        {"nativeRetainView", "(J)V", (void *)jni_native_retain_view},
        {"nativeDropView", "(J)V", (void *)jni_native_drop_view},
    };
    if ((*env)->RegisterNatives(env, bridge_cls, methods, 4) != JNI_OK) {
        clear_if_exception(env);
        return false;
    }
    return true;
}

typedef struct {
    JavaVM *vm;
    jobject session_ref;
    jmethodID turn_mid;
    jmethodID release_mid;
    jmethodID close_mid;
    jmethodID invoke_main_mid;
    jmethodID drop_main_mid;
    exact_view *out_views;
    size_t out_views_cap;
    exact_main_closure *out_closures;
    size_t out_closures_cap;
    jlong last_out_cap;
} kotlin_app_t;

typedef struct {
    JavaVM *vm;
    jobject session_ref;
    jmethodID invoke_mid;
    jmethodID drop_mid;
    jlong closure_id;
} kotlin_main_job_t;

static void kotlin_main_run(void *user_data, const exact_platform_handles *handles) {
    kotlin_main_job_t *job = (kotlin_main_job_t *)user_data;
    if (job == NULL) return;
    JNIEnv *env = ensure_thread_attached(job->vm);
    if (env != NULL && !(*env)->ExceptionCheck(env)) {
        if ((*env)->PushLocalFrame(env, 16) == 0) {
            jint kind = handles ? (jint)handles->platform_kind : 0;
            jobject app_obj = handles ? (jobject)handles->android_application : NULL;
            jobject act_obj = handles ? (jobject)handles->android_activity : NULL;
            jobject ldr_obj = handles ? (jobject)handles->class_loader : NULL;
            (*env)->CallVoidMethod(
                env, job->session_ref, job->invoke_mid, job->closure_id, kind,
                app_obj, act_obj, ldr_obj
            );
            clear_if_exception(env);
            (*env)->PopLocalFrame(env, NULL);
        } else {
            clear_if_exception(env);
        }
        (*env)->DeleteGlobalRef(env, job->session_ref);
        TRACK_GLOBAL_REF_SUB();
    }
    free(job);
}

static void kotlin_main_drop(void *user_data) {
    kotlin_main_job_t *job = (kotlin_main_job_t *)user_data;
    if (job == NULL) return;
    JNIEnv *env = ensure_thread_attached(job->vm);
    if (env != NULL && !(*env)->ExceptionCheck(env)) {
        if ((*env)->PushLocalFrame(env, 8) == 0) {
            (*env)->CallVoidMethod(env, job->session_ref, job->drop_mid, job->closure_id);
            clear_if_exception(env);
            (*env)->PopLocalFrame(env, NULL);
        } else {
            clear_if_exception(env);
        }
        (*env)->DeleteGlobalRef(env, job->session_ref);
        TRACK_GLOBAL_REF_SUB();
    }
    free(job);
}

static void *kotlin_open_impl(
    kotlin_library_slot_t *slot,
    const exact_host *host,
    const char *app_class_dot_name,
    bool force_mid_open_fail
) {
    if (host == NULL || app_class_dot_name == NULL) return NULL;
    JavaVM *vm = kotlin_slot_vm(slot);
    JNIEnv *env = ensure_thread_attached(vm);
    if (env == NULL || (*env)->ExceptionCheck(env)) return NULL;

    if ((*env)->PushLocalFrame(env, 32) < 0) {
        clear_if_exception(env);
        return NULL;
    }

    kotlin_app_t *app = NULL;
    jobject session = NULL;
    jmethodID close_mid = NULL;

    jobject loader = kotlin_slot_local_loader(slot, env);
    jclass bridge_cls = find_app_class(env, loader, "exact/app/JniBridge", "exact.app.JniBridge");
    if (bridge_cls == NULL || !register_bridge_natives(env, bridge_cls)) goto done;

    jstring cls_name = (*env)->NewStringUTF(env, app_class_dot_name);
    if (clear_if_exception(env) || cls_name == NULL) goto done;

    jmethodID open_mid = get_static_method_id(
        env,
        bridge_cls,
        "openWithLoader",
        "(Ljava/lang/String;Ljava/lang/ClassLoader;JJJ)Lexact/app/JniSession;"
    );
    if (open_mid == NULL) goto done;
    session = (*env)->CallStaticObjectMethod(
        env,
        bridge_cls,
        open_mid,
        cls_name,
        loader,
        (jlong)host->opening,
        (jlong)(uintptr_t)host->context,
        (jlong)(uintptr_t)host->wake
    );
    if (clear_if_exception(env) || session == NULL) goto done;

    jclass session_cls = (*env)->GetObjectClass(env, session);
    if (clear_if_exception(env) || session_cls == NULL) goto done;

    close_mid = get_method_id(env, session_cls, "close", "()V");
    if (close_mid == NULL) goto done;
    if (force_mid_open_fail) goto done;

    jmethodID turn_mid = get_method_id(
        env,
        session_cls,
        "turn",
        "(Ljava/nio/ByteBuffer;[J[Ljava/nio/ByteBuffer;)Ljava/nio/ByteBuffer;"
    );
    jmethodID release_mid = get_method_id(env, session_cls, "release", "()V");
    jmethodID invoke_main_mid = get_method_id(
        env,
        session_cls,
        "invokeMainClosure",
        "(JILjava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)V"
    );
    jmethodID drop_main_mid = get_method_id(env, session_cls, "dropMainClosure", "(J)V");
    if (turn_mid == NULL || release_mid == NULL || invoke_main_mid == NULL || drop_main_mid == NULL) {
        goto done;
    }

    jobject session_ref = (*env)->NewGlobalRef(env, session);
    if (clear_if_exception(env) || session_ref == NULL) goto done;
    TRACK_GLOBAL_REF_ADD();

    app = (kotlin_app_t *)calloc(1, sizeof(kotlin_app_t));
    if (app == NULL) {
        (*env)->DeleteGlobalRef(env, session_ref);
        TRACK_GLOBAL_REF_SUB();
        goto done;
    }
    app->vm = vm;
    app->session_ref = session_ref;
    app->turn_mid = turn_mid;
    app->release_mid = release_mid;
    app->close_mid = close_mid;
    app->invoke_main_mid = invoke_main_mid;
    app->drop_main_mid = drop_main_mid;

done:
    if (app == NULL && session != NULL && close_mid != NULL) {
        (*env)->CallVoidMethod(env, session, close_mid);
        clear_if_exception(env);
    }
#ifdef EXACT_KOTLIN_SHIM_CORE_ONLY
    if (force_mid_open_fail && session != NULL) {
        int32_t closed = -1;
        jclass js_cls = (*env)->GetObjectClass(env, session);
        jfieldID f_sess = js_cls ? (*env)->GetFieldID(env, js_cls, "session", "Lexact/app/OpenSession;") : NULL;
        jobject os = (!clear_if_exception(env) && f_sess) ? (*env)->GetObjectField(env, session, f_sess) : NULL;
        jclass os_cls = os ? (*env)->GetObjectClass(env, os) : NULL;
        jfieldID f_rt = os_cls ? (*env)->GetFieldID(env, os_cls, "runtime", "Lexact/app/Runtime;") : NULL;
        jobject rt = (!clear_if_exception(env) && f_rt) ? (*env)->GetObjectField(env, os, f_rt) : NULL;
        jclass rt_cls = rt ? (*env)->GetObjectClass(env, rt) : NULL;
        jfieldID f_sh = rt_cls ? (*env)->GetFieldID(env, rt_cls, "shared", "Lexact/app/SharedState;") : NULL;
        jobject sh = (!clear_if_exception(env) && f_sh) ? (*env)->GetObjectField(env, rt, f_sh) : NULL;
        jclass sh_cls = sh ? (*env)->GetObjectClass(env, sh) : NULL;
        jfieldID f_cl = sh_cls ? (*env)->GetFieldID(env, sh_cls, "closed", "Z") : NULL;
        if (!clear_if_exception(env) && f_cl != NULL) {
            closed = (*env)->GetBooleanField(env, sh, f_cl) ? 1 : 0;
        }
        atomic_store_explicit(&g_last_mid_open_closed, closed, memory_order_release);
    }
#endif
    (*env)->PopLocalFrame(env, NULL);
    return app;
}

static uint32_t read_u32_le(const uint8_t *p) {
    uint32_t v;
    memcpy(&v, p, sizeof(v));
    return v;
}

static int32_t kotlin_turn(void *open, const exact_batch *events, exact_batch *work) {
    kotlin_app_t *app = (kotlin_app_t *)open;
    if (app == NULL || events == NULL || work == NULL) return 2;
    if (events->view_count > (size_t)INT32_MAX - 16u) return 2;
    if (events->view_count > 0 && events->views == NULL) return 2;

    JNIEnv *env = ensure_thread_attached(app->vm);
    if (env == NULL || (*env)->ExceptionCheck(env)) return 1;

    jint frame_cap = (jint)(16 + events->view_count);
    if ((*env)->PushLocalFrame(env, frame_cap) < 0) {
        clear_if_exception(env);
        return 1;
    }

    int32_t status = 1;
    jobject rec_bb = NULL;
    if (events->records.length > 0 && events->records.data != NULL) {
        rec_bb = (*env)->NewDirectByteBuffer(
            env, (void *)events->records.data, (jlong)events->records.length
        );
        if (clear_if_exception(env) || rec_bb == NULL) goto fail;
    }

    jlongArray handles_arr = NULL;
    jobjectArray views_arr = NULL;
    if (events->view_count > 0 && events->views != NULL) {
        jsize n = (jsize)events->view_count;
        handles_arr = (*env)->NewLongArray(env, n);
        if (clear_if_exception(env) || handles_arr == NULL) goto fail;

        jclass bb_cls = (*env)->FindClass(env, "java/nio/ByteBuffer");
        if (clear_if_exception(env) || bb_cls == NULL) goto fail;

        views_arr = (*env)->NewObjectArray(env, n, bb_cls, NULL);
        if (clear_if_exception(env) || views_arr == NULL) goto fail;

        jlong stack_handles[16];
        jlong *handles_buf = (events->view_count <= 16)
            ? stack_handles
            : (jlong *)malloc(events->view_count * sizeof(jlong));
        if (handles_buf == NULL) goto fail;

        for (size_t i = 0; i < events->view_count; i++) {
            handles_buf[i] = (jlong)events->views[i].handle;
            const exact_bytes *vb = &events->views[i].bytes;
            if (vb->length > 0 && vb->data != NULL) {
                jobject vbb = (*env)->NewDirectByteBuffer(env, (void *)vb->data, (jlong)vb->length);
                if (clear_if_exception(env) || vbb == NULL) {
                    if (handles_buf != stack_handles) free(handles_buf);
                    goto fail;
                }
                (*env)->SetObjectArrayElement(env, views_arr, (jsize)i, vbb);
                (*env)->DeleteLocalRef(env, vbb);
                if (clear_if_exception(env)) {
                    if (handles_buf != stack_handles) free(handles_buf);
                    goto fail;
                }
            }
        }
        (*env)->SetLongArrayRegion(env, handles_arr, 0, n, handles_buf);
        if (handles_buf != stack_handles) free(handles_buf);
        if (clear_if_exception(env)) goto fail;
    }

    jobject out_bb = (*env)->CallObjectMethod(
        env, app->session_ref, app->turn_mid, rec_bb, handles_arr, views_arr
    );
    if (clear_if_exception(env) || out_bb == NULL) goto fail;

    const uint8_t *base = (const uint8_t *)(*env)->GetDirectBufferAddress(env, out_bb);
    jlong cap = (*env)->GetDirectBufferCapacity(env, out_bb);
    if (base == NULL || cap < 12) goto fail;

    int32_t turn_status = (int32_t)read_u32_le(base);
    if (turn_status != 0) {
        status = turn_status;
        goto fail;
    }

    uint32_t rec_len = read_u32_le(base + 4);
    uint32_t view_count = read_u32_le(base + 8);
    if ((size_t)view_count > ((size_t)cap - 12u) / 8u) goto fail;

    size_t header_len = 12u + (size_t)view_count * 8u;
    if ((size_t)cap < header_len || (size_t)cap - header_len < rec_len) goto fail;

    if (view_count > app->out_views_cap) {
        exact_view *grown =
            (exact_view *)realloc(app->out_views, (size_t)view_count * sizeof(exact_view));
        if (grown == NULL) goto fail;
        app->out_views = grown;
        app->out_views_cap = view_count;
    }

    size_t closure_idx = 0;
    size_t offset = header_len + rec_len;
    for (uint32_t i = 0; i < view_count; i++) {
        uint32_t vlen = read_u32_le(base + 12u + (size_t)i * 8u);
        uint32_t vflags = read_u32_le(base + 16u + (size_t)i * 8u);
        if ((size_t)cap - offset < vlen) {
            for (uint32_t j = 0; j < i; j++) {
                if (app->out_views[j].handle != 0) kotlin_drop_view(app->out_views[j].handle);
            }
            for (size_t c = 0; c < closure_idx; c++) {
                kotlin_main_drop(app->out_closures[c].user_data);
            }
            goto fail;
        }
        if (vflags & 2u) {
            if (vlen != 8u) {
                for (uint32_t j = 0; j < i; j++) {
                    if (app->out_views[j].handle != 0) kotlin_drop_view(app->out_views[j].handle);
                }
                for (size_t c = 0; c < closure_idx; c++) {
                    kotlin_main_drop(app->out_closures[c].user_data);
                }
                goto fail;
            }
            if (closure_idx == app->out_closures_cap) {
                size_t next_cap = app->out_closures_cap ? app->out_closures_cap * 2u : 4u;
                exact_main_closure *grown = (exact_main_closure *)realloc(
                    app->out_closures, next_cap * sizeof(exact_main_closure)
                );
                if (grown == NULL) {
                    for (uint32_t j = 0; j < i; j++) {
                        if (app->out_views[j].handle != 0) kotlin_drop_view(app->out_views[j].handle);
                    }
                    for (size_t c = 0; c < closure_idx; c++) {
                        kotlin_main_drop(app->out_closures[c].user_data);
                    }
                    goto fail;
                }
                app->out_closures = grown;
                app->out_closures_cap = next_cap;
            }
            jlong cid = 0;
            memcpy(&cid, base + offset, 8u);
            jobject job_ref = (*env)->NewGlobalRef(env, app->session_ref);
            kotlin_main_job_t *job = (kotlin_main_job_t *)calloc(1, sizeof(kotlin_main_job_t));
            if (clear_if_exception(env) || job_ref == NULL || job == NULL) {
                if (job_ref != NULL) (*env)->DeleteGlobalRef(env, job_ref);
                free(job);
                for (uint32_t j = 0; j < i; j++) {
                    if (app->out_views[j].handle != 0) kotlin_drop_view(app->out_views[j].handle);
                }
                for (size_t c = 0; c < closure_idx; c++) {
                    kotlin_main_drop(app->out_closures[c].user_data);
                }
                goto fail;
            }
            TRACK_GLOBAL_REF_ADD();
            job->vm = app->vm;
            job->session_ref = job_ref;
            job->invoke_mid = app->invoke_main_mid;
            job->drop_mid = app->drop_main_mid;
            job->closure_id = cid;
            exact_main_closure *slot = &app->out_closures[closure_idx++];
            slot->run = kotlin_main_run;
            slot->drop_ctx = kotlin_main_drop;
            slot->user_data = job;
            app->out_views[i].handle = 0;
            app->out_views[i].bytes.data = (const uint8_t *)slot;
            app->out_views[i].bytes.length = sizeof(exact_main_closure);
        } else if (vflags & 1u) {
            exact_kt_slab_t *slab = exact_kt_slab_alloc(base + offset, (size_t)vlen);
            if (slab == NULL) {
                for (uint32_t j = 0; j < i; j++) {
                    if (app->out_views[j].handle != 0) kotlin_drop_view(app->out_views[j].handle);
                }
                for (size_t c = 0; c < closure_idx; c++) {
                    kotlin_main_drop(app->out_closures[c].user_data);
                }
                goto fail;
            }
            app->out_views[i].handle = (uint64_t)(uintptr_t)slab;
            app->out_views[i].bytes.data = slab->data;
            app->out_views[i].bytes.length = vlen;
        } else {
            app->out_views[i].handle = 0;
            app->out_views[i].bytes.data = vlen > 0 ? (base + offset) : NULL;
            app->out_views[i].bytes.length = vlen;
        }
        offset += vlen;
    }

    app->last_out_cap = cap;
    work->records.data = rec_len > 0 ? (base + header_len) : NULL;
    work->records.length = rec_len;
    work->views = view_count > 0 ? app->out_views : NULL;
    work->view_count = view_count;
    status = 0;

fail:
    (*env)->PopLocalFrame(env, NULL);
    return status;
}

static void kotlin_release(void *open) {
    kotlin_app_t *app = (kotlin_app_t *)open;
    if (app == NULL || app->last_out_cap <= OUT_SHRINK_THRESHOLD) return;

    void *raw = NULL;
    if ((*app->vm)->GetEnv(app->vm, &raw, JNI_VERSION_1_6) != JNI_OK) return;
    JNIEnv *env = (JNIEnv *)raw;
    if ((*env)->ExceptionCheck(env)) return;
    if ((*env)->PushLocalFrame(env, 8) < 0) {
        clear_if_exception(env);
        return;
    }
    (*env)->CallVoidMethod(env, app->session_ref, app->release_mid);
    clear_if_exception(env);
    app->last_out_cap = 0;
    (*env)->PopLocalFrame(env, NULL);
}

static void kotlin_close(void *open) {
    kotlin_app_t *app = (kotlin_app_t *)open;
    if (app == NULL) return;

    JNIEnv *env = ensure_thread_attached(app->vm);
    if (env != NULL) {
        if (!(*env)->ExceptionCheck(env)) {
            bool pushed = ((*env)->PushLocalFrame(env, 8) == 0);
            if (!pushed) clear_if_exception(env);
            (*env)->CallVoidMethod(env, app->session_ref, app->close_mid);
            clear_if_exception(env);
            if (pushed) (*env)->PopLocalFrame(env, NULL);
        }
        (*env)->DeleteGlobalRef(env, app->session_ref);
        TRACK_GLOBAL_REF_SUB();
    }
    free(app->out_views);
    free(app->out_closures);
    free(app);
}

#ifndef EXACT_KOTLIN_SHIM_CORE_ONLY

static kotlin_library_slot_t g_app_slot = KOTLIN_LIBRARY_SLOT_INIT;
static const uint8_t g_empty_exports[5] = {EXACT_LIST, 0, 0, 0, 0};

static void *kotlin_open(const exact_host *host) {
    return kotlin_open_impl(&g_app_slot, host, "ExactAppEntry", false);
}

static exact_library g_library = {
    EXACT_LIBRARY_VERSION,
    sizeof(exact_library),
    {g_empty_exports, sizeof(g_empty_exports)},
    NULL,
    0,
    kotlin_open,
    kotlin_turn,
    kotlin_release,
    kotlin_close,
    kotlin_drop_view,
};

static void load_compiled_exports_once(JNIEnv *env, jobject loader, exact_bytes *out) {
    if (env == NULL || (*env)->ExceptionCheck(env)) return;
    if ((*env)->PushLocalFrame(env, 16) < 0) {
        clear_if_exception(env);
        return;
    }
    jclass entry_cls = find_app_class(env, loader, "ExactAppEntry", "ExactAppEntry");
    jmethodID mid = get_static_method_id(env, entry_cls, "encodedExports", "()[B");
    jbyteArray arr = mid ? (jbyteArray)(*env)->CallStaticObjectMethod(env, entry_cls, mid) : NULL;
    if (!clear_if_exception(env) && arr != NULL) {
        jsize len = (*env)->GetArrayLength(env, arr);
        if (len > 0) {
            uint8_t *copy = (uint8_t *)malloc((size_t)len);
            if (copy != NULL) {
                (*env)->GetByteArrayRegion(env, arr, 0, len, (jbyte *)copy);
                if (!clear_if_exception(env)) {
                    out->data = copy;
                    out->length = (size_t)len;
                } else {
                    free(copy);
                }
            }
        }
    }
    (*env)->PopLocalFrame(env, NULL);
}

/* The process has one Kotlin class loader because an edit restarts the app. Take the first
 * loader, encode exports once, and refuse any later call with a different loader. */
const exact_library *exact_library_kotlin(const exact_platform *platform) {
    jobject incoming = platform ? (jobject)platform->class_loader : NULL;
    const exact_library *result = NULL;
    pthread_mutex_lock(&g_app_slot.lock);
    slot_record_vm(&g_app_slot, platform);
    JavaVM *vm = g_app_slot.vm != NULL ? g_app_slot.vm : get_default_vm();
    JNIEnv *env = ensure_thread_attached(vm);
    if (g_app_slot.bound) {
        if (same_loader(env, g_app_slot.class_loader, incoming)) result = &g_library;
    } else if (slot_bind_loader(&g_app_slot, env, incoming)) {
        load_compiled_exports_once(env, g_app_slot.class_loader, &g_library.exports);
        g_app_slot.bound = true;
        result = &g_library;
    }
    pthread_mutex_unlock(&g_app_slot.lock);
    return result;
}

#endif
