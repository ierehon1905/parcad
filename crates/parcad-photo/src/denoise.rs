//! Open Image Denoise, loaded from the `ospray/` folder beside the renderer when a picture is ready to clean.

use libloading::Library;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;

type Handle = *mut c_void;
const FLOAT3: c_int = 3;

#[derive(Clone, Copy, Debug)]
pub enum On {
    /// The fastest device the machine has: Metal, CUDA, HIP or SYCL where its library is there, else the CPU.
    Fastest = 0,
    Cpu = 1,
}

/// How long a cleaning may take, against how clean it leaves the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// For a frame replaced in a moment.
    Fast = 4,
    High = 6,
}

impl Quality {
    /// The network it uses, beside the libraries: tools/build-photo.sh builds them with none inside.
    fn network(self) -> &'static str {
        match self {
            Quality::Fast => "rt_hdr_alb_nrm_small.tza",
            Quality::High => "rt_hdr_alb_nrm.tza",
        }
    }
}

const LIBRARY: &str = if cfg!(target_os = "macos") {
    "libOpenImageDenoise.2.dylib"
} else if cfg!(windows) {
    "OpenImageDenoise.dll"
} else {
    "libOpenImageDenoise.so.2"
};

/// Where a bundle puts the libraries, from the folder this program is in: beside it in an archive
/// and on Windows, then as the Mac app and the Linux packages carry their resources.
const FOLDERS: [&str; 3] = ["ospray", "../Resources/ospray", "../lib/ParCAD/ospray"];

pub struct Denoiser {
    library: Library,
    folder: PathBuf,
    device: Handle,
    /// Set up for a size and a quality: a turning part's and a still one's.
    ready: Vec<Ready>,
}

struct Ready {
    quality: Quality,
    width: usize,
    height: usize,
    buffer: Handle,
    filter: Handle,
    /// The filter reads it where it lies.
    _network: Vec<u8>,
}

/// Windows looks for what a library needs beside the program alone, never beside that library.
#[cfg(windows)]
unsafe fn look_for_libraries_in(folder: &std::path::Path) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetDllDirectoryW(folder: *const u16) -> c_int;
    }
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    SetDllDirectoryW(wide.as_ptr());
}

#[cfg(not(windows))]
unsafe fn look_for_libraries_in(_: &std::path::Path) {}

macro_rules! call {
    ($self:ident, $name:literal, fn($($t:ty),*) $(-> $r:ty)?, $($arg:expr),*) => {{
        let f = $self.library.get::<unsafe extern "C" fn($($t),*) $(-> $r)?>($name).map_err(|e| e.to_string())?;
        f($($arg),*)
    }};
}

impl Denoiser {
    /// The one shipped with this program.
    pub fn load(on: On) -> Result<Denoiser, String> {
        let program = std::env::current_exe().map_err(|e| format!("could not tell where this program is: {e}"))?;
        let folders = FOLDERS.map(|folder| program.with_file_name(folder));
        let folder = folders.iter().find(|folder| folder.join(LIBRARY).is_file()).unwrap_or(&folders[0]).clone();
        let path = folder.join(LIBRARY);
        // SAFETY: the library is the one the renderer ships; every signature below is OIDN 2's C API.
        unsafe {
            look_for_libraries_in(&folder);
            let library = Library::new(&path).map_err(|e| format!("could not load {}: {e}", path.display()))?;
            let mut it = Denoiser { library, folder, device: std::ptr::null_mut(), ready: Vec::new() };
            it.device = call!(it, b"oidnNewDevice", fn(c_int) -> Handle, on as c_int);
            call!(it, b"oidnCommitDevice", fn(Handle), it.device);
            it.check()?;
            Ok(it)
        }
    }

    unsafe fn check(&self) -> Result<(), String> {
        let mut said: *const c_char = std::ptr::null();
        match call!(self, b"oidnGetDeviceError", fn(Handle, *mut *const c_char) -> c_int, self.device, &mut said) {
            0 => Ok(()),
            _ if said.is_null() => Err("the denoiser failed without a word".into()),
            _ => Err(format!("the denoiser failed: {}", CStr::from_ptr(said).to_string_lossy())),
        }
    }

