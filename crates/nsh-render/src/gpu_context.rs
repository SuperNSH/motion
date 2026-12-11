//! The process's one GPU: a wgpu device and queue shared by shader programs and Skia's Ganesh painters, opened on
//! first use and kept open. Ganesh draws on the same native device and queue through wgpu's HAL handles.

use std::{
    cell::Cell,
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
};

use skia_safe::gpu::DirectContext;

use crate::gpu::{NO_ADAPTER, open_device, shader_limits};

/// The message a GPU painter fails with when the shared device's backend has no Ganesh context.
pub const NO_GANESH: &str = "the GPU renderer needs a Metal or Vulkan device";

/// One wgpu adapter, device and queue, and the native handles Ganesh contexts are made on.
pub struct SharedGpuContext {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    backend: wgpu::Backend,
    native: Option<Native>,
    queue_lock: Mutex<()>,
}

thread_local! {
    static HOLDS_QUEUE: Cell<bool> = const { Cell::new(false) };
}

/// Holds the shared queue for submits on a backend whose queue is not thread-safe; nested holds on one thread pass.
pub struct QueueGuard<'a> {
    lock: Option<MutexGuard<'a, ()>>,
}

impl Drop for QueueGuard<'_> {
    fn drop(&mut self) {
        if self.lock.is_some() {
            HOLDS_QUEUE.set(false);
        }
    }
}

impl SharedGpuContext {
    /// The process's shared GPU, opened by the first call. A failure is kept: every later call returns it.
    pub fn get() -> Result<&'static SharedGpuContext, String> {
        static SHARED: OnceLock<Result<SharedGpuContext, String>> = OnceLock::new();
        SHARED.get_or_init(Self::open).as_ref().map_err(Clone::clone)
    }

    fn open() -> Result<Self, String> {
        let (adapter, device, queue) = open_device(NO_ADAPTER, |adapter| wgpu::DeviceDescriptor {
            label: Some("nsh-render shared"),
            required_limits: shader_limits(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        })?;
        let backend = adapter.get_info().backend;
        let native = Native::of(&device, &queue);
        Ok(Self { adapter, device, queue, backend, native, queue_lock: Mutex::new(()) })
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn backend(&self) -> wgpu::Backend {
        self.backend
    }

    /// Whether Ganesh contexts can be made on this device, tried once per process.
    pub fn ganesh_available(&self) -> Result<(), String> {
        static PROBE: OnceLock<Result<(), String>> = OnceLock::new();
        PROBE.get_or_init(|| self.direct_context().map(drop)).clone()
    }

    /// A new Ganesh context on the shared device and queue, for the calling thread alone.
    pub fn direct_context(&self) -> Result<DirectContext, String> {
        let native = self.native.as_ref().ok_or_else(|| format!("{NO_GANESH}, not {:?}", self.backend))?;
        native.direct_context()
    }

    /// Serializes submits to the native queue where its API requires it (Vulkan); Metal queues need no lock.
    pub fn lock_queue(&self) -> QueueGuard<'_> {
        if self.backend != wgpu::Backend::Vulkan || HOLDS_QUEUE.get() {
            return QueueGuard { lock: None };
        }
        let lock = self.queue_lock.lock().unwrap_or_else(PoisonError::into_inner);
        HOLDS_QUEUE.set(true);
        QueueGuard { lock: Some(lock) }
    }
}

#[cfg(target_os = "macos")]
pub(crate) struct Native {
    pub(crate) device: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLDevice>>,
    pub(crate) queue: objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_metal::MTLCommandQueue>>,
}

#[cfg(target_os = "macos")]
impl Native {
    fn of(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        use objc2::Message;
        // SAFETY: the handles are only read and retained; wgpu keeps using them as before.
        let device = unsafe { device.as_hal::<wgpu::hal::api::Metal>() }?.raw_device().clone();
        // SAFETY: as above.
        let queue = unsafe { queue.as_hal::<wgpu::hal::api::Metal>() }?.as_raw().retain();
        Some(Self { device, queue })
    }

