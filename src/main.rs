mod animation;
mod maze;
mod skeleton;

use animation::{animate_skeleton, AnimMode};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use maze::{HedgeMaze, CORRIDOR_WIDTH_M, WALL_HEIGHT_M, WALL_THICKNESS_M};
use serde::{Deserialize, Serialize};
use skeleton::{CharacterKind, Expression, GpuSegmentInstance, RenderOptions, Skeleton, SolidVertex};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;
use winit::{
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Event, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::Window,
};

const TARGET_FPS: u32 = 25;
const FRAME_DURATION: Duration = Duration::from_millis(1000 / TARGET_FPS as u64); // 40 ms (25 FPS)
const ROLLING_WINDOW: usize = 25;
const STATE_FILE_PATH: &str = "app_state.json";

// ============================================================================
// STATO PERSISTENTE IN JSON (Stato del gioco + Posizione/Dimensione finestre)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlTarget {
    All,
    Character(usize),
}

impl ControlTarget {
    pub fn label(self) -> &'static str {
        match self {
            ControlTarget::All => "Tutti insieme (Gruppo)",
            ControlTarget::Character(0) => "Solo Uomo",
            ControlTarget::Character(1) => "Solo Donna",
            ControlTarget::Character(2) => "Solo Cane",
            ControlTarget::Character(_) => "Personaggio",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CharacterState {
    pub name: String,
    pub kind: CharacterKind,
    pub visible: bool,
    pub world_pos: (f64, f64),
    pub default_offset: (f64, f64),
    pub heading_yaw: f32,
    pub scale: f32,
    pub anim_mode: AnimMode,
    pub expression: Expression,
    pub phase_offset: f32,
    /// ProprietÃ  Tappa 2/3: flag se il personaggio ha un ostacolo davanti che ne blocca l'avanzamento
    pub blocked_by_obstacle: bool,
    /// ProprietÃ  Tappa 3: punti del Filo di Arianna lasciati sul terreno
    pub ariadne_trail: Vec<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct FloatingWinRect {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub open: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppState {
    pub main_window_pos: Option<[i32; 2]>,
    pub main_window_size: [f32; 2],

    // Posizione e dimensione delle finestre egui flottanti
    pub gpu_win: FloatingWinRect,
    pub perf_win: FloatingWinRect,
    pub chars_win: FloatingWinRect,
    #[serde(default = "default_maze_win")]
    pub maze_win: FloatingWinRect,

    // Stato del Labirinto di Siepi (Tappa 2)
    #[serde(default)]
    pub maze: HedgeMaze,

    // Stato globale della scena e opzioni di rendering
    pub characters: Vec<CharacterState>,
    pub active_target: ControlTarget,
    pub move_all_together: bool,
    pub paused: bool,
    pub show_grid: bool,
    pub show_grass_tiles: bool,
    pub use_msaa: bool,
    pub render_opts: RenderOptions,
    pub origin_pos: (f64, f64),

    // Stato telecamera orbitale 3D
    pub cam_yaw: f32,
    pub cam_pitch: f32,
    pub cam_dist: f32,
    pub cam_pan_offset: [f32; 3],
}

fn default_maze_win() -> FloatingWinRect {
    FloatingWinRect {
        pos: [16.0, 560.0],
        size: [298.0, 275.0],
        open: true,
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            main_window_pos: None,
            main_window_size: [1360.0, 860.0],
            gpu_win: FloatingWinRect {
                pos: [330.0, 24.0],
                size: [995.0, 790.0],
                open: true,
            },
            perf_win: FloatingWinRect {
                pos: [16.0, 20.0],
                size: [298.0, 205.0],
                open: true,
            },
            chars_win: FloatingWinRect {
                pos: [16.0, 238.0],
                size: [298.0, 310.0],
                open: true,
            },
            maze_win: default_maze_win(),
            maze: HedgeMaze::default(),
            characters: vec![
                CharacterState {
                    name: "Uomo".to_string(),
                    kind: CharacterKind::Male,
                    visible: true,
                    world_pos: (-0.42, -0.05),
                    default_offset: (-0.42, -0.05),
                    heading_yaw: 0.0,
                    scale: 1.0,
                    anim_mode: AnimMode::Walk,
                    expression: Expression::Calm,
                    phase_offset: 0.0,
                    blocked_by_obstacle: false,
                    ariadne_trail: vec![(-0.42, -0.05)],
                },
                CharacterState {
                    name: "Donna".to_string(),
                    kind: CharacterKind::Female,
                    visible: true,
                    world_pos: (0.42, -0.05),
                    default_offset: (0.42, -0.05),
                    heading_yaw: 0.0,
                    scale: 1.0,
                    anim_mode: AnimMode::Walk,
                    expression: Expression::Calm,
                    phase_offset: 0.85,
                    blocked_by_obstacle: false,
                    ariadne_trail: vec![(0.42, -0.05)],
                },
                CharacterState {
                    name: "Cane".to_string(),
                    kind: CharacterKind::Dog,
                    visible: true,
                    world_pos: (0.0, 0.22),
                    default_offset: (0.0, 0.22),
                    heading_yaw: 0.0,
                    scale: 1.0,
                    anim_mode: AnimMode::Walk,
                    expression: Expression::Calm,
                    phase_offset: 0.42,
                    blocked_by_obstacle: false,
                    ariadne_trail: vec![(0.0, 0.22)],
                },
            ],
            active_target: ControlTarget::All,
            move_all_together: true,
            paused: false,
            show_grid: true,
            show_grass_tiles: true,
            use_msaa: true,
            render_opts: RenderOptions {
                show_head_meridians: false,
                show_ponytail: true,
            },
            origin_pos: (0.0, 0.0),
            cam_yaw: 0.28,
            cam_pitch: 0.34,
            cam_dist: 8.50,
            cam_pan_offset: [0.0, 0.52, 0.0],
        }
    }
}

impl AppState {
    pub fn load_or_default() -> Self {
        let path = Path::new(STATE_FILE_PATH);
        if path.exists() {
            match std::fs::read_to_string(path) {
                Ok(json) => match serde_json::from_str::<AppState>(&json) {
                    Ok(mut state) => {
                        if state.characters.len() < 3 {
                            state.characters = Self::default().characters;
                        }
                        // Garantisce che la finestra GPU e Labirinto siano sempre aperte all'avvio
                        state.gpu_win.open = true;
                        state.maze_win.open = true;
                        if state.maze.walls.is_empty() {
                            let start_pos = state.reference_world_pos();
                            state.maze.generate(start_pos, state.maze.seed.max(1));
                        }
                        println!(" Stato caricato da '{}'", STATE_FILE_PATH);
                        return state;
                    }
                    Err(e) => {
                        eprintln!(
                            " Avviso: errore parsing '{}': {} (uso default)",
                            STATE_FILE_PATH, e
                        );
                    }
                },
                Err(e) => {
                    eprintln!(
                        " Avviso: impossibile leggere '{}': {} (uso default)",
                        STATE_FILE_PATH, e
                    );
                }
            }
        }
        Self::default()
    }

    pub fn save_to_file(&self) {
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = std::fs::write(STATE_FILE_PATH, json) {
                    eprintln!(" Errore salvataggio '{}': {}", STATE_FILE_PATH, e);
                } else {
                    println!(" Stato salvato in '{}'", STATE_FILE_PATH);
                }
            }
            Err(e) => {
                eprintln!(" Errore serializzazione JSON: {}", e);
            }
        }
    }

    /// Centro di riferimento nel mondo (sul piano XZ) seguito dalla telecamera e usato dalla bussola:
    /// - Se comandiamo un singolo personaggio -> la posizione di quel personaggio
    /// - Se comandiamo "Tutti insieme" -> il baricentro dei personaggi visibili (o di tutti se nessuno Ã¨ visibile)
    pub fn reference_world_pos(&self) -> (f64, f64) {
        match self.active_target {
            ControlTarget::Character(idx) => self
                .characters
                .get(idx)
                .map(|c| (c.world_pos.0 - c.default_offset.0, c.world_pos.1 - c.default_offset.1))
                .unwrap_or((0.0, 0.0)),
            ControlTarget::All => {
                let mut sum_x = 0.0;
                let mut sum_z = 0.0;
                let mut count = 0usize;
                for c in &self.characters {
                    if c.visible {
                        sum_x += c.world_pos.0 - c.default_offset.0;
                        sum_z += c.world_pos.1 - c.default_offset.1;
                        count += 1;
                    }
                }
                if count > 0 {
                    (sum_x / count as f64, sum_z / count as f64)
                } else if !self.characters.is_empty() {
                    let c = &self.characters[0];
                    (c.world_pos.0 - c.default_offset.0, c.world_pos.1 - c.default_offset.1)
                } else {
                    (0.0, 0.0)
                }
            }
        }
    }

    /// Direzione di marcia mostrata dall'ago della bussola
    pub fn reference_heading_yaw(&self) -> f32 {
        match self.active_target {
            ControlTarget::Character(idx) => self
                .characters
                .get(idx)
                .map(|c| c.heading_yaw)
                .unwrap_or(0.0),
            ControlTarget::All => self
                .characters
                .iter()
                .find(|c| c.visible)
                .or_else(|| self.characters.first())
                .map(|c| c.heading_yaw)
                .unwrap_or(0.0),
        }
    }

    pub fn set_target_anim_mode(&mut self, mode: AnimMode) {
        match self.active_target {
            ControlTarget::All => {
                for c in &mut self.characters {
                    c.anim_mode = mode;
                }
            }
            ControlTarget::Character(idx) => {
                if let Some(c) = self.characters.get_mut(idx) {
                    c.anim_mode = mode;
                }
            }
        }
    }

    pub fn set_target_expression(&mut self, expr: Expression) {
        match self.active_target {
            ControlTarget::All => {
                for c in &mut self.characters {
                    c.expression = expr;
                }
            }
            ControlTarget::Character(idx) => {
                if let Some(c) = self.characters.get_mut(idx) {
                    c.expression = expr;
                }
            }
        }
    }

    pub fn rotate_target_heading(&mut self, delta_yaw: f32) {
        match self.active_target {
            ControlTarget::All => {
                // Ruotiamo anche la posizione relativa nel gruppo se i personaggi marciano in formazione
                let center = self.reference_world_pos();
                let (s, c_cos) = (delta_yaw as f64).sin_cos();
                for ch in &mut self.characters {
                    ch.heading_yaw = (ch.heading_yaw + delta_yaw).rem_euclid(std::f32::consts::TAU);
                    let rx = ch.world_pos.0 - center.0;
                    let rz = ch.world_pos.1 - center.1;
                    // Rotazione attorno all'asse Y (+X = Est, +Z = Nord): yaw=0 -> +Z, yaw=90 -> +X
                    let nx = rx * c_cos + rz * s;
                    let nz = -rx * s + rz * c_cos;
                    ch.world_pos = (center.0 + nx, center.1 + nz);
                }
            }
            ControlTarget::Character(idx) => {
                if let Some(ch) = self.characters.get_mut(idx) {
                    ch.heading_yaw = (ch.heading_yaw + delta_yaw).rem_euclid(std::f32::consts::TAU);
                }
            }
        }
    }
}

// ============================================================================
// STRUTTURE GPU E TEXTURE
// ============================================================================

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

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct HudVertex {
    pos_ndc: [f32; 2],
    /// uv.x < 0.0 => colore pieno solido; uv.x >= 0.0 => campionamento texture del Font Atlas "Courier New"
    uv: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GroundVertex {
    local_pos: [f32; 3],
    /// Coordinate in unitÃ  di piastrelle da 0.25m (1.0 UV = 1 piastrella da 0.25m x 0.25m)
    tile_uv: [f32; 2],
}

/// Texture offscreen per la vista 3D GPU ospitata dentro la finestra flottante `egui::Window`
struct OffscreenGpuViewport {
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    color_view_1x: wgpu::TextureView,
    msaa_color_view_4x: wgpu::TextureView,
    depth_view_1x: wgpu::TextureView,
    depth_view_4x: wgpu::TextureView,
    egui_tex_id: egui::TextureId,
}

impl OffscreenGpuViewport {
    fn new(
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        let w = width.clamp(64, 4096);
        let h = height.clamp(64, 4096);
        let (color_view_1x, msaa_color_view_4x, depth_view_1x, depth_view_4x) =
            Self::create_views(device, w, h, format);

        let egui_tex_id = egui_renderer.register_native_texture(
            device,
            &color_view_1x,
            wgpu::FilterMode::Linear,
        );

        Self {
            width: w,
            height: h,
            format,
            color_view_1x,
            msaa_color_view_4x,
            depth_view_1x,
            depth_view_4x,
            egui_tex_id,
        }
    }

    fn create_views(
        device: &wgpu::Device,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
    ) -> (
        wgpu::TextureView,
        wgpu::TextureView,
        wgpu::TextureView,
        wgpu::TextureView,
    ) {
        let color_tex_1x = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Viewport 3D Offscreen Color 1x"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view_1x = color_tex_1x.create_view(&wgpu::TextureViewDescriptor::default());

        let msaa_tex_4x = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Viewport 3D Offscreen MSAA 4x"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 4,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_color_view_4x = msaa_tex_4x.create_view(&wgpu::TextureViewDescriptor::default());

        let create_depth = |samples: u32| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Viewport 3D Offscreen Depth"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            tex.create_view(&wgpu::TextureViewDescriptor::default())
        };

        let depth_view_1x = create_depth(1);
        let depth_view_4x = create_depth(4);

        (
            color_view_1x,
            msaa_color_view_4x,
            depth_view_1x,
            depth_view_4x,
        )
    }

    fn ensure_size(
        &mut self,
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        desired_w: u32,
        desired_h: u32,
    ) {
        let w = desired_w.clamp(64, 4096);
        let h = desired_h.clamp(64, 4096);
        if w == self.width && h == self.height {
            return;
        }
        self.width = w;
        self.height = h;
        let (c1, c4, d1, d4) = Self::create_views(device, w, h, self.format);
        self.color_view_1x = c1;
        self.msaa_color_view_4x = c4;
        self.depth_view_1x = d1;
        self.depth_view_4x = d4;
        egui_renderer.update_egui_texture_from_wgpu_texture(
            device,
            &self.color_view_1x,
            wgpu::FilterMode::Linear,
            self.egui_tex_id,
        );
    }
}

/// Genera una texture 128x128 RGBA8 seamlessly tileable che rappresenta una piastrella d'erba da 0.25m x 0.25m
fn generate_grass_tile_texture_rgba8() -> (u32, u32, Vec<u8>) {
    let w = 128u32;
    let h = 128u32;
    let mut pixels = vec![0u8; (w * h * 4) as usize];

    let hash2d = |x: i32, y: i32, seed: u32| -> u32 {
        let ux = (x.rem_euclid(w as i32)) as u32;
        let uy = (y.rem_euclid(h as i32)) as u32;
        let mut n = ux
            .wrapping_mul(374761393)
            .wrapping_add(uy.wrapping_mul(668265263))
            .wrapping_add(seed.wrapping_mul(1442695041));
        n = (n ^ (n >> 13)).wrapping_mul(1274126177);
        n ^ (n >> 16)
    };

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mut sum = 0u32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    sum += hash2d(x + dx, y + dy, 17) & 0xFF;
                }
            }
            let noise = (sum / 9) as i32 - 128;
            let r = (28 + (noise * 6) / 128).clamp(16, 55) as u8;
            let g = (58 + (noise * 14) / 128).clamp(38, 95) as u8;
            let b = (30 + (noise * 6) / 128).clamp(18, 58) as u8;

            let idx = ((y as u32 * w + x as u32) * 4) as usize;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = 242;
        }
    }

    let mut set_blade_px = |x: i32, y: i32, col: [u8; 3]| {
        let wx = x.rem_euclid(w as i32) as u32;
        let wy = y.rem_euclid(h as i32) as u32;
        let idx = ((wy * w + wx) * 4) as usize;
        pixels[idx] = col[0];
        pixels[idx + 1] = col[1];
        pixels[idx + 2] = col[2];
        pixels[idx + 3] = 250;
    };

    for i in 0..145u32 {
        let h1 = hash2d(i as i32, (i * 7) as i32, 101);
        let h2 = hash2d((i * 13) as i32, (i * 3) as i32, 211);
        let bx = (h1 % w) as i32;
        let by = (h2 % h) as i32;
        let blade_h = 6 + ((h1 >> 8) % 8) as i32;
        let lean = (((h2 >> 8) % 7) as i32) - 3;

        let variant = (h1 >> 16) % 3;
        for step in 0..blade_h {
            let t = step as f32 / blade_h as f32;
            let px = bx + ((lean as f32 * t * t).round() as i32);
            let py = by - step;
            let (r, g, b) = match variant {
                0 => (
                    (36.0 + t * 28.0) as u8,
                    (78.0 + t * 52.0) as u8,
                    (38.0 + t * 22.0) as u8,
                ),
                1 => (
                    (44.0 + t * 34.0) as u8,
                    (86.0 + t * 58.0) as u8,
                    (36.0 + t * 20.0) as u8,
                ),
                _ => (
                    (30.0 + t * 22.0) as u8,
                    (68.0 + t * 44.0) as u8,
                    (34.0 + t * 18.0) as u8,
                ),
            };
            set_blade_px(px, py, [r, g, b]);
            if step < 3 {
                set_blade_px(
                    px + 1,
                    py,
                    [
                        r.saturating_sub(6),
                        g.saturating_sub(10),
                        b.saturating_sub(6),
                    ],
                );
            }
        }
    }

    (w, h, pixels)
}