    unsafe fn prepare(&self, quality: Quality, width: usize, height: usize) -> Result<Ready, String> {
        let pixels = width * height;
        let buffer = call!(self, b"oidnNewBuffer", fn(Handle, usize) -> Handle, self.device, pixels * 16 * 4);
        let name = |s: &str| CString::new(s).expect("no zero byte");
        let filter = call!(self, b"oidnNewFilter", fn(Handle, *const c_char) -> Handle, self.device, name("RT").as_ptr());
        for (k, image) in ["color", "albedo", "normal", "output"].into_iter().enumerate() {
            call!(
                self,
                b"oidnSetFilterImage",
                fn(Handle, *const c_char, Handle, c_int, usize, usize, usize, usize, usize),
                filter,
                name(image).as_ptr(),
                buffer,
                FLOAT3,
                width,
                height,
                k * pixels * 16,
                16,
                0
            );
        }
        call!(self, b"oidnSetFilterBool", fn(Handle, *const c_char, bool), filter, name("hdr").as_ptr(), true);
        call!(self, b"oidnSetFilterInt", fn(Handle, *const c_char, c_int), filter, name("quality").as_ptr(), quality as c_int);
        let path = self.folder.join(quality.network());
        let mut network = std::fs::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
        call!(
            self,
            b"oidnSetSharedFilterData",
            fn(Handle, *const c_char, *mut c_void, usize),
            filter,
            name("weights").as_ptr(),
            network.as_mut_ptr().cast(),
            network.len()
        );
        call!(self, b"oidnCommitFilter", fn(Handle), filter);
        self.check()?;
        Ok(Ready { quality, width, height, buffer, filter, _network: network })
    }

    unsafe fn release(&mut self, quality: Option<Quality>) -> Result<(), String> {
        let (over, kept) = std::mem::take(&mut self.ready).into_iter().partition(|r| quality.is_none_or(|q| q == r.quality));
        self.ready = kept;
        let over: Vec<Ready> = over;
        for old in over {
            call!(self, b"oidnReleaseFilter", fn(Handle), old.filter);
            call!(self, b"oidnReleaseBuffer", fn(Handle), old.buffer);
        }
        Ok(())
    }

    /// `layers` is the picture, then its albedo, then its normals, each `width × height`, linear.
    pub fn clean(&mut self, layers: &[[f32; 4]], quality: Quality, width: usize, height: usize) -> Result<Vec<[f32; 4]>, String> {
        let pixels = width * height;
        assert_eq!(layers.len(), 3 * pixels);
        // SAFETY: the buffer holds four layers of `pixels`, and `layers` fills the first three.
        unsafe {
            let fits = |r: &Ready| (r.quality, r.width, r.height) == (quality, width, height);
            if !self.ready.iter().any(fits) {
                self.release(Some(quality))?;
                let ready = self.prepare(quality, width, height)?;
                self.ready.push(ready);
            }
            let ready = self.ready.iter().find(|r| fits(r)).expect("just made");
            let data = call!(self, b"oidnGetBufferData", fn(Handle) -> *mut c_void, ready.buffer).cast::<[f32; 4]>();
            if data.is_null() {
                return Err("the denoiser's memory cannot be reached from here".into());
            }
            std::ptr::copy_nonoverlapping(layers.as_ptr(), data, layers.len());
            call!(self, b"oidnExecuteFilter", fn(Handle), ready.filter);
            self.check()?;
            Ok(std::slice::from_raw_parts(data.add(3 * pixels), pixels).to_vec())
        }
    }
}

impl Drop for Denoiser {
    fn drop(&mut self) {
        // SAFETY: the device outlives the filter and buffer released first.
        unsafe {
            let _ = self.release(None);
            if let Ok(release) = self.library.get::<unsafe extern "C" fn(Handle)>(b"oidnReleaseDevice") {
                release(self.device);
            }
        }
    }
}
