//! Direct3D 11, for Windows games: under Wine on a Mac (with DXMT) there is no Vulkan underneath
//! them for the Vulkan backend to take, so their textures are copied into D3D11 swapchains here.
//!
//! The COM calls go through the interfaces' vtables directly; only the handful of methods used
//! are named, by their slot.

use super::GraphicsBackend;
use log::{info, warn};
use openvr as vr;
use openxr as xr;
use std::ffi::c_void;

type HResult = i32;

// DXGI formats this needs to know about.
const DXGI_FORMAT_R16G16B16A16_TYPELESS: u32 = 9;
const DXGI_FORMAT_R16G16B16A16_FLOAT: u32 = 10;
const DXGI_FORMAT_R10G10B10A2_TYPELESS: u32 = 23;
const DXGI_FORMAT_R10G10B10A2_UNORM: u32 = 24;
const DXGI_FORMAT_R8G8B8A8_TYPELESS: u32 = 27;
const DXGI_FORMAT_R8G8B8A8_UNORM: u32 = 28;
const DXGI_FORMAT_R8G8B8A8_UNORM_SRGB: u32 = 29;
const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
const DXGI_FORMAT_B8G8R8A8_TYPELESS: u32 = 90;
const DXGI_FORMAT_B8G8R8A8_UNORM_SRGB: u32 = 91;

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
struct SampleDesc {
    count: u32,
    quality: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
struct Texture2dDesc {
    width: u32,
    height: u32,
    mip_levels: u32,
    array_size: u32,
    format: u32,
    sample_desc: SampleDesc,
    usage: u32,
    bind_flags: u32,
    cpu_access_flags: u32,
    misc_flags: u32,
}

#[repr(C)]
struct D3d11Box {
    left: u32,
    top: u32,
    front: u32,
    right: u32,
    bottom: u32,
    back: u32,
}

/// Slot `index` of the vtable of COM object `this`, as a function of type F.
unsafe fn method<F: Copy>(this: *mut c_void, index: usize) -> F {
    unsafe {
        let vtbl = *(this as *const *const *const c_void);
        std::mem::transmute_copy(&*vtbl.add(index))
    }
}

unsafe fn release(this: *mut c_void) {
    if !this.is_null() {
        unsafe { method::<unsafe extern "system" fn(*mut c_void) -> u32>(this, 2)(this) };
    }
}

unsafe fn add_ref(this: *mut c_void) {
    unsafe { method::<unsafe extern "system" fn(*mut c_void) -> u32>(this, 1)(this) };
}

/// ID3D11Texture2D::GetDesc (slot 10).
unsafe fn texture_desc(texture: *mut c_void) -> Texture2dDesc {
    let mut desc = Texture2dDesc::default();
    unsafe { method::<unsafe extern "system" fn(*mut c_void, *mut Texture2dDesc)>(texture, 10)(texture, &mut desc) };
    desc
}

/// ID3D11DeviceChild::GetDevice (slot 3); the device comes with a reference.
unsafe fn device_of(child: *mut c_void) -> *mut c_void {
    let mut device = std::ptr::null_mut();
    unsafe { method::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void)>(child, 3)(child, &mut device) };
    device
}

/// ID3D11Device::GetImmediateContext (slot 40); with a reference.
unsafe fn immediate_context(device: *mut c_void) -> *mut c_void {
    let mut context = std::ptr::null_mut();
    unsafe { method::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void)>(device, 40)(device, &mut context) };
    context
}

/// A format's typeless family, to tell whether a copy between two formats is allowed.
fn family(format: u32) -> u32 {
    match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS..=32 => DXGI_FORMAT_R8G8B8A8_TYPELESS, // 27..=32: R8G8B8A8_*
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_TYPELESS | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => {
            DXGI_FORMAT_B8G8R8A8_TYPELESS
        }
        DXGI_FORMAT_R10G10B10A2_TYPELESS..=25 => DXGI_FORMAT_R10G10B10A2_TYPELESS,
        DXGI_FORMAT_R16G16B16A16_TYPELESS..=14 => DXGI_FORMAT_R16G16B16A16_TYPELESS,
        other => other,
    }
}

