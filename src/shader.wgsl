struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct VertexInput {
    @location(0) local_pos: vec3<f32>,
    @location(1) local_normal: vec3<f32>,
    // 0.0 = parte della mesh cilindro (osso), 1.0 = parte della mesh sfera (snodo sul punto start)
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

    if (vertex.part_kind > 0.5) {
        // SFERA SNODO (puntino nero sul giunto start_pos)
        if (joint_radius <= 0.00001) {
            var hidden: VertexOutput;
            hidden.clip_position = vec4<f32>(0.0, 0.0, -2.0, 1.0);
            hidden.world_normal = vec3<f32>(0.0, 1.0, 0.0);
            hidden.color = instance.color;
            return hidden;
        }
        world_pos = start_pos + vertex.local_pos * joint_radius;
        world_normal = normalize(vertex.local_normal);
    } else {
        // CILINDRO OSSO (orientato dinamicamente tra start_pos e end_pos)
        let delta = end_pos - start_pos;
        let len = length(delta);
        if (bone_thickness <= 0.00001 || len <= 0.00001) {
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

        // vertex.local_pos.y va da 0.0 (start) a 1.0 (end), x e z sono sul cerchio unitario
        let radial = (tangent * vertex.local_pos.x + bitangent * vertex.local_pos.z) * bone_thickness;
        world_pos = start_pos + dir * (vertex.local_pos.y * len) + radial;
        world_normal = normalize(tangent * vertex.local_normal.x + dir * vertex.local_normal.y + bitangent * vertex.local_normal.z);
    }

    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_normal = world_normal;
    out.color = instance.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Illuminazione morbida stile inchiostro / china su carta chiara
    let light_dir = normalize(vec3<f32>(0.45, 0.85, 0.65));
    let ndotl = max(dot(normalize(in.world_normal), light_dir), 0.0);
    let shade = 0.78 + 0.22 * ndotl;
    return vec4<f32>(in.color.rgb * shade, in.color.a);
}
