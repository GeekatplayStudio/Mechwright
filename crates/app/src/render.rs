//! The 3D viewport renderer. Each view draws the shared scene geometry into
//! its own anti-aliased, depth-buffered texture, which is then copied into
//! the egui frame. Labels and handles are drawn on top by egui itself.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use eframe::egui;
use eframe::egui_wgpu::{self, wgpu, wgpu::util::DeviceExt as _};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct LineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ViewUniform {
    pub view_proj: [[f32; 4]; 4],
    /// The direction to the viewer; then pixels per point.
    pub to_eye: [f32; 4],
}

/// Everything drawn in 3D this frame, already in world coordinates.
#[derive(Default)]
pub struct Geometry {
    /// Changes whenever the contents do, so buffers are only re-uploaded then.
    pub version: u64,
    pub tris: Vec<Vertex>,
    pub lines: Vec<LineVertex>,
    /// Out-of-focus parts, drawn see-through after everything else.
    pub ghosts: Vec<Vertex>,
    /// What is selected once more, in the colour of the line around it.
    pub marked: Vec<Vertex>,
}

struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolved: wgpu::TextureView,
    blit_bind: wgpu::BindGroup,
    /// Where the selected parts are in the picture, hidden or not.
    mask: wgpu::TextureView,
    mask_bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    uniform_bind: wgpu::BindGroup,
}

struct Gpu {
    mesh: wgpu::RenderPipeline,
    ghost: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    blit: wgpu::RenderPipeline,
    mask: wgpu::RenderPipeline,
    /// The copy to the window, with a line around what is selected.
    outline: wgpu::RenderPipeline,
    view_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    targets: HashMap<u32, Target>,
    tris: Option<(wgpu::Buffer, u32)>,
    lines: Option<(wgpu::Buffer, u32)>,
    ghosts: Option<(wgpu::Buffer, u32)>,
    marked: Option<(wgpu::Buffer, u32)>,
    version: u64,
    clear: wgpu::Color,
}

/// Create the pipelines. Returns false when there is no GPU renderer.
pub fn install(cc: &eframe::CreationContext<'_>) -> bool {
    let Some(rs) = cc.wgpu_render_state.as_ref() else { return false };
    let device = &rs.device;
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mechwright viewport"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
    });
    let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("view uniform"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("blit"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scene"),
        bind_group_layouts: &[Some(&view_layout)],
        immediate_size: 0,
    });
    let blit_pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("blit"),
        bind_group_layouts: &[Some(&blit_layout)],
        immediate_size: 0,
    });
    let depth = |bias: i32, write: bool| {
        Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            // Faces sit slightly behind their own outlines.
            bias: wgpu::DepthBiasState { constant: bias, slope_scale: if bias > 0 { 1.5 } else { 0.0 }, clamp: 0.0 },
        })
    };
    let multisample = wgpu::MultisampleState { count: SAMPLES, mask: !0, alpha_to_coverage_enabled: false };
    // See-through drawing: mix over what is there, leave the target opaque.
    let over = wgpu::BlendState {
        color: wgpu::BlendComponent::OVER,
        alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
    };
    let color_over = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::SrcAlpha,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    let over = wgpu::BlendState { color: color_over, ..over };
    let scene_pipeline = |label, vs, fs, layout: wgpu::VertexBufferLayout<'_>, topology, cull, bias, ghost: bool| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(vs),
                buffers: &[Some(layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR,
                    blend: ghost.then_some(over),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState { topology, cull_mode: cull, ..Default::default() },
            depth_stencil: depth(bias, !ghost),
            multisample,
            multiview_mask: None,
            cache: None,
        })
    };
    let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
    let line_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
    let mesh = scene_pipeline(
        "mesh",
        "vs_mesh",
        "fs_mesh",
        wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &mesh_attrs,
        },
        wgpu::PrimitiveTopology::TriangleList,
        Some(wgpu::Face::Back),
        2,
        false,
    );
    let ghost = scene_pipeline(
        "ghost",
        "vs_mesh",
        "fs_ghost",
        wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &mesh_attrs,
        },
        wgpu::PrimitiveTopology::TriangleList,
        Some(wgpu::Face::Back),
        2,
        true,
    );
    let line = scene_pipeline(
        "line",
        "vs_line",
        "fs_line",
        wgpu::VertexBufferLayout {
            array_stride: size_of::<LineVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &line_attrs,
        },
        wgpu::PrimitiveTopology::LineList,
        None,
        0,
        false,
    );
    let mask = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mask"),
        layout: Some(&scene_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_mesh"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &mesh_attrs,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_mask"),
            targets: &[Some(COLOR.into())],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    let outline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("outline"),
        bind_group_layouts: &[Some(&blit_layout), Some(&blit_layout), Some(&view_layout)],
        immediate_size: 0,
    });
    let to_window = |label, layout: &wgpu::PipelineLayout, fs| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_blit"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fs),
            targets: &[Some(rs.target_format.into())],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    let blit = to_window("blit", &blit_pl_layout, "fs_blit");
    let outline = to_window("outline", &outline_layout, "fs_outline");
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("blit"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    rs.renderer.write().callback_resources.insert(Gpu {
        mesh,
        ghost,
        line,
        blit,
        mask,
        outline,
        view_layout,
        blit_layout,
        sampler,
        targets: HashMap::new(),
        tris: None,
        lines: None,
        ghosts: None,
        marked: None,
        version: u64::MAX,
        clear: wgpu::Color::BLACK,
    });
    true
}

