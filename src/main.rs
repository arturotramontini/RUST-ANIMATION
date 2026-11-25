mod animation;
mod skeleton;

use animation::{animate_skeleton, AnimMode};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use skeleton::{Expression, GpuSegmentInstance, Skeleton};
use std::sync::Arc;
use std::time::Instant;
use wgpu::util::DeviceExt;
use winit::{
    event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::EventLoop,
    keyboard::{KeyCode, PhysicalKey},
    window::WindowBuilder,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct TemplateVertex {
    local_pos: [f32; 3],
    local_normal: [f32; 3],
    part_kind: f32, // 0.0 = cilindro osso, 1.0 = sfera snodo
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
}

/// Genera un'unica mesh template combinata (Cilindro a 8 facce + Sfera snodo low-poly)
/// così la GPU disegna sia l'osso sia il pallino dello snodo con una sola draw call instanced!
fn build_combined_template_mesh() -> (Vec<TemplateVertex>, Vec<u16>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // 1. CILINDRO UNITARIO (part_kind = 0.0, y da 0.0 a 1.0, raggio 1.0)
    let radial_segments = 10u16;
    for i in 0..radial_segments {
        let angle = (i as f32 / radial_segments as f32) * std::f32::consts::TAU;
        let (s, c) = angle.sin_cos();
        // Anello inferiore (y = 0)
        vertices.push(TemplateVertex {
            local_pos: [c, 0.0, s],
            local_normal: [c, 0.0, s],
            part_kind: 0.0,
        });
        // Anello superiore (y = 1)
        vertices.push(TemplateVertex {
            local_pos: [c, 1.0, s],
            local_normal: [c, 0.0, s],
            part_kind: 0.0,
        });
    }

    for i in 0..radial_segments {
        let next = (i + 1) % radial_segments;
        let b0 = i * 2;
        let t0 = i * 2 + 1;
        let b1 = next * 2;
        let t1 = next * 2 + 1;

        indices.extend_from_slice(&[b0, t0, b1, b1, t0, t1]);
    }

    // 2. SFERA UNITARIA SNODO (part_kind = 1.0, centrata in 0,0,0, raggio 1.0)
    let base_v = vertices.len() as u16;
    let stacks = 8u16;
    let slices = 12u16;

    for st in 0..=stacks {
        let phi = (st as f32 / stacks as f32) * std::f32::consts::PI;
        let (sin_p, cos_p) = phi.sin_cos();

        for sl in 0..=slices {
            let theta = (sl as f32 / slices as f32) * std::f32::consts::TAU;
            let (sin_t, cos_t) = theta.sin_cos();

            let x = sin_p * cos_t;
            let y = cos_p;
            let z = sin_p * sin_t;

            vertices.push(TemplateVertex {
                local_pos: [x, y, z],
                local_normal: [x, y, z],
                part_kind: 1.0,
            });
        }
    }

    let stride = slices + 1;
    for st in 0..stacks {
        for sl in 0..slices {
            let i0 = base_v + st * stride + sl;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;

            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    (vertices, indices)
}

/// Aggiunge una griglia "da tavolo da disegno" a Y = 0 per dare riferimento spaziale 3D
fn append_ground_grid(out: &mut Vec<GpuSegmentInstance>) {
    let grid_color = [0.80, 0.78, 0.73, 1.0];
    let axis_x_color = [0.72, 0.45, 0.42, 1.0];
    let axis_z_color = [0.42, 0.55, 0.72, 1.0];

    let half = 5;
    let step = 0.25;
    let extent = half as f32 * step;

    for i in -half..=half {
        let p = i as f32 * step;
        let is_center = i == 0;

        // Linee parallele a X
        out.push(GpuSegmentInstance {
            start_and_radius: [-extent, 0.0, p, 0.0],
            end_and_thickness: [
                extent,
                0.0,
                p,
                if is_center { 0.0028 } else { 0.0014 },
            ],
            color: if is_center { axis_x_color } else { grid_color },
        });

        // Linee parallele a Z
        out.push(GpuSegmentInstance {
            start_and_radius: [p, 0.0, -extent, 0.0],
            end_and_thickness: [
                p,
                0.0,
                extent,
                if is_center { 0.0028 } else { 0.0014 },
            ],
            color: if is_center { axis_z_color } else { grid_color },
        });
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("Impossibile creare l'EventLoop");
    let window = Arc::new(
        WindowBuilder::new()
            .with_title(
                "Rust + Metal 3D Stick-Figure Lab | [1-4] Animazione | [E] Espressione | [Spazio] Pausa | Mouse: Orbita 3D",
            )
            .with_inner_size(winit::dpi::LogicalSize::new(1180.0, 780.0))
            .build(&event_loop)
            .expect("Impossibile creare la finestra"),
    );

    // Forziamo il backend nativo Metal su macOS tramite wgpu
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL | wgpu::Backends::PRIMARY,
        ..Default::default()
    });

    let surface = instance
        .create_surface(window.clone())
        .expect("Impossibile creare la surface Metal");

    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
    }))
    .expect("Nessun adapter GPU Metal trovato");

    println!("=========================================================");
    println!(" GPU Attiva : {} ({:?})", adapter.get_info().name, adapter.get_info().backend);
    println!(" Controlli  :");
    println!("   [1] Posa Riposo (I-Pose / Respiro)");
    println!("   [2] Camminata Tranquilla");
    println!("   [3] Corsa Dinamica");
    println!("   [4] Salto / Esultanza");
    println!("   [E] Cambia Espressione Facciale (Calmo, Arrabbiato, Stupito, Ghigno)");
    println!("   [U / J] Ingrandisci / Rimpicciolisci UOMO rispetto all'ambiente");
    println!("   [I / K] Ingrandisci / Rimpicciolisci DONNA rispetto all'ambiente");
    println!("   [0] Resetta scala di entrambi i personaggi a 1.0x");
    println!("   [G] Mostra/Nascondi Griglia 3D");
    println!("   [Spazio] Pausa / Riprendi animazione");
    println!("   [Frecce / Mouse Drag] Ruota telecamera 3D intorno ai personaggi");
    println!("   [Rotellina / W / S] Zoom avanti e indietro");
    println!("=========================================================");

    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("Metal Device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: Default::default(),
        },
        None,
    ))
    .expect("Impossibile inizializzare il device GPU");

    let size = window.inner_size();
    let surface_caps = surface.get_capabilities(&adapter);
    let surface_format = surface_caps
        .formats
        .iter()
        .copied()
        .find(|f| f.is_srgb())
        .unwrap_or(surface_caps.formats[0]);

    let mut config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: surface_format,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode: surface_caps.alpha_modes[0],
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&device, &config);

    // Depth buffer per la corretta sovrapposizione 3D di ossa e snodi
    let create_depth_view = |dev: &wgpu::Device, w: u32, h: u32| {
        let tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    };
    let mut depth_view = create_depth_view(&device, config.width, config.height);

    // Mesh template (cilindro + sfera snodo)
    let (template_vertices, template_indices) = build_combined_template_mesh();
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Template Vertex Buffer"),
        contents: bytemuck::cast_slice(&template_vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Template Index Buffer"),
        contents: bytemuck::cast_slice(&template_indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    let num_indices = template_indices.len() as u32;

    // Buffer delle istanze (GpuSegmentInstance) pre-allocato per max 1024 segmenti
    let max_instances = 1024usize;
    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuSegmentInstance Buffer"),
        size: (max_instances * std::mem::size_of::<GpuSegmentInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Uniform telecamera
    let camera_uniform = CameraUniform {
        view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        camera_pos: [0.0, 0.6, 2.0, 1.0],
    };
    let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Camera Uniform Buffer"),
        contents: bytemuck::cast_slice(&[camera_uniform]),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    let camera_bind_group_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Camera Bind Group Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

    let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Camera Bind Group"),
        layout: &camera_bind_group_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: camera_buffer.as_entire_binding(),
        }],
    });

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Stickman Metal Shader"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
    });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Render Pipeline Layout"),
        bind_group_layouts: &[&camera_bind_group_layout],
        push_constant_ranges: &[],
    });

    let render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Stickman Instanced Pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[
                // Buffer 0: TemplateVertex
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TemplateVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32,
                    ],
                },
                // Buffer 1: GpuSegmentInstance
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GpuSegmentInstance>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        3 => Float32x4,
                        4 => Float32x4,
                        5 => Float32x4,
                    ],
                },
            ],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: config.format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    // Creiamo entrambi i personaggi affiancati:
    // - A sinistra (-0.38): Personaggio Maschile (cappello a trapezio, ciuffo zig-zag, pipa a L, sciarpa)
    // - A destra (+0.38): Personaggio Femminile (fiocco angolare, coda di cavallo oscillante, colletto, gonna a trapezio)
    let mut male_skel = Skeleton::new_male(Vec3::new(-0.38, 0.0, 0.0));
    let mut female_skel = Skeleton::new_female(Vec3::new(0.38, 0.0, 0.0));

    let mut anim_mode = AnimMode::Walk;
    let mut expression = Expression::Calm;
    let mut show_grid = true;
    let mut paused = false;

    // Stato telecamera orbitale 3D
    let mut cam_yaw: f32 = 0.28;
    let mut cam_pitch: f32 = 0.16;
    let mut cam_dist: f32 = 1.95;
    let cam_target = Vec3::new(0.0, 0.52, 0.0);

    let mut dragging = false;
    let mut last_cursor: Option<(f64, f64)> = None;

    let mut last_frame = Instant::now();
    let mut anim_time: f32 = 0.0;
    let mut instances: Vec<GpuSegmentInstance> = Vec::with_capacity(max_instances);

    let update_title = |win: &winit::window::Window,
                        mode: AnimMode,
                        expr: Expression,
                        m_scale: f32,
                        f_scale: f32,
                        is_paused: bool| {
        let status = if is_paused { " [PAUSA]" } else { "" };
        win.set_title(&format!(
            "Rust + Metal 3D | {} | Espr: {} | Scala Uomo[U/J]: {:.2}x Donna[I/K]: {:.2}x{}",
            mode.name(),
            expr.name(),
            m_scale,
            f_scale,
            status
        ));
    };
    update_title(
        &window,
        anim_mode,
        expression,
        male_skel.scale,
        female_skel.scale,
        paused,
    );

    event_loop
        .run(move |event, elwt| match event {
            Event::WindowEvent { event, window_id } if window_id == window.id() => match event {
                WindowEvent::CloseRequested => elwt.exit(),
                WindowEvent::Resized(new_size) => {
                    if new_size.width > 0 && new_size.height > 0 {
                        config.width = new_size.width;
                        config.height = new_size.height;
                        surface.configure(&device, &config);
                        depth_view = create_depth_view(&device, config.width, config.height);
                    }
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    dragging = state == ElementState::Pressed;
                    if !dragging {
                        last_cursor = None;
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if dragging {
                        if let Some((lx, ly)) = last_cursor {
                            let dx = (position.x - lx) as f32;
                            let dy = (position.y - ly) as f32;
                            cam_yaw -= dx * 0.008;
                            cam_pitch = (cam_pitch + dy * 0.008).clamp(-1.2, 1.2);
                        }
                        last_cursor = Some((position.x, position.y));
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let scroll = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y * 0.15,
                        MouseScrollDelta::PixelDelta(pos) => pos.y as f32 * 0.003,
                    };
                    cam_dist = (cam_dist - scroll).clamp(0.7, 5.0);
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    if event.state == ElementState::Pressed {
                        if let PhysicalKey::Code(code) = event.physical_key {
                            match code {
                                KeyCode::Escape => elwt.exit(),
                                KeyCode::Digit1 => {
                                    anim_mode = AnimMode::Idle;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::Digit2 => {
                                    anim_mode = AnimMode::Walk;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::Digit3 => {
                                    anim_mode = AnimMode::Run;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::Digit4 => {
                                    anim_mode = AnimMode::Jump;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::KeyE => {
                                    expression = expression.next();
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                // Ingrandisci / Rimpicciolisci UOMO (rispetto all'ambiente, piedi ancorati a Y=0)
                                KeyCode::KeyU => {
                                    male_skel.adjust_scale(0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::KeyJ => {
                                    male_skel.adjust_scale(-0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                // Ingrandisci / Rimpicciolisci DONNA (rispetto all'ambiente, piedi ancorati a Y=0)
                                KeyCode::KeyI => {
                                    female_skel.adjust_scale(0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::KeyK => {
                                    female_skel.adjust_scale(-0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                // Reset della scala di entrambi a 1.0x
                                KeyCode::Digit0 => {
                                    male_skel.scale = 1.0;
                                    female_skel.scale = 1.0;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::KeyG => {
                                    show_grid = !show_grid;
                                }
                                KeyCode::Space => {
                                    paused = !paused;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        paused,
                                    );
                                }
                                KeyCode::ArrowLeft | KeyCode::KeyA => cam_yaw -= 0.10,
                                KeyCode::ArrowRight | KeyCode::KeyD => cam_yaw += 0.10,
                                KeyCode::ArrowUp => cam_pitch = (cam_pitch + 0.08).clamp(-1.2, 1.2),
                                KeyCode::ArrowDown => {
                                    cam_pitch = (cam_pitch - 0.08).clamp(-1.2, 1.2)
                                }
                                KeyCode::KeyW => cam_dist = (cam_dist - 0.12).clamp(0.7, 5.0),
                                KeyCode::KeyS => cam_dist = (cam_dist + 0.12).clamp(0.7, 5.0),
                                KeyCode::KeyR => {
                                    cam_yaw = 0.28;
                                    cam_pitch = 0.16;
                                    cam_dist = 1.95;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    let now = Instant::now();
                    let dt = (now - last_frame).as_secs_f32().min(0.1);
                    last_frame = now;
                    if !paused {
                        anim_time += dt;
                    }

                    // 1. Aggiorna la cinematica 3D di entrambi gli scheletri
                    animate_skeleton(&mut male_skel, anim_mode, anim_time, 0.0);
                    animate_skeleton(&mut female_skel, anim_mode, anim_time, 0.85);

                    // 2. Popola l'array di GpuSegmentInstance
                    instances.clear();
                    if show_grid {
                        append_ground_grid(&mut instances);
                    }
                    male_skel.append_gpu_segments(expression, &mut instances);
                    female_skel.append_gpu_segments(expression, &mut instances);

                    if instances.len() > max_instances {
                        instances.truncate(max_instances);
                    }
                    queue.write_buffer(&instance_buffer, 0, bytemuck::cast_slice(&instances));

                    // 3. Aggiorna matrice telecamera 3D
                    let aspect = config.width as f32 / config.height.max(1) as f32;
                    let proj = Mat4::perspective_rh(42.0_f32.to_radians(), aspect, 0.05, 25.0);
                    let cam_pos = cam_target
                        + Vec3::new(
                            cam_dist * cam_pitch.cos() * cam_yaw.sin(),
                            cam_dist * cam_pitch.sin(),
                            cam_dist * cam_pitch.cos() * cam_yaw.cos(),
                        );
                    let view = Mat4::look_at_rh(cam_pos, cam_target, Vec3::Y);
                    let view_proj = proj * view;

                    let cam_u = CameraUniform {
                        view_proj: view_proj.to_cols_array_2d(),
                        camera_pos: [cam_pos.x, cam_pos.y, cam_pos.z, 1.0],
                    };
                    queue.write_buffer(&camera_buffer, 0, bytemuck::cast_slice(&[cam_u]));

                    // 4. Render pass su GPU Metal
                    let output = match surface.get_current_texture() {
                        Ok(t) => t,
                        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                            surface.configure(&device, &config);
                            return;
                        }
                        Err(e) => {
                            eprintln!("Errore surface GPU: {:?}", e);
                            return;
                        }
                    };
                    let view_tex = output
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default());

                    let mut encoder =
                        device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Metal Render Encoder"),
                        });

                    {
                        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("Stickman Render Pass"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &view_tex,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    // Sfondo "carta da disegno calda" come nei bozzetti della chat Gemini
                                    load: wgpu::LoadOp::Clear(wgpu::Color {
                                        r: 0.95,
                                        g: 0.93,
                                        b: 0.88,
                                        a: 1.0,
                                    }),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: Some(
                                wgpu::RenderPassDepthStencilAttachment {
                                    view: &depth_view,
                                    depth_ops: Some(wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(1.0),
                                        store: wgpu::StoreOp::Store,
                                    }),
                                    stencil_ops: None,
                                },
                            ),
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });

                        rpass.set_pipeline(&render_pipeline);
                        rpass.set_bind_group(0, &camera_bind_group, &[]);
                        rpass.set_vertex_buffer(0, vertex_buffer.slice(..));
                        rpass.set_vertex_buffer(1, instance_buffer.slice(..));
                        rpass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint16);
                        rpass.draw_indexed(0..num_indices, 0, 0..instances.len() as u32);
                    }

                    queue.submit(std::iter::once(encoder.finish()));
                    output.present();
                }
                _ => {}
            },
            Event::AboutToWait => {
                window.request_redraw();
            }
            _ => {}
        })
        .expect("Errore durante l'esecuzione dell'event loop");
}
