//! A native component for a motion composition (`examples/rust-badge`): `video.tsx` imports `Badge` from
//! `motion-badge/native`, and the runner supermotion builds for the app links this crate's UI set in.

use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_gpu::{GpuFrame, GpuRegistry, GpuRenderer, wgpu};

/// The badge's props.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BadgeProps {
    /// The text the badge shows.
    pub label: Prop<SharedString>,
}

/// A rounded label in the theme's primary colors.
#[component]
pub fn Badge(props: BadgeProps) -> impl IntoElement {
    view()
        .px_5()
        .py_3()
        .rounded(px(10.0))
        .bg(move || theme().primary)
        .child(text(move || props.label.get()).text_size(px(28.0)).text_color(move || theme().primary_foreground))
}

/// The crate's UI set: what the composition imports from `motion-badge/native`.
#[native_module("motion-badge/native")]
fn native(registry: &mut Registry) {
    registry.register::<Badge>();
    registry.gpu_renderer("motion-badge/quad", Quad::default);
}
/// A gradient that moves with the composition's clock: its only input is the frame time, in a uniform.
const QUAD_SHADER: &str = "
@group(0) @binding(0) var<uniform> time: vec4f;
struct Corner { @builtin(position) position: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) index: u32) -> Corner {
    let p = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Corner(vec4f(p * 2.0 - 1.0, 0.0, 1.0), vec2f(p.x, 1.0 - p.y));
}
@fragment fn fs(in: Corner) -> @location(0) vec4f {
    let t = time.x;
    return vec4f(0.5 + 0.5 * cos(vec3f(t, t + 2.0, t + 4.0) + vec3f(in.uv, in.uv.x) * 3.0), 1.0);
}
";

/// The quad a `gpuView` draws: a pipeline for the frame's format, built on first use, and the time in a uniform.
#[derive(Default)]
pub struct Quad {
    format: Option<wgpu::TextureFormat>,
    pipeline: Option<wgpu::RenderPipeline>,
    uniform: Option<wgpu::Buffer>,
    group: Option<wgpu::BindGroup>,
}

impl Quad {
    fn build(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(QUAD_SHADER.into()),
        });
        let entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[entry] });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        self.pipeline = Some(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        }));
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let entry = wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() };
        self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[entry],
        }));
        self.uniform = Some(uniform);
        self.format = Some(format);
    }
}

impl GpuRenderer for Quad {
    fn animating(&self) -> bool {
        true
    }

    fn render(&mut self, frame: &mut GpuFrame<'_>) {
        if self.format != Some(frame.format()) {
            self.build(frame.device(), frame.format());
        }
        let (Some(pipeline), Some(uniform), Some(group)) = (&self.pipeline, &self.uniform, &self.group) else {
            return;
        };
        frame.queue().write_buffer(uniform, 0, &frame.time().as_secs_f32().to_le_bytes());
        let target = frame.target().clone();
        let mut pass = frame.encoder().begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}
