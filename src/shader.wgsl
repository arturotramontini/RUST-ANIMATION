struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    ref_xz: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct VertexInput {
    @location(0) local_pos: vec3<f32>,
    @location(1) local_normal: vec3<f32>,
    // 0.0 = parte della mesh cilindro (osso), 1.0 = parte della mesh sfera (snodo o sfera piena)
    @location(2) part_kind: f32,
};

struct InstanceInput {
    @location(3) start_and_radius: vec4<f32>,
    @location(4) end_and_thickness: vec4<f32>,
    @location(5) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(vertex: VertexInput, instance: InstanceInput) -> VertexOutput {
    let start_pos = instance.start_and_radius.xyz;
    let joint_radius = instance.start_and_radius.w;
    let end_pos = instance.end_and_thickness.xyz;
    let bone_thickness = instance.end_and_thickness.w;

    var world_pos = vec3<f32>(0.0, 0.0, 0.0);
    var world_normal = vec3<f32>(0.0, 1.0, 0.0);
    var out_color = instance.color;

    if (vertex.part_kind > 0.5) {
        // SFERA PIENA (snodo o sfera mesh della testa sul punto start_pos)
        if (joint_radius <= 0.00001) {
            var hidden: VertexOutput;
            hidden.clip_position = vec4<f32>(0.0, 0.0, -2.0, 1.0);
            hidden.world_normal = vec3<f32>(0.0, 1.0, 0.0);
            hidden.color = instance.color;
            return hidden;
        }
        let cam_dist = distance(camera.camera_pos.xyz, start_pos);
        let min_r = cam_dist * 0.00095;
        let eff_r = max(joint_radius, min_r);
        world_pos = start_pos + vertex.local_pos * eff_r;
        world_normal = normalize(vertex.local_normal);
    } else {
        // CILINDRO OSSO / LINEA GRIGLIA (orientato dinamicamente tra start_pos e end_pos)
        let delta = end_pos - start_pos;
        let len = length(delta);
        if (abs(bone_thickness) <= 0.00001 || len <= 0.00001) {
            var hidden: VertexOutput;
            hidden.clip_position = vec4<f32>(0.0, 0.0, -2.0, 1.0);
            hidden.world_normal = vec3<f32>(0.0, 1.0, 0.0);
            hidden.color = instance.color;
            return hidden;
        }

        // Costruisce una base ortonormale con Y lungo il segmento (start -> end)
        let dir = delta / len;
        var up_ref = vec3<f32>(0.0, 0.0, 1.0);
        if (abs(dir.z) > 0.92) {
            up_ref = vec3<f32>(1.0, 0.0, 0.0);
        }
        let tangent = normalize(cross(up_ref, dir));
        let bitangent = cross(dir, tangent);

        // Posizione lungo l'asse del cilindro per questo vertice (y va da 0.0 a 1.0)
        let spine_pos = start_pos + dir * (vertex.local_pos.y * len);
        let cam_dist = distance(camera.camera_pos.xyz, spine_pos);

        var effective_thickness = 0.0;
        if (bone_thickness < 0.0) {
            // SPESSORE COSTANTE SULLO SCHERMO (usato per la griglia):
            // `abs(bone_thickness)` è un fattore angolare in screen-space: moltiplicandolo per `cam_dist`
            // la linea mantiene SEMPRE ~1 pixel di spessore sia da lontanissimo (niente tratteggio)
            // sia con zoom ravvicinatissimo (non si ingrossa mai come un tubo)!
            effective_thickness = cam_dist * abs(bone_thickness);
            // Leggera attenuazione morbida solo a grande distanza (> 10m)
            let dist_fade = clamp(14.0 / max(cam_dist, 1.0), 0.35, 1.0);
            out_color = vec4<f32>(instance.color.rgb * dist_fade, instance.color.a);
        } else {
            // SPESSORE MONDO CON LIMITE MINIMO E MASSIMO SULLO SCHERMO (usato per i tratti dei personaggi):
            // - da lontano: non scende mai sotto `min_thickness` (~0.9 px) per evitare il tratteggio
            // - con zoom molto ravvicinato: limitiamo l'ingrossamento con `max_screen_thickness`
            //   così il tratto resta sempre molto fine e filiforme anche da vicino!
            let min_thickness = cam_dist * 0.00075;
            let max_screen_thickness = cam_dist * 0.00145;
            effective_thickness = clamp(bone_thickness, min_thickness, max(min_thickness, max_screen_thickness));
            let coverage = clamp(bone_thickness / max(effective_thickness, 0.00001), 0.35, 1.0);
            out_color = vec4<f32>(instance.color.rgb * coverage, instance.color.a * coverage);
        }

        let radial = (tangent * vertex.local_pos.x + bitangent * vertex.local_pos.z) * effective_thickness;
        world_pos = spine_pos + radial;
        world_normal = normalize(tangent * vertex.local_normal.x + dir * vertex.local_normal.y + bitangent * vertex.local_normal.z);
    }

    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_normal = world_normal;
    out.color = out_color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Illuminazione 3D direzionale morbida per dare volume alla sfera della testa e alle superfici piene
    let light_dir = normalize(vec3<f32>(0.45, 0.85, 0.65));
    let n = normalize(in.world_normal);
    let ndotl = abs(dot(n, light_dir));
    let shade = 0.72 + 0.28 * ndotl;
    return vec4<f32>(in.color.rgb * shade, in.color.a);
}

// ============================================================================
// SUPERFICI PIENE 3D (Sfera testa, cappello, fiocco, sciarpa, colletto, gonna)
// Con Z-buffer attivo per nascondere automaticamente qualsiasi elemento sul retro
// ============================================================================
struct SolidVertexInput {
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct SolidVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_solid(in: SolidVertexInput) -> SolidVertexOutput {
    var out: SolidVertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.world_pos, 1.0);
    out.world_normal = in.world_normal;
    out.color = in.color;
    out.world_pos = vec3<f32>(
        in.world_pos.x + camera.ref_xz.x,
        in.world_pos.y,
        in.world_pos.z + camera.ref_xz.y,
    );
    return out;
}

@fragment
fn fs_solid(in: SolidVertexOutput) -> @location(0) vec4<f32> {
    let light_dir = normalize(vec3<f32>(0.40, 0.80, 0.70));
    let n = normalize(in.world_normal);
    let ndotl = max(dot(n, light_dir), 0.0);
    let shade = 0.62 + 0.38 * ndotl;
    var base_rgb = in.color.rgb;
    if (in.color.a < 0.0) {
        let wx = in.world_pos.x;
        let wz = in.world_pos.z;
        let u = select(wz, wx, abs(n.z) > 0.5 || abs(n.y) > 0.5) * 0.55;
        let v_raw = select(2.45 - in.world_pos.y, wz, abs(n.y) > 0.5) * 0.55;
        let v_base = select(0.0, 0.5, in.color.a < -1.5);
        let v = fract(v_raw) * 0.5 + v_base;
        base_rgb = textureSample(grass_tex, grass_sampler, vec2<f32>(u, v)).rgb;
    }
    return vec4<f32>(base_rgb * shade, 1.0);
}

struct LineVertexInput {
    @location(0) world_pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(in: LineVertexInput) -> LineVertexOutput {
    var out: LineVertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.world_pos, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_line(in: LineVertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}

// ============================================================================
// TERRENO 3D CON TEXTURE D'ERBA PER OGNI PIASTRELLA DA 0.25m x 0.25m
// ============================================================================
@group(1) @binding(0)
var grass_tex: texture_2d<f32>;
@group(1) @binding(1)
var grass_sampler: sampler;

struct GroundVertexInput {
    @location(0) local_pos: vec3<f32>,
    // Coordinate reali sul piano del mondo in unità di piastrelle (1.0 unità UV = 1 piastrella da 0.25 m)
    @location(1) tile_uv: vec2<f32>,
};

struct GroundVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) tile_uv: vec2<f32>,
    @location(1) world_pos: vec3<f32>,
};

@vertex
fn vs_ground(in: GroundVertexInput) -> GroundVertexOutput {
    var out: GroundVertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.local_pos, 1.0);
    out.tile_uv = in.tile_uv;
    out.world_pos = in.local_pos;
    return out;
}