/// The typed format of a typeless one, for a swapchain (which can't be typeless), honouring the
/// texture's colour space.
fn typed(format: u32, color_space: vr::EColorSpace) -> u32 {
    let srgb = !matches!(color_space, vr::EColorSpace::Linear);
    match family(format) {
        DXGI_FORMAT_R8G8B8A8_TYPELESS => match format {
            DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => {
                if srgb || format == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB {
                    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
                } else {
                    DXGI_FORMAT_R8G8B8A8_UNORM
                }
            }
            other => other,
        },
        DXGI_FORMAT_B8G8R8A8_TYPELESS => {
            if srgb || format == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB {
                DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
            } else {
                DXGI_FORMAT_B8G8R8A8_UNORM
            }
        }
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        _ => format,
    }
}

pub struct D3D11Data {
    device: *mut c_void,
    context: *mut c_void,
    images: Vec<*mut c_void>,
    format: u32,
}

// SAFETY: D3D11 devices are free-threaded; the immediate context is only used from the thread the
// game submits on, as the game itself uses it.
unsafe impl Send for D3D11Data {}
unsafe impl Sync for D3D11Data {}

impl Drop for D3D11Data {
    fn drop(&mut self) {
        unsafe {
            release(self.context);
            release(self.device);
        }
    }
}

impl D3D11Data {
    /// For the game's texture: its device and that device's immediate context.
    pub fn new(texture: *mut c_void) -> Option<Self> {
        if texture.is_null() {
            return None;
        }
        let device = unsafe { device_of(texture) };
        if device.is_null() {
            warn!("D3D11 texture has no device");
            return None;
        }
        let context = unsafe { immediate_context(device) };
        Some(Self {
            device,
            context,
            images: Vec::new(),
            format: 0,
        })
    }

    /// A device of our own, for the session before the game has submitted anything.
    pub fn new_temporary(instance: &xr::Instance, system_id: xr::SystemId) -> Self {
        let _ = instance.graphics_requirements::<xr::D3D11>(system_id);
        type CreateDevice = unsafe extern "system" fn(
            *mut c_void, // adapter
            u32,         // driver type
            *mut c_void, // software
            u32,         // flags
            *const u32,  // feature levels
            u32,
            u32, // SDK version
            *mut *mut c_void,
            *mut u32,
            *mut *mut c_void,
        ) -> HResult;
        unsafe extern "system" {
            fn LoadLibraryA(name: *const u8) -> *mut c_void;
            fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        }
        let (mut device, mut context) = (std::ptr::null_mut(), std::ptr::null_mut());
        unsafe {
            let module = LoadLibraryA(c"d3d11.dll".as_ptr().cast());
            assert!(!module.is_null(), "Couldn't load d3d11.dll for the temporary session");
            let create: CreateDevice =
                std::mem::transmute(GetProcAddress(module, c"D3D11CreateDevice".as_ptr().cast()));
            let level = 0xb000u32; // D3D_FEATURE_LEVEL_11_0
            let hr = create(
                std::ptr::null_mut(),
                1, // D3D_DRIVER_TYPE_HARDWARE
                std::ptr::null_mut(),
                0x20, // D3D11_CREATE_DEVICE_BGRA_SUPPORT
                &level,
                1,
                7, // D3D11_SDK_VERSION
                &mut device,
                std::ptr::null_mut(),
                &mut context,
            );
            assert!(hr >= 0 && !device.is_null(), "D3D11CreateDevice failed ({hr:#x})");
        }
        info!("Created a temporary D3D11 device for the session");
        Self {
            device,
            context,
            images: Vec::new(),
            format: 0,
        }
    }

    /// The part of the texture the bounds name, in pixels.
    fn rect(desc: &Texture2dDesc, bounds: vr::VRTextureBounds_t) -> xr::Rect2Di {
        let (w, h) = (desc.width as f32, desc.height as f32);
        let (u0, u1, v0, v1) = (bounds.uMin * w, bounds.uMax * w, bounds.vMin * h, bounds.vMax * h);
        xr::Rect2Di {
            extent: xr::Extent2Di {
                width: (u1 - u0).abs() as i32,
                height: (v1 - v0).abs() as i32,
            },
            offset: xr::Offset2Di {
                x: u0.min(u1) as i32,
                y: v0.min(v1) as i32,
            },
        }
    }

