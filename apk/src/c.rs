//! The bridge to Swift: plain C calls, declared in ios/dfc.h.
use crate::app;

extern "C" {
    /// Written in Swift. Null means it failed; otherwise `len` bytes from malloc, ours to free.
    fn dfc_up(op: i32, data: *const u8, n: usize, len: *mut usize) -> *mut u8;
    fn free(p: *mut std::ffi::c_void);
}

#[derive(Clone, Copy)]
pub struct Env;
impl Env {
    pub fn up(&self, op: i32, b: &[u8]) -> Option<Vec<u8>> {
        unsafe {
            let mut n = 0;
            let p = dfc_up(op, b.as_ptr(), b.len(), &mut n);
            if p.is_null() { return None }
            let v = std::slice::from_raw_parts(p, n).to_vec();
            free(p as _);
            Some(v)
        }
    }
}

/// The answer is `len` bytes that go back to `dfc_drop`.
#[no_mangle]
pub unsafe extern "C" fn dfc_rust(op: i32, data: *const u8, n: usize, len: *mut usize) -> *mut u8 {
    let b = if n == 0 { &[][..] } else { std::slice::from_raw_parts(data, n) };
    let r = std::panic::catch_unwind(|| app::entry(Env, op, b)).unwrap_or_default().into_boxed_slice();
    *len = r.len();
    Box::into_raw(r) as *mut u8
}
#[no_mangle]
pub unsafe extern "C" fn dfc_drop(p: *mut u8, n: usize) { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n))) }
