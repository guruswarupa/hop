//! JNI entry point that hands the Android application context to iroh, so
//! its DNS resolver can read the active network's DNS servers (Android has no
//! /etc/resolv.conf). Without it iroh falls back to public resolvers, which
//! fails on networks that block outside DNS.
//!
//! Kotlin: `HopAndroid.installContext(applicationContext)` after
//! `System.loadLibrary("hop_core")`, once per process, before `HopNode.open`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use jni_sys::{JNIEnv, JavaVM, jclass, jobject};

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// # Safety
/// Called by the JVM with a valid `env` and a live `context` reference.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_social_hop_data_rust_HopAndroid_installContext(
    env: *mut JNIEnv,
    _class: jclass,
    context: jobject,
) {
    if env.is_null() || context.is_null() || INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    unsafe {
        let fns = &**env;
        let mut vm: *mut JavaVM = std::ptr::null_mut();
        if (fns.v1_1.GetJavaVM)(env, &mut vm) != 0 || vm.is_null() {
            INSTALLED.store(false, Ordering::SeqCst);
            return;
        }
        // A global ref keeps the application context valid for the process lifetime.
        let global = (fns.v1_1.NewGlobalRef)(env, context);
        if global.is_null() {
            INSTALLED.store(false, Ordering::SeqCst);
            return;
        }
        hop_net::iroh::dns::install_android_jni_context(vm as *mut c_void, global as *mut c_void);
    }
    crate::logging::init();
    tracing::info!("android context installed (system DNS available to iroh)");
}
