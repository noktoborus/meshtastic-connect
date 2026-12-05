//! Choose a native graphics backend and fit device limits to the adapter.

use std::sync::Arc;

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, WgpuSetupExisting};
use eframe::wgpu;

pub(crate) fn native_options(viewport: egui::ViewportBuilder) -> eframe::NativeOptions {
    let order = if let Some(backends) = wgpu::Backends::from_env() {
        vec![backends]
    } else if cfg!(target_os = "macos") {
        vec![wgpu::Backends::METAL, wgpu::Backends::GL]
    } else if cfg!(target_os = "windows") {
        vec![
            wgpu::Backends::VULKAN,
            wgpu::Backends::DX12,
            wgpu::Backends::GL,
        ]
    } else {
        vec![wgpu::Backends::VULKAN, wgpu::Backends::GL]
    };

    let wgpu_setup = match open_before_window(&order) {
        Some(device) => WgpuSetup::Existing(device),
        None => WgpuSetup::CreateNew(open_with_window(order)),
    };
    eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: WgpuConfiguration {
            wgpu_setup,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Try each backend that does not need a display handle before opening the window.
fn open_before_window(order: &[wgpu::Backends]) -> Option<WgpuSetupExisting> {
    for &backends in order.iter().take_while(|b| !b.contains(wgpu::Backends::GL)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::from_build_config().with_env(),
            backend_options: wgpu::BackendOptions::from_env_or_default(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters = pollster::block_on(instance.enumerate_adapters(backends));
        for adapter in adapters.into_iter().filter(|a| !is_software(&a.get_info())) {
            match pollster::block_on(adapter.request_device(&device_descriptor(&adapter))) {
                Ok((device, queue)) => {
                    return Some(WgpuSetupExisting {
                        instance,
                        adapter,
                        device,
                        queue,
                    });
                }
                Err(error) => log::warn!("{}: {error}", adapter.get_info().name),
            }
        }
    }
    None
}

/// Once the display exists, try hardware across all backends before software.
fn open_with_window(order: Vec<wgpu::Backends>) -> WgpuSetupCreateNew {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = order.iter().copied().collect();
    setup.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        for software in [false, true] {
            for backends in &order {
                if let Some(adapter) = adapters.iter().find(|adapter| {
                    let info = adapter.get_info();
                    backends.contains(info.backend.into())
                        && is_software(&info) == software
                        && surface.is_none_or(|surface| adapter.is_surface_supported(surface))
                }) {
                    return Ok(adapter.clone());
                }
            }
        }
        Err("no graphics adapter supports the window".into())
    }));
    setup.device_descriptor = Arc::new(device_descriptor);
    setup
}

pub(crate) fn log_adapter(state: &eframe::egui_wgpu::RenderState) {
    let info = state.adapter.get_info();
    log::info!("Graphics adapter: {} ({:?})", info.name, info.backend);
    if is_software(&info) {
        log::warn!("Softnode is using software rendering");
    }
}

fn is_software(info: &wgpu::AdapterInfo) -> bool {
    let name = info.name.to_ascii_lowercase();
    info.device_type == wgpu::DeviceType::Cpu
        || ["llvmpipe", "softpipe", "swrast", "lavapipe"]
            .iter()
            .any(|marker| name.contains(marker))
}

fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        label: Some("Softnode window"),
        required_limits: device_limits(&adapter.limits()),
        ..Default::default()
    }
}

/// Fit default limits to the adapter and request its full texture size for egui.
fn device_limits(offered: &wgpu::Limits) -> wgpu::Limits {
    wgpu::Limits {
        max_texture_dimension_1d: offered.max_texture_dimension_1d,
        max_texture_dimension_2d: offered.max_texture_dimension_2d,
        max_texture_dimension_3d: offered.max_texture_dimension_3d,
        ..wgpu::Limits::default().or_worse_values_from(offered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_limits_match_the_adapter() {
        for size in [2048, 16384] {
            let offered = wgpu::Limits {
                max_texture_dimension_2d: size,
                ..Default::default()
            };
            assert_eq!(device_limits(&offered).max_texture_dimension_2d, size);
        }
    }
}
