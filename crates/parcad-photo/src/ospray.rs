//! The few calls of OSPRay's C API the renderer makes, and owned handles.
//! Values are OSPRay 3.2's `OSPEnums.h`; the build links that release only.
#![allow(non_camel_case_types)]

use glam::Vec3;
use std::ffi::{c_char, c_int, c_void, CStr, CString};

type Handle = *mut c_void;

pub const NO_ERROR: c_int = 0;
pub const BOOL: u32 = 250;
pub const INT: u32 = 4000;
pub const UINT: u32 = 4500;
pub const VEC3UI: u32 = 4502;
pub const FLOAT: u32 = 6000;
pub const VEC2F: u32 = 6001;
pub const VEC3F: u32 = 6002;
pub const VEC4F: u32 = 6003;
const OBJECT: u32 = 0x800_0000;
pub const DATA: u32 = OBJECT + 100;
pub const GEOMETRIC_MODEL: u32 = OBJECT + 104;
pub const INSTANCE: u32 = OBJECT + 108;
pub const LIGHT: u32 = OBJECT + 109;
pub const MATERIAL: u32 = OBJECT + 110;
pub const TEXTURE: u32 = OBJECT + 112;

pub const FB_RGBA32F: u32 = 3;
pub const FB_COLOR: u32 = 1 << 0;
pub const FB_DEPTH: u32 = 1 << 1;
pub const FB_ACCUM: u32 = 1 << 2;
pub const FB_NORMAL: u32 = 1 << 4;
pub const FB_ALBEDO: u32 = 1 << 5;
pub const TEXTURE_RGB32F: u32 = 5;
pub const TEXTURE_R32F: u32 = 7;
const TASK_FINISHED: u32 = 100_000;

extern "C" {
    fn ospGetCurrentDevice() -> Handle;
    fn ospDeviceSetParam(device: Handle, id: *const c_char, kind: u32, value: *const c_void);
    fn ospDeviceCommit(device: Handle);
    fn ospDeviceRelease(device: Handle);
    fn ospInit(argc: *mut c_int, argv: *mut *const c_char) -> c_int;
    fn ospShutdown();
    fn ospDeviceGetLastErrorMsg(device: Handle) -> *const c_char;

    fn ospNewGeometry(kind: *const c_char) -> Handle;
    fn ospNewMaterial(kind: *const c_char) -> Handle;
    fn ospNewGeometricModel(geometry: Handle) -> Handle;
    fn ospNewGroup() -> Handle;
    fn ospNewInstance(group: Handle) -> Handle;
    fn ospNewWorld() -> Handle;
    fn ospNewLight(kind: *const c_char) -> Handle;
    fn ospNewCamera(kind: *const c_char) -> Handle;
    fn ospNewRenderer(kind: *const c_char) -> Handle;
    fn ospNewTexture(kind: *const c_char) -> Handle;
    fn ospNewFrameBuffer(w: c_int, h: c_int, format: u32, channels: u32) -> Handle;
    fn ospNewSharedData(
        data: *const c_void,
        kind: u32,
        n1: u64,
        stride1: i64,
        n2: u64,
        stride2: i64,
        n3: u64,
        stride3: i64,
        deleter: *const c_void,
        user: *const c_void,
    ) -> Handle;
    fn ospNewData(kind: u32, n1: u64, n2: u64, n3: u64) -> Handle;
    fn ospCopyData(source: Handle, destination: Handle, x: u64, y: u64, z: u64);

    fn ospSetParam(object: Handle, id: *const c_char, kind: u32, value: *const c_void);
    fn ospCommit(object: Handle);
    fn ospRelease(object: Handle);

    fn ospResetAccumulation(fb: Handle);
    fn ospRenderFrame(fb: Handle, renderer: Handle, camera: Handle, world: Handle) -> Handle;
    fn ospWait(future: Handle, event: u32);
    fn ospMapFrameBuffer(fb: Handle, channel: u32) -> *const c_void;
    fn ospUnmapFrameBuffer(mapped: *const c_void, fb: Handle);
}

/// What OSPRay last said went wrong, for an error that names the cause.
pub fn last_error() -> String {
    unsafe {
        let device = ospGetCurrentDevice();
        if device.is_null() {
            return "no OSPRay device".into();
        }
        let msg = ospDeviceGetLastErrorMsg(device);
        if msg.is_null() {
            String::new()
        } else {
            CStr::from_ptr(msg).to_string_lossy().into_owned()
        }
    }
}

/// Starts OSPRay's CPU device. One per process.
pub struct Device;

impl Device {
    pub fn start() -> Result<Device, String> {
        let name = CString::new("parcad-photo").unwrap();
        let mut argv = [name.as_ptr()];
        let mut argc: c_int = 1;
        if unsafe { ospInit(&mut argc, argv.as_mut_ptr()) } != NO_ERROR {
            return Err(format!("OSPRay would not start: {}", last_error()));
        }
        // A print's lines are drawn as fine as the photo shows them: averaged again, a wall lost them.
        let parameter = CString::new("disableMipMapGeneration").unwrap();
        let on = true;
        unsafe {
            let device = ospGetCurrentDevice();
            ospDeviceSetParam(device, parameter.as_ptr(), BOOL, (&raw const on).cast());
            ospDeviceCommit(device);
            ospDeviceRelease(device);
        }
        Ok(Device)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { ospShutdown() }
    }
}

