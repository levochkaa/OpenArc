//! Which interface the library was built for. The Kotlin bindings name a type by its place among all types, so with
//! bindings of another build they would read and free objects as other types. UniFFI's JNI generator does not compare
//! the two; the bindings do it when they load the library (script/rust_core_android.sh), and Gradle before it packs it.

use std::ffi::c_void;

const NAME: &[u8; 23] = b"openarc-core-interface:";

/// 16 hexadecimal digits. Cargo builds the library again when they change.
const HASH: &str = match option_env!("OPENARC_CORE_INTERFACE") {
    Some(hash) => hash,
    None => "0000000000000000",
};

/// `openarc-core-interface:` and the hash, for Gradle to find in the file (Android/core/build.gradle.kts).
#[no_mangle]
pub static OPENARC_CORE_INTERFACE: [u8; NAME.len() + 16] = {
    assert!(HASH.len() == 16, "OPENARC_CORE_INTERFACE is 16 hexadecimal digits");
    let mut text = [0; NAME.len() + 16];
    let mut index = 0;
    while index < text.len() {
        text[index] = if index < NAME.len() { NAME[index] } else { HASH.as_bytes()[index - NAME.len()] };
        index += 1;
    }
    text
};

/// `CoreInterface.library()` in the Kotlin bindings, in the package the APK keeps the names of (openarc.flags).
#[no_mangle]
extern "system" fn Java_uniffi_openarc_1core_CoreInterface_library(_env: *mut c_void, _class: *mut c_void) -> i64 {
    u64::from_str_radix(HASH, 16).unwrap_or_default() as i64
}
