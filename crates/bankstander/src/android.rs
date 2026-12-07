//! JNI bridge to `java/dev/bankstander/app/AndroidUi.java`.
//!
//! cargo-apk packages no Java code, so `build.rs` compiles that class into a dex that
//! is embedded here and loaded with `InMemoryDexClassLoader` (API 26+). Rust only calls
//! static methods and polls for results; Java never calls back into native code.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JIntArray, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use winit::platform::android::activity::AndroidApp;

static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dex/classes.dex"));
const CLASS: &str = "dev.bankstander.app.AndroidUi";
/// Local refs reserved per JNI call; each call creates at most a handful.
const LOCAL_FRAME: i32 = 16;

struct Bridge {
    vm: JavaVM,
    activity: GlobalRef,
    class: GlobalRef,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

/// Loads the helper class. Call once from `android_main`; failures are logged and
/// leave the bridge unavailable.
pub fn init(app: &AndroidApp) {
    match load(app) {
        Ok(b) => {
            let _ = BRIDGE.set(b);
        }
        Err(e) => log::error!("android bridge unavailable: {e}"),
    }
}

fn load(app: &AndroidApp) -> Result<Bridge, String> {
    // SAFETY: android-activity hands out the process's JavaVM and the activity's global ref.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    // A local frame frees the temporary local refs; only the global refs survive.
    let result = env.with_local_frame(LOCAL_FRAME, |env| -> jni::errors::Result<(GlobalRef, GlobalRef)> {
        // SAFETY: the pointer is a valid global reference owned by NativeActivity.
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        let activity = env.new_global_ref(activity)?;
        // The class loader may keep reading the buffer, so it gets 'static memory.
        let dex: &'static mut [u8] = Box::leak(DEX.to_vec().into_boxed_slice());
        // SAFETY: `dex` is leaked, so it outlives the buffer.
        let buf = unsafe { env.new_direct_byte_buffer(dex.as_mut_ptr(), dex.len()) }?;
        let parent = env.call_method(&activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
        let loader = env.new_object(
            "dalvik/system/InMemoryDexClassLoader",
            "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
            &[JValue::Object(&buf), JValue::Object(&parent)],
        )?;
        let name = env.new_string(CLASS)?;
        let class = env
            .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
            .l()?;
        Ok((activity, env.new_global_ref(class)?))
    });
    match result {
        Ok((activity, class)) => Ok(Bridge { vm, activity, class }),
        Err(e) => Err(describe(&mut env, e)),
    }
}

/// Clears a pending Java exception (logging it) and returns a message.
fn describe(env: &mut JNIEnv, e: jni::errors::Error) -> String {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    e.to_string()
}

fn with_bridge<T>(what: &str, f: impl FnOnce(&mut JNIEnv, &Bridge, &JClass) -> jni::errors::Result<T>) -> Option<T> {
    let b = BRIDGE.get()?;
    let mut env = match b.vm.attach_current_thread_permanently() {
        Ok(env) => env,
        Err(e) => {
            log::error!("{what}: attach failed: {e}");
            return None;
        }
    };
    let class: &JClass = b.class.as_obj().into();
    // This thread stays attached and never returns to Java, so local refs would never
    // be freed (ART aborts at ~512); every call gets its own local frame.
    match env.with_local_frame(LOCAL_FRAME, |env| f(env, b, class)) {
        Ok(v) => Some(v),
        Err(e) => {
            let msg = describe(&mut env, e);
            log::error!("{what}: {msg}");
            None
        }
    }
}

/// Opens the native text dialog in the app's look (`None`: no frame drawn yet, so the
/// Java side picks its own sizes). Returns false if it could not be opened.
pub fn show_text_input(id: u64, title: &str, initial: &str, look: Option<&crate::text_input::DialogLook>) -> bool {
    with_bridge("showTextInput", |env, b, class| {
        let title = env.new_string(title)?;
        let initial = env.new_string(initial)?;
        let fonts_dir = env.new_string(look.map_or("", |l| l.fonts_dir.as_str()))?;
        // Zeros tell Java to use its own defaults.
        let (ppp, title_px, text_px, width, pad, touch) =
            look.map_or((0.0, 0.0, 0.0, 0, 0, 0), |l| (l.px_per_point, l.title_px, l.text_px, l.width_px, l.pad_px, l.touch_px));
        env.call_static_method(
            class,
            "showTextInput",
            "(Landroid/app/Activity;JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;FFFIII)V",
            &[
                JValue::Object(b.activity.as_obj()),
                JValue::Long(id as i64),
                JValue::Object(&title),
                JValue::Object(&initial),
                JValue::Object(&fonts_dir),
                JValue::Float(ppp),
                JValue::Float(title_px),
                JValue::Float(text_px),
                JValue::Int(width),
                JValue::Int(pad),
                JValue::Int(touch),
            ],
        )?;
        Ok(())
    })
    .is_some()
}

/// The oldest queued dialog event (live text or result) in its wire form (see
/// `text_input::decode`).
pub fn poll_text_input() -> Option<String> {
    with_bridge("poll", |env, _, class| {
        let obj = env.call_static_method(class, "poll", "()Ljava/lang/String;", &[])?.l()?;
        if obj.is_null() {
            return Ok(None);
        }
        Ok(Some(env.get_string(&JString::from(obj))?.into()))
    })
    .flatten()
}

/// System bar + cutout insets in pixels as `[left, top, right, bottom]`, or `None`
/// while the window isn't attached.
pub fn insets_px() -> Option<[i32; 4]> {
    with_bridge("insets", |env, b, class| {
        let obj = env
            .call_static_method(class, "insets", "(Landroid/app/Activity;)[I", &[JValue::Object(b.activity.as_obj())])?
            .l()?;
        if obj.is_null() {
            return Ok(None);
        }
        let arr = JIntArray::from(obj);
        let mut px = [0i32; 4];
        env.get_int_array_region(&arr, 0, &mut px)?;
        Ok(Some(px))
    })
    .flatten()
}

/// Moves the app's task to the background, as Back does at the root of an app.
pub fn move_to_back() {
    with_bridge("moveToBack", |env, b, class| {
        env.call_static_method(class, "moveToBack", "(Landroid/app/Activity;)V", &[JValue::Object(b.activity.as_obj())])?;
        Ok(())
    });
}
