//! The bridge to Java.
use crate::app;
use std::ffi::{c_char, c_void};
type Obj = *mut c_void;

/// The JNI function table of the current thread. Slots are fixed by the JNI specification.
#[derive(Clone, Copy)]
pub struct Env { env: *mut *const [*const c_void; 230], class: Obj }
impl Env {
    unsafe fn slot(&self, i: usize) -> *const c_void { (**self.env)[i] }
    unsafe fn bytes(&self, a: Obj) -> Vec<u8> {
        if a.is_null() { return vec![] }
        let len: extern "system" fn(*mut c_void, Obj) -> i32 = std::mem::transmute(self.slot(171));
        let get: extern "system" fn(*mut c_void, Obj, i32, i32, *mut u8) = std::mem::transmute(self.slot(200));
        let n = len(self.env as _, a);
        let mut v = vec![0; n as usize];
        get(self.env as _, a, 0, n, v.as_mut_ptr());
        v
    }
    unsafe fn array(&self, b: &[u8]) -> Obj {
        let new: extern "system" fn(*mut c_void, i32) -> Obj = std::mem::transmute(self.slot(176));
        let set: extern "system" fn(*mut c_void, Obj, i32, i32, *const u8) = std::mem::transmute(self.slot(208));
        let a = new(self.env as _, b.len() as i32);
        if !a.is_null() { set(self.env as _, a, 0, b.len() as i32, b.as_ptr()); }
        a
    }
    /// Calls `static byte[] Core.up(int, byte[])`. `None` when Java returned null or threw.
    pub fn up(&self, op: i32, b: &[u8]) -> Option<Vec<u8>> {
        unsafe {
            let e = self.env as *mut c_void;
            let method: extern "system" fn(*mut c_void, Obj, *const c_char, *const c_char) -> Obj = std::mem::transmute(self.slot(113));
            let call: extern "system" fn(*mut c_void, Obj, Obj, *const u64) -> Obj = std::mem::transmute(self.slot(116));
            let clear: extern "system" fn(*mut c_void) = std::mem::transmute(self.slot(17));
            let threw: extern "system" fn(*mut c_void) -> u8 = std::mem::transmute(self.slot(228));
            let drop: extern "system" fn(*mut c_void, Obj) = std::mem::transmute(self.slot(23));
            let a = self.array(b);
            if a.is_null() { clear(e); return None }
            let id = method(e, self.class, c"up".as_ptr(), c"(I[B)[B".as_ptr());
            if id.is_null() { clear(e); drop(e, a); return None }
            let r = call(e, self.class, id, [op as u32 as u64, a as u64].as_ptr());
            drop(e, a);
            if threw(e) != 0 { clear(e); return None }
            if r.is_null() { return None }
            let v = self.bytes(r);
            drop(e, r);
            Some(v)
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_dfc_cloud_Core_rust(env: *mut *const [*const c_void; 230], class: Obj, op: i32, data: Obj) -> Obj {
    let e = Env { env, class };
    let b = e.bytes(data);
    let r = std::panic::catch_unwind(|| app::entry(e, op, &b)).unwrap_or_default();
    e.array(&r)
}