    fn copy(&self, texture: *mut c_void, bounds: vr::VRTextureBounds_t, image_index: usize, slice: u32) -> xr::Extent2Di {
        let desc = unsafe { texture_desc(texture) };
        let xr::Rect2Di { extent, offset } = Self::rect(&desc, bounds);
        let dst = self.images[image_index];
        if family(desc.format) != family(self.format) {
            warn!(
                "Game texture format {} can't be copied into swapchain format {}",
                desc.format, self.format
            );
            return extent;
        }
        unsafe {
            if desc.sample_desc.count > 1 {
                // ID3D11DeviceContext::ResolveSubresource (slot 57): the whole texture.
                method::<unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut c_void, u32, u32)>(
                    self.context,
                    57,
                )(self.context, dst, slice, texture, 0, self.format);
            } else {
                let src_box = D3d11Box {
                    left: offset.x as u32,
                    top: offset.y as u32,
                    front: 0,
                    right: (offset.x + extent.width) as u32,
                    bottom: (offset.y + extent.height) as u32,
                    back: 1,
                };
                // ID3D11DeviceContext::CopySubresourceRegion (slot 46).
                method::<
                    unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32, u32, *mut c_void, u32, *const D3d11Box),
                >(self.context, 46)(self.context, dst, slice, 0, 0, 0, texture, 0, &src_box);
            }
        }
        extent
    }
}

impl GraphicsBackend for D3D11Data {
    type Api = xr::D3D11;
    type OpenVrTexture = *mut c_void;
    type NiceFormat = u32;

    fn to_nice_format(format: u32) -> Self::NiceFormat {
        format
    }

    fn session_create_info(&self) -> <Self::Api as xr::Graphics>::SessionCreateInfo {
        xr::d3d::SessionCreateInfoD3D11 {
            device: self.device.cast(),
        }
    }

    #[inline]
    fn get_texture(texture: &vr::Texture_t) -> Option<Self::OpenVrTexture> {
        (!texture.handle.is_null()).then_some(texture.handle)
    }

    fn store_swapchain_images(&mut self, images: Vec<<Self::Api as xr::Graphics>::SwapchainImage>, format: u32) {
        for &image in &images {
            unsafe { add_ref(image.cast()) };
        }
        for image in std::mem::take(&mut self.images) {
            unsafe { release(image) };
        }
        self.images = images.into_iter().map(|i| i.cast()).collect();
        self.format = format;
    }

    fn swapchain_info_for_texture(
        &self,
        texture: Self::OpenVrTexture,
        bounds: vr::VRTextureBounds_t,
        color_space: vr::EColorSpace,
    ) -> xr::SwapchainCreateInfo<Self::Api> {
        let desc = unsafe { texture_desc(texture) };
        let xr::Rect2Di { extent, .. } = Self::rect(&desc, bounds);
        xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::TRANSFER_DST | xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
            format: typed(desc.format, color_space),
            sample_count: 1,
            width: extent.width as u32,
            height: extent.height as u32,
            face_count: 1,
            array_size: 2,
            mip_count: 1,
        }
    }

    fn copy_texture_to_swapchain(
        &self,
        eye: vr::EVREye,
        texture: Self::OpenVrTexture,
        _color_space: vr::EColorSpace,
        bounds: vr::VRTextureBounds_t,
        image_index: usize,
        _submit_flags: vr::EVRSubmitFlags,
    ) -> xr::Extent2Di {
        self.copy(texture, bounds, image_index, eye as u32)
    }

    fn copy_overlay_to_swapchain(
        &mut self,
        texture: Self::OpenVrTexture,
        bounds: vr::VRTextureBounds_t,
        image_index: usize,
    ) -> xr::Extent2Di {
        self.copy(texture, bounds, image_index, 0)
    }
}
