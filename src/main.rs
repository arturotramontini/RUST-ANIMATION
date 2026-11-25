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
    /// uv.x < 0.0 => colore pieno solido; uv.x >= 0.0 => campionamento texture del Font Atlas "Courier New"
    uv: [f32; 2],
    color: [f32; 4],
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

/// Font Atlas GPU per "Courier New" (caricato dal font TrueType di macOS)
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
        // Carica Courier New Regular (normale, non grassetto) direttamente da macOS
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

        // Rasterizziamo i glifi ASCII a 48px dentro una texture 512x512 R8Unorm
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

            // Coordinate UV nell'atlas (in texture space top-left 0..1)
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

    /// Disegna una stringa usando il Font Atlas di Courier New con un rettangolo di sfondo opzionale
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

        // Rettangolo di sfondo solido (uv = [-1, -1])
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
                HudVertex { pos_ndc: p00, uv: solid_uv, color: bg },
                HudVertex { pos_ndc: p10, uv: solid_uv, color: bg },
                HudVertex { pos_ndc: p11, uv: solid_uv, color: bg },
                HudVertex { pos_ndc: p00, uv: solid_uv, color: bg },
                HudVertex { pos_ndc: p11, uv: solid_uv, color: bg },
                HudVertex { pos_ndc: p01, uv: solid_uv, color: bg },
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

                // Nella bitmap di fontdue la riga 0 (v_min) è in ALTO (gy1),
                // mentre la riga height-1 (v_max) è in BASSO (gy0)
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

    /// Disegna una stringa centrata orizzontalmente e verticalmente sul punto `(center_x_px, center_y_px)`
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

/// Formatta una distanza con UN SOLO DECIMALE in metri (`m`) o chilometri (`km` oltre 1000 m)
fn format_dist_1dec(meters: f64) -> String {
    if meters >= 1000.0 {
        format!("{:.1}km", meters / 1000.0)
    } else {
        format!("{:.1}m", meters)
    }
}