/// Costruisce i 6 vertici (2 triangoli) del tappeto erboso 17.5m x 17.5m a Y = -0.0015
fn build_grass_ground_quad(world_pos: (f64, f64)) -> [GroundVertex; 6] {
    let half: i32 = 35;
    let step: f64 = 0.25;
    let extent = half as f32 * step as f32;

    let tile_center_u = ((world_pos.0 / step).rem_euclid(64.0)) as f32;
    let tile_center_v = ((world_pos.1 / step).rem_euclid(64.0)) as f32;
    let half_tiles = half as f32;

    let u_min = tile_center_u - half_tiles;
    let u_max = tile_center_u + half_tiles;
    let v_min = tile_center_v - half_tiles;
    let v_max = tile_center_v + half_tiles;

    let y = -0.0015;
    let p00 = GroundVertex {
        local_pos: [-extent, y, -extent],
        tile_uv: [u_min, v_min],
    };
    let p10 = GroundVertex {
        local_pos: [extent, y, -extent],
        tile_uv: [u_max, v_min],
    };
    let p11 = GroundVertex {
        local_pos: [extent, y, extent],
        tile_uv: [u_max, v_max],
    };
    let p01 = GroundVertex {
        local_pos: [-extent, y, extent],
        tile_uv: [u_min, v_max],
    };

    [p00, p01, p10, p10, p01, p11]
}

#[derive(Clone, Copy, Debug, Default)]
struct GlyphInfo {
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    width_px: f32,
    height_px: f32,
    xmin_px: f32,
    ymin_px: f32,
    advance_px: f32,
}

/// Font Atlas GPU per "Courier New" (usato sulla GPU per la Bussola e le 4 Distanze)
struct CourierFontAtlas {
    base_size_px: f32,
    line_ascent_px: f32,
    line_height_px: f32,
    glyphs: [GlyphInfo; 128],
    atlas_width: u32,
    atlas_height: u32,
    atlas_r8: Vec<u8>,
}

