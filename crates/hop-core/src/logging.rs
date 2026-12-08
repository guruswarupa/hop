//! Routes `tracing` output to logcat on Android (tag `hop`). Elsewhere the
//! embedding program installs its own subscriber, so this is a no-op.

#[cfg(target_os = "android")]
mod imp {
    use std::ffi::CString;
    use std::io::{self, Write};
    use std::os::raw::{c_char, c_int};

    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    const ANDROID_LOG_INFO: c_int = 4;
    const TAG: &[u8] = b"hop\0";

    /// One logcat line per formatted event.
    #[derive(Default)]
    pub struct Logcat(Vec<u8>);

    impl Write for Logcat {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for Logcat {
        fn drop(&mut self) {
            let mut line = std::mem::take(&mut self.0);
            while line.last().is_some_and(|b| *b == b'\n') {
                line.pop();
            }
            line.retain(|b| *b != 0);
            if line.is_empty() {
                return;
            }
            if let Ok(text) = CString::new(line) {
                // SAFETY: both pointers are valid NUL-terminated strings for the call.
                unsafe {
                    __android_log_write(ANDROID_LOG_INFO, TAG.as_ptr().cast(), text.as_ptr());
                }
            }
        }
    }

    pub fn init() {
        use tracing_subscriber::EnvFilter;
        let filter =
            EnvFilter::new("info,iroh=warn,noq=warn,iroh_relay=warn,netwatch=warn,portmapper=warn");
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .without_time() // logcat stamps lines itself
            .with_target(true)
            .with_writer(Logcat::default)
            .try_init();
    }
}

/// Installs the logcat subscriber once per process (Android only).
pub fn init() {
    #[cfg(target_os = "android")]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(imp::init);
    }
}
