//! Java <-> Rust bridge. Java is thin by design (like rustyhome's
//! bridges): overlay service + window, SurfaceView hosting,
//! HttpURLConnection, SharedPreferences dump/apply, intents, SAF.
//! Everything else is Rust/GPUI.
//!
//! Wire formats (all strings, no parcelables):
//! - prefs dump: see rustyfeed_core::settings.
//! - http result: `code \n etag \n lastModified \n base64(body)`,
//!   or `ERR \n message`.
//! - events Java -> Rust: one string per event, first line is the
//!   kind (`panel_open`, `activity_resume`, `opml_import\n<text>`,
//!   `opml_error\n<msg>`, `back`, `mode <n>`,
//!   `overlay_bind\n<status>` — last overlay bind outcome, also
//!   persisted by Java in feed_state for Settings).

#![cfg(target_os = "android")]

use crate::engine::{Engine, HttpClient, HttpResponse, MAX_BODY_BYTES};
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jobject};
use jni::errors::ThrowRuntimeExAndDefault;
use jni::{Env, EnvUnowned, JavaVM};
use rustyfeed_core::settings::Settings;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static JAVA_VM: OnceLock<JavaVM> = OnceLock::new();
/// Raw global-ref jobject for FeedBridge class (leaked global
/// ref, process lifetime), as usize for Sync.
static BRIDGE_CLASS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// 0 = overlay panel, 1 = main activity, 2 = settings activity.
static MODE: Mutex<i32> = Mutex::new(1);

pub fn engine() -> Option<Arc<Engine>> {
    ENGINE.get().cloned()
}

pub fn mode() -> i32 {
    *MODE.lock().unwrap()
}

pub fn poll_events() -> Vec<String> {
    EVENTS.lock().unwrap().drain(..).collect()
}

fn queue_event(event: String) {
    EVENTS.lock().unwrap().push(event);
}

fn get_string(env: &mut Env, obj: &JObject) -> String {
    if obj.is_null() {
        return String::new();
    }
    let jstr = unsafe { JString::from_raw(env, obj.as_raw()) };
    jstr.to_string()
}

