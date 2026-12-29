//! The few calls of OpenCL that the flow solver needs. The library is part of the graphics driver and is looked up at run time,
//! so nothing has to be installed and a computer without one still runs everything else.
use std::ffi::{c_char, c_void, CString};
use std::ptr::{null, null_mut};

type P = *mut c_void;
#[cfg(windows)]
mod sys {
    use super::*;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const c_char) -> P;
        fn GetProcAddress(lib: P, name: *const c_char) -> P;
    }
    pub unsafe fn open() -> P { LoadLibraryA(c"OpenCL.dll".as_ptr()) }
    pub unsafe fn find(l: P, n: *const c_char) -> P { GetProcAddress(l, n) }
}
#[cfg(not(windows))]
mod sys {
    use super::*;
    extern "C" {
        fn dlopen(name: *const c_char, flags: i32) -> P;
        fn dlsym(lib: P, name: *const c_char) -> P;
    }
    pub unsafe fn open() -> P { dlopen(c"libOpenCL.so.1".as_ptr(), 2) }
    pub unsafe fn find(l: P, n: *const c_char) -> P { dlsym(l, n) }
}

pub struct Gpu { lib: P, ctx: P, queue: P, dev: P, pub name: String }
#[derive(Clone, Copy)]
pub struct Buf(P);
pub struct Program(P);
pub struct Kernel(P);

macro_rules! call {
    ($s:expr, $name:literal, ($($t:ty),*) -> $r:ty, $($a:expr),*) => {{
        let p = sys::find($s, concat!($name, "\0").as_ptr() as *const c_char);
        assert!(!p.is_null(), concat!("OpenCL has no ", $name));
        std::mem::transmute::<P, extern "system" fn($($t),*) -> $r>(p)($($a),*)
    }};
}
fn ok(e: i32, what: &str) -> Result<(), String> { if e == 0 { Ok(()) } else { Err(format!("OpenCL error {e}: {what}")) } }

impl Gpu {
    pub fn new() -> Result<Gpu, String> {
        unsafe {
            let lib = sys::open();
            if lib.is_null() { return Err("no OpenCL: the flow solver needs a graphics card with its driver".into()); }
            let (mut plats, mut n) = ([null_mut(); 8], 0u32);
            ok(call!(lib, "clGetPlatformIDs", (u32, *mut P, *mut u32) -> i32, 8, plats.as_mut_ptr(), &mut n), "platforms")?;
            for &pl in &plats[..n.min(8) as usize] {
                let (mut dev, mut found) = (null_mut(), 0u32);
                if call!(lib, "clGetDeviceIDs", (P, u64, u32, *mut P, *mut u32) -> i32, pl, 4, 1, &mut dev, &mut found) != 0 || found == 0 { continue; }
                let mut name = [0u8; 256];
                call!(lib, "clGetDeviceInfo", (P, u32, usize, *mut u8, *mut usize) -> i32, dev, 0x102B, 256, name.as_mut_ptr(), null_mut());
                let mut e = 0;
                let ctx = call!(lib, "clCreateContext", (*const isize, u32, *const P, P, P, *mut i32) -> P, null(), 1, &dev, null_mut(), null_mut(), &mut e);
                ok(e, "context")?;
                let queue = call!(lib, "clCreateCommandQueue", (P, P, u64, *mut i32) -> P, ctx, dev, 0, &mut e);
                ok(e, "queue")?;
                let name = String::from_utf8_lossy(&name).trim_end_matches('\0').to_string();
                return Ok(Gpu { lib, ctx, queue, dev, name });
            }
            Err("no graphics card with OpenCL found".into())
        }
    }
    pub fn program(&self, src: &str) -> Result<Program, String> {
        unsafe {
            let (p, len, mut e) = (src.as_ptr(), src.len(), 0);
            let prog = call!(self.lib, "clCreateProgramWithSource", (P, u32, *const *const u8, *const usize, *mut i32) -> P, self.ctx, 1, &p, &len, &mut e);
            ok(e, "source")?;
            let e = call!(self.lib, "clBuildProgram", (P, u32, *const P, *const c_char, P, P) -> i32, prog, 1, &self.dev, c"-cl-fast-relaxed-math -cl-mad-enable".as_ptr(), null_mut(), null_mut());
            if e != 0 {
                let mut log = vec![0u8; 20_000];
                let mut n = 0;
                call!(self.lib, "clGetProgramBuildInfo", (P, P, u32, usize, *mut u8, *mut usize) -> i32, prog, self.dev, 0x1183, log.len(), log.as_mut_ptr(), &mut n);
                return Err(String::from_utf8_lossy(&log[..n.min(log.len())]).into());
            }
            Ok(Program(prog))
        }
    }
    pub fn kernel(&self, p: &Program, name: &str) -> Result<Kernel, String> {
        let (n, mut e) = (CString::new(name).unwrap(), 0);
        let k = unsafe { call!(self.lib, "clCreateKernel", (P, *const c_char, *mut i32) -> P, p.0, n.as_ptr(), &mut e) };
        ok(e, name).map(|_| Kernel(k))
    }
    pub fn buffer(&self, bytes: usize) -> Result<Buf, String> {
        let mut e = 0;
        let b = unsafe { call!(self.lib, "clCreateBuffer", (P, u64, usize, P, *mut i32) -> P, self.ctx, 1, bytes, null_mut(), &mut e) };
        ok(e, "not enough video memory").map(|_| Buf(b))
    }
    pub fn write<T: Copy>(&self, b: Buf, v: &[T]) -> Result<(), String> {
        ok(unsafe { call!(self.lib, "clEnqueueWriteBuffer", (P, P, u32, usize, usize, *const c_void, u32, P, P) -> i32, self.queue, b.0, 1, 0, std::mem::size_of_val(v), v.as_ptr() as *const c_void, 0, null_mut(), null_mut()) }, "write")
    }
    pub fn read(&self, b: Buf, v: &mut [f32]) -> Result<(), String> {
        ok(unsafe { call!(self.lib, "clEnqueueReadBuffer", (P, P, u32, usize, usize, *mut c_void, u32, P, P) -> i32, self.queue, b.0, 1, 0, std::mem::size_of_val(v), v.as_mut_ptr() as *mut c_void, 0, null_mut(), null_mut()) }, "read")
    }
    pub fn arg<T: Copy>(&self, k: &Kernel, i: u32, v: T) -> Result<(), String> {
        ok(unsafe { call!(self.lib, "clSetKernelArg", (P, u32, usize, *const c_void) -> i32, k.0, i, std::mem::size_of::<T>(), &v as *const T as *const c_void) }, "argument")
    }
    pub fn run(&self, k: &Kernel, n: usize) -> Result<(), String> {
        ok(unsafe { call!(self.lib, "clEnqueueNDRangeKernel", (P, P, u32, *const usize, *const usize, *const usize, u32, P, P) -> i32, self.queue, k.0, 1, null(), &n, null(), 0, null_mut(), null_mut()) }, "run")
    }
    pub fn finish(&self) -> Result<(), String> { ok(unsafe { call!(self.lib, "clFinish", (P) -> i32, self.queue) }, "finish") }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        // buffers and kernels go with the context when the process ends; only one solver runs per process
        unsafe { call!(self.lib, "clReleaseCommandQueue", (P) -> i32, self.queue); }
    }
}