/// Costruisce la bussola grafica 2D in basso a destra con le 4 distanze dall'Origine
/// scritte direttamente INTORNO alla bussola nelle 4 direzioni (Nord sopra, Sud sotto, Est a destra, Ovest a sinistra)
/// usando il Font Atlas di "Courier New" con 1 solo decimale!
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
    let push_tri =
        |verts: &mut Vec<HudVertex>, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), col: [f32; 4]| {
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

    // Lasciamo margine sufficiente a destra e in basso per ospitare le etichette Est (a destra) e Sud (sotto)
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

    // 1. Disco di sfondo circolare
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

    // 2. Tacche graduate ogni 30 gradi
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

    // 3. Lettere cardinali N, E, S, W dentro il quadrante con Courier New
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

    // 4. Indicatore azzurro dell'angolo visuale della telecamera (`cam_yaw`)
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

    // 5. Ago della bussola (direzione di marcia `heading_yaw`)
    let (hx, hy) = dir_to_2d(heading_yaw);
    let (px, py) = (-hy, hx);
    let tip_fwd = (cx + hx * (radius * 0.70), cy + hy * (radius * 0.70));
    let tip_back = (cx - hx * (radius * 0.42), cy - hy * (radius * 0.42));
    let wing_w = 6.8 * scale_factor;
    let wing_l = (cx + px * wing_w, cy + py * wing_w);
    let wing_r = (cx - px * wing_w, cy - py * wing_w);

    push_tri(out, tip_fwd, wing_l, wing_r, needle_fwd_col);
    push_tri(out, tip_back, wing_r, wing_l, needle_back_col);

    // Pernetto centrale dorato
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

    // 6. Scritte degli spostamenti dall'Origine INTORNO alla bussola nelle 4 direzioni (1 solo decimale!)
    let dist_font_px = 18.5 * scale_factor;
    let active_col = [0.94, 0.95, 0.98, 1.0];
    let zero_col = [0.64, 0.67, 0.73, 0.88];
    let pill_bg = Some([0.0, 0.0, 0.0, 0.58]);

    // NORD (Sopra la bussola)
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

    // SUD (Sotto la bussola)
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

    // EST (A destra della bussola)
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

    // OVEST (A sinistra della bussola)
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

/// Aggiunge la griglia del terreno a Y = 0 che SCORRE sotto i piedi dei personaggi
/// e (sempre, anche quando `show_grid` è false) l'indicatore/paletto giallo dell'Origine fissata!
fn append_scrolling_ground_grid(
    world_pos: (f64, f64),
    origin_pos: (f64, f64),
    show_grid: bool,
    out: &mut Vec<GpuSegmentInstance>,
) {
    // Linee di suddivisione più scure e discrete
    let grid_minor_color = [0.16, 0.17, 0.21, 1.0]; // Suddivisioni da 25 cm molto più scure
    let grid_major_color = [0.28, 0.30, 0.36, 1.0]; // Linee ogni 1.0 metro
    let axis_ew_color = [0.62, 0.30, 0.30, 1.0];    // Asse Est-Ovest passante per l'Origine
    let axis_ns_color = [0.30, 0.48, 0.65, 1.0];    // Asse Nord-Sud passante per l'Origine
    let origin_beacon_color = [0.95, 0.78, 0.32, 1.0];

    // Porzione di terreno 5 volte più grande (da half=7 a half=35 celle per lato -> 17.5m x 17.5m!)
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

        // NOTA: passiamo `thick` negativo per le linee della griglia!
        // Nello shader `vs_main`, un valore negativo indica "spessore costante in screen-space (pixel)",
        // così anche facendo zoom ravvicinatissimo le linee della griglia restano sempre sottilissime (~1px)!
        for i in -half..=half {
            // Linee parallele a X (variano lungo Z)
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

            // Linee parallele a Z (variano lungo X)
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

    // L'indicatore dell'Origine rimane SEMPRE visibile anche quando la griglia è spenta!
    let rel_origin_x = (origin_pos.0 - world_pos.0) as f32;
    let rel_origin_z = (origin_pos.1 - world_pos.1) as f32;
    if rel_origin_x.abs() <= extent * 2.0 && rel_origin_z.abs() <= extent * 2.0 {
        // Piccola croce di base a terra sull'origine + paletto verticale con sfera in cima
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
    println!("   [Mouse Tasto Centrale (Rotella premuta) Drag] PAN: trasla il centro del terreno nella finestra");
    println!("   [N] Fissa/Azzera Nuova Origine delle coordinate nel punto attuale");
    println!("   [R] Resetta inquadratura e Pan della telecamera");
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

    // Costruisce il Font Atlas di Courier New e lo carica in una texture R8Unorm sulla GPU Metal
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

    let max_instances = 4096usize;
    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuSegmentInstance Buffer"),
        size: (max_instances * std::mem::size_of::<GpuSegmentInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let max_solid_vertices = 16_384usize;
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
        bind_group_layouts: &[&hud_bind_group_layout],
        push_constant_ranges: &[],
    });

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

        (solid_pipe, instanced_pipe, hud_pipe)
    };

    let (solid_pipeline_1x, render_pipeline_1x, hud_pipeline_1x) = create_pipelines_for_samples(1);
    let (solid_pipeline_4x, render_pipeline_4x, hud_pipeline_4x) = create_pipelines_for_samples(4);

    // Creiamo i tre personaggi nella scena 3D
    let mut male_skel = Skeleton::new_male(Vec3::new(-0.42, 0.0, -0.05));
    let mut female_skel = Skeleton::new_female(Vec3::new(0.42, 0.0, -0.05));
    let mut dog_skel = Skeleton::new_dog(Vec3::new(0.0, 0.0, 0.22));

    let mut anim_mode = AnimMode::Walk;
    let mut expression = Expression::Calm;
    let mut show_grid = true;
    let mut use_msaa = true;
    let mut render_opts = RenderOptions {
        show_head_meridians: false,
        show_ponytail: true,
    };
    let mut paused = false;

    // Stato telecamera orbitale 3D (Tasto Sinistro = Orbita, Tasto Centrale/Rotella premuta = Pan)
    let mut cam_yaw: f32 = 0.28;
    let mut cam_pitch: f32 = 0.34;
    let mut cam_dist: f32 = 8.50;
    let default_cam_target = Vec3::new(0.0, 0.52, 0.0);
    let mut cam_target = default_cam_target;

    // Stato navigazione sul terreno e direzione di avanzamento (Tasto Destro del mouse)
    let mut heading_yaw: f32 = 0.0;
    let mut world_pos: (f64, f64) = (0.0, 0.0);
    let mut origin_pos: (f64, f64) = (0.0, 0.0);

    let mut dragging_left = false;
    let mut dragging_right = false;
    let mut dragging_middle = false;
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
                        MouseButton::Middle => {
                            dragging_middle = state == ElementState::Pressed;
                        }
                        _ => {}
                    }
                    if !dragging_left && !dragging_right && !dragging_middle {
                        last_cursor = None;
                    }
                }
                WindowEvent::CursorMoved { position, .. } => {
                    if dragging_left || dragging_right || dragging_middle {
                        if let Some((lx, ly)) = last_cursor {
                            let dx = (position.x - lx) as f32;
                            let dy = (position.y - ly) as f32;
                            if dragging_left {
                                cam_yaw -= dx * 0.008;
                                cam_pitch = (cam_pitch + dy * 0.008).clamp(-1.2, 1.2);
                            }
                            if dragging_right {
                                heading_yaw = (heading_yaw + dx * 0.008)
                                    .rem_euclid(std::f32::consts::TAU);
                            }
                            if dragging_middle {
                                // PAN (Tasto Centrale / Rotella premuta):
                                // Trasla `cam_target` nel piano parallelo allo schermo (vettori Right e Up della telecamera),
                                // scalando la sensibilità in proporzione alla distanza (`cam_dist`) così la scena segue il cursore!
                                let forward = -Vec3::new(
                                    cam_pitch.cos() * cam_yaw.sin(),
                                    cam_pitch.sin(),
                                    cam_pitch.cos() * cam_yaw.cos(),
                                )
                                .normalize_or_zero();
                                let right = forward.cross(Vec3::Y).normalize_or_zero();
                                let up = right.cross(forward).normalize_or_zero();

                                let pan_speed = cam_dist * 0.0014;
                                cam_target += (-right * dx + up * dy) * pan_speed;
                            }
                        }
                        last_cursor = Some((position.x, position.y));
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let scroll = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y * 0.35,
                        MouseScrollDelta::PixelDelta(pos) => pos.y as f32 * 0.008,
                    };
                    cam_dist = (cam_dist - scroll).clamp(0.7, 25.0);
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
                                KeyCode::KeyW => cam_dist = (cam_dist - 0.30).clamp(0.7, 25.0),
                                KeyCode::KeyS => cam_dist = (cam_dist + 0.30).clamp(0.7, 25.0),
                                KeyCode::KeyQ => {
                                    heading_yaw =
                                        (heading_yaw - 0.10).rem_euclid(std::f32::consts::TAU);
                                }
                                KeyCode::KeyZ => {
                                    heading_yaw =
                                        (heading_yaw + 0.10).rem_euclid(std::f32::consts::TAU);
                                }
                                KeyCode::KeyN => {
                                    origin_pos = world_pos;
                                }
                                KeyCode::KeyR => {
                                    cam_yaw = 0.28;
                                    cam_pitch = 0.34;
                                    cam_dist = 8.50;
                                    cam_target = default_cam_target;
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
                        let speed_mps = anim_mode.ground_speed_mps() as f64;
                        let step_dist = speed_mps * (dt as f64);
                        world_pos.0 += (heading_yaw as f64).sin() * step_dist; // +X = Est, -X = Ovest
                        world_pos.1 += (heading_yaw as f64).cos() * step_dist; // +Z = Nord, -Z = Sud
                    }

                    male_skel.heading_yaw = heading_yaw;
                    female_skel.heading_yaw = heading_yaw;
                    dog_skel.heading_yaw = heading_yaw;

                    // 1. Aggiorna la cinematica 3D di tutti e tre gli scheletri (Uomo, Donna, Cane)
                    animate_skeleton(&mut male_skel, anim_mode, anim_time, 0.0);
                    animate_skeleton(&mut female_skel, anim_mode, anim_time, 0.85);
                    animate_skeleton(&mut dog_skel, anim_mode, anim_time, 0.42);

                    // 2. Popola sia le superfici piene sia i segmenti/snodi, la griglia scorrevole 5x e l'indicatore d'origine (sempre visibile)
                    instances.clear();
                    solid_vertices.clear();

                    append_scrolling_ground_grid(world_pos, origin_pos, show_grid, &mut instances);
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
                    let proj = Mat4::perspective_rh(42.0_f32.to_radians(), aspect, 0.05, 80.0);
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

                    // 4. Costruisce l'HUD con il Font Atlas "Courier New":
                    //    - In basso a sinistra: 1 sola riga per 25 FPS + MSAA + Tempo medio (25)
                    //    - In basso a destra: Bussola grafica con le 4 distanze (1 solo decimale!) disposte a N, S, E, W intorno alla ghiera
                    let dx = world_pos.0 - origin_pos.0; // +Est / -Ovest
                    let dz = world_pos.1 - origin_pos.1; // +Nord / -Sud
                    let north_m = dz.max(0.0);
                    let south_m = (-dz).max(0.0);
                    let east_m = dx.max(0.0);
                    let west_m = (-dx).max(0.0);

                    let scale_factor = window.scale_factor() as f32;
                    let hud_font_px = 19.0 * scale_factor;
                    let msaa_hud = if use_msaa { "MSAA:4x" } else { "MSAA:OFF" };
                    let hud_label = format!(
                        "25 FPS | {} | Prep Media(25): {:.3} ms (Ultimo: {:.3} ms)",
                        msaa_hud, avg_ms, last_ms
                    );

                    hud_vertices.clear();
                    courier_atlas.append_text(
                        &hud_label,
                        config.width as f32,
                        config.height as f32,
                        16.0 * scale_factor,
                        16.0 * scale_factor,
                        hud_font_px,
                        [0.92, 0.93, 0.96, 1.0],
                        Some([0.0, 0.0, 0.0, 0.58]),
                        &mut hud_vertices,
                    );

                    // Bussola in basso a destra con le 4 distanze (1 decimale) scritte intorno a N, S, E, W
                    append_hud_compass_with_distances(
                        &courier_atlas,
                        config.width as f32,
                        config.height as f32,
                        scale_factor,
                        heading_yaw,
                        cam_yaw,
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

                        // PASSO C: Disegna overlay HUD (Font Atlas Courier New + Bussola con distanze)
                        if !hud_vertices.is_empty() {
                            rpass.set_pipeline(hud_pipe);
                            rpass.set_bind_group(0, &hud_bind_group, &[]);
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