@fragment
fn fs_ground(in: GroundVertexOutput) -> @location(0) vec4<f32> {
    // Indice intero della singola piastrella da 0.25m nel mondo (per variare leggermente tonalità/rotazione tra piastrelle!)
    let cell = floor(in.tile_uv);
    let local_uv = fract(in.tile_uv);

    // Hash deterministico leggero basato sulle coordinate intere della piastrella (cell.x, cell.y)
    let h = fract(sin(dot(cell, vec2<f32>(12.9898, 78.233))) * 43758.5453);

    // Campioniamo la texture d'erba tileable
    let tex_color = textureSample(grass_tex, grass_sampler, in.tile_uv);

    // Piccola variazione naturale di luminosità tra una piastrella da 0.25m e l'altra (+/- 6%)
    let tile_shade = 0.94 + 0.12 * h;

    // Nessuna sfumatura forzata a distanza fissa: il tappeto erboso è centrato sull'Origine
    // e si estende dinamicamente a tutta la dimensione visibile della finestra GPU!
    return vec4<f32>(tex_color.rgb * tile_shade, tex_color.a);
}

// ============================================================================
// OVERLAY 2D HUD + FONT ATLAS "COURIER NEW"
// uv.x < 0.0 -> geometria solida 2D (rettangoli di sfondo, ghiera bussola, ago)
// uv.x >= 0.0 -> campionamento texture Alpha dal Font Atlas di Courier New
// ============================================================================
@group(0) @binding(0)
var hud_font_tex: texture_2d<f32>;
@group(0) @binding(1)
var hud_font_sampler: sampler;

struct HudVertexInput {
    @location(0) pos_ndc: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct HudVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_hud(in: HudVertexInput) -> HudVertexOutput {
    var out: HudVertexOutput;
    out.clip_position = vec4<f32>(in.pos_ndc, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_hud(in: HudVertexOutput) -> @location(0) vec4<f32> {
    if (in.uv.x < 0.0) {
        return in.color;
    }
    let coverage = textureSample(hud_font_tex, hud_font_sampler, in.uv).r;
    return vec4<f32>(in.color.rgb, in.color.a * coverage);
}
