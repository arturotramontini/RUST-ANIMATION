mod animation;
mod skeleton;

use animation::{animate_skeleton, AnimMode};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use skeleton::{Expression, GpuSegmentInstance, RenderOptions, Skeleton, SolidVertex};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;
use winit::{
    event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::WindowBuilder,
};

const TARGET_FPS: u32 = 25;
const FRAME_DURATION: Duration = Duration::from_millis(1000 / TARGET_FPS as u64); // 40 ms (25 FPS)
const ROLLING_WINDOW: usize = 25;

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
    color: [f32; 4],
}

/// Bitmap 8x8 monospace per i caratteri usati nell'HUD in basso a sinistra
fn mono_glyph_8x8(ch: char) -> [u8; 8] {
    match ch.to_ascii_uppercase() {
        '0' => [0x3C, 0x66, 0x6E, 0x76, 0x66, 0x66, 0x3C, 0x00],
        '1' => [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00],
        '2' => [0x3C, 0x66, 0x06, 0x1C, 0x30, 0x66, 0x7E, 0x00],
        '3' => [0x3C, 0x66, 0x06, 0x1C, 0x06, 0x66, 0x3C, 0x00],
        '4' => [0x0C, 0x1C, 0x3C, 0x6C, 0x7E, 0x0C, 0x1E, 0x00],
        '5' => [0x7E, 0x60, 0x7C, 0x06, 0x06, 0x66, 0x3C, 0x00],
        '6' => [0x1C, 0x30, 0x60, 0x7C, 0x66, 0x66, 0x3C, 0x00],
        '7' => [0x7E, 0x66, 0x06, 0x0C, 0x18, 0x18, 0x18, 0x00],
        '8' => [0x3C, 0x66, 0x66, 0x3C, 0x66, 0x66, 0x3C, 0x00],
        '9' => [0x3C, 0x66, 0x66, 0x3E, 0x06, 0x0C, 0x38, 0x00],
        'A' => [0x18, 0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x00],
        'B' => [0x7C, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x7C, 0x00],
        'C' => [0x3C, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3C, 0x00],
        'D' => [0x78, 0x6C, 0x66, 0x66, 0x66, 0x6C, 0x78, 0x00],
        'E' => [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x7E, 0x00],
        'F' => [0x7E, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x60, 0x00],
        'G' => [0x3C, 0x66, 0x60, 0x6E, 0x66, 0x66, 0x3E, 0x00],
        'H' => [0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0x00],
        'I' => [0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00],
        'L' => [0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7E, 0x00],
        'M' => [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63, 0x00],
        'N' => [0x66, 0x76, 0x7E, 0x7E, 0x6E, 0x66, 0x66, 0x00],
        'O' => [0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00],
        'P' => [0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x00],
        'R' => [0x7C, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x00],
        'S' => [0x3C, 0x66, 0x60, 0x3C, 0x06, 0x66, 0x3C, 0x00],
        'T' => [0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        'U' => [0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00],
        'V' => [0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00],
        'W' => [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63, 0x00],
        'K' => [0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0x00],
        'Z' => [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0x00],
        'X' => [0x66, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x66, 0x00],
        '+' => [0x00, 0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x00],
        '=' => [0x00, 0x00, 0x7E, 0x00, 0x7E, 0x00, 0x00, 0x00],
        '[' => [0x3C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3C, 0x00],
        ']' => [0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3C, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00],
        ':' => [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00],
        '/' => [0x06, 0x0C, 0x18, 0x30, 0x60, 0x40, 0x00, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x0C, 0x18, 0x30, 0x30, 0x30, 0x18, 0x0C, 0x00],
        ')' => [0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0x00],
        '|' => [0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        _ => [0x00; 8],
    }
}

/// Costruisce i triangoli NDC per una o più righe monospace piccole in basso a sinistra
fn append_hud_text_line(
    text: &str,
    screen_w: f32,
    screen_h: f32,
    pixel_size: f32,
    margin_left_px: f32,
    margin_bottom_px: f32,
    text_color: [f32; 4],
    bg_color: [f32; 4],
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

    let push_rect =
        |verts: &mut Vec<HudVertex>, x0: f32, y0: f32, x1: f32, y1: f32, col: [f32; 4]| {
            let p00 = to_ndc(x0, y0);
            let p10 = to_ndc(x1, y0);
            let p11 = to_ndc(x1, y1);
            let p01 = to_ndc(x0, y1);
            verts.extend_from_slice(&[
                HudVertex {
                    pos_ndc: p00,
                    color: col,
                },
                HudVertex {
                    pos_ndc: p10,
                    color: col,
                },
                HudVertex {
                    pos_ndc: p11,
                    color: col,
                },
                HudVertex {
                    pos_ndc: p00,
                    color: col,
                },
                HudVertex {
                    pos_ndc: p11,
                    color: col,
                },
                HudVertex {
                    pos_ndc: p01,
                    color: col,
                },
            ]);
        };

    let char_advance = 8.0 * pixel_size + pixel_size;
    let char_height = 8.0 * pixel_size;
    let total_w = text.len() as f32 * char_advance;

    let pad = 5.0 * (pixel_size * 0.5).max(1.0);
    push_rect(
        out,
        margin_left_px - pad,
        margin_bottom_px - pad,
        margin_left_px + total_w + pad,
        margin_bottom_px + char_height + pad,
        bg_color,
    );

    for (ci, ch) in text.chars().enumerate() {
        let glyph = mono_glyph_8x8(ch);
        let base_x = margin_left_px + ci as f32 * char_advance;

        for (row_idx, &row_bits) in glyph.iter().enumerate() {
            if row_bits == 0 {
                continue;
            }
            let y1 = margin_bottom_px + (8 - row_idx) as f32 * pixel_size;
            let y0 = y1 - pixel_size;

            for col_idx in 0..8 {
                if (row_bits & (0x80 >> col_idx)) != 0 {
                    let x0 = base_x + col_idx as f32 * pixel_size;
                    let x1 = x0 + pixel_size;
                    push_rect(out, x0, y0, x1, y1, text_color);
                }
            }
        }
    }
}

/// Genera un'unica mesh template combinata (Cilindro a 10 facce + Sfera snodo low-poly)
fn build_combined_template_mesh() -> (Vec<TemplateVertex>, Vec<u16>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // 1. CILINDRO UNITARIO (part_kind = 0.0, y da 0.0 a 1.0, raggio 1.0)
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

/// Costruisce una bussola grafica 2D in basso a destra dello schermo:
/// - Quadrante circolare scuro semitrasparente con ghiera graduata e tacche cardinali
/// - Lettere N (Nord, in alto sulla mappa), S (Sud), E (Est), W (Ovest)
/// - Ago della bussola bicolore che ruota con `heading_yaw` (punta verde/oro nella direzione di marcia!)
/// - Nota: ruotiamo il quadrante rispetto all'angolo della telecamera (`cam_yaw`) oppure mostriamo
///   sia il Nord del mondo sia la direzione di marcia dei personaggi così si capisce all'istante dove stanno andando!
fn append_hud_compass_bottom_right(
    screen_w: f32,
    screen_h: f32,
    scale_factor: f32,
    heading_yaw: f32,
    cam_yaw: f32,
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

    let push_tri =
        |verts: &mut Vec<HudVertex>, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), col: [f32; 4]| {
            verts.extend_from_slice(&[
                HudVertex {
                    pos_ndc: to_ndc(p0.0, p0.1),
                    color: col,
                },
                HudVertex {
                    pos_ndc: to_ndc(p1.0, p1.1),
                    color: col,
                },
                HudVertex {
                    pos_ndc: to_ndc(p2.0, p2.1),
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

    let radius = 58.0 * scale_factor;
    let margin = 26.0 * scale_factor;
    let cx = screen_w - margin - radius;
    let cy = margin + radius;

    let bg_col = [0.06, 0.07, 0.09, 0.72];
    let ring_col = [0.75, 0.78, 0.84, 0.95];
    let tick_col = [0.55, 0.58, 0.65, 0.85];
    let north_col = [0.95, 0.42, 0.42, 1.0];
    let cardinal_col = [0.88, 0.90, 0.94, 0.95];
    let needle_fwd_col = [0.38, 0.92, 0.62, 1.0];  // Punta direzione di marcia (verde brillante)
    let needle_back_col = [0.45, 0.48, 0.56, 0.90]; // Coda ago
    let center_pin_col = [0.95, 0.82, 0.35, 1.0];

    // 1. Disco di sfondo circolare
    let segments = 36;
    for i in 0..segments {
        let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
        let p0 = (cx + a0.cos() * radius, cy + a0.sin() * radius);
        let p1 = (cx + a1.cos() * radius, cy + a1.sin() * radius);
        push_tri(out, (cx, cy), p0, p1, bg_col);
        // Bordo circolare esterno
        push_thick_seg(out, p0, p1, 1.4 * scale_factor, ring_col);
    }

    // Ruotiamo la rosa dei venti (N, E, S, W) in base a `cam_yaw`, così il "Nord" della bussola
    // punta esattamente nella direzione del Nord (+Z) della griglia 3D che vedi sullo schermo!
    // Nella vista 3D: +Z (Nord) visto dalla telecamera con angolo `cam_yaw` punta verso il basso/alto
    // e ruotando la telecamera la rosa ruota in sincronia, mentre l'ago punta verso `heading_yaw`.
    // In alternativa, teniamo il quadrante fisso con N in alto (+Y schermo = Nord +Z, +X schermo = Est +X)
    // e un piccolo indicatore esterno per la visuale. Tenere N fisso in alto è super immediato da leggere
    // insieme alle coordinate N / S / E / W!
    // Angolo 2D sulla bussola: 0 rad (heading_yaw = 0 = Nord) -> punta in ALTO (dx=0, dy=+1)
    // heading_yaw = +PI/2 (Est) -> punta a DESTRA (dx=+1, dy=0)
    let dir_to_2d = |yaw: f32| -> (f32, f32) { (yaw.sin(), yaw.cos()) };

    // 2. Tacche graduate ogni 30 gradi
    for deg_step in 0..12 {
        let yaw = (deg_step as f32) * (std::f32::consts::TAU / 12.0);
        let (dx, dy) = dir_to_2d(yaw);
        let is_cardinal = deg_step % 3 == 0;
        let r_outer = radius * 0.94;
        let r_inner = if is_cardinal {
            radius * 0.78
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

    // 3. Lettere cardinali N, E, S, W dentro la ghiera
    let glyph_px = (1.65 * scale_factor).round().max(1.0);
    let glyph_half = 4.0 * glyph_px;
    let label_r = radius * 0.61;
    let cardinals = [
        ('N', 0.0_f32, north_col),
        ('E', std::f32::consts::FRAC_PI_2, cardinal_col),
        ('S', std::f32::consts::PI, cardinal_col),
        ('W', -std::f32::consts::FRAC_PI_2, cardinal_col),
    ];

    for (ch, yaw, col) in cardinals {
        let (dx, dy) = dir_to_2d(yaw);
        let lx = cx + dx * label_r - glyph_half;
        let ly = cy + dy * label_r - glyph_half;
        let glyph = mono_glyph_8x8(ch);
        for (row_idx, &row_bits) in glyph.iter().enumerate() {
            if row_bits == 0 {
                continue;
            }
            let y1 = ly + (8 - row_idx) as f32 * glyph_px;
            let y0 = y1 - glyph_px;
            for col_idx in 0..8 {
                if (row_bits & (0x80 >> col_idx)) != 0 {
                    let x0 = lx + col_idx as f32 * glyph_px;
                    let x1 = x0 + glyph_px;
                    push_tri(out, (x0, y0), (x1, y0), (x1, y1), col);
                    push_tri(out, (x0, y0), (x1, y1), (x0, y1), col);
                }
            }
        }
    }

    // 4. Piccolo arco/tacca azzurra sul bordo esterno che indica da dove guarda la telecamera (`cam_yaw`)
    let (cam_dx, cam_dy) = dir_to_2d(cam_yaw);
    let cam_marker = (cx + cam_dx * (radius * 0.98), cy + cam_dy * (radius * 0.98));
    let cam_perp = (-cam_dy * 4.5 * scale_factor, cam_dx * 4.5 * scale_factor);
    push_tri(
        out,
        (
            cx + cam_dx * (radius * 0.86),
            cy + cam_dy * (radius * 0.86),
        ),
        (cam_marker.0 + cam_perp.0, cam_marker.1 + cam_perp.1),
        (cam_marker.0 - cam_perp.0, cam_marker.1 - cam_perp.1),
        [0.45, 0.72, 0.95, 0.90],
    );

    // 5. Ago della bussola (losanga bicolore che ruota con `heading_yaw`, direzione di marcia dei personaggi)
    let (hx, hy) = dir_to_2d(heading_yaw);
    let (px, py) = (-hy, hx); // Perpendicolare all'ago
    let tip_fwd = (cx + hx * (radius * 0.70), cy + hy * (radius * 0.70));
    let tip_back = (cx - hx * (radius * 0.42), cy - hy * (radius * 0.42));
    let wing_w = 7.0 * scale_factor;
    let wing_l = (cx + px * wing_w, cy + py * wing_w);
    let wing_r = (cx - px * wing_w, cy - py * wing_w);

    // Metà anteriore dell'ago (direzione di avanzamento)
    push_tri(out, tip_fwd, wing_l, wing_r, needle_fwd_col);
    // Metà posteriore dell'ago
    push_tri(out, tip_back, wing_r, wing_l, needle_back_col);

    // Pernetto centrale dorato
    let pin_r = 3.8 * scale_factor;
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
}
/// Formatta una distanza in metri (`M`) oppure in chilometri (`KM`) quando supera 1000 m
fn format_dist_m_or_km(meters: f64) -> String {
    if meters >= 1000.0 {
        format!("{:.3} KM", meters / 1000.0)
    } else {
        format!("{:.2} M", meters)
    }
}

/// Aggiunge la griglia del terreno a Y = 0 che SCORRE sotto i piedi dei personaggi:
/// - I personaggi rimangono sempre centrati in (0, 0, 0) nella vista 3D
/// - La griglia del terreno si sposta in senso opposto a `world_pos` (con modulo `step`)
///   simulando un piano infinito con tacche principali ogni 1.0 metro (4 celle da 0.25m)
/// - Disegna anche un pilastrino/bandierina sull'Origine fissata (`origin_pos`) quando è nel raggio visivo
fn append_scrolling_ground_grid(
    world_pos: (f64, f64),
    origin_pos: (f64, f64),
    out: &mut Vec<GpuSegmentInstance>,
) {
    let grid_minor_color = [0.38, 0.40, 0.46, 1.0];
    let grid_major_color = [0.56, 0.59, 0.66, 1.0]; // Ogni 1.0 metro
    let axis_ew_color = [0.88, 0.46, 0.46, 1.0];    // Asse Est-Ovest passante per l'Origine
    let axis_ns_color = [0.46, 0.70, 0.92, 1.0];    // Asse Nord-Sud passante per l'Origine
    let origin_beacon_color = [0.95, 0.78, 0.32, 1.0];

    let half: i32 = 7;
    let step: f64 = 0.25; // 25 cm per cella, 4 celle = 1.0 metro
    let extent = half as f32 * step as f32;

    // Indice intero della cella del mondo attualmente sotto i piedi (0, 0)
    let base_cell_x = (world_pos.0 / step).floor() as i64;
    let base_cell_z = (world_pos.1 / step).floor() as i64;
    let origin_cell_x = (origin_pos.0 / step).round() as i64;
    let origin_cell_z = (origin_pos.1 / step).round() as i64;

    // Offset frazionario per lo scorrimento fluido continuo
    let frac_x = (world_pos.0 - (base_cell_x as f64 * step)) as f32;
    let frac_z = (world_pos.1 - (base_cell_z as f64 * step)) as f32;

    for i in -half..=half {
        // Linee parallele a X (variano lungo Z)
        let world_idx_z = base_cell_z + i as i64;
        let local_z = (i as f32 * step as f32) - frac_z;
        if local_z.abs() <= extent {
            let is_origin_axis = world_idx_z == origin_cell_z;
            let is_meter_line = world_idx_z.rem_euclid(4) == 0;
            let (col, thick) = if is_origin_axis {
                (axis_ew_color, 0.0015)
            } else if is_meter_line {
                (grid_major_color, 0.00095)
            } else {
                (grid_minor_color, 0.00055)
            };

            out.push(GpuSegmentInstance {
                start_and_radius: [-extent, 0.0, local_z, 0.0],
                end_and_thickness: [extent, 0.0, local_z, thick],
                color: col,
            });
        }

        // Linee parallele a Z (variano lungo X)
        let world_idx_x = base_cell_x + i as i64;
        let local_x = (i as f32 * step as f32) - frac_x;
        if local_x.abs() <= extent {
            let is_origin_axis = world_idx_x == origin_cell_x;
            let is_meter_line = world_idx_x.rem_euclid(4) == 0;
            let (col, thick) = if is_origin_axis {
                (axis_ns_color, 0.0015)
            } else if is_meter_line {
                (grid_major_color, 0.00095)
            } else {
                (grid_minor_color, 0.00055)
            };

            out.push(GpuSegmentInstance {
                start_and_radius: [local_x, 0.0, -extent, 0.0],
                end_and_thickness: [local_x, 0.0, extent, thick],
                color: col,
            });
        }
    }

    // Se l'Origine fissata (`origin_pos`) è abbastanza vicina ai personaggi, disegniamo un paletto di riferimento sul terreno
    let rel_origin_x = (origin_pos.0 - world_pos.0) as f32;
    let rel_origin_z = (origin_pos.1 - world_pos.1) as f32;
    if rel_origin_x.abs() <= extent * 1.4 && rel_origin_z.abs() <= extent * 1.4 {
        out.push(GpuSegmentInstance {
            start_and_radius: [rel_origin_x, 0.0, rel_origin_z, 0.012],
            end_and_thickness: [rel_origin_x, 0.14, rel_origin_z, 0.0022],
            color: origin_beacon_color,
        });
        out.push(GpuSegmentInstance {
            start_and_radius: [rel_origin_x, 0.14, rel_origin_z, 0.010],
            end_and_thickness: [rel_origin_x, 0.14, rel_origin_z, 0.0],
            color: origin_beacon_color,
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
            .with_transparent(true)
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
    println!(" Frame Rate : {} FPS fissi (budget 40.0 ms/frame)", TARGET_FPS);
    println!(" Controlli  :");
    println!("   [1] Posa Riposo (I-Pose / Respiro)");
    println!("   [2] Camminata Tranquilla");
    println!("   [3] Corsa Dinamica");
    println!("   [4] Salto / Esultanza");
    println!("   [E] Cambia Espressione Facciale (Calmo, Arrabbiato, Stupito, Ghigno)");
    println!("   [U / J] Ingrandisci / Rimpicciolisci UOMO rispetto all'ambiente");
    println!("   [I / K] Ingrandisci / Rimpicciolisci DONNA rispetto all'ambiente");
    println!("   [O / L] Ingrandisci / Rimpicciolisci CANE rispetto all'ambiente");
    println!("   [0] Resetta scala di tutti i personaggi a 1.0x");
    println!("   [P] Mostra/Nascondi Coda dei capelli della Donna (Ponytail)");
    println!("   [M] Attiva/Disattiva Antialiasing 4x MSAA");
    println!("   [H] Mostra/Nascondi tutti e 3 i cerchi meridiani della testa");
    println!("   [G] Mostra/Nascondi Griglia 3D scorrevole");
    println!("   [Mouse Tasto Destro Drag / Q / Z] Ruota DIREZIONE DI MARCIA dei personaggi");
    println!("   [N] Fissa/Azzera Nuova Origine delle coordinate nel punto attuale");
    println!("   [Spazio] Pausa / Riprendi animazione e avanzamento");
    println!("   [Frecce / Mouse Tasto Sinistro Drag] Ruota telecamera 3D intorno ai personaggi");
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

    let alpha_mode = surface_caps
        .alpha_modes
        .iter()
        .copied()
        .find(|m| {
            matches!(
                m,
                wgpu::CompositeAlphaMode::PostMultiplied | wgpu::CompositeAlphaMode::PreMultiplied
            )
        })
        .unwrap_or(surface_caps.alpha_modes[0]);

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

    // Funzione helper per creare Depth Buffer (1x oppure 4x MSAA)
    let create_depth_view = |dev: &wgpu::Device, w: u32, h: u32, samples: u32| {
        let tex = dev.create_texture(&wgpu::TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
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

    // Funzione helper per creare il Color Buffer 4x MSAA (usato come attachment quando MSAA è attivo,
    // con resolve automatico sulla texture della finestra Metal)
    let create_msaa_color_view =
        |dev: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat| {
            let tex = dev.create_texture(&wgpu::TextureDescriptor {
                label: Some("MSAA 4x Color Texture"),
                size: wgpu::Extent3d {
                    width: w.max(1),
                    height: h.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            tex.create_view(&wgpu::TextureViewDescriptor::default())
        };

    let mut depth_view_1x = create_depth_view(&device, config.width, config.height, 1);
    let mut depth_view_4x = create_depth_view(&device, config.width, config.height, 4);
    let mut msaa_color_view =
        create_msaa_color_view(&device, config.width, config.height, config.format);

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

    // Buffer delle istanze (GpuSegmentInstance) per ossa e snodi
    let max_instances = 1024usize;
    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuSegmentInstance Buffer"),
        size: (max_instances * std::mem::size_of::<GpuSegmentInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Buffer dei vertici 3D per le superfici piene (sfera mesh della testa + accessori pieni)
    let max_solid_vertices = 16_384usize;
    let solid_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Solid Mesh Vertex Buffer"),
        size: (max_solid_vertices * std::mem::size_of::<SolidVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Buffer per il testo HUD 2D monospace in basso a sinistra (2 righe)
    let max_hud_vertices = 64_000usize;
    let hud_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("HUD Monospace Vertex Buffer"),
        size: (max_hud_vertices * std::mem::size_of::<HudVertex>()) as u64,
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

    let hud_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("HUD Pipeline Layout"),
        bind_group_layouts: &[],
        push_constant_ranges: &[],
    });

    // Helper che costruisce la terna di pipeline (Solid 3D, Instanced Segments 3D, HUD 2D)
    // per un dato sample_count (1 = No AA, 4 = 4x MSAA hardware Metal)
    let create_pipelines_for_samples = |samples: u32| {
        let multisample = wgpu::MultisampleState {
            count: samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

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
                        1 => Float32x4,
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

        (solid_pipe, instanced_pipe, hud_pipe)
    };

    let (solid_pipeline_1x, render_pipeline_1x, hud_pipeline_1x) = create_pipelines_for_samples(1);
    let (solid_pipeline_4x, render_pipeline_4x, hud_pipeline_4x) = create_pipelines_for_samples(4);

    // Creiamo i tre personaggi nella scena 3D:
    // - Uomo a sinistra (-0.42, 0.0, -0.05)
    // - Donna a destra (+0.42, 0.0, -0.05)
    // - Piccolo Cane stilizzato al centro leggermente più avanti (0.0, 0.0, +0.22)
    let mut male_skel = Skeleton::new_male(Vec3::new(-0.42, 0.0, -0.05));
    let mut female_skel = Skeleton::new_female(Vec3::new(0.42, 0.0, -0.05));
    let mut dog_skel = Skeleton::new_dog(Vec3::new(0.0, 0.0, 0.22));

    let mut anim_mode = AnimMode::Walk;
    let mut expression = Expression::Calm;
    let mut show_grid = true;
    let mut use_msaa = true; // Antialiasing 4x MSAA attivo di default, commutabile con [M]
    let mut render_opts = RenderOptions {
        show_head_meridians: false,
        show_ponytail: true,
    };
    let mut paused = false;

    // Stato telecamera orbitale 3D (Tasto Sinistro del mouse)
    let mut cam_yaw: f32 = 0.28;
    let mut cam_pitch: f32 = 0.16;
    let mut cam_dist: f32 = 1.95;
    let cam_target = Vec3::new(0.0, 0.52, 0.0);

    // Stato navigazione sul terreno e direzione di avanzamento (Tasto Destro del mouse)
    // Convenzione:
    // - heading_yaw = 0.0 rad -> avanzano verso NORD (+Z)
    // - heading_yaw = +PI/2   -> avanzano verso EST (+X)
    // - heading_yaw = PI      -> avanzano verso SUD (-Z)
    // - heading_yaw = -PI/2   -> avanzano verso OVEST (-X)
    let mut heading_yaw: f32 = 0.0;
    let mut world_pos: (f64, f64) = (0.0, 0.0);  // (X = Est/Ovest, Z = Nord/Sud) in metri
    let mut origin_pos: (f64, f64) = (0.0, 0.0); // Origine settabile dall'utente con [N]

    let mut dragging_left = false;
    let mut dragging_right = false;
    let mut last_cursor: Option<(f64, f64)> = None;

    let mut next_frame_deadline = Instant::now();
    let mut last_frame = Instant::now();
    let mut anim_time: f32 = 0.0;
    let mut prep_times_ms: VecDeque<f64> = VecDeque::with_capacity(ROLLING_WINDOW);

    let mut instances: Vec<GpuSegmentInstance> = Vec::with_capacity(max_instances);
    let mut solid_vertices: Vec<SolidVertex> = Vec::with_capacity(max_solid_vertices);
    let mut hud_vertices: Vec<HudVertex> = Vec::with_capacity(max_hud_vertices);

    let update_title = |win: &winit::window::Window,
                        mode: AnimMode,
                        expr: Expression,
                        m_scale: f32,
                        f_scale: f32,
                        d_scale: f32,
                        opts: RenderOptions,
                        msaa: bool,
                        is_paused: bool| {
        let status = if is_paused { " [PAUSA]" } else { "" };
        let pony_str = if opts.show_ponytail { "ON" } else { "OFF" };
        let msaa_str = if msaa { "4x" } else { "OFF" };
        win.set_title(&format!(
            "Rust+Metal 3D (25 FPS) | {} | Espr:{} | Uomo[U/J]:{:.1}x Donna[I/K]:{:.1}x Cane[O/L]:{:.1}x | Coda[P]:{} MSAA[M]:{}{}",
            mode.name(),
            expr.name(),
            m_scale,
            f_scale,
            d_scale,
            pony_str,
            msaa_str,
            status
        ));
    };
    update_title(
        &window,
        anim_mode,
        expression,
        male_skel.scale,
        female_skel.scale,
        dog_skel.scale,
        render_opts,
        use_msaa,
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
                        depth_view_1x = create_depth_view(&device, config.width, config.height, 1);
                        depth_view_4x = create_depth_view(&device, config.width, config.height, 4);
                        msaa_color_view = create_msaa_color_view(
                            &device,
                            config.width,
                            config.height,
                            config.format,
                        );
                    }
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    match button {
                        MouseButton::Left => {
                            dragging_left = state == ElementState::Pressed;
                        }
                        MouseButton::Right => {
                            dragging_right = state == ElementState::Pressed;
                        }
                        _ => {}
                    }
                    if !dragging_left && !dragging_right {
                        last_cursor = None;
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if dragging_left || dragging_right {
                        if let Some((lx, ly)) = last_cursor {
                            let dx = (position.x - lx) as f32;
                            let dy = (position.y - ly) as f32;
                            if dragging_left {
                                // Tasto Sinistro: ruota la visuale della telecamera attorno ai personaggi
                                cam_yaw -= dx * 0.008;
                                cam_pitch = (cam_pitch + dy * 0.008).clamp(-1.2, 1.2);
                            }
                            if dragging_right {
                                // Tasto Destro: ruota la direzione di avanzamento dei personaggi sul terreno!
                                heading_yaw = (heading_yaw + dx * 0.008)
                                    .rem_euclid(std::f32::consts::TAU);
                            }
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
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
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
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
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
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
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
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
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
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::KeyU => {
                                    male_skel.adjust_scale(0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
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
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::KeyI => {
                                    female_skel.adjust_scale(0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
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
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::KeyO => {
                                    dog_skel.adjust_scale(0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::KeyL => {
                                    dog_skel.adjust_scale(-0.10);
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::Digit0 => {
                                    male_skel.scale = 1.0;
                                    female_skel.scale = 1.0;
                                    dog_skel.scale = 1.0;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::KeyP => {
                                    render_opts.show_ponytail = !render_opts.show_ponytail;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::KeyM => {
                                    use_msaa = !use_msaa;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
                                        paused,
                                    );
                                }
                                KeyCode::KeyG => {
                                    show_grid = !show_grid;
                                }
                                KeyCode::KeyH => {
                                    render_opts.show_head_meridians =
                                        !render_opts.show_head_meridians;
                                }
                                KeyCode::Space => {
                                    paused = !paused;
                                    update_title(
                                        &window,
                                        anim_mode,
                                        expression,
                                        male_skel.scale,
                                        female_skel.scale,
                                        dog_skel.scale,
                                        render_opts,
                                        use_msaa,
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
                                // Ruota direzione di avanzamento anche da tastiera con [Q] / [Z]
                                KeyCode::KeyQ => {
                                    heading_yaw =
                                        (heading_yaw - 0.10).rem_euclid(std::f32::consts::TAU);
                                }
                                KeyCode::KeyZ => {
                                    heading_yaw =
                                        (heading_yaw + 0.10).rem_euclid(std::f32::consts::TAU);
                                }
                                // [N]: Fissa/Azzera una nuova Origine delle coordinate nel punto attuale
                                KeyCode::KeyN => {
                                    origin_pos = world_pos;
                                }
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
                    let prep_start = Instant::now();

                    let dt = (prep_start - last_frame).as_secs_f32().min(0.1);
                    last_frame = prep_start;
                    if !paused {
                        anim_time += dt;
                        // Calcola lo spostamento sul terreno in base alla velocità dell'animazione e alla direzione `heading_yaw`
                        let speed_mps = anim_mode.ground_speed_mps() as f64;
                        let step_dist = speed_mps * (dt as f64);
                        world_pos.0 += (heading_yaw as f64).sin() * step_dist; // +X = Est, -X = Ovest
                        world_pos.1 += (heading_yaw as f64).cos() * step_dist; // +Z = Nord, -Z = Sud
                    }

                    // Imposta la direzione di marcia su tutti e tre i personaggi
                    male_skel.heading_yaw = heading_yaw;
                    female_skel.heading_yaw = heading_yaw;
                    dog_skel.heading_yaw = heading_yaw;

                    // 1. Aggiorna la cinematica 3D di tutti e tre gli scheletri (Uomo, Donna, Cane)
                    animate_skeleton(&mut male_skel, anim_mode, anim_time, 0.0);
                    animate_skeleton(&mut female_skel, anim_mode, anim_time, 0.85);
                    animate_skeleton(&mut dog_skel, anim_mode, anim_time, 0.42);

                    // 2. Popola sia le superfici piene sia i segmenti/snodi e la griglia scorrevole
                    instances.clear();
                    solid_vertices.clear();

                    if show_grid {
                        append_scrolling_ground_grid(world_pos, origin_pos, &mut instances);
                    }
                    male_skel.append_gpu_geometry(
                        expression,
                        render_opts,
                        &mut instances,
                        &mut solid_vertices,
                    );
                    female_skel.append_gpu_geometry(
                        expression,
                        render_opts,
                        &mut instances,
                        &mut solid_vertices,
                    );
                    dog_skel.append_gpu_geometry(
                        expression,
                        render_opts,
                        &mut instances,
                        &mut solid_vertices,
                    );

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

                    // Media mobile sugli ultimi 25 frame del tempo di preparazione
                    let avg_ms = if prep_times_ms.is_empty() {
                        0.0
                    } else {
                        prep_times_ms.iter().sum::<f64>() / prep_times_ms.len() as f64
                    };
                    let last_ms = prep_times_ms.back().copied().unwrap_or(0.0);

                    // 4. Costruisce il testo HUD con font monospace piccolo in basso a sinistra (2 righe):
                    //    - Riga superiore: Spostamento nelle 4 direzioni (N, S, E, W) rispetto all'Origine settabile [N] + Direzione in gradi
                    //    - Riga inferiore: 25 FPS + MSAA + Tempo medio di preparazione degli ultimi 25 frame
                    let dx = world_pos.0 - origin_pos.0; // +Est / -Ovest
                    let dz = world_pos.1 - origin_pos.1; // +Nord / -Sud
                    let north_m = dz.max(0.0);
                    let south_m = (-dz).max(0.0);
                    let east_m = dx.max(0.0);
                    let west_m = (-dx).max(0.0);
                    let heading_deg = heading_yaw.to_degrees().rem_euclid(360.0);

                    let nav_label = format!(
                        "POS DA ORIG[N] | N:{} S:{} E:{} W:{} | DIR:{:03.0} DEG",
                        format_dist_m_or_km(north_m),
                        format_dist_m_or_km(south_m),
                        format_dist_m_or_km(east_m),
                        format_dist_m_or_km(west_m),
                        heading_deg
                    );

                    let scale_factor = window.scale_factor() as f32;
                    // Font più grande e ben leggibile (da 1.35x a 2.25x!)
                    let pixel_size = (2.25 * scale_factor).round().max(2.0);
                    let msaa_hud = if use_msaa { "MSAA:4X" } else { "MSAA:OFF" };
                    let hud_label = format!(
                        "25 FPS | {} | PREP MEDIA(25): {:.3} MS (ULTIMO: {:.3} MS)",
                        msaa_hud, avg_ms, last_ms
                    );

                    hud_vertices.clear();
                    // Riga 1 (in basso a sinistra): statistiche FPS e tempo frame
                    append_hud_text_line(
                        &hud_label,
                        config.width as f32,
                        config.height as f32,
                        pixel_size,
                        16.0 * scale_factor,
                        16.0 * scale_factor,
                        [0.92, 0.93, 0.96, 1.0],
                        [0.0, 0.0, 0.0, 0.55],
                        &mut hud_vertices,
                    );
                    // Riga 2 (sopra la riga 1): spostamento nelle 4 direzioni N / S / E / W in M o KM
                    let line2_bottom = (16.0 * scale_factor) + (13.0 * pixel_size);
                    append_hud_text_line(
                        &nav_label,
                        config.width as f32,
                        config.height as f32,
                        pixel_size,
                        16.0 * scale_factor,
                        line2_bottom,
                        [0.92, 0.93, 0.96, 1.0],
                        [0.0, 0.0, 0.0, 0.55],
                        &mut hud_vertices,
                    );

                    // Bussola grafica 2D in basso a destra (al posto della freccia sul terreno)
                    append_hud_compass_bottom_right(
                        config.width as f32,
                        config.height as f32,
                        scale_factor,
                        heading_yaw,
                        cam_yaw,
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

                    // 5. Render pass su GPU Metal con Z-buffer attivo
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
                        let (color_view, resolve_target, active_depth_view) = if use_msaa {
                            (&msaa_color_view, Some(&view_tex), &depth_view_4x)
                        } else {
                            (&view_tex, None, &depth_view_1x)
                        };

                        let (solid_pipe, instanced_pipe, hud_pipe) = if use_msaa {
                            (&solid_pipeline_4x, &render_pipeline_4x, &hud_pipeline_4x)
                        } else {
                            (&solid_pipeline_1x, &render_pipeline_1x, &hud_pipeline_1x)
                        };

                        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("Stickman Render Pass"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: color_view,
                                resolve_target,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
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

                        // PASSO A: Disegna tutte le SUPERFICI PIENE 3D
                        if !solid_vertices.is_empty() {
                            rpass.set_pipeline(solid_pipe);
                            rpass.set_bind_group(0, &camera_bind_group, &[]);
                            rpass.set_vertex_buffer(0, solid_vertex_buffer.slice(..));
                            rpass.draw(0..solid_vertices.len() as u32, 0..1);
                        }

                        // PASSO B: Disegna i segmenti cilindrici e le sfere snodo
                        rpass.set_pipeline(instanced_pipe);
                        rpass.set_bind_group(0, &camera_bind_group, &[]);
                        rpass.set_vertex_buffer(0, vertex_buffer.slice(..));
                        rpass.set_vertex_buffer(1, instance_buffer.slice(..));
                        rpass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint16);
                        rpass.draw_indexed(0..num_indices, 0, 0..instances.len() as u32);

                        // PASSO C: Disegna overlay HUD monospace piccolo in basso a sinistra
                        if !hud_vertices.is_empty() {
                            rpass.set_pipeline(hud_pipe);
                            rpass.set_vertex_buffer(0, hud_vertex_buffer.slice(..));
                            rpass.draw(0..hud_vertices.len() as u32, 0..1);
                        }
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
            },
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
