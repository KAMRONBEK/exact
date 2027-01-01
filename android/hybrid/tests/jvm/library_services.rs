//! Real JVM verification of `LibraryServices.kt` and `LibraryBackgroundService.kt`:
//! compiles both production Kotlin files against Android 36 + a C JNI probe and executes
//! `LibraryServicesTest` verifying `BgCancelHandle` concurrency, `lifePusher` lock safety,
//! `AndroidPromptController` scoped cancellation, SAF picker cancellation, Activity recreation
//! on rotation, and asset path validation (`LLP 1279 step 5`, `P12`).
use super::*;

#[test]
#[ignore = "compiles LibraryServices.kt and LibraryBackgroundService.kt with kotlinc and runs LibraryServicesTest on the JVM"]
fn library_services_kotlin_teardown_cancellation_and_rotation() {
    let jdk = tools::Jdk::resolve(&["java", "javac"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let android_jar = tools::android_jar(36, true);
    let root = repo_root().join("android/hybrid");
    let host = root.join("app/src/main/java/exact/android");
    let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let stage = TempDir(std::env::temp_dir().join(format!(
        "exact-library-services-{}-{nanos}",
        std::process::id()
    )));
    fs::create_dir_all(&stage.0).unwrap();

    // Minimal JVM Android stubs placed ahead of `android.jar` so `Handler`, `Looper`,
    // `CancellationSignal`, `Context`, `Activity`, `Intent`, `Uri`, and `ContentResolver`
    // run cleanly on the desktop JVM without Robolectric.
    let stub_src = stage.0.join("stubs");
    let stub_classes = stage.0.join("stub-classes");
    fs::create_dir_all(&stub_classes).unwrap();
    let write_stub = |rel: &str, body: &str| {
        let p = stub_src.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, body).unwrap();
        p
    };
    let java_stubs = vec![
        write_stub(
            "android/R.java",
            r#"package android;
public final class R {
    public static final class string {
        public static final int cancel = 17039360;
        public static final int dialog_alert_title = 17039380;
    }
}
"#,
        ),
        write_stub(
            "android/os/Build.java",
            r#"package android.os;
public class Build {
    public static class VERSION {
        public static volatile int SDK_INT = 36;
    }
    public static class VERSION_CODES {
        public static final int N = 24;
        public static final int P = 28;
        public static final int R = 30;
        public static final int S = 31;
    }
}
"#,
        ),
        write_stub(
            "android/util/Log.java",
            r#"package android.util;
public final class Log {
    public static int i(String tag, String msg) { return 0; }
    public static int w(String tag, String msg) { return 0; }
    public static int w(String tag, String msg, Throwable tr) { return 0; }
}
"#,
        ),
        write_stub(
            "android/os/PersistableBundle.java",
            r#"package android.os;
import java.util.HashMap;
import java.util.Map;
public final class PersistableBundle {
    private final Map<String, String> strings = new HashMap<>();
    public void putString(String key, String value) { strings.put(key, value); }
    public String getString(String key) { return strings.get(key); }
}
"#,
        ),
        write_stub(
            "android/app/job/JobParameters.java",
            r#"package android.app.job;
import android.os.PersistableBundle;
public class JobParameters {
    private final int jobId;
    private final PersistableBundle extras;
    public JobParameters(int jobId, PersistableBundle extras) {
        this.jobId = jobId;
        this.extras = extras;
    }
    public int getJobId() { return jobId; }
    public PersistableBundle getExtras() { return extras; }
}
"#,
        ),
        write_stub(
            "android/app/job/JobService.java",
            r#"package android.app.job;
import android.content.Context;
public abstract class JobService {
    public Context appContext;
    public volatile int finishedCount = 0;
    public volatile boolean lastWantsReschedule = false;
    public Context getApplicationContext() { return appContext; }
    public ClassLoader getClassLoader() { return getClass().getClassLoader(); }
    public final void jobFinished(JobParameters params, boolean wantsReschedule) {
        finishedCount++;
        lastWantsReschedule = wantsReschedule;
    }
    public abstract boolean onStartJob(JobParameters params);
    public abstract boolean onStopJob(JobParameters params);
    public void onDestroy() {}
}
"#,
        ),
        write_stub(
            "android/security/keystore/KeyProperties.java",
            r#"package android.security.keystore;
public final class KeyProperties {
    public static final String KEY_ALGORITHM_AES = "AES";
    public static final String KEY_ALGORITHM_RSA = "RSA";
    public static final String KEY_ALGORITHM_EC = "EC";
    public static final int PURPOSE_ENCRYPT = 1;
    public static final int PURPOSE_DECRYPT = 2;
    public static final int PURPOSE_SIGN = 4;
    public static final int PURPOSE_AGREE_KEY = 64;
    public static final String BLOCK_MODE_GCM = "GCM";
    public static final String ENCRYPTION_PADDING_NONE = "NoPadding";
    public static final String ENCRYPTION_PADDING_RSA_OAEP = "OAEPPadding";
    public static final String DIGEST_SHA256 = "SHA-256";
    public static final String DIGEST_SHA1 = "SHA-1";
    public static final int AUTH_DEVICE_CREDENTIAL = 1;
    public static final int AUTH_BIOMETRIC_STRONG = 2;
    public static final int SECURITY_LEVEL_TRUSTED_ENVIRONMENT = 1;
    public static final int SECURITY_LEVEL_STRONGBOX = 2;
}
"#,
        ),
        write_stub(
            "android/security/keystore/StrongBoxUnavailableException.java",
            r#"package android.security.keystore;
import java.security.ProviderException;
public class StrongBoxUnavailableException extends ProviderException {
    public StrongBoxUnavailableException(String msg) { super(msg); }
}
"#,
        ),
        write_stub(
            "android/security/keystore/KeyGenParameterSpec.java",
            r#"package android.security.keystore;
import java.security.spec.AlgorithmParameterSpec;
public final class KeyGenParameterSpec implements AlgorithmParameterSpec {
    private final String alias;
    private final int purposes;
    private final int keySize;
    private final boolean authRequired;
    private final int authValidity;
    private final int authType;
    private final boolean invalidatedByBiometricEnrollment;
    private final boolean strongBox;
    private final boolean unlockedDeviceRequired;
    private final AlgorithmParameterSpec algSpec;

    private KeyGenParameterSpec(Builder b) {
        this.alias = b.alias;
        this.purposes = b.purposes;
        this.keySize = b.keySize;
        this.authRequired = b.authRequired;
        this.authValidity = b.authValidity;
        this.authType = b.authType;
        this.invalidatedByBiometricEnrollment = b.invalidatedByBiometricEnrollment;
        this.strongBox = b.strongBox;
        this.unlockedDeviceRequired = b.unlockedDeviceRequired;
        this.algSpec = b.algSpec;
    }

    public String getKeystoreAlias() { return alias; }
    public int getPurposes() { return purposes; }
    public int getKeySize() { return keySize; }
    public boolean isUserAuthenticationRequired() { return authRequired; }
    public int getUserAuthenticationValidityDurationSeconds() { return authValidity; }
    public int getUserAuthenticationType() { return authType; }
    public boolean isInvalidatedByBiometricEnrollment() { return invalidatedByBiometricEnrollment; }
    public boolean isStrongBoxBacked() { return strongBox; }
    public boolean isUnlockedDeviceRequired() { return unlockedDeviceRequired; }
    public AlgorithmParameterSpec getAlgorithmParameterSpec() { return algSpec; }

    public static final class Builder {
        private final String alias;
        private final int purposes;
        private int keySize = -1;
        private boolean authRequired = false;
        private int authValidity = -1;
        private int authType = KeyProperties.AUTH_BIOMETRIC_STRONG;
        private boolean invalidatedByBiometricEnrollment = true;
        private boolean strongBox = false;
        private boolean unlockedDeviceRequired = false;
        private AlgorithmParameterSpec algSpec;

        public Builder(String alias, int purposes) {
            this.alias = alias;
            this.purposes = purposes;
        }
        public Builder setBlockModes(String... modes) { return this; }
        public Builder setEncryptionPaddings(String... paddings) { return this; }
        public Builder setDigests(String... digests) { return this; }
        public Builder setKeySize(int size) { this.keySize = size; return this; }
        public Builder setAlgorithmParameterSpec(AlgorithmParameterSpec s) { this.algSpec = s; return this; }
        public Builder setUnlockedDeviceRequired(boolean v) { this.unlockedDeviceRequired = v; return this; }
        public Builder setUserAuthenticationRequired(boolean v) { this.authRequired = v; return this; }
        public Builder setUserAuthenticationValidityDurationSeconds(int s) { this.authValidity = s; return this; }
        public Builder setUserAuthenticationParameters(int timeout, int type) {
            this.authValidity = timeout;
            this.authType = type;
            return this;
        }
        public Builder setInvalidatedByBiometricEnrollment(boolean v) {
            this.invalidatedByBiometricEnrollment = v;
            return this;
        }
        public Builder setIsStrongBoxBacked(boolean v) { this.strongBox = v; return this; }
        public KeyGenParameterSpec build() { return new KeyGenParameterSpec(this); }
    }
}
"#,
        ),
        write_stub(
            "android/security/keystore/KeyInfo.java",
            r#"package android.security.keystore;
import java.security.spec.KeySpec;
public class KeyInfo implements KeySpec {
    private final boolean authRequired;
    private final int authValidity;
    private final int authType;
    private final boolean invalidatedByEnrollment;
    private final boolean insideSecureHardware;
    private final int securityLevel;

    public KeyInfo(
        boolean authRequired,
        int authValidity,
        int authType,
        boolean invalidatedByEnrollment,
        boolean insideSecureHardware,
        int securityLevel
    ) {
        this.authRequired = authRequired;
        this.authValidity = authValidity;
        this.authType = authType;
        this.invalidatedByEnrollment = invalidatedByEnrollment;
        this.insideSecureHardware = insideSecureHardware;
        this.securityLevel = securityLevel;
    }
    public boolean isUserAuthenticationRequired() { return authRequired; }
    public int getUserAuthenticationValidityDurationSeconds() { return authValidity; }
    public int getUserAuthenticationType() { return authType; }
    public boolean isInvalidatedByBiometricEnrollment() { return invalidatedByEnrollment; }
    public boolean isInsideSecureHardware() { return insideSecureHardware; }
    public int getSecurityLevel() { return securityLevel; }
}
"#,
        ),
        write_stub(
            "android/hardware/biometrics/BiometricManager.java",
            r#"package android.hardware.biometrics;
public class BiometricManager {
    public static final class Authenticators {
        public static final int BIOMETRIC_STRONG = 15;
        public static final int DEVICE_CREDENTIAL = 32768;
    }
    public static class Strings {
        private final CharSequence promptMessage;
        public Strings(CharSequence promptMessage) { this.promptMessage = promptMessage; }
        public CharSequence getPromptMessage() { return promptMessage; }
    }
    public static volatile String nextPromptMessage = null;
    public static volatile int lastQueriedAuthenticators = -1;
    public Strings getStrings(int authenticators) {
        lastQueriedAuthenticators = authenticators;
        return nextPromptMessage == null ? null : new Strings(nextPromptMessage);
    }
}
"#,
        ),
        write_stub(
            "android/hardware/biometrics/BiometricPrompt.java",
            r#"package android.hardware.biometrics;
import android.content.Context;
import android.content.DialogInterface;
import android.os.CancellationSignal;
import java.security.Signature;
import java.util.concurrent.Executor;
import javax.crypto.Cipher;
import javax.crypto.KeyAgreement;

public class BiometricPrompt {
    public static final int BIOMETRIC_ERROR_CANCELED = 5;
    public static final int BIOMETRIC_ERROR_LOCKOUT = 7;
    public static final int BIOMETRIC_ERROR_LOCKOUT_PERMANENT = 9;
    public static final int BIOMETRIC_ERROR_USER_CANCELED = 10;

    public static volatile boolean autoSucceed = false;
    public static volatile int authCalls = 0;
    public static volatile CharSequence lastTitle = null;
    public static volatile CharSequence lastDescription = null;
    public static volatile CharSequence lastNegativeText = null;
    public static volatile int lastAuthenticators = 0;
    public static volatile CryptoObject lastCryptoObject = null;

    public static void resetProbe() {
        autoSucceed = false;
        authCalls = 0;
        lastTitle = null;
        lastDescription = null;
        lastNegativeText = null;
        lastAuthenticators = 0;
        lastCryptoObject = null;
    }

    public static final class CryptoObject {
        private final Cipher cipher;
        private final Signature signature;
        private final KeyAgreement keyAgreement;
        public CryptoObject(Cipher c) { this.cipher = c; this.signature = null; this.keyAgreement = null; }
        public CryptoObject(Signature s) { this.cipher = null; this.signature = s; this.keyAgreement = null; }
        public CryptoObject(KeyAgreement ka) { this.cipher = null; this.signature = null; this.keyAgreement = ka; }
        public Cipher getCipher() { return cipher; }
        public Signature getSignature() { return signature; }
        public KeyAgreement getKeyAgreement() { return keyAgreement; }
    }

    public static class AuthenticationResult {
        private final CryptoObject crypto;
        public AuthenticationResult(CryptoObject crypto) { this.crypto = crypto; }
        public CryptoObject getCryptoObject() { return crypto; }
    }

    public static abstract class AuthenticationCallback {
        public void onAuthenticationSucceeded(AuthenticationResult result) {}
        public void onAuthenticationError(int errorCode, CharSequence errString) {}
    }

    private final CharSequence title;
    private final CharSequence description;
    private final CharSequence negativeText;
    private final int authenticators;

    private BiometricPrompt(Builder b) {
        this.title = b.title;
        this.description = b.description;
        this.negativeText = b.negativeText;
        this.authenticators = b.authenticators;
    }

    public static class Builder {
        CharSequence title;
        CharSequence description;
        CharSequence negativeText;
        int authenticators;
        public Builder(Context ctx) {}
        public Builder setTitle(CharSequence t) { this.title = t; return this; }
        public Builder setDescription(CharSequence d) { this.description = d; return this; }
        public Builder setAllowedAuthenticators(int a) { this.authenticators = a; return this; }
        public Builder setDeviceCredentialAllowed(boolean v) {
            if (v) this.authenticators |= BiometricManager.Authenticators.DEVICE_CREDENTIAL;
            return this;
        }
        public Builder setNegativeButton(CharSequence text, Executor e, DialogInterface.OnClickListener l) {
            this.negativeText = text;
            return this;
        }
        public BiometricPrompt build() { return new BiometricPrompt(this); }
    }

    public void authenticate(CancellationSignal cancel, Executor exec, AuthenticationCallback cb) {
        record(null);
        if (autoSucceed) {
            exec.execute(() -> cb.onAuthenticationSucceeded(new AuthenticationResult(null)));
        }
    }

    public void authenticate(CryptoObject crypto, CancellationSignal cancel, Executor exec, AuthenticationCallback cb) {
        record(crypto);
        if (autoSucceed) {
            exec.execute(() -> cb.onAuthenticationSucceeded(new AuthenticationResult(crypto)));
        }
    }

    private void record(CryptoObject crypto) {
        authCalls++;
        lastTitle = title;
        lastDescription = description;
        lastNegativeText = negativeText;
        lastAuthenticators = authenticators;
        lastCryptoObject = crypto;
    }
}
"#,
        ),
        write_stub(
            "android/content/pm/PackageManager.java",
            "package android.content.pm;\npublic class PackageManager {}\n",
        ),
        write_stub(
            "android/content/pm/ApplicationInfo.java",
            r#"package android.content.pm;
public class ApplicationInfo {
    public CharSequence label = "TestApp";
    public CharSequence loadLabel(PackageManager pm) { return label; }
}
"#,
        ),
        write_stub(
            "android/os/Looper.java",
            "package android.os;\npublic final class Looper { public static Looper getMainLooper() { return new Looper(); } }\n",
        ),
        write_stub(
            "android/os/Handler.java",
            r#"package android.os;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
public class Handler {
    private static final LinkedBlockingQueue<Runnable> posted = new LinkedBlockingQueue<>();
    public static volatile boolean runImmediate = false;
    public Handler(Looper l) {}
    public final boolean post(Runnable r) {
        if (runImmediate) {
            r.run();
            return true;
        }
        return posted.add(r);
    }
    public static void runNext() throws InterruptedException {
        Runnable r = posted.poll(5, TimeUnit.SECONDS);
        if (r == null) throw new AssertionError("no posted main-thread task");
        r.run();
    }
    public static void waitPosted(int count) throws InterruptedException {
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5);
        while (posted.size() < count) {
            if (System.nanoTime() > deadline) throw new AssertionError("expected " + count + " posted tasks, saw " + posted.size());
            Thread.sleep(2);
        }
    }
    public static void clearPosted() { posted.clear(); }
}
"#,
        ),
        write_stub(
            "android/os/CancellationSignal.java",
            r#"package android.os;
public final class CancellationSignal {
    private volatile boolean canceled = false;
    public boolean isCanceled() { return canceled; }
    public void cancel() { canceled = true; }
}
"#,
        ),
        write_stub(
            "android/net/Uri.java",
            r#"package android.net;
public class Uri {
    private final String value;
    private Uri(String v) { this.value = v; }
    public static Uri parse(String s) { return new Uri(s); }
    public String getLastPathSegment() {
        int i = value.lastIndexOf('/');
        return i >= 0 ? value.substring(i + 1) : value;
    }
    @Override public String toString() { return value; }
}
"#,
        ),
        write_stub(
            "android/content/ClipData.java",
            r#"package android.content;
import android.net.Uri;
public class ClipData {
    public static class Item { public Uri getUri() { return null; } }
    public int getItemCount() { return 0; }
    public Item getItemAt(int i) { return null; }
}
"#,
        ),
        write_stub(
            "android/content/Intent.java",
            r#"package android.content;
import android.net.Uri;
public class Intent {
    public static final String ACTION_OPEN_DOCUMENT = "android.intent.action.OPEN_DOCUMENT";
    public static final String ACTION_OPEN_DOCUMENT_TREE = "android.intent.action.OPEN_DOCUMENT_TREE";
    public static final String CATEGORY_OPENABLE = "android.intent.category.OPENABLE";
    public static final String EXTRA_MIME_TYPES = "android.intent.extra.MIME_TYPES";
    public static final String EXTRA_ALLOW_MULTIPLE = "android.intent.extra.ALLOW_MULTIPLE";
    public static final int FLAG_GRANT_READ_URI_PERMISSION = 1;
    public static final int FLAG_GRANT_WRITE_URI_PERMISSION = 2;
    public static final int FLAG_GRANT_PERSISTABLE_URI_PERMISSION = 64;
    private Uri data;
    private String type;
    public Intent() {}
    public Intent(String action) {}
    public Intent addFlags(int flags) { return this; }
    public Intent addCategory(String c) { return this; }
    public Intent putExtra(String k, String[] v) { return this; }
    public Intent putExtra(String k, boolean v) { return this; }
    public Uri getData() { return data; }
    public void setData(Uri u) { this.data = u; }
    public String getType() { return type; }
    public void setType(String t) { this.type = t; }
    public ClipData getClipData() { return null; }
}
"#,
        ),
        write_stub(
            "android/content/ContentResolver.java",
            r#"package android.content;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.FileNotFoundException;
public abstract class ContentResolver {
    public void takePersistableUriPermission(Uri uri, int modeFlags) {}
    public Cursor query(Uri uri, String[] proj, String sel, String[] args, String sort) { return null; }
    public ParcelFileDescriptor openFileDescriptor(Uri uri, String mode) throws FileNotFoundException { return null; }
}
"#,
        ),
        write_stub(
            "android/content/Context.java",
            r#"package android.content;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.res.AssetManager;
import java.io.File;
import java.util.concurrent.Executor;
public abstract class Context {
    public static final int MODE_PRIVATE = 0;
    public static final String JOB_SCHEDULER_SERVICE = "jobscheduler";
    public abstract Context getApplicationContext();
    public ClassLoader getClassLoader() { return getClass().getClassLoader(); }
    public abstract File getFilesDir();
    public abstract File getCacheDir();
    public abstract File getNoBackupFilesDir();
    public abstract ContentResolver getContentResolver();
    public AssetManager getAssets() { return null; }
    public Executor getMainExecutor() { return Runnable::run; }
    public SharedPreferences getSharedPreferences(String name, int mode) { return null; }
    public Object getSystemService(String name) { return null; }
    public <T> T getSystemService(Class<T> serviceClass) { return null; }
    public String getString(int resId) { return "res:" + resId; }
    public ApplicationInfo getApplicationInfo() { return new ApplicationInfo(); }
    public PackageManager getPackageManager() { return new PackageManager(); }
}
"#,
        ),
        write_stub(
            "android/app/Activity.java",
            r#"package android.app;
import android.content.Context;
import android.content.Intent;
public abstract class Activity extends Context {
    public static final int RESULT_OK = -1;
    public boolean isFinishing() { return false; }
    public boolean isDestroyed() { return false; }
    public void startActivityForResult(Intent intent, int requestCode) {}
}
"#,
        ),
    ];
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&stub_classes)
            .args(&java_stubs),
        "javac LibraryServices JVM stubs",
    );

    // Compile the C JNI probe verifying exact-once frees and zero UAFs across JNI calls.
    let java_home = jdk
        .command("java")
        .get_envs()
        .find_map(|(k, v)| (k == "JAVA_HOME").then_some(v)?.map(PathBuf::from))
        .or_else(|| std::env::var_os("EXACT_JAVA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("JAVA_HOME").map(PathBuf::from))
        .expect("JAVA_HOME");
    let mut jni_inc = java_home.join("include");
    let jni_os_inc = jni_inc.join(if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    });
    if !jni_inc.join("jni.h").is_file() {
        let newest = |dir: PathBuf| {
            fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
                .map(|entry| entry.unwrap().path())
                .max()
                .unwrap()
        };
        let ndk = newest(android_jar.ancestors().nth(3).unwrap().join("ndk"));
        let host = newest(ndk.join("toolchains/llvm/prebuilt"));
        jni_inc = stage.0.join("include");
        fs::create_dir(&jni_inc).unwrap();
        fs::copy(
            host.join("sysroot/usr/include/jni.h"),
            jni_inc.join("jni.h"),
        )
        .unwrap();
    }
    let probe_c = stage.0.join("probe.c");
    fs::write(
        &probe_c,
        r#"
#include <jni.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <unistd.h>

typedef struct { atomic_int state; atomic_int triggered; } Handle;
static atomic_int life_freed = 0;
static atomic_int life_uaf = 0;
static atomic_int bg_uaf = 0;
static atomic_int bg_double_free = 0;
static atomic_int bg_live = 0;
static atomic_int pm_invoked = 0;
static atomic_int pm_dropped = 0;
static atomic_int pm_had_app = 0;
static atomic_int pm_had_act = 0;
static atomic_int pm_had_loader = 0;
static atomic_int bg_run_http = 0;
static atomic_int bg_run_sockets = 0;
static atomic_int bg_run_started = 0;
static atomic_int bg_trigger_count = 0;
static atomic_int bg_run_delay_ms = 0;

JNIEXPORT jlong JNICALL Java_exact_android_ProbeNative_lifeNew(JNIEnv *e, jclass c) {
    (void)e; (void)c;
    Handle *h = calloc(1, sizeof(Handle));
    atomic_store(&h->state, 1);
    return (jlong)(uintptr_t)h;
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_lifeFreeCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&life_freed);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_lifeUafCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&life_uaf);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_bgUafCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&bg_uaf);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_bgDoubleFreeCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&bg_double_free);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_bgLiveCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&bg_live);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_pmInvokedCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&pm_invoked);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_pmDroppedCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&pm_dropped);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_pmHandlesMask(JNIEnv *e, jclass c) {
    (void)e; (void)c;
    return (atomic_load(&pm_had_app) > 0 ? 1 : 0)
        | (atomic_load(&pm_had_act) > 0 ? 2 : 0)
        | (atomic_load(&pm_had_loader) > 0 ? 4 : 0);
}