    fn direct_context(&self) -> Result<DirectContext, String> {
        use skia_safe::gpu::{direct_contexts, mtl};
        // SAFETY: both handles are live Metal objects; Skia retains its own references to them.
        let backend = unsafe {
            mtl::BackendContext::new(
                objc2::rc::Retained::as_ptr(&self.device).cast(),
                objc2::rc::Retained::as_ptr(&self.queue).cast(),
            )
        };
        direct_contexts::make_metal(&backend, None).ok_or_else(|| "Skia refused the Metal device".to_owned())
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) struct Native {
    entry: ash::Entry,
    instance: ash::Instance,
    physical: ash::vk::PhysicalDevice,
    device: ash::Device,
    queue: ash::vk::Queue,
    family: u32,
    instance_extensions: Vec<String>,
    device_extensions: Vec<String>,
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl Native {
    fn of(device: &wgpu::Device, _queue: &wgpu::Queue) -> Option<Self> {
        // SAFETY: the handles are only read and cloned; wgpu keeps owning them for the process's life.
        let hal = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }?;
        let shared = hal.shared_instance();
        let names = |list: &[&std::ffi::CStr]| list.iter().map(|name| name.to_string_lossy().into_owned()).collect();
        Some(Self {
            entry: shared.entry().clone(),
            instance: shared.raw_instance().clone(),
            physical: hal.raw_physical_device(),
            device: hal.raw_device().clone(),
            queue: hal.raw_queue(),
            family: hal.queue_family_index(),
            instance_extensions: names(shared.extensions()),
            device_extensions: names(hal.enabled_device_extensions()),
        })
    }

    fn direct_context(&self) -> Result<DirectContext, String> {
        use ash::vk::Handle;
        use skia_safe::gpu::{direct_contexts, vk};
        let entry = self.entry.clone();
        let instance = self.instance.clone();
        let get_proc = move |of: vk::GetProcOf| -> vk::GetProcResult {
            // SAFETY: Skia passes handles of the instance and device below and NUL-terminated names.
            let found = unsafe {
                match of {
                    vk::GetProcOf::Instance(raw, name) => {
                        entry.get_instance_proc_addr(ash::vk::Instance::from_raw(raw as usize as u64), name)
                    }
                    vk::GetProcOf::Device(raw, name) => {
                        (instance.fp_v1_0().get_device_proc_addr)(ash::vk::Device::from_raw(raw as usize as u64), name)
                    }
                }
            };
            found.map_or(std::ptr::null(), |function| function as vk::GetProcResult)
        };
        let instance_extensions: Vec<&str> = self.instance_extensions.iter().map(String::as_str).collect();
        let device_extensions: Vec<&str> = self.device_extensions.iter().map(String::as_str).collect();
        // SAFETY: wgpu keeps the instance, device and queue alive for the process; the context outlives none of them.
        let backend = unsafe {
            vk::BackendContext::new_builder(
                self.instance.handle().as_raw() as usize as _,
                self.physical.as_raw() as usize as _,
                self.device.handle().as_raw() as usize as _,
                (self.queue.as_raw() as usize as _, self.family as usize),
                &get_proc,
                None,
            )
            .with_extensions(&instance_extensions, &device_extensions)
            .build()
        };
        direct_contexts::make_vulkan(&backend, None).ok_or_else(|| "Skia refused the Vulkan device".to_owned())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub(crate) struct Native;

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl Native {
    fn of(_device: &wgpu::Device, _queue: &wgpu::Queue) -> Option<Self> {
        None
    }

    fn direct_context(&self) -> Result<DirectContext, String> {
        Err(NO_GANESH.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use skia_safe::{AlphaType, Color, ColorType, ImageInfo, gpu};

    use super::*;

    fn shared() -> &'static SharedGpuContext {
        SharedGpuContext::get().expect("this machine has a GPU adapter")
    }

    #[test]
    fn the_shared_context_is_opened_once() {
        assert!(std::ptr::eq(shared(), shared()));
        assert!(shared().device().limits().max_texture_dimension_2d >= 2048);
    }

    #[test]
    fn a_ganesh_context_on_the_shared_device_draws_and_reads_back() {
        let shared = shared();
        let ganesh = matches!(shared.backend(), wgpu::Backend::Metal | wgpu::Backend::Vulkan);
        if cfg!(target_os = "macos") {
            assert_eq!(shared.backend(), wgpu::Backend::Metal);
        }
        let mut context = match shared.direct_context() {
            Ok(context) => context,
            Err(message) => {
                assert!(!ganesh, "{message}");
                return;
            }
        };
        assert!(ganesh);
        let _queue = shared.lock_queue();
        let info = ImageInfo::new((8, 8), ColorType::RGBA8888, AlphaType::Premul, None);
        let mut surface =
            gpu::surfaces::render_target(&mut context, gpu::Budgeted::Yes, &info, None, None, None, None, None)
                .expect("a Ganesh render target");
        surface.canvas().clear(Color::from_argb(255, 10, 200, 30));
        let mut out = vec![0u8; 8 * 8 * 4];
        assert!(surface.read_pixels(&info, &mut out, 32, (0, 0)));
        assert_eq!(&out[..4], &[10, 200, 30, 255]);
    }

    #[test]
    fn a_held_queue_lock_passes_on_the_same_thread() {
        let shared = shared();
        let _outer = shared.lock_queue();
        let _inner = shared.lock_queue();
    }
}