impl Gpu {
    fn target(&mut self, device: &wgpu::Device, id: u32, size: [u32; 2]) {
        if self.targets.get(&id).is_some_and(|t| t.size == size) {
            return;
        }
        let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
        let texture = |label, format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: extent,
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let attach = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let msaa = texture("view msaa", COLOR, SAMPLES, attach);
        let depth = texture("view depth", DEPTH, SAMPLES, attach);
        let resolved = texture("view", COLOR, 1, attach | wgpu::TextureUsages::TEXTURE_BINDING);
        let mask = texture("view mask", COLOR, 1, attach | wgpu::TextureUsages::TEXTURE_BINDING);
        let bind = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blit"),
                layout: &self.blit_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            })
        };
        let (blit_bind, mask_bind) = (bind(&resolved), bind(&mask));
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view uniform"),
            size: size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view uniform"),
            layout: &self.view_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        self.targets.insert(id, Target { size, msaa, depth, resolved, blit_bind, mask, mask_bind, uniform, uniform_bind });
    }
}

struct ViewCallback {
    id: u32,
    size: [u32; 2],
    uniform: ViewUniform,
    geometry: Arc<Geometry>,
    clear: [f32; 3],
}

fn upload<T: Pod>(device: &wgpu::Device, label: &str, data: &[T]) -> Option<(wgpu::Buffer, u32)> {
    (!data.is_empty()).then(|| {
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(data),
            usage: wgpu::BufferUsages::VERTEX,
        });
        (buffer, data.len() as u32)
    })
}

impl egui_wgpu::CallbackTrait for ViewCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<Gpu>() else { return Vec::new() };
        if gpu.version != self.geometry.version {
            gpu.tris = upload(device, "scene triangles", &self.geometry.tris);
            gpu.lines = upload(device, "scene lines", &self.geometry.lines);
            gpu.ghosts = upload(device, "scene ghosts", &self.geometry.ghosts);
            gpu.marked = upload(device, "scene marks", &self.geometry.marked);
            gpu.version = self.geometry.version;
        }
        gpu.clear = wgpu::Color { r: self.clear[0].into(), g: self.clear[1].into(), b: self.clear[2].into(), a: 1.0 };
        gpu.target(device, self.id, self.size);
        let Some(target) = gpu.targets.get(&self.id) else { return Vec::new() };
        queue.write_buffer(&target.uniform, 0, bytemuck::bytes_of(&self.uniform));
        if let Some((buffer, count)) = &gpu.marked {
            let rim = if self.clear.iter().sum::<f32>() < 1.5 { 1.0 } else { 0.0 };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mask"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.mask,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: rim, g: rim, b: rim, a: 0.0 }), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &target.uniform_bind, &[]);
            pass.set_pipeline(&gpu.mask);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..*count, 0..1);
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("view"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.msaa,
                depth_slice: None,
                resolve_target: Some(&target.resolved),
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(gpu.clear), store: wgpu::StoreOp::Discard },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &target.uniform_bind, &[]);
        if let Some((buffer, count)) = &gpu.tris {
            pass.set_pipeline(&gpu.mesh);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..*count, 0..1);
        }
        if let Some((buffer, count)) = &gpu.lines {
            pass.set_pipeline(&gpu.line);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..*count, 0..1);
        }
        if let Some((buffer, count)) = &gpu.ghosts {
            pass.set_pipeline(&gpu.ghost);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..*count, 0..1);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(target) = resources.get::<Gpu>().and_then(|g| g.targets.get(&self.id).map(|t| (g, t))) else {
            return;
        };
        let (gpu, target) = target;
        pass.set_bind_group(0, &target.blit_bind, &[]);
        if gpu.marked.is_some() {
            pass.set_pipeline(&gpu.outline);
            pass.set_bind_group(1, &target.mask_bind, &[]);
            pass.set_bind_group(2, &target.uniform_bind, &[]);
        } else {
            pass.set_pipeline(&gpu.blit);
        }
        pass.draw(0..3, 0..1);
    }
}

/// Draw the scene into `rect` as seen through `view_proj`.
pub fn paint(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: u32,
    view_proj: [[f32; 4]; 4],
    to_eye: [f32; 3],
    geometry: Arc<Geometry>,
    clear: egui::Color32,
) {
    let ppp = ui.ctx().pixels_per_point();
    let size = [(rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32];
    // Guard against absurd sizes while a window is being dragged out.
    if size[0] > 8192 || size[1] > 8192 {
        return;
    }
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        ViewCallback {
            id,
            size,
            uniform: ViewUniform { view_proj, to_eye: [to_eye[0], to_eye[1], to_eye[2], ppp] },
            geometry,
            clear: [f32::from(clear.r()) / 255.0, f32::from(clear.g()) / 255.0, f32::from(clear.b()) / 255.0],
        },
    ));
}