JNIEXPORT void JNICALL Java_exact_android_LibraryServicesNative_invokeMainClosure(
    JNIEnv *e, jclass c, jlong ptr, jobject app, jobject act, jobject loader
) {
    (void)e; (void)c; (void)ptr;
    atomic_fetch_add(&pm_invoked, 1);
    if (app) atomic_fetch_add(&pm_had_app, 1);
    if (act) atomic_fetch_add(&pm_had_act, 1);
    if (loader) atomic_fetch_add(&pm_had_loader, 1);
}
JNIEXPORT void JNICALL Java_exact_android_LibraryServicesNative_dropMainClosure(
    JNIEnv *e, jclass c, jlong ptr, jstring code, jstring msg
) {
    (void)e; (void)c; (void)ptr; (void)code; (void)msg;
    atomic_fetch_add(&pm_dropped, 1);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_bgRunHttpCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&bg_run_http);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_bgRunSocketsCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&bg_run_sockets);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_bgRunStartedCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&bg_run_started);
}
JNIEXPORT jint JNICALL Java_exact_android_ProbeNative_bgTriggerCount(JNIEnv *e, jclass c) {
    (void)e; (void)c; return atomic_load(&bg_trigger_count);
}
JNIEXPORT void JNICALL Java_exact_android_ProbeNative_bgSetRunDelayMs(JNIEnv *e, jclass c, jint ms) {
    (void)e; (void)c; atomic_store(&bg_run_delay_ms, ms);
}