fn with_bridge_env<T>(f: impl FnOnce(&mut Env, &JClass) -> Result<T, String>) -> Result<T, String> {
    let vm = JAVA_VM.get().ok_or("JavaVM not captured yet")?;
    let class_raw = BRIDGE_CLASS.load(std::sync::atomic::Ordering::SeqCst);
    if class_raw == 0 {
        return Err("bridge class not captured yet".into());
    }
    let mut result: Option<Result<T, String>> = None;
    vm.attach_current_thread(|env: &mut Env| -> Result<(), jni::errors::Error> {
        let class = unsafe { JClass::from_raw(env, class_raw as jobject) };
        let r = f(env, &class);
        if r.is_err() {
            env.exception_clear();
        }
        result = Some(r);
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    result.unwrap()
}

fn call_static_string(
    method: &'static jni::strings::JNIStr,
    sig: jni::signature::MethodSignature<'static, 'static>,
    args: &[&str],
) -> Result<String, String> {
    with_bridge_env(|env, class| {
        let jargs: Vec<JString> = args
            .iter()
            .map(|a| env.new_string(a).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        let values: Vec<JValue> = jargs.iter().map(|a| JValue::Object(a)).collect();
        let result = env
            .call_static_method(class, method, &sig, &values)
            .and_then(|v| v.l())
            .map_err(|e| e.to_string())?;
        Ok(get_string(env, &result))
    })
}

pub fn apply_prefs(dump: &str) {
    let _ = call_static_string(
        jni::jni_str!("applyPrefs"),
        jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
        &[dump],
    );
}

pub fn open_url(url: &str) -> bool {
    call_static_string(
        jni::jni_str!("openUrl"),
        jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
        &[url],
    )
    .map(|s| s == "ok")
    .unwrap_or(false)
}

pub fn open_settings() {
    let _ = call_static_string(
        jni::jni_str!("openSettings"),
        jni::jni_sig!("()Ljava/lang/String;"),
        &[],
    );
}

pub fn close_panel_or_finish() {
    let _ = call_static_string(
        jni::jni_str!("closePanelOrFinish"),
        jni::jni_sig!("()Ljava/lang/String;"),
        &[],
    );
}

pub fn import_opml() {
    let _ = call_static_string(
        jni::jni_str!("importOpml"),
        jni::jni_sig!("()Ljava/lang/String;"),
        &[],
    );
}

pub fn import_bundle() {
    let _ = call_static_string(
        jni::jni_str!("importBundle"),
        jni::jni_sig!("()Ljava/lang/String;"),
        &[],
    );
}

pub fn export_opml(content: &str) {
    let _ = call_static_string(
        jni::jni_str!("exportOpml"),
        jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
        &[content],
    );
}

/// Downscaled PNG bytes for an image URL, or empty on failure.
pub fn fetch_image_png(url: &str) -> Vec<u8> {
    let encoded = call_static_string(
        jni::jni_str!("fetchImagePng"),
        jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
        &[url],
    )
    .unwrap_or_default();
    b64_decode(&encoded)
}

pub fn show_keyboard() {
    gpui_mobile::show_keyboard();
}

pub fn hide_keyboard() {
    gpui_mobile::hide_keyboard();
}

struct JavaHttp;

impl HttpClient for JavaHttp {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, String> {
        let header_text = headers
            .iter()
            .map(|(k, v)| format!("{k}\t{v}"))
            .collect::<Vec<_>>()
            .join("\n");
        let body_text = body
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let raw = call_static_string(
            jni::jni_str!("http"),
            jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            &[method, url, &header_text, &body_text],
        )?;
        let mut lines = raw.splitn(8, '\n');
        let first = lines.next().unwrap_or("");
        if first == "ERR" {
            let kind = lines.next().unwrap_or("network").to_string();
            let message = lines.next().unwrap_or("network error").to_string();
            return Err(if kind == "too-large" {
                format!("too-large: {message}")
            } else {
                message
            });
        }
        let code: i32 = first
            .trim()
            .parse()
            .map_err(|_| "bad http bridge reply".to_string())?;
        let opt = |v: Option<&str>| {
            let v = v.unwrap_or("").to_string();
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        };
        let etag = opt(lines.next());
        let last_modified = opt(lines.next());
        let content_type = opt(lines.next());
        let cache_control = opt(lines.next());
        let retry_after = opt(lines.next());
        let final_url = lines.next().unwrap_or("").to_string();
        let body = b64_decode(lines.next().unwrap_or(""));
        if body.len() > MAX_BODY_BYTES * 4 && (200..300).contains(&code) {
            return Err("too-large: response larger than 8 MB, refusing".into());
        }
        Ok(HttpResponse {
            code,
            etag,
            last_modified,
            content_type,
            cache_control,
            retry_after,
            final_url,
            body,
        })
    }
}

fn b64_decode(s: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| val(*b).is_some()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut acc: u32 = 0;
        for (i, b) in chunk.iter().enumerate() {
            acc |= (val(*b).unwrap_or(0) as u32) << (18 - 6 * i);
        }
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(acc as u8);
        }
    }
    out
}

// ---- JNI entry points (dev.rustyhome.feed.FeedBridge) ----
//
// CRITICAL (0.5.3, emulator-reproduced SIGSEGV): the first JNI
// argument must be `EnvUnowned`, the repr(transparent) FFI-safe
// wrapper around the raw JNIEnv pointer the JVM passes.
// `jni::Env` is a multi-field struct (raw + level + owns flag)
// that is NOT FFI-safe; declaring `env: Env` here (0.3.0-0.5.2)
// shifted every argument and dereferenced garbage, crashing
// the process in nativeInit before the overlay service could
// return its binder (connect_timeout in rustyhome) and before
// the standalone activity could draw. Upgrade via with_env,
// which also catch_unwinds so panics cannot cross FFI.

/// Called once from Java (service or activity, whichever starts
/// first): captures VM + bridge class, builds the engine from
/// the prefs dump, starts the GPUI render thread.
#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeInit<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    class: JClass<'caller>,
    files_dir: JString<'caller>,
    prefs_dump: JString<'caller>,
    tz_offset_minutes: jint,
) {
    unowned_env
        .with_env(|env| -> Result<(), jni::errors::Error> {
            if let Ok(vm) = env.get_java_vm() {
                let _ = JAVA_VM.set(vm);
            }
            if let Ok(global) = env.new_global_ref(&class) {
                // Leak the global ref: process lifetime, like the VM.
                let raw = AsRef::<JObject>::as_ref(&global).as_raw() as usize;
                std::mem::forget(global);
                BRIDGE_CLASS.store(raw, std::sync::atomic::Ordering::SeqCst);
            }
            if ENGINE.get().is_some() {
                return Ok(());
            }
            android_logger::init_once(
                android_logger::Config::default()
                    .with_max_level(log::LevelFilter::Info)
                    .with_tag("rustyfeed"),
            );
            gpui_mobile::android::jni::install_panic_hook();
            let files_dir = get_string(env, &files_dir);
            let prefs_dump = get_string(env, &prefs_dump);
            let settings = Settings::from_dump(&prefs_dump);
            crate::agent::init(
                &PathBuf::from(&files_dir),
                tz_offset_minutes,
                settings.wykop_tags(),
            );
            crate::endpoint::init(&PathBuf::from(&files_dir));
            let engine = Engine::new(
                PathBuf::from(files_dir),
                Arc::new(JavaHttp),
                tz_offset_minutes,
                settings,
            );
            *engine.on_settings_changed.lock().unwrap() =
                Some(Box::new(|settings: &Settings| {
                    apply_prefs(&settings.to_dump());
                }));
            let _ = ENGINE.set(engine);
            crate::start_gpui();
            log::info!("rustyfeed nativeInit done");
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// Register the current Activity with gpui-mobile (IME + a11y).
#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeSetHostActivity<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    activity: JObject<'caller>,
) {
    unowned_env
        .with_env(|env| -> Result<(), jni::errors::Error> {
            if let Err(e) = gpui_mobile::android::jni::set_host_activity(env, &activity) {
                log::warn!("set_host_activity failed: {e}");
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeSurfaceCreated<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    surface: JObject<'caller>,
    scale: f32,
    mode_arg: jint,
) {
    unowned_env
        .with_env(|env| -> Result<(), jni::errors::Error> {
            *MODE.lock().unwrap() = mode_arg;
            queue_event(format!("mode {mode_arg}"));
            let window = unsafe {
                ndk::native_window::NativeWindow::from_surface(
                    env.get_raw() as *mut std::ffi::c_void as *mut _,
                    surface.as_raw() as *mut std::ffi::c_void as *mut _,
                )
            };
            match window {
                Some(window) => {
                    gpui_mobile::android::host::surface_created(window, scale);
                    gpui_mobile::android::host::resumed();
                }
                None => log::error!("ANativeWindow_fromSurface returned null"),
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeSurfaceDestroyed<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    mode_arg: jint,
) {
    unowned_env
        .with_env(|_env| -> Result<(), jni::errors::Error> {
            // Respect the mode: panel/main/settings share one GPUI
            // host, so a stale destroy from a surface that is no
            // longer current must not tear down the live surface.
            let current = mode();
            if crate::surface_destroy_applies(current, mode_arg) {
                gpui_mobile::android::host::surface_destroyed();
            } else {
                log::info!(
                    "ignoring surfaceDestroyed for stale mode {mode_arg} (current mode {current})"
                );
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeMotion<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    action: jint,
    action_index: jint,
    ids: JObject<'caller>,
    xs: JObject<'caller>,
    ys: JObject<'caller>,
) {
    unowned_env
        .with_env(|env| -> Result<(), jni::errors::Error> {
            let read_ints = |env: &mut Env, obj: &JObject| -> Vec<i32> {
                let arr = unsafe { jni::objects::JIntArray::from_raw(env, obj.as_raw()) };
                let len = env.get_array_length(&arr).unwrap_or(0);
                let mut buf = vec![0i32; len.max(0) as usize];
                if env.get_int_array_region(&arr, 0, &mut buf).is_err() {
                    env.exception_clear();
                    return Vec::new();
                }
                buf
            };
            let read_floats = |env: &mut Env, obj: &JObject| -> Vec<f32> {
                let arr = unsafe { jni::objects::JFloatArray::from_raw(env, obj.as_raw()) };
                let len = env.get_array_length(&arr).unwrap_or(0);
                let mut buf = vec![0f32; len.max(0) as usize];
                if env.get_float_array_region(&arr, 0, &mut buf).is_err() {
                    env.exception_clear();
                    return Vec::new();
                }
                buf
            };
            let ids = read_ints(env, &ids);
            let xs = read_floats(env, &xs);
            let ys = read_floats(env, &ys);
            let pointers: Vec<gpui_mobile::android::host::Pointer> = ids
                .iter()
                .enumerate()
                .map(|(i, id)| gpui_mobile::android::host::Pointer {
                    id: *id,
                    x: xs.get(i).copied().unwrap_or(0.0),
                    y: ys.get(i).copied().unwrap_or(0.0),
                })
                .collect();
            gpui_mobile::android::host::motion_event(
                action as u32,
                action_index.max(0) as usize,
                &pointers,
            );
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeKey<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    key_code: jint,
    action: jint,
    meta_state: jint,
) {
    unowned_env
        .with_env(|_env| -> Result<(), jni::errors::Error> {
            gpui_mobile::android::host::key(key_code, action, meta_state);
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeEvent<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    event: JString<'caller>,
) {
    unowned_env
        .with_env(|env| -> Result<(), jni::errors::Error> {
            queue_event(get_string(env, &event));
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeHasContent<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> jboolean {
    unowned_env
        .with_env(|_env| -> Result<jboolean, jni::errors::Error> {
            Ok(match engine() {
                Some(engine) => engine.settings().has_any_source(),
                None => true,
            })
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// MCP-shaped agent dispatch (AgentService IPC); caller is
/// Binder-verified in Java.
#[no_mangle]
pub extern "system" fn Java_dev_rustyhome_feed_FeedBridge_nativeAgentCall<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    request_json: JString<'caller>,
    caller: JString<'caller>,
) -> jni::sys::jstring {
    unowned_env
        .with_env(|env| -> Result<jni::sys::jstring, jni::errors::Error> {
            let request = get_string(env, &request_json);
            let caller = get_string(env, &caller);
            let response = match engine() {
                Some(engine) => crate::agent::dispatch(&engine, &request, &caller),
                None => "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32000,\"message\":\"engine not initialised\"}}".into(),
            };
            Ok(match env.new_string(&response) {
                Ok(s) => s.into_raw(),
                Err(_) => {
                    env.exception_clear();
                    std::ptr::null_mut()
                }
            })
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

// Keep jobject import used on all cfgs of this module.
#[allow(dead_code)]
fn _unused(_: jobject) {}