/// An OSPRay object this process holds one reference to.
pub struct Object(Handle);

impl Drop for Object {
    fn drop(&mut self) {
        unsafe { ospRelease(self.0) }
    }
}

fn made(handle: Handle, what: &str) -> Result<Object, String> {
    if handle.is_null() {
        Err(format!("OSPRay could not make {what}: {}", last_error()))
    } else {
        Ok(Object(handle))
    }
}

macro_rules! constructor {
    ($name:ident, $ffi:ident) => {
        pub fn $name(kind: &str) -> Result<Object, String> {
            let k = CString::new(kind).unwrap();
            made(unsafe { $ffi(k.as_ptr()) }, kind)
        }
    };
}

constructor!(geometry, ospNewGeometry);
constructor!(material, ospNewMaterial);
constructor!(light, ospNewLight);
constructor!(camera, ospNewCamera);
constructor!(renderer, ospNewRenderer);
constructor!(texture, ospNewTexture);

pub fn geometric_model(geometry: &Object) -> Result<Object, String> {
    made(unsafe { ospNewGeometricModel(geometry.0) }, "a geometric model")
}
pub fn group() -> Result<Object, String> {
    made(unsafe { ospNewGroup() }, "a group")
}
pub fn instance(group: &Object) -> Result<Object, String> {
    made(unsafe { ospNewInstance(group.0) }, "an instance")
}
pub fn world() -> Result<Object, String> {
    made(unsafe { ospNewWorld() }, "a world")
}
pub fn frame_buffer(w: u32, h: u32, format: u32, channels: u32) -> Result<Object, String> {
    made(unsafe { ospNewFrameBuffer(w as c_int, h as c_int, format, channels) }, "a frame buffer")
}

/// A 1D or 2D array OSPRay owns a copy of, so nothing here must outlive it.
pub fn data<T: Copy>(items: &[T], kind: u32, width: usize, height: usize) -> Result<Object, String> {
    debug_assert_eq!(items.len() * std::mem::size_of::<T>() % (width * height), 0);
    let shared = made(
        unsafe {
            ospNewSharedData(
                items.as_ptr() as *const c_void,
                kind,
                width as u64,
                0,
                height as u64,
                0,
                1,
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        },
        "shared data",
    )?;
    let owned = made(unsafe { ospNewData(kind, width as u64, height as u64, 1) }, "data")?;
    unsafe {
        ospCopyData(shared.0, owned.0, 0, 0, 0);
        ospCommit(owned.0);
    }
    Ok(owned)
}

/// An array of OSPRay objects, for a group's geometry or a world's lights.
pub fn objects(items: &[&Object], kind: u32) -> Result<Object, String> {
    let handles: Vec<Handle> = items.iter().map(|o| o.0).collect();
    data(&handles, kind, handles.len(), 1)
}

impl Object {
    fn set(&self, id: &str, kind: u32, value: *const c_void) {
        let id = CString::new(id).unwrap();
        unsafe { ospSetParam(self.0, id.as_ptr(), kind, value) }
    }
    pub fn float(&self, id: &str, v: f32) -> &Self {
        self.set(id, FLOAT, &v as *const f32 as *const c_void);
        self
    }
    pub fn int(&self, id: &str, v: i32) -> &Self {
        self.set(id, INT, &v as *const i32 as *const c_void);
        self
    }
    pub fn uint(&self, id: &str, v: u32) -> &Self {
        self.set(id, UINT, &v as *const u32 as *const c_void);
        self
    }
    pub fn boolean(&self, id: &str, v: bool) -> &Self {
        // OSPRay reads an OSP_BOOL as one byte.
        let b: u8 = v.into();
        self.set(id, BOOL, &b as *const u8 as *const c_void);
        self
    }
    pub fn vec3(&self, id: &str, v: Vec3) -> &Self {
        let a = v.to_array();
        self.set(id, VEC3F, a.as_ptr() as *const c_void);
        self
    }
    pub fn object(&self, id: &str, kind: u32, o: &Object) -> &Self {
        self.set(id, kind, &o.0 as *const Handle as *const c_void);
        self
    }
    pub fn commit(&self) -> &Self {
        unsafe { ospCommit(self.0) }
        self
    }
}

pub fn render(fb: &Object, renderer: &Object, camera: &Object, world: &Object) -> Result<(), String> {
    unsafe {
        ospResetAccumulation(fb.0);
        let future = ospRenderFrame(fb.0, renderer.0, camera.0, world.0);
        if future.is_null() {
            return Err(format!("OSPRay would not render: {}", last_error()));
        }
        ospWait(future, TASK_FINISHED);
        ospRelease(future);
    }
    Ok(())
}

/// One channel of the frame as floats, `each` a pixel, rows from the bottom.
pub fn pixels(fb: &Object, channel: u32, each: usize, w: u32, h: u32) -> Result<Vec<f32>, String> {
    unsafe {
        let mapped = ospMapFrameBuffer(fb.0, channel) as *const f32;
        if mapped.is_null() {
            return Err(format!("OSPRay gave no picture: {}", last_error()));
        }
        let copy = std::slice::from_raw_parts(mapped, w as usize * h as usize * each).to_vec();
        ospUnmapFrameBuffer(mapped as *const c_void, fb.0);
        Ok(copy)
    }
}