JNIEXPORT void JNICALL Java_exact_android_LibraryServicesNative_pushLife(
    JNIEnv *e, jclass c, jlong ptr, jint kind, jlong task_id
) {
    (void)e; (void)c; (void)kind; (void)task_id;
    Handle *h = (Handle *)(uintptr_t)ptr;
    if (!h) return;
    if (atomic_load(&h->state) != 1) atomic_fetch_add(&life_uaf, 1);
}
JNIEXPORT void JNICALL Java_exact_android_LibraryServicesNative_freeLife(
    JNIEnv *e, jclass c, jlong ptr
) {
    (void)e; (void)c;
    Handle *h = (Handle *)(uintptr_t)ptr;
    if (!h) return;
    if (atomic_exchange(&h->state, 2) != 1) atomic_fetch_add(&life_uaf, 1);
    atomic_fetch_add(&life_freed, 1);
}
JNIEXPORT jlong JNICALL Java_exact_android_LibraryServicesNative_bgCancelNew(JNIEnv *e, jclass c) {
    (void)e; (void)c;
    Handle *h = calloc(1, sizeof(Handle));
    atomic_store(&h->state, 1);
    atomic_fetch_add(&bg_live, 1);
    return (jlong)(uintptr_t)h;
}
JNIEXPORT void JNICALL Java_exact_android_LibraryServicesNative_bgCancelTrigger(
    JNIEnv *e, jclass c, jlong ptr
) {
    (void)e; (void)c;
    Handle *h = (Handle *)(uintptr_t)ptr;
    if (!h) return;
    if (atomic_load(&h->state) != 1) atomic_fetch_add(&bg_uaf, 1);
    atomic_store(&h->triggered, 1);
    atomic_fetch_add(&bg_trigger_count, 1);
}
JNIEXPORT void JNICALL Java_exact_android_LibraryServicesNative_bgCancelFree(
    JNIEnv *e, jclass c, jlong ptr
) {
    (void)e; (void)c;
    Handle *h = (Handle *)(uintptr_t)ptr;
    if (!h) return;
    if (atomic_exchange(&h->state, 2) != 1) atomic_fetch_add(&bg_double_free, 1);
    atomic_fetch_sub(&bg_live, 1);
}
JNIEXPORT jint JNICALL Java_exact_android_LibraryServicesNative_runBackground(
    JNIEnv *e, jclass c,
    jstring source, jobject classLoader, jlong timeoutMs, jlong cancelHandle,
    jobject host, jstring dataDir, jstring cachesDir, jstring tempDir,
    jobject httpFactory, jobject socketsFactory
) {
    (void)e; (void)c;
    if (!source || !classLoader || timeoutMs <= 0 || cancelHandle == 0 || !host || !dataDir || !cachesDir || !tempDir) {
        return 2;
    }
    if (httpFactory != NULL) {
        atomic_fetch_add(&bg_run_http, 1);
    }
    if (socketsFactory != NULL) {
        atomic_fetch_add(&bg_run_sockets, 1);
    }
    Handle *h = (Handle *)(uintptr_t)cancelHandle;
    atomic_fetch_add(&bg_run_started, 1);
    int delay_ms = atomic_load(&bg_run_delay_ms);
    for (int elapsed = 0; elapsed < delay_ms; elapsed += 2) {
        if (atomic_load(&h->triggered)) return 1;
        usleep(2000);
    }
    return atomic_load(&h->triggered) ? 1 : 0;
}
"#,
    )
    .unwrap();
    let probe_lib = stage.0.join(if cfg!(target_os = "macos") {
        "libservices_probe.dylib"
    } else {
        "libservices_probe.so"
    });
    let mut cc = Command::new("clang");
    if cfg!(target_os = "macos") {
        cc.arg("-dynamiclib");
    } else {
        cc.args(["-shared", "-fPIC"]);
    }
    run_checked(
        cc.arg("-I")
            .arg(&jni_inc)
            .arg("-I")
            .arg(&jni_os_inc)
            .arg(&probe_c)
            .arg("-o")
            .arg(&probe_lib),
        "clang libservices_probe",
    );

    // Compile production LibraryServices.kt + LibraryBackgroundService.kt + test harness.
    let native_stub = stage.0.join("NativeStub.kt");
    fs::write(
        &native_stub,
        "package exact.android\n\
         internal object Native { fun ensureLoaded() {} }\n\
         internal fun bindKotlinAndroidContext(context: android.content.Context) {}\n\
         internal fun createLibraryHttpFactory(context: android.content.Context): Any? = Object()\n\
         internal fun createLibrarySocketsFactory(): Any? = Object()\n",
    )
    .unwrap();
    let jar = stage.0.join("library-services.jar");
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&stub_classes, &stdlib, &android_jar]).unwrap())
            .arg(&native_stub)
            .arg(host.join("appcode/LibraryServices.kt"))
            .arg(host.join("appcode/LibraryBackgroundService.kt"))
            .arg(root.join("tests/jvm/LibraryServicesTest.kt"))
            .arg("-d")
            .arg(&jar),
        "kotlinc LibraryServices",
    );

    let data_dir = stage.0.join("data");
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&stub_classes, &jar, &stdlib, &android_jar]).unwrap())
            .arg("exact.android.LibraryServicesTest")
            .arg(&probe_lib)
            .arg(&data_dir),
        "java LibraryServicesTest",
    );
    println!("{stdout}");
    assert!(
        stdout
            .lines()
            .any(|line| line == "LibraryServicesTest passed"),
        "{stdout}"
    );
}