impl CourierFontAtlas {
    fn build() -> Self {
        let font_paths = [
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
            "/System/Library/Fonts/Courier.ttc",
        ];
        let mut font_bytes = None;
        for path in font_paths {
            if let Ok(bytes) = std::fs::read(path) {
                println!(" Font Atlas : Caricato '{}'", path);
                font_bytes = Some(bytes);
                break;
            }
        }
        let bytes = font_bytes.expect("Impossibile trovare Courier New in /System/Library/Fonts");
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .expect("Errore nel parsing del font Courier New");

        let base_size_px = 48.0_f32;
        let atlas_width = 512u32;
        let atlas_height = 512u32;
        let mut atlas_r8 = vec![0u8; (atlas_width * atlas_height) as usize];
        let mut glyphs = [GlyphInfo::default(); 128];

        let line_metrics = font.horizontal_line_metrics(base_size_px).unwrap_or(
            fontdue::LineMetrics {
                ascent: base_size_px * 0.8,
                descent: -base_size_px * 0.2,
                line_gap: 0.0,
                new_line_size: base_size_px,
            },
        );

        let pad = 3u32;
        let mut cursor_x = pad;
        let mut cursor_y = pad;
        let mut row_h = 0u32;

        for code in 32u8..=126u8 {
            let ch = code as char;
            let (metrics, bitmap) = font.rasterize(ch, base_size_px);
            let gw = metrics.width as u32;
            let gh = metrics.height as u32;

            if cursor_x + gw + pad >= atlas_width {
                cursor_x = pad;
                cursor_y += row_h + pad;
                row_h = 0;
            }

            if gh > row_h {
                row_h = gh;
            }

            if gw > 0 && gh > 0 && cursor_y + gh < atlas_height {
                for ry in 0..gh {
                    for rx in 0..gw {
                        let src = bitmap[(ry * gw + rx) as usize];
                        let dst_idx = ((cursor_y + ry) * atlas_width + (cursor_x + rx)) as usize;
                        atlas_r8[dst_idx] = src;
                    }
                }
            }

            let u0 = cursor_x as f32 / atlas_width as f32;
            let v0 = cursor_y as f32 / atlas_height as f32;
            let u1 = (cursor_x + gw) as f32 / atlas_width as f32;
            let v1 = (cursor_y + gh) as f32 / atlas_height as f32;

            glyphs[code as usize] = GlyphInfo {
                uv_min: [u0, v0],
                uv_max: [u1, v1],
                width_px: metrics.width as f32,
                height_px: metrics.height as f32,
                xmin_px: metrics.xmin as f32,
                ymin_px: metrics.ymin as f32,
                advance_px: metrics.advance_width,
            };

            cursor_x += gw + pad;
        }

        Self {
            base_size_px,
            line_ascent_px: line_metrics.ascent,
            line_height_px: line_metrics.new_line_size,
            glyphs,
            atlas_width,
            atlas_height,
            atlas_r8,
        }
    }

    fn glyph(&self, ch: char) -> GlyphInfo {
        let code = ch as usize;
        if code < 128 {
            self.glyphs[code]
        } else {
            self.glyphs[b'?' as usize]
        }
    }

    fn measure_text_width(&self, text: &str, font_size_px: f32) -> f32 {
        let scale = font_size_px / self.base_size_px;
        text.chars().map(|c| self.glyph(c).advance_px * scale).sum()
    }

