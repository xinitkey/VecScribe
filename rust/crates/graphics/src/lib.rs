//! Choose a software renderer on Windows when wgpu itself would run on the CPU.

#[cfg(any(test, windows))]
use wgpu::DeviceType;

#[cfg(any(test, windows))]
fn use_skia(override_set: bool, adapters: impl FnOnce() -> Vec<DeviceType>) -> bool {
    if override_set {
        return false;
    }
    let found = adapters();
    !found.is_empty() && found.iter().all(|kind| *kind == DeviceType::Cpu)
}

/// Leave iced in charge when there is a GPU. On a software-only machine, drawing
/// directly on the CPU avoids emulating the GPU and its multisampling in WARP.
#[cfg(windows)]
pub fn select() {
    let explicit = ["ICED_BACKEND", "WGPU_BACKEND"].iter().any(|key| std::env::var_os(key).is_some());
    if use_skia(explicit, adapters) {
        use_software_renderer();
    }
}

#[cfg(windows)]
fn adapters() -> Vec<DeviceType> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { flags: wgpu::InstanceFlags::empty(), ..Default::default() });
    let report = std::env::var_os("VECSCRIBE_TEST_GRAPHICS").is_some();
    instance
        .enumerate_adapters(wgpu::Backends::all())
        .iter()
        .map(|adapter| {
            let info = adapter.get_info();
            if report {
                eprintln!("graphics adapter: {:?} {:?} {}", info.backend, info.device_type, info.name);
            }
            info.device_type
        })
        .collect()
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "iced takes its renderer preference from the process environment")]
fn use_software_renderer() {
    // SAFETY: std::env::set_var is safe on Windows even in multithreaded programs.
    // This function is only built for Windows and runs before iced starts.
    unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DeviceType::*;

    #[test]
    fn a_software_adapter_is_not_a_graphics_card() {
        assert!(use_skia(false, || vec![Cpu]));
        assert!(use_skia(false, || vec![Cpu, Cpu]));
    }

    #[test]
    fn keep_the_default_for_hardware_and_for_an_inconclusive_probe() {
        for kind in [IntegratedGpu, DiscreteGpu, VirtualGpu, Other] {
            assert!(!use_skia(false, || vec![Cpu, kind]));
            assert!(!use_skia(false, || vec![kind, Cpu]));
        }
        assert!(!use_skia(false, Vec::new));
    }

    #[test]
    fn an_explicit_backend_skips_the_probe() {
        assert!(!use_skia(true, || panic!("a choice was already made")));
    }
}