    #[allow(clippy::too_many_arguments)]
    fn append_text(
        &self,
        text: &str,
        screen_w: f32,
        screen_h: f32,
        x_left_px: f32,
        y_bottom_px: f32,
        font_size_px: f32,
        text_color: [f32; 4],
        bg_color: Option<[f32; 4]>,
        out: &mut Vec<HudVertex>,
    ) {
        if screen_w <= 1.0 || screen_h <= 1.0 || text.is_empty() {
            return;
        }

        let scale = font_size_px / self.base_size_px;
        let total_w = self.measure_text_width(text, font_size_px);
        let box_h = self.line_height_px * scale;
        let baseline_y = y_bottom_px + (box_h - self.line_ascent_px * scale).max(4.0 * scale);

        let to_ndc = |px_x: f32, px_y_from_bottom: f32| -> [f32; 2] {
            [
                (px_x / screen_w) * 2.0 - 1.0,
                (px_y_from_bottom / screen_h) * 2.0 - 1.0,
            ]
        };

        if let Some(bg) = bg_color {
            let pad_x = 7.0 * (font_size_px / 22.0);
            let pad_y = 4.0 * (font_size_px / 22.0);
            let x0 = x_left_px - pad_x;
            let y0 = y_bottom_px - pad_y;
            let x1 = x_left_px + total_w + pad_x;
            let y1 = y_bottom_px + box_h + pad_y;
            let p00 = to_ndc(x0, y0);
            let p10 = to_ndc(x1, y0);
            let p11 = to_ndc(x1, y1);
            let p01 = to_ndc(x0, y1);
            let solid_uv = [-1.0, -1.0];
            out.extend_from_slice(&[
                HudVertex {
                    pos_ndc: p00,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p10,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p11,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p00,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p11,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p01,
                    uv: solid_uv,
                    color: bg,
                },
            ]);
        }

        let mut pen_x = x_left_px;
        for ch in text.chars() {
            let g = self.glyph(ch);
            if g.width_px > 0.0 && g.height_px > 0.0 {
                let gx0 = pen_x + g.xmin_px * scale;
                let gy0 = baseline_y + g.ymin_px * scale;
                let gx1 = gx0 + g.width_px * scale;
                let gy1 = gy0 + g.height_px * scale;

                let p00 = to_ndc(gx0, gy0);
                let p10 = to_ndc(gx1, gy0);
                let p11 = to_ndc(gx1, gy1);
                let p01 = to_ndc(gx0, gy1);

                let u0 = g.uv_min[0];
                let v_top = g.uv_min[1];
                let u1 = g.uv_max[0];
                let v_bot = g.uv_max[1];

                out.extend_from_slice(&[
                    HudVertex {
                        pos_ndc: p00,
                        uv: [u0, v_bot],
                        color: text_color,
                    },
                    HudVertex {
                        pos_ndc: p10,
                        uv: [u1, v_bot],
                        color: text_color,
                    },
                    HudVertex {
                        pos_ndc: p11,
                        uv: [u1, v_top],
                        color: text_color,
                    },
                    HudVertex {
                        pos_ndc: p00,
                        uv: [u0, v_bot],
                        color: text_color,
                    },
                    HudVertex {
                        pos_ndc: p11,
                        uv: [u1, v_top],
                        color: text_color,
                    },
                    HudVertex {
                        pos_ndc: p01,
                        uv: [u0, v_top],
                        color: text_color,
                    },
                ]);
            }
            pen_x += g.advance_px * scale;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn append_text_centered(
        &self,
        text: &str,
        screen_w: f32,
        screen_h: f32,
        center_x_px: f32,
        center_y_px: f32,
        font_size_px: f32,
        text_color: [f32; 4],
        bg_color: Option<[f32; 4]>,
        out: &mut Vec<HudVertex>,
    ) {
        let scale = font_size_px / self.base_size_px;
        let w = self.measure_text_width(text, font_size_px);
        let h = self.line_height_px * scale;
        self.append_text(
            text,
            screen_w,
            screen_h,
            center_x_px - w * 0.5,
            center_y_px - h * 0.5,
            font_size_px,
            text_color,
            bg_color,
            out,
        );
    }
}

fn format_dist_1dec(meters: f64) -> String {
    if meters >= 1000.0 {
        format!("{:.1}km", meters / 1000.0)
    } else {
        format!("{:.1}m", meters)
    }
}

/// Costruisce la bussola grafica 2D in basso a destra nella vista GPU con le 4 distanze dall'Origine
#[allow(clippy::too_many_arguments)]
fn append_hud_compass_with_distances(
    atlas: &CourierFontAtlas,
    screen_w: f32,
    screen_h: f32,
    scale_factor: f32,
    heading_yaw: f32,
    cam_yaw: f32,
    north_m: f64,
    south_m: f64,
    east_m: f64,
    west_m: f64,
    out: &mut Vec<HudVertex>,
) {
    if screen_w <= 1.0 || screen_h <= 1.0 {
        return;
    }

    let to_ndc = |px_x: f32, px_y_from_bottom: f32| -> [f32; 2] {
        [
            (px_x / screen_w) * 2.0 - 1.0,
            (px_y_from_bottom / screen_h) * 2.0 - 1.0,
        ]
    };

    let solid_uv = [-1.0, -1.0];
    let push_tri = |verts: &mut Vec<HudVertex>,
                    p0: (f32, f32),
                    p1: (f32, f32),
                    p2: (f32, f32),
                    col: [f32; 4]| {
        verts.extend_from_slice(&[
            HudVertex {
                pos_ndc: to_ndc(p0.0, p0.1),
                uv: solid_uv,
                color: col,
            },
            HudVertex {
                pos_ndc: to_ndc(p1.0, p1.1),
                uv: solid_uv,
                color: col,
            },
            HudVertex {
                pos_ndc: to_ndc(p2.0, p2.1),
                uv: solid_uv,
                color: col,
            },
        ]);
    };

    let push_thick_seg = |verts: &mut Vec<HudVertex>,
                          a: (f32, f32),
                          b: (f32, f32),
                          half_t: f32,
                          col: [f32; 4]| {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.001 {
            return;
        }
        let nx = -dy / len * half_t;
        let ny = dx / len * half_t;
        let p0 = (a.0 - nx, a.1 - ny);
        let p1 = (a.0 + nx, a.1 + ny);
        let p2 = (b.0 + nx, b.1 + ny);
        let p3 = (b.0 - nx, b.1 - ny);
        push_tri(verts, p0, p1, p2, col);
        push_tri(verts, p0, p2, p3, col);
    };

    let radius = 56.0 * scale_factor;
    let cx = screen_w - 155.0 * scale_factor;
    let cy = 115.0 * scale_factor;

    let bg_col = [0.06, 0.07, 0.09, 0.76];
    let ring_col = [0.75, 0.78, 0.84, 0.95];
    let tick_col = [0.55, 0.58, 0.65, 0.85];
    let north_col = [0.98, 0.48, 0.48, 1.0];
    let cardinal_col = [0.88, 0.90, 0.94, 0.95];
    let needle_fwd_col = [0.38, 0.92, 0.62, 1.0];
    let needle_back_col = [0.45, 0.48, 0.56, 0.90];
    let center_pin_col = [0.95, 0.82, 0.35, 1.0];

    let segments = 36;
    for i in 0..segments {
        let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
        let p0 = (cx + a0.cos() * radius, cy + a0.sin() * radius);
        let p1 = (cx + a1.cos() * radius, cy + a1.sin() * radius);
        push_tri(out, (cx, cy), p0, p1, bg_col);
        push_thick_seg(out, p0, p1, 1.4 * scale_factor, ring_col);
    }

    let dir_to_2d = |yaw: f32| -> (f32, f32) { (yaw.sin(), yaw.cos()) };

    for deg_step in 0..12 {
        let yaw = (deg_step as f32) * (std::f32::consts::TAU / 12.0);
        let (dx, dy) = dir_to_2d(yaw);
        let is_cardinal = deg_step % 3 == 0;
        let r_outer = radius * 0.94;
        let r_inner = if is_cardinal {
            radius * 0.77
        } else {
            radius * 0.85
        };
        let thick = if is_cardinal {
            1.6 * scale_factor
        } else {
            1.0 * scale_factor
        };
        let col = if deg_step == 0 {
            north_col
        } else if is_cardinal {
            ring_col
        } else {
            tick_col
        };
        push_thick_seg(
            out,
            (cx + dx * r_inner, cy + dy * r_inner),
            (cx + dx * r_outer, cy + dy * r_outer),
            thick,
            col,
        );
    }

    let inner_font_px = 16.0 * scale_factor;
    let label_r = radius * 0.56;
    let cardinals = [
        ("N", 0.0_f32, north_col),
        ("E", std::f32::consts::FRAC_PI_2, cardinal_col),
        ("S", std::f32::consts::PI, cardinal_col),
        ("W", -std::f32::consts::FRAC_PI_2, cardinal_col),
    ];
    for (label, yaw, col) in cardinals {
        let (dx, dy) = dir_to_2d(yaw);
        atlas.append_text_centered(
            label,
            screen_w,
            screen_h,
            cx + dx * label_r,
            cy + dy * label_r,
            inner_font_px,
            col,
            None,
            out,
        );
    }

    let (cam_dx, cam_dy) = dir_to_2d(cam_yaw);
    let cam_marker = (cx + cam_dx * (radius * 0.98), cy + cam_dy * (radius * 0.98));
    let cam_perp = (-cam_dy * 4.5 * scale_factor, cam_dx * 4.5 * scale_factor);
    push_tri(
        out,
        (
            cx + cam_dx * (radius * 0.85),
            cy + cam_dy * (radius * 0.85),
        ),
        (cam_marker.0 + cam_perp.0, cam_marker.1 + cam_perp.1),
        (cam_marker.0 - cam_perp.0, cam_marker.1 - cam_perp.1),
        [0.45, 0.72, 0.95, 0.90],
    );

    let (hx, hy) = dir_to_2d(heading_yaw);
    let (px, py) = (-hy, hx);
    let tip_fwd = (cx + hx * (radius * 0.70), cy + hy * (radius * 0.70));
    let tip_back = (cx - hx * (radius * 0.42), cy - hy * (radius * 0.42));
    let wing_w = 6.8 * scale_factor;
    let wing_l = (cx + px * wing_w, cy + py * wing_w);
    let wing_r = (cx - px * wing_w, cy - py * wing_w);

    push_tri(out, tip_fwd, wing_l, wing_r, needle_fwd_col);
    push_tri(out, tip_back, wing_r, wing_l, needle_back_col);

    let pin_r = 3.6 * scale_factor;
    for i in 0..12 {
        let a0 = (i as f32 / 12.0) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / 12.0) * std::f32::consts::TAU;
        push_tri(
            out,
            (cx, cy),
            (cx + a0.cos() * pin_r, cy + a0.sin() * pin_r),
            (cx + a1.cos() * pin_r, cy + a1.sin() * pin_r),
            center_pin_col,
        );
    }

    let dist_font_px = 18.5 * scale_factor;
    let active_col = [0.94, 0.95, 0.98, 1.0];
    let zero_col = [0.64, 0.67, 0.73, 0.88];
    let pill_bg = Some([0.0, 0.0, 0.0, 0.58]);

    // NORD
    let n_text = format_dist_1dec(north_m);
    atlas.append_text_centered(
        &n_text,
        screen_w,
        screen_h,
        cx,
        cy + radius + 20.0 * scale_factor,
        dist_font_px,
        if north_m > 0.05 { north_col } else { zero_col },
        pill_bg,
        out,
    );

    // SUD
    let s_text = format_dist_1dec(south_m);
    atlas.append_text_centered(
        &s_text,
        screen_w,
        screen_h,
        cx,
        cy - radius - 20.0 * scale_factor,
        dist_font_px,
        if south_m > 0.05 { active_col } else { zero_col },
        pill_bg,
        out,
    );

    // EST
    let e_text = format_dist_1dec(east_m);
    let e_w = atlas.measure_text_width(&e_text, dist_font_px);
    atlas.append_text_centered(
        &e_text,
        screen_w,
        screen_h,
        cx + radius + 14.0 * scale_factor + e_w * 0.5,
        cy,
        dist_font_px,
        if east_m > 0.05 { active_col } else { zero_col },
        pill_bg,
        out,
    );

    // OVEST
    let w_text = format_dist_1dec(west_m);
    let w_w = atlas.measure_text_width(&w_text, dist_font_px);
    atlas.append_text_centered(
        &w_text,
        screen_w,
        screen_h,
        cx - radius - 14.0 * scale_factor - w_w * 0.5,
        cy,
        dist_font_px,
        if west_m > 0.05 { active_col } else { zero_col },
        pill_bg,
        out,
    );
}

fn build_combined_template_mesh() -> (Vec<TemplateVertex>, Vec<u16>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    let radial_segments = 10u16;
    for i in 0..radial_segments {
        let angle = (i as f32 / radial_segments as f32) * std::f32::consts::TAU;
        let (s, c) = angle.sin_cos();
        vertices.push(TemplateVertex {
            local_pos: [c, 0.0, s],
            local_normal: [c, 0.0, s],
            part_kind: 0.0,
        });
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

fn append_scrolling_ground_grid(
    world_pos: (f64, f64),
    origin_pos: (f64, f64),
    show_grid: bool,
    out: &mut Vec<GpuSegmentInstance>,
) {
    let grid_minor_color = [0.025, 0.028, 0.036, 1.0];
    let grid_major_color = [0.075, 0.082, 0.105, 1.0];
    let axis_ew_color = [0.28, 0.11, 0.11, 1.0];
    let axis_ns_color = [0.11, 0.20, 0.32, 1.0];
    let origin_beacon_color = [0.95, 0.78, 0.32, 1.0];

    let half: i32 = 35;
    let step: f64 = 0.25;
    let extent = half as f32 * step as f32;

    if show_grid {
        let base_cell_x = (world_pos.0 / step).floor() as i64;
        let base_cell_z = (world_pos.1 / step).floor() as i64;
        let origin_cell_x = (origin_pos.0 / step).round() as i64;
        let origin_cell_z = (origin_pos.1 / step).round() as i64;

        let frac_x = (world_pos.0 - (base_cell_x as f64 * step)) as f32;
        let frac_z = (world_pos.1 - (base_cell_z as f64 * step)) as f32;

        for i in -half..=half {
            let world_idx_z = base_cell_z + i as i64;
            let local_z = (i as f32 * step as f32) - frac_z;
            if local_z.abs() <= extent {
                let is_origin_axis = world_idx_z == origin_cell_z;
                let is_meter_line = world_idx_z.rem_euclid(4) == 0;
                let (col, thick) = if is_origin_axis {
                    (axis_ew_color, -0.00095)
                } else if is_meter_line {
                    (grid_major_color, -0.00075)
                } else {
                    (grid_minor_color, -0.00060)
                };

                out.push(GpuSegmentInstance {
                    start_and_radius: [-extent, 0.0, local_z, 0.0],
                    end_and_thickness: [extent, 0.0, local_z, thick],
                    color: col,
                });
            }

            let world_idx_x = base_cell_x + i as i64;
            let local_x = (i as f32 * step as f32) - frac_x;
            if local_x.abs() <= extent {
                let is_origin_axis = world_idx_x == origin_cell_x;
                let is_meter_line = world_idx_x.rem_euclid(4) == 0;
                let (col, thick) = if is_origin_axis {
                    (axis_ns_color, -0.00095)
                } else if is_meter_line {
                    (grid_major_color, -0.00075)
                } else {
                    (grid_minor_color, -0.00060)
                };

                out.push(GpuSegmentInstance {
                    start_and_radius: [local_x, 0.0, -extent, 0.0],
                    end_and_thickness: [local_x, 0.0, extent, thick],
                    color: col,
                });
            }
        }
    }

    let rel_origin_x = (origin_pos.0 - world_pos.0) as f32;
    let rel_origin_z = (origin_pos.1 - world_pos.1) as f32;
    if rel_origin_x.abs() <= extent * 2.0 && rel_origin_z.abs() <= extent * 2.0 {
        let cross_r = 0.08;
        out.push(GpuSegmentInstance {
            start_and_radius: [rel_origin_x - cross_r, 0.0, rel_origin_z, 0.0],
            end_and_thickness: [rel_origin_x + cross_r, 0.0, rel_origin_z, 0.0018],
            color: origin_beacon_color,
        });
        out.push(GpuSegmentInstance {
            start_and_radius: [rel_origin_x, 0.0, rel_origin_z - cross_r, 0.0],
            end_and_thickness: [rel_origin_x, 0.0, rel_origin_z + cross_r, 0.0018],
            color: origin_beacon_color,
        });
        out.push(GpuSegmentInstance {
            start_and_radius: [rel_origin_x, 0.0, rel_origin_z, 0.012],
            end_and_thickness: [rel_origin_x, 0.16, rel_origin_z, 0.0022],
            color: origin_beacon_color,
        });
        out.push(GpuSegmentInstance {
            start_and_radius: [rel_origin_x, 0.16, rel_origin_z, 0.011],
            end_and_thickness: [rel_origin_x, 0.16, rel_origin_z, 0.0],
            color: origin_beacon_color,
        });
    }
}

#[allow(deprecated)]
fn main() {
    let mut app_state = AppState::load_or_default();

    let event_loop = EventLoop::new().expect("Impossibile creare l'EventLoop");
    let mut win_attrs = Window::default_attributes()
        .with_title("Rust + Metal 3D Stick-Figure Lab + egui | Tappa 1")
        .with_inner_size(LogicalSize::new(
            app_state.main_window_size[0] as f64,
            app_state.main_window_size[1] as f64,
        ));
    if let Some([wx, wy]) = app_state.main_window_pos {
        win_attrs = win_attrs.with_position(LogicalPosition::new(wx as f64, wy as f64));
    }

    let window = Arc::new(
        event_loop
            .create_window(win_attrs)
            .expect("Impossibile creare la finestra"),
    );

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
    println!(
        " GPU Attiva : {} ({:?})",
        adapter.get_info().name,
        adapter.get_info().backend
    );
    println!(" Frame Rate : {} FPS fissi (budget 40.0 ms/frame)", TARGET_FPS);
    println!(" Stato JSON : '{}' (auto-caricato e auto-salvato all'uscita)", STATE_FILE_PATH);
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

    let alpha_mode = surface_caps.alpha_modes[0];

    let mut config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: surface_format,
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&device, &config);

    // Inizializzazione egui + egui-winit + egui-wgpu
    let egui_ctx = egui::Context::default();
    let mut visuals = egui::Visuals::dark();
    visuals.window_shadow.blur = 12;
    egui_ctx.set_visuals(visuals);

    let egui_viewport_id = egui_ctx.viewport_id();
    let mut egui_state = egui_winit::State::new(
        egui_ctx.clone(),
        egui_viewport_id,
        &window,
        Some(window.scale_factor() as f32),
        None,
        None,
    );
    let mut egui_renderer = egui_wgpu::Renderer::new(&device, config.format, None, 1, false);

    // Viewport GPU Offscreen mostrato dentro la finestra flottante egui
    let mut gpu_viewport = OffscreenGpuViewport::new(
        &device,
        &mut egui_renderer,
        (app_state.gpu_win.size[0] as u32).max(320),
        (app_state.gpu_win.size[1] as u32).max(240),
        config.format,
    );

    // Costruisce il Font Atlas di Courier New per la Bussola e le 4 Distanze in GPU
    let courier_atlas = CourierFontAtlas::build();
    let font_texture = device.create_texture_with_data(
        &queue,
        &wgpu::TextureDescriptor {
            label: Some("Courier New Font Atlas Texture"),
            size: wgpu::Extent3d {
                width: courier_atlas.atlas_width,
                height: courier_atlas.atlas_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &courier_atlas.atlas_r8,
    );
    let font_texture_view = font_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let font_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("Courier New Linear Sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });

    let hud_bind_group_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("HUD Font Atlas Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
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

    let hud_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("HUD Font Atlas Bind Group"),
        layout: &hud_bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&font_texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&font_sampler),
            },
        ],
    });

    // Texture d'Erba procedurale tileable per piastrelle da 0.25m x 0.25m
    let (grass_w, grass_h, grass_rgba8) = generate_grass_tile_texture_rgba8();
    let grass_texture = device.create_texture_with_data(
        &queue,
        &wgpu::TextureDescriptor {
            label: Some("Grass Tile 0.25m Texture"),
            size: wgpu::Extent3d {
                width: grass_w,
                height: grass_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &grass_rgba8,
    );
    let grass_texture_view = grass_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let grass_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("Grass Tile Repeat Sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let grass_bind_group_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Grass Texture Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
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

    let grass_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Grass Texture Bind Group"),
        layout: &grass_bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&grass_texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&grass_sampler),
            },
        ],
    });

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

    let max_instances = 8192usize;
    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuSegmentInstance Buffer"),
        size: (max_instances * std::mem::size_of::<GpuSegmentInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let max_solid_vertices = 32_768usize;
    let solid_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Solid Mesh Vertex Buffer"),
        size: (max_solid_vertices * std::mem::size_of::<SolidVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let max_hud_vertices = 16_384usize;
    let hud_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("HUD Courier New Vertex Buffer"),
        size: (max_hud_vertices * std::mem::size_of::<HudVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let ground_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Grass Ground Vertex Buffer"),
        size: (6 * std::mem::size_of::<GroundVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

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

    let ground_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Ground Grass Pipeline Layout"),
        bind_group_layouts: &[&camera_bind_group_layout, &grass_bind_group_layout],
        push_constant_ranges: &[],
    });

    let hud_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("HUD Pipeline Layout"),
        bind_group_layouts: &[&hud_bind_group_layout],
        push_constant_ranges: &[],
    });

    let create_pipelines_for_samples = |samples: u32| {
        let multisample = wgpu::MultisampleState {
            count: samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

        let ground_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Ground Grass Pipeline"),
            layout: Some(&ground_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_ground"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GroundVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x2,
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_ground"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 4,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample,
            multiview: None,
            cache: None,
        });

        let solid_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Solid Mesh Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_solid"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<SolidVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x4,
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_solid"),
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
                cull_mode: Some(wgpu::Face::Back),
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.0,
                },
            }),
            multisample,
            multiview: None,
            cache: None,
        });

        let instanced_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Stickman Instanced Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<TemplateVertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3,
                            1 => Float32x3,
                            2 => Float32,
                        ],
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<GpuSegmentInstance>()
                            as wgpu::BufferAddress,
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
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            multiview: None,
            cache: None,
        });

        let hud_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("HUD Text Pipeline"),
            layout: Some(&hud_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_hud"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<HudVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2,
                        1 => Float32x2,
                        2 => Float32x4,
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_hud"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            multiview: None,
            cache: None,
        });

        (ground_pipe, solid_pipe, instanced_pipe, hud_pipe)
    };

    let (ground_pipeline_1x, solid_pipeline_1x, render_pipeline_1x, hud_pipeline_1x) =
        create_pipelines_for_samples(1);
    let (ground_pipeline_4x, solid_pipeline_4x, render_pipeline_4x, hud_pipeline_4x) =
        create_pipelines_for_samples(4);

    // Scheletri 3D associati ai personaggi in `app_state.characters`
    let mut skeletons: Vec<Skeleton> = app_state
        .characters
        .iter()
        .map(|c| match c.kind {
            CharacterKind::Male => Skeleton::new_male(Vec3::ZERO),
            CharacterKind::Female => Skeleton::new_female(Vec3::ZERO),
            CharacterKind::Dog => Skeleton::new_dog(Vec3::ZERO),
        })
        .collect();

    let mut next_frame_deadline = Instant::now();
    let mut last_frame = Instant::now();
    let mut anim_time: f32 = 0.0;
    let mut prep_times_ms: VecDeque<f64> = VecDeque::with_capacity(ROLLING_WINDOW);
    let mut fps_measured: f64 = TARGET_FPS as f64;
    let mut frame_intervals_ms: VecDeque<f64> = VecDeque::with_capacity(ROLLING_WINDOW);

    let mut instances: Vec<GpuSegmentInstance> = Vec::with_capacity(max_instances);
    let mut solid_vertices: Vec<SolidVertex> = Vec::with_capacity(max_solid_vertices);
    let mut hud_vertices: Vec<HudVertex> = Vec::with_capacity(max_hud_vertices);

    event_loop
        .run(move |event, elwt| match event {
            Event::WindowEvent { event, window_id } if window_id == window.id() => {
                // Passiamo prima l'evento a egui_state
                let egui_resp = egui_state.on_window_event(&window, &event);

                match event {
                    WindowEvent::CloseRequested => {
                        // Aggiorna dimensioni e posizione finestra principale prima di salvare il JSON
                        let sf = window.scale_factor();
                        let inner = window.inner_size().to_logical::<f32>(sf);
                        app_state.main_window_size = [inner.width, inner.height];
                        if let Ok(pos) = window.outer_position() {
                            let lpos = pos.to_logical::<i32>(sf);
                            app_state.main_window_pos = Some([lpos.x, lpos.y]);
                        }
                        app_state.save_to_file();
                        elwt.exit();
                    }
                    WindowEvent::Moved(phys_pos) => {
                        let sf = window.scale_factor();
                        let lpos = phys_pos.to_logical::<i32>(sf);
                        app_state.main_window_pos = Some([lpos.x, lpos.y]);
                    }
                    WindowEvent::Resized(new_size) => {
                        if new_size.width > 0 && new_size.height > 0 {
                            config.width = new_size.width;
                            config.height = new_size.height;
                            surface.configure(&device, &config);
                            let sf = window.scale_factor();
                            let logical = new_size.to_logical::<f32>(sf);
                            app_state.main_window_size = [logical.width, logical.height];
                        }
                    }
                    WindowEvent::MouseWheel { delta, .. } if !egui_resp.consumed => {
                        let scroll = match delta {
                            MouseScrollDelta::LineDelta(_, y) => y * 0.35,
                            MouseScrollDelta::PixelDelta(pos) => pos.y as f32 * 0.008,
                        };
                        app_state.cam_dist = (app_state.cam_dist - scroll).clamp(0.7, 30.0);
                    }
                    WindowEvent::KeyboardInput { event, .. } if !egui_ctx.wants_keyboard_input() => {
                        if event.state == ElementState::Pressed {
                            if let PhysicalKey::Code(code) = event.physical_key {
                                match code {
                                    KeyCode::Escape => {
                                        app_state.save_to_file();
                                        elwt.exit();
                                    }
                                    KeyCode::Digit1 => {
                                        app_state.set_target_anim_mode(AnimMode::Idle);
                                    }
                                    KeyCode::Digit2 => {
                                        app_state.set_target_anim_mode(AnimMode::Walk);
                                    }
                                    KeyCode::Digit3 => {
                                        app_state.set_target_anim_mode(AnimMode::Run);
                                    }
                                    KeyCode::Digit4 => {
                                        app_state.set_target_anim_mode(AnimMode::Jump);
                                    }
                                    KeyCode::KeyE => {
                                        let next_expr = app_state
                                            .characters
                                            .first()
                                            .map(|c| c.expression.next())
                                            .unwrap_or(Expression::Calm);
                                        app_state.set_target_expression(next_expr);
                                    }
                                    KeyCode::KeyU => {
                                        if let Some(c) = app_state.characters.get_mut(0) {
                                            c.scale = (c.scale + 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyJ => {
                                        if let Some(c) = app_state.characters.get_mut(0) {
                                            c.scale = (c.scale - 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyI => {
                                        if let Some(c) = app_state.characters.get_mut(1) {
                                            c.scale = (c.scale + 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyK => {
                                        if let Some(c) = app_state.characters.get_mut(1) {
                                            c.scale = (c.scale - 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyO => {
                                        if let Some(c) = app_state.characters.get_mut(2) {
                                            c.scale = (c.scale + 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyL => {
                                        if let Some(c) = app_state.characters.get_mut(2) {
                                            c.scale = (c.scale - 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::Digit0 => {
                                        for c in &mut app_state.characters {
                                            c.scale = 1.0;
                                        }
                                    }
                                    KeyCode::KeyP => {
                                        app_state.render_opts.show_ponytail =
                                            !app_state.render_opts.show_ponytail;
                                    }
                                    KeyCode::KeyM => {
                                        app_state.use_msaa = !app_state.use_msaa;
                                    }
                                    KeyCode::KeyG => {
                                        app_state.show_grid = !app_state.show_grid;
                                    }
                                    KeyCode::KeyT => {
                                        app_state.show_grass_tiles = !app_state.show_grass_tiles;
                                    }
                                    KeyCode::KeyH => {
                                        app_state.render_opts.show_head_meridians =
                                            !app_state.render_opts.show_head_meridians;
                                    }
                                    KeyCode::Space => {
                                        app_state.paused = !app_state.paused;
                                    }
                                    KeyCode::ArrowLeft | KeyCode::KeyA => {
                                        app_state.cam_yaw -= 0.10;
                                    }
                                    KeyCode::ArrowRight | KeyCode::KeyD => {
                                        app_state.cam_yaw += 0.10;
                                    }
                                    KeyCode::ArrowUp => {
                                        app_state.cam_pitch =
                                            (app_state.cam_pitch + 0.08).clamp(-1.2, 1.2);
                                    }
                                    KeyCode::ArrowDown => {
                                        app_state.cam_pitch =
                                            (app_state.cam_pitch - 0.08).clamp(-1.2, 1.2);
                                    }
                                    KeyCode::KeyW => {
                                        app_state.cam_dist =
                                            (app_state.cam_dist - 0.30).clamp(0.7, 30.0);
                                    }
                                    KeyCode::KeyS => {
                                        app_state.cam_dist =
                                            (app_state.cam_dist + 0.30).clamp(0.7, 30.0);
                                    }
                                    KeyCode::KeyQ => {
                                        app_state.rotate_target_heading(-0.10);
                                    }
                                    KeyCode::KeyZ => {
                                        app_state.rotate_target_heading(0.10);
                                    }
                                    KeyCode::KeyN => {
                                        app_state.origin_pos = app_state.reference_world_pos();
                                    }
                                    KeyCode::KeyR => {
                                        app_state.cam_yaw = 0.28;
                                        app_state.cam_pitch = 0.34;
                                        app_state.cam_dist = 8.50;
                                        app_state.cam_pan_offset = [0.0, 0.52, 0.0];
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    WindowEvent::RedrawRequested => {
                        let prep_start = Instant::now();

                        let raw_dt = (prep_start - last_frame).as_secs_f64();
                        if raw_dt > 0.0001 {
                            let interval_ms = raw_dt * 1000.0;
                            if frame_intervals_ms.len() == ROLLING_WINDOW {
                                frame_intervals_ms.pop_front();
                            }
                            frame_intervals_ms.push_back(interval_ms);
                            let avg_interval = frame_intervals_ms.iter().sum::<f64>()
                                / frame_intervals_ms.len() as f64;
                            if avg_interval > 0.1 {
                                fps_measured = 1000.0 / avg_interval;
                            }
                        }

                        let dt = (raw_dt as f32).min(0.1);
                        last_frame = prep_start;

                        // 1. Avanzamento dei personaggi sul terreno + Controllo collisioni con i Muri di Siepe (Punto 3)
                        if !app_state.paused {
                            anim_time += dt;
                            for idx in 0..app_state.characters.len() {
                                let should_move = match app_state.active_target {
                                    ControlTarget::All => true,
                                    ControlTarget::Character(active_idx) => {
                                        app_state.move_all_together || idx == active_idx
                                    }
                                };
                                let visible = app_state.characters[idx].visible;
                                if !should_move || !visible {
                                    app_state.characters[idx].blocked_by_obstacle = false;
                                    continue;
                                }

                                let speed_mps =
                                    app_state.characters[idx].anim_mode.ground_speed_mps() as f64;
                                let step_dist = speed_mps * (dt as f64);
                                let yaw = app_state.characters[idx].heading_yaw as f64;
                                let cur_pos = app_state.characters[idx].world_pos;
                                let scale = app_state.characters[idx].scale as f64;

                                // Raggio fisico di collisione sul piano XZ + sonda frontale ("davanti a ostacolo")
                                let body_radius = (0.24 * scale).clamp(0.14, 0.55);
                                let probe_dist = step_dist.max(0.06);
                                let next_x = cur_pos.0 + yaw.sin() * step_dist;
                                let next_z = cur_pos.1 + yaw.cos() * step_dist;
                                let probe_x = cur_pos.0 + yaw.sin() * probe_dist;
                                let probe_z = cur_pos.1 + yaw.cos() * probe_dist;

                                let blocked = app_state
                                    .maze
                                    .check_collision(next_x, next_z, body_radius)
                                    || app_state
                                        .maze
                                        .check_collision(probe_x, probe_z, body_radius);

                                app_state.characters[idx].blocked_by_obstacle = blocked;

                                if !blocked && step_dist > 0.0 {
                                    app_state.characters[idx].world_pos = (next_x, next_z);
                                }
                            }
                        } else {
                            // Anche in pausa aggiorniamo la proprietà `blocked_by_obstacle` se si ruota il personaggio davanti a un muro
                            for idx in 0..app_state.characters.len() {
                                let yaw = app_state.characters[idx].heading_yaw as f64;
                                let cur_pos = app_state.characters[idx].world_pos;
                                let scale = app_state.characters[idx].scale as f64;
                                let body_radius = (0.24 * scale).clamp(0.14, 0.55);
                                let probe_x = cur_pos.0 + yaw.sin() * 0.08;
                                let probe_z = cur_pos.1 + yaw.cos() * 0.08;
                                app_state.characters[idx].blocked_by_obstacle = app_state
                                    .maze
                                    .check_collision(probe_x, probe_z, body_radius);
                            }
                        }

                        let ref_world_pos = app_state.reference_world_pos();
                        let ref_heading_yaw = app_state.reference_heading_yaw();

                        // 2. Aggiorna la cinematica 3D e genera la geometria GPU per terreno, Labirinto di Siepi e personaggi visibili
                        instances.clear();
                        solid_vertices.clear();

                        append_scrolling_ground_grid(
                            ref_world_pos,
                            app_state.origin_pos,
                            app_state.show_grid,
                            &mut instances,
                        );

                        // Aggiunge i Muri di Siepe 3D del Labirinto (altezza 2.5m, spessore 0.5m, corridoi 2.5m)
                        app_state.maze.append_gpu_geometry(
                            ref_world_pos,
                            &mut instances,
                            &mut solid_vertices,
                        );

                        for (idx, ch) in app_state.characters.iter().enumerate() {
                            if !ch.visible {
                                continue;
                            }
                            if let Some(skel) = skeletons.get_mut(idx) {
                                // Posizione relativa al punto di riferimento della telecamera (`ref_world_pos`)
                                let rel_x = (ch.world_pos.0 - ref_world_pos.0) as f32;
                                let rel_z = (ch.world_pos.1 - ref_world_pos.1) as f32;
                                skel.root_translation = Vec3::new(rel_x, 0.0, rel_z);
                                skel.scale = ch.scale;
                                skel.heading_yaw = ch.heading_yaw;

                                let is_active_mover = match app_state.active_target {
                                    ControlTarget::All => true,
                                    ControlTarget::Character(active_idx) => {
                                        app_state.move_all_together || idx == active_idx
                                    }
                                };
                                // Se il personaggio è bloccato da un muro di siepe davanti a sé, passa in posa Idle finché non cambia direzione!
                                let effective_mode = if is_active_mover && !ch.blocked_by_obstacle {
                                    ch.anim_mode
                                } else {
                                    AnimMode::Idle
                                };

                                animate_skeleton(
                                    skel,
                                    effective_mode,
                                    anim_time,
                                    ch.phase_offset,
                                );
                                skel.append_gpu_geometry(
                                    ch.expression,
                                    app_state.render_opts,
                                    &mut instances,
                                    &mut solid_vertices,
                                );
                            }
                        }

                        if instances.len() > max_instances {
                            instances.truncate(max_instances);
                        }
                        if solid_vertices.len() > max_solid_vertices {
                            solid_vertices.truncate(max_solid_vertices);
                        }

                        queue.write_buffer(&instance_buffer, 0, bytemuck::cast_slice(&instances));
                        queue.write_buffer(
                            &solid_vertex_buffer,
                            0,
                            bytemuck::cast_slice(&solid_vertices),
                        );
                        if app_state.show_grass_tiles {
                            let ground_quad = build_grass_ground_quad(ref_world_pos);
                            queue.write_buffer(
                                &ground_vertex_buffer,
                                0,
                                bytemuck::cast_slice(&ground_quad),
                            );
                        }

                        // Media mobile sugli ultimi 25 frame del tempo di preparazione
                        let avg_ms = if prep_times_ms.is_empty() {
                            0.0
                        } else {
                            prep_times_ms.iter().sum::<f64>() / prep_times_ms.len() as f64
                        };
                        let last_ms = prep_times_ms.back().copied().unwrap_or(0.0);

                        // 3. Costruiamo l'interfaccia egui con le finestre flottanti!
                        let raw_input = egui_state.take_egui_input(&window);
                        let mut desired_vp_size = (gpu_viewport.width, gpu_viewport.height);
                        let scale_factor = window.scale_factor() as f32;

                        let full_output = egui_ctx.run(raw_input, |ctx| {
                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 1: FPS & Tempi di Preparazione
                            // ------------------------------------------------------------
                            let perf_win = egui::Window::new("⏱ FPS & Tempi (GPU Metal)")
                                .id(egui::Id::new("win_perf_stats"))
                                .default_pos(app_state.perf_win.pos)
                                .default_size(app_state.perf_win.size)
                                .resizable(true);

                            if let Some(resp) = perf_win.show(ctx, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Target: {} FPS ({:.1} FPS reali)",
                                            TARGET_FPS, fps_measured
                                        ))
                                        .strong()
                                        .color(egui::Color32::from_rgb(110, 235, 160)),
                                    );
                                    if app_state.paused {
                                        ui.label(
                                            egui::RichText::new("[PAUSA]")
                                                .strong()
                                                .color(egui::Color32::from_rgb(250, 190, 80)),
                                        );
                                    }
                                });
                                ui.separator();

                                egui::Grid::new("perf_metrics_grid")
                                    .num_columns(2)
                                    .spacing([12.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label("Prep Media (25 frame):");
                                        ui.label(
                                            egui::RichText::new(format!("{:.3} ms", avg_ms))
                                                .monospace()
                                                .strong(),
                                        );
                                        ui.end_row();

                                        ui.label("Ultimo frame:");
                                        ui.label(
                                            egui::RichText::new(format!("{:.3} ms", last_ms))
                                                .monospace(),
                                        );
                                        ui.end_row();

                                        ui.label("Budget 25 FPS:");
                                        ui.label(
                                            egui::RichText::new("40.000 ms").monospace().weak(),
                                        );
                                        ui.end_row();

                                        ui.label("Viewport GPU 3D:");
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} x {} px",
                                                gpu_viewport.width, gpu_viewport.height
                                            ))
                                            .monospace(),
                                        );
                                        ui.end_row();
                                    });

                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(&mut app_state.use_msaa, "MSAA 4x");
                                    ui.checkbox(&mut app_state.show_grid, "Griglia [G]");
                                    ui.checkbox(&mut app_state.show_grass_tiles, "Erba [T]");
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(
                                        &mut app_state.render_opts.show_ponytail,
                                        "Coda Donna [P]",
                                    );
                                    ui.checkbox(
                                        &mut app_state.render_opts.show_head_meridians,
                                        "Meridiani Testa [H]",
                                    );
                                });

                                ui.separator();
                                ui.horizontal(|ui| {
                                    let pause_label = if app_state.paused {
                                        "▶ Riprendi [Spazio]"
                                    } else {
                                        "⏸ Pausa [Spazio]"
                                    };
                                    if ui.button(pause_label).clicked() {
                                        app_state.paused = !app_state.paused;
                                    }
                                    if ui.button("💾 Salva Stato JSON").clicked() {
                                        app_state.save_to_file();
                                    }
                                });
                            }) {
                                app_state.perf_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.perf_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }

                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 2: Personaggi, Visibilità e Movimento
                            // ------------------------------------------------------------
                            let chars_win = egui::Window::new("👥 Personaggi & Visibilità")
                                .id(egui::Id::new("win_characters"))
                                .default_pos(app_state.chars_win.pos)
                                .default_size(app_state.chars_win.size)
                                .resizable(true);

                            if let Some(resp) = chars_win.show(ctx, |ui| {
                                ui.label(
                                    egui::RichText::new("Spunte Visibilità Personaggi:")
                                        .strong(),
                                );
                                for idx in 0..app_state.characters.len() {
                                    ui.horizontal(|ui| {
                                        let ch = &mut app_state.characters[idx];
                                        ui.checkbox(&mut ch.visible, &ch.name);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "({:+.1}m E, {:+.1}m N)",
                                                ch.world_pos.0 - app_state.origin_pos.0,
                                                ch.world_pos.1 - app_state.origin_pos.1
                                            ))
                                            .monospace()
                                            .small(),
                                        );
                                        if ch.blocked_by_obstacle && ch.visible {
                                            ui.label(
                                                egui::RichText::new("⛔ OSTACOLO")
                                                    .small()
                                                    .strong()
                                                    .color(egui::Color32::from_rgb(255, 110, 95)),
                                            );
                                        }
                                    });
                                }

                                ui.separator();
                                ui.label(
                                    egui::RichText::new("Controllo Movimento & Bussola:")
                                        .strong(),
                                );
                                ui.radio_value(
                                    &mut app_state.active_target,
                                    ControlTarget::All,
                                    ControlTarget::All.label(),
                                );
                                for idx in 0..app_state.characters.len() {
                                    let label = format!(
                                        "Solo {}",
                                        app_state.characters[idx].name
                                    );
                                    ui.radio_value(
                                        &mut app_state.active_target,
                                        ControlTarget::Character(idx),
                                        label,
                                    );
                                }
                                if matches!(app_state.active_target, ControlTarget::Character(_)) {
                                    ui.checkbox(
                                        &mut app_state.move_all_together,
                                        "Gli altri personaggi continuano ad avanzare",
                                    );
                                }

                                ui.separator();
                                ui.label(
                                    egui::RichText::new("Animazione & Espressione:")
                                        .strong(),
                                );
                                let current_mode = match app_state.active_target {
                                    ControlTarget::All => app_state.characters[0].anim_mode,
                                    ControlTarget::Character(i) => {
                                        app_state.characters.get(i).map(|c| c.anim_mode).unwrap_or(AnimMode::Walk)
                                    }
                                };
                                for mode in AnimMode::ALL {
                                    if ui
                                        .selectable_label(current_mode == mode, mode.name())
                                        .clicked()
                                    {
                                        app_state.set_target_anim_mode(mode);
                                    }
                                }

                                ui.add_space(4.0);
                                let current_expr = match app_state.active_target {
                                    ControlTarget::All => app_state.characters[0].expression,
                                    ControlTarget::Character(i) => {
                                        app_state.characters.get(i).map(|c| c.expression).unwrap_or(Expression::Calm)
                                    }
                                };
                                egui::ComboBox::from_label("Espr. [E]")
                                    .selected_text(current_expr.name())
                                    .show_ui(ui, |ui| {
                                        for expr in Expression::ALL {
                                            if ui
                                                .selectable_label(
                                                    current_expr == expr,
                                                    expr.name(),
                                                )
                                                .clicked()
                                            {
                                                app_state.set_target_expression(expr);
                                            }
                                        }
                                    });

                                ui.separator();
                                ui.label(egui::RichText::new("Scala Personaggi:").strong());
                                for ch in &mut app_state.characters {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("{}:", ch.name));
                                        ui.add(
                                            egui::Slider::new(&mut ch.scale, 0.25..=3.5)
                                                .step_by(0.05)
                                                .suffix("x"),
                                        );
                                    });
                                }

                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("📍 Fissa Origine Qui [N]").clicked() {
                                        app_state.origin_pos = app_state.reference_world_pos();
                                    }
                                    if ui.button("🔄 Riallinea Gruppo").clicked() {
                                        let center = app_state.reference_world_pos();
                                        let yaw = app_state.reference_heading_yaw();
                                        let (s, c_cos) = (yaw as f64).sin_cos();
                                        for ch in &mut app_state.characters {
                                            ch.heading_yaw = yaw;
                                            let ox = ch.default_offset.0;
                                            let oz = ch.default_offset.1;
                                            ch.world_pos = (
                                                center.0 + ox * c_cos + oz * s,
                                                center.1 - ox * s + oz * c_cos,
                                            );
                                        }
                                    }
                                    if ui.button("🎥 Reset Camera [R]").clicked() {
                                        app_state.cam_yaw = 0.28;
                                        app_state.cam_pitch = 0.34;
                                        app_state.cam_dist = 8.50;
                                        app_state.cam_pan_offset = [0.0, 0.52, 0.0];
                                    }
                                });
                            }) {
                                app_state.chars_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.chars_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }

                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 3: Labirinto di Siepi (Tappa 2)
                            // ------------------------------------------------------------
                            let maze_win = egui::Window::new("🌿 Labirinto di Siepi (3D)")
                                .id(egui::Id::new("win_hedge_maze"))
                                .default_pos(app_state.maze_win.pos)
                                .default_size(app_state.maze_win.size)
                                .resizable(true);

                            if let Some(resp) = maze_win.show(ctx, |ui| {
                                ui.checkbox(
                                    &mut app_state.maze.enabled,
                                    "Mostra Labirinto e Blocca Ostacoli",
                                );
                                ui.separator();

                                ui.label(
                                    egui::RichText::new("Dimensioni dei 2 Lati in Metri:").strong(),
                                );
                                egui::Grid::new("maze_dimensions_grid")
                                    .num_columns(2)
                                    .spacing([10.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label("Lato Est-Ovest (m):");
                                        ui.add(
                                            egui::DragValue::new(
                                                &mut app_state.maze.requested_width_ew_m,
                                            )
                                            .range(6.5..=180.0)
                                            .speed(0.5)
                                            .suffix(" m"),
                                        );
                                        ui.end_row();

                                        ui.label("Lato Nord-Sud (m):");
                                        ui.add(
                                            egui::DragValue::new(
                                                &mut app_state.maze.requested_length_ns_m,
                                            )
                                            .range(6.5..=180.0)
                                            .speed(0.5)
                                            .suffix(" m"),
                                        );
                                        ui.end_row();
                                    });

                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "• Larghezza percorsi: {:.1} m\n• Spessore muri siepe: {:.1} m\n• Altezza muri siepe: {:.1} m",
                                        CORRIDOR_WIDTH_M, WALL_THICKNESS_M, WALL_HEIGHT_M
                                    ))
                                    .small(),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Celle: {} x {} ({:.1}m x {:.1}m reali, {} segmenti siepe)",
                                        app_state.maze.cols,
                                        app_state.maze.rows,
                                        app_state.maze.actual_width_ew_m,
                                        app_state.maze.actual_length_ns_m,
                                        app_state.maze.walls.len()
                                    ))
                                    .small()
                                    .monospace(),
                                );

                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .button("🎲 Genera Nuovo Labirinto Qui")
                                        .on_hover_text(
                                            "Genera un nuovo labirinto facendo partire i personaggi nella cella d'ingresso",
                                        )
                                        .clicked()
                                    {
                                        let start_pos = app_state.reference_world_pos();
                                        let new_seed = app_state.maze.seed.wrapping_add(1);
                                        // Allinea i personaggi nel corridoio di partenza rivolti a Nord (+Z, heading = 0)
                                        for ch in &mut app_state.characters {
                                            ch.heading_yaw = 0.0;
                                            ch.world_pos = (
                                                start_pos.0 + ch.default_offset.0,
                                                start_pos.1 + ch.default_offset.1,
                                            );
                                            ch.blocked_by_obstacle = false;
                                        }
                                        app_state.origin_pos = start_pos;
                                        app_state.maze.generate(start_pos, new_seed);
                                    }

                                    if ui
                                        .button("📐 Applica Misure (Stesso Seme)")
                                        .clicked()
                                    {
                                        let start_pos = app_state.maze.start_anchor_pos;
                                        let seed = app_state.maze.seed;
                                        app_state.maze.generate(start_pos, seed);
                                    }
                                });

                                if ui
                                    .button("🏃 Riporta Personaggi all'Ingresso")
                                    .clicked()
                                {
                                    let start_pos = app_state.maze.start_anchor_pos;
                                    for ch in &mut app_state.characters {
                                        ch.heading_yaw = 0.0;
                                        ch.world_pos = (
                                            start_pos.0 + ch.default_offset.0,
                                            start_pos.1 + ch.default_offset.1,
                                        );
                                        ch.blocked_by_obstacle = false;
                                    }
                                    app_state.origin_pos = start_pos;
                                }
                            }) {
                                app_state.maze_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.maze_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }

                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 4: Finestra GPU 3D (con Bussola + Distanze in GPU)
                            // ------------------------------------------------------------
                            let gpu_win = egui::Window::new(format!(
                                "🎮 Finestra GPU 3D — Controllo: {} (SX: Orbita | DX: Direzione | Centro: Pan)",
                                app_state.active_target.label()
                            ))
                            .id(egui::Id::new("win_gpu_3d_viewport"))
                            .default_pos(app_state.gpu_win.pos)
                            .default_size(app_state.gpu_win.size)
                            .min_size([360.0, 280.0])
                            .resizable(true);

                            if let Some(resp) = gpu_win.show(ctx, |ui| {
                                let avail = ui.available_size().max(egui::vec2(120.0, 120.0));
                                let px_w = (avail.x * scale_factor).round() as u32;
                                let px_h = (avail.y * scale_factor).round() as u32;
                                desired_vp_size = (px_w.max(64), px_h.max(64));

                                let (rect, vp_resp) = ui.allocate_exact_size(
                                    avail,
                                    egui::Sense::click_and_drag(),
                                );

                                // Disegna la texture 3D GPU dentro la finestra flottante egui
                                ui.painter().image(
                                    gpu_viewport.egui_tex_id,
                                    rect,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    egui::Color32::WHITE,
                                );

                                // Gestione Mouse Drag direttamente dentro la finestra GPU 3D:
                                // - Tasto Sinistro: Orbita telecamera 3D
                                // - Tasto Destro: Ruota direzione di marcia del personaggio attivo (o gruppo)
                                // - Tasto Centrale: Pan telecamera
                                let delta = vp_resp.drag_delta();
                                if delta.x != 0.0 || delta.y != 0.0 {
                                    if vp_resp.dragged_by(egui::PointerButton::Primary) {
                                        app_state.cam_yaw -= delta.x * 0.008;
                                        app_state.cam_pitch =
                                            (app_state.cam_pitch + delta.y * 0.008).clamp(-1.2, 1.2);
                                    }
                                    if vp_resp.dragged_by(egui::PointerButton::Secondary) {
                                        app_state.rotate_target_heading(delta.x * 0.008);
                                    }
                                    if vp_resp.dragged_by(egui::PointerButton::Middle) {
                                        let forward = -Vec3::new(
                                            app_state.cam_pitch.cos() * app_state.cam_yaw.sin(),
                                            app_state.cam_pitch.sin(),
                                            app_state.cam_pitch.cos() * app_state.cam_yaw.cos(),
                                        )
                                        .normalize_or_zero();
                                        let right = forward.cross(Vec3::Y).normalize_or_zero();
                                        let up = right.cross(forward).normalize_or_zero();

                                        let pan_speed = app_state.cam_dist * 0.0014;
                                        let pan_delta =
                                            (-right * delta.x + up * delta.y) * pan_speed;
                                        app_state.cam_pan_offset[0] += pan_delta.x;
                                        app_state.cam_pan_offset[1] += pan_delta.y;
                                        app_state.cam_pan_offset[2] += pan_delta.z;
                                    }
                                }

                                // Zoom con la rotellina quando il cursore è sopra la vista 3D GPU
                                if vp_resp.hovered() {
                                    let scroll_y =
                                        ctx.input(|i| i.smooth_scroll_delta.y);
                                    if scroll_y.abs() > 0.01 {
                                        app_state.cam_dist = (app_state.cam_dist
                                            - scroll_y * 0.012)
                                            .clamp(0.7, 30.0);
                                    }
                                }
                            }) {
                                app_state.gpu_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.gpu_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }
                        });

                        egui_state.handle_platform_output(&window, full_output.platform_output);

                        // Ridimensiona la texture offscreen del viewport GPU se la finestra egui è stata ridimensionata
                        gpu_viewport.ensure_size(
                            &device,
                            &mut egui_renderer,
                            desired_vp_size.0,
                            desired_vp_size.1,
                        );

                        // 4. Aggiorna matrice telecamera 3D in base alle dimensioni del viewport GPU interno a egui
                        let vp_w = gpu_viewport.width as f32;
                        let vp_h = gpu_viewport.height.max(1) as f32;
                        let aspect = vp_w / vp_h;
                        let proj = Mat4::perspective_rh(42.0_f32.to_radians(), aspect, 0.05, 80.0);
                        let cam_target = Vec3::from_array(app_state.cam_pan_offset);
                        let cam_pos = cam_target
                            + Vec3::new(
                                app_state.cam_dist
                                    * app_state.cam_pitch.cos()
                                    * app_state.cam_yaw.sin(),
                                app_state.cam_dist * app_state.cam_pitch.sin(),
                                app_state.cam_dist
                                    * app_state.cam_pitch.cos()
                                    * app_state.cam_yaw.cos(),
                            );
                        let view = Mat4::look_at_rh(cam_pos, cam_target, Vec3::Y);
                        let view_proj = proj * view;

                        let cam_u = CameraUniform {
                            view_proj: view_proj.to_cols_array_2d(),
                            camera_pos: [cam_pos.x, cam_pos.y, cam_pos.z, 1.0],
                        };
                        queue.write_buffer(&camera_buffer, 0, bytemuck::cast_slice(&[cam_u]));

                        // 5. Costruisce l'HUD GPU: SOLO Bussola + 4 Distanze in basso a destra del viewport GPU
                        //    (FPS e tempi sono ora nella finestra egui dedicata!)
                        let dx = ref_world_pos.0 - app_state.origin_pos.0;
                        let dz = ref_world_pos.1 - app_state.origin_pos.1;
                        let north_m = dz.max(0.0);
                        let south_m = (-dz).max(0.0);
                        let east_m = dx.max(0.0);
                        let west_m = (-dx).max(0.0);

                        hud_vertices.clear();
                        append_hud_compass_with_distances(
                            &courier_atlas,
                            vp_w,
                            vp_h,
                            scale_factor,
                            ref_heading_yaw,
                            app_state.cam_yaw,
                            north_m,
                            south_m,
                            east_m,
                            west_m,
                            &mut hud_vertices,
                        );

                        if hud_vertices.len() > max_hud_vertices {
                            hud_vertices.truncate(max_hud_vertices);
                        }
                        queue.write_buffer(
                            &hud_vertex_buffer,
                            0,
                            bytemuck::cast_slice(&hud_vertices),
                        );

                        // 6. Render pass 1: Renderizza la scena 3D + Bussola dentro la texture offscreen `gpu_viewport`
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
                        let window_surface_view = output
                            .texture
                            .create_view(&wgpu::TextureViewDescriptor::default());

                        let mut encoder =
                            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("Metal Render Encoder"),
                            });

                        {
                            let (color_view, resolve_target, active_depth_view) =
                                if app_state.use_msaa {
                                    (
                                        &gpu_viewport.msaa_color_view_4x,
                                        Some(&gpu_viewport.color_view_1x),
                                        &gpu_viewport.depth_view_4x,
                                    )
                                } else {
                                    (
                                        &gpu_viewport.color_view_1x,
                                        None,
                                        &gpu_viewport.depth_view_1x,
                                    )
                                };

                            let (ground_pipe, solid_pipe, instanced_pipe, hud_pipe) =
                                if app_state.use_msaa {
                                    (
                                        &ground_pipeline_4x,
                                        &solid_pipeline_4x,
                                        &render_pipeline_4x,
                                        &hud_pipeline_4x,
                                    )
                                } else {
                                    (
                                        &ground_pipeline_1x,
                                        &solid_pipeline_1x,
                                        &render_pipeline_1x,
                                        &hud_pipeline_1x,
                                    )
                                };

                            let mut rpass =
                                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                    label: Some("Offscreen 3D Viewport Render Pass"),
                                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                        view: color_view,
                                        resolve_target,
                                        ops: wgpu::Operations {
                                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                                r: 0.035,
                                                g: 0.042,
                                                b: 0.055,
                                                a: 1.0,
                                            }),
                                            store: wgpu::StoreOp::Store,
                                        },
                                    })],
                                    depth_stencil_attachment: Some(
                                        wgpu::RenderPassDepthStencilAttachment {
                                            view: active_depth_view,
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

                            if app_state.show_grass_tiles {
                                rpass.set_pipeline(ground_pipe);
                                rpass.set_bind_group(0, &camera_bind_group, &[]);
                                rpass.set_bind_group(1, &grass_bind_group, &[]);
                                rpass.set_vertex_buffer(0, ground_vertex_buffer.slice(..));
                                rpass.draw(0..6, 0..1);
                            }

                            if !solid_vertices.is_empty() {
                                rpass.set_pipeline(solid_pipe);
                                rpass.set_bind_group(0, &camera_bind_group, &[]);
                                rpass.set_vertex_buffer(0, solid_vertex_buffer.slice(..));
                                rpass.draw(0..solid_vertices.len() as u32, 0..1);
                            }

                            rpass.set_pipeline(instanced_pipe);
                            rpass.set_bind_group(0, &camera_bind_group, &[]);
                            rpass.set_vertex_buffer(0, vertex_buffer.slice(..));
                            rpass.set_vertex_buffer(1, instance_buffer.slice(..));
                            rpass.set_index_buffer(
                                index_buffer.slice(..),
                                wgpu::IndexFormat::Uint16,
                            );
                            rpass.draw_indexed(0..num_indices, 0, 0..instances.len() as u32);

                            if !hud_vertices.is_empty() {
                                rpass.set_pipeline(hud_pipe);
                                rpass.set_bind_group(0, &hud_bind_group, &[]);
                                rpass.set_vertex_buffer(0, hud_vertex_buffer.slice(..));
                                rpass.draw(0..hud_vertices.len() as u32, 0..1);
                            }
                        }

                        // 7. Render pass 2: Disegna il desktop egui con tutte le finestre flottanti sulla surface principale
                        let tris = egui_ctx
                            .tessellate(full_output.shapes, full_output.pixels_per_point);
                        let screen_descriptor = egui_wgpu::ScreenDescriptor {
                            size_in_pixels: [config.width, config.height],
                            pixels_per_point: full_output.pixels_per_point,
                        };

                        for (id, image_delta) in &full_output.textures_delta.set {
                            egui_renderer.update_texture(&device, &queue, *id, image_delta);
                        }
                        egui_renderer.update_buffers(
                            &device,
                            &queue,
                            &mut encoder,
                            &tris,
                            &screen_descriptor,
                        );

                        {
                            let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("egui Main Window Render Pass"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &window_surface_view,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(wgpu::Color {
                                            r: 0.07,
                                            g: 0.08,
                                            b: 0.10,
                                            a: 1.0,
                                        }),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                            });
                            let mut rpass_static = rpass.forget_lifetime();
                            egui_renderer.render(&mut rpass_static, &tris, &screen_descriptor);
                        }

                        for id in &full_output.textures_delta.free {
                            egui_renderer.free_texture(id);
                        }

                        queue.submit(std::iter::once(encoder.finish()));

                        let elapsed_prep_ms = prep_start.elapsed().as_secs_f64() * 1000.0;
                        if prep_times_ms.len() == ROLLING_WINDOW {
                            prep_times_ms.pop_front();
                        }
                        prep_times_ms.push_back(elapsed_prep_ms);

                        output.present();
                    }
                    _ => {}
                }
            }
            Event::AboutToWait => {
                let now = Instant::now();
                if now >= next_frame_deadline {
                    next_frame_deadline += FRAME_DURATION;
                    if next_frame_deadline <= now {
                        next_frame_deadline = now + FRAME_DURATION;
                    }
                    window.request_redraw();
                }
                elwt.set_control_flow(ControlFlow::WaitUntil(next_frame_deadline));
            }
            _ => {}
        })
        .expect("Errore durante l'esecuzione dell'event loop");
}
