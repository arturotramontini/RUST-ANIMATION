use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};

/// Indici fissi dei 21 nodi dello scheletro (20 base + 1 coda di cavallo femminile)
pub mod joint_idx {
    pub const PELVIS: usize = 0;
    pub const SHOULDER_CENTER: usize = 1;
    pub const NECK: usize = 2;
    pub const HEAD_CENTER: usize = 3;

    pub const SHOULDER_L: usize = 4;
    pub const ELBOW_L: usize = 5;
    pub const WRIST_L: usize = 6;
    pub const HAND_L: usize = 7;

    pub const SHOULDER_R: usize = 8;
    pub const ELBOW_R: usize = 9;
    pub const WRIST_R: usize = 10;
    pub const HAND_R: usize = 11;

    pub const HIP_L: usize = 12;
    pub const KNEE_L: usize = 13;
    pub const ANKLE_L: usize = 14;
    pub const FOOT_L: usize = 15;

    pub const HIP_R: usize = 16;
    pub const KNEE_R: usize = 17;
    pub const ANKLE_R: usize = 18;
    pub const FOOT_R: usize = 19;

    pub const PONYTAIL: usize = 20;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterKind {
    Male,
    Female,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expression {
    Calm,
    Angry,
    Surprised,
    Smirk,
}

impl Expression {
    pub fn name(self) -> &'static str {
        match self {
            Expression::Calm => "Calmo (con Pipa)",
            Expression::Angry => "Arrabbiato",
            Expression::Surprised => "Stupito / Spaventato",
            Expression::Smirk => "Sorriso Sornione",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Expression::Calm => Expression::Angry,
            Expression::Angry => Expression::Surprised,
            Expression::Surprised => Expression::Smirk,
            Expression::Smirk => Expression::Calm,
        }
    }
}

/// Vincoli angolari in radianti per evitare piegamenti innaturali
#[derive(Clone, Copy, Debug)]
pub struct AngleLimits {
    pub min: Vec3, // Limiti minimi (Pitch X, Yaw Y, Roll Z)
    pub max: Vec3, // Limiti massimi (Pitch X, Yaw Y, Roll Z)
}

impl AngleLimits {
    pub const FIXED: Self = Self {
        min: Vec3::ZERO,
        max: Vec3::ZERO,
    };

    pub const FREE: Self = Self {
        min: Vec3::splat(-std::f32::consts::PI),
        max: Vec3::splat(std::f32::consts::PI),
    };

    pub fn new_deg(min_deg: (f32, f32, f32), max_deg: (f32, f32, f32)) -> Self {
        Self {
            min: Vec3::new(
                min_deg.0.to_radians(),
                min_deg.1.to_radians(),
                min_deg.2.to_radians(),
            ),
            max: Vec3::new(
                max_deg.0.to_radians(),
                max_deg.1.to_radians(),
                max_deg.2.to_radians(),
            ),
        }
    }

    pub fn clamp_euler(&self, euler_xyz: Vec3) -> Vec3 {
        euler_xyz.clamp(self.min, self.max)
    }
}

/// Singolo nodo dello scheletro (CPU-side per il calcolo cinematico)
#[derive(Clone, Debug)]
pub struct Joint {
    #[allow(dead_code)]
    pub name: &'static str,
    pub parent: Option<usize>,
    /// Distanza fissa dal padre nella posa di riposo (lunghezza/direzione osso)
    pub rest_offset: Vec3,
    /// Rotazione attuale applicata al nodo (quello che cambieremo nelle animazioni)
    pub local_rotation: Quat,
    /// Limiti di movimento dell'articolazione
    pub limits: AngleLimits,
    /// Matrice calcolata nello spazio del mondo (aggiornata ad ogni frame)
    pub world_matrix: Mat4,
    /// Raggio della sfera-snodo (puntino nero) disegnata su questo nodo
    pub joint_radius: f32,
    /// Spessore del segmento (cilindro) che collega il padre a questo nodo
    pub bone_thickness: f32,
}

/// Struttura allineata a 16 byte pronta per essere copiata in un MTLBuffer / wgpu::Buffer
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GpuSegmentInstance {
    /// Punto di partenza del segmento (xyz) + raggio sfera giunto di partenza (w)
    pub start_and_radius: [f32; 4],
    /// Punto di arrivo del segmento (xyz) + spessore cilindro osso (w)
    pub end_and_thickness: [f32; 4],
    /// Colore RGBA del tratto/segmento
    pub color: [f32; 4],
}

pub struct Skeleton {
    pub kind: CharacterKind,
    pub joints: Vec<Joint>,
    /// Offset di posizione nel mondo (per affiancare più personaggi nella scena)
    pub root_translation: Vec3,
    /// Fattore di scala del personaggio rispetto all'ambiente (1.0 = dimensione standard)
    pub scale: f32,
}

impl Skeleton {
    /// Costruisce il personaggio Maschile secondo la tabella esatta della discussione Gemini
    pub fn new_male(root_translation: Vec3) -> Self {
        Self::build(CharacterKind::Male, root_translation)
    }

    /// Costruisce il personaggio Femminile secondo la tabella esatta della discussione Gemini
    pub fn new_female(root_translation: Vec3) -> Self {
        Self::build(CharacterKind::Female, root_translation)
    }

    fn build(kind: CharacterKind, root_translation: Vec3) -> Self {
        let is_male = kind == CharacterKind::Male;

        let pelvis_y = if is_male { 0.48 } else { 0.46 };
        let spine_y = if is_male { 0.26 } else { 0.24 };
        let neck_y = 0.05;
        let head_y = 0.11;

        let shoulder_x = if is_male { 0.11 } else { 0.08 };
        let upper_arm_y = if is_male { -0.16 } else { -0.15 };
        let forearm_y = if is_male { -0.15 } else { -0.14 };
        let hand_y = if is_male { -0.05 } else { -0.04 };

        let hip_x = if is_male { 0.07 } else { 0.08 };
        let thigh_y = if is_male { -0.22 } else { -0.21 };
        let shin_y = if is_male { -0.22 } else { -0.21 };
        let foot_y = -0.04;
        let foot_z = if is_male { 0.07 } else { 0.06 };

        let bone_t = 0.0065;
        let joint_r = 0.015;

        let mut joints = vec![
            // 0: Pelvis (Root)
            Joint {
                name: "Pelvis",
                parent: None,
                rest_offset: Vec3::new(0.0, pelvis_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FREE,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 1.1,
                bone_thickness: 0.0,
            },
            // 1: ShoulderCenter
            Joint {
                name: "ShoulderCenter",
                parent: Some(joint_idx::PELVIS),
                rest_offset: Vec3::new(0.0, spine_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-35.0, -45.0, -25.0), (45.0, 45.0, 25.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t * 1.15,
            },
            // 2: Neck
            Joint {
                name: "Neck",
                parent: Some(joint_idx::SHOULDER_CENTER),
                rest_offset: Vec3::new(0.0, neck_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-35.0, -60.0, -30.0), (35.0, 60.0, 30.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.8,
                bone_thickness: bone_t,
            },
            // 3: HeadCenter
            Joint {
                name: "HeadCenter",
                parent: Some(joint_idx::NECK),
                rest_offset: Vec3::new(0.0, head_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: 0.0, // La testa viene disegnata come anello/sfera sferoide di raggio 0.11
                bone_thickness: 0.0,
            },
            // 4: Shoulder_L
            Joint {
                name: "Shoulder_L",
                parent: Some(joint_idx::SHOULDER_CENTER),
                rest_offset: Vec3::new(shoulder_x, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-140.0, -90.0, -90.0), (140.0, 90.0, 160.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 1.15,
                bone_thickness: bone_t * 1.1,
            },
            // 5: Elbow_L
            Joint {
                name: "Elbow_L",
                parent: Some(joint_idx::SHOULDER_L),
                rest_offset: Vec3::new(0.0, upper_arm_y, 0.0),
                local_rotation: Quat::IDENTITY,
                // Cerniera gomito: solo flessione in avanti (asse X negativo)
                limits: AngleLimits::new_deg((-145.0, 0.0, 0.0), (0.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            // 6: Wrist_L
            Joint {
                name: "Wrist_L",
                parent: Some(joint_idx::ELBOW_L),
                rest_offset: Vec3::new(0.0, forearm_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-45.0, -30.0, -45.0), (45.0, 30.0, 45.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.85,
                bone_thickness: bone_t * 0.9,
            },
            // 7: Hand_L
            Joint {
                name: "Hand_L",
                parent: Some(joint_idx::WRIST_L),
                rest_offset: Vec3::new(0.0, hand_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.85,
            },
            // 8: Shoulder_R
            Joint {
                name: "Shoulder_R",
                parent: Some(joint_idx::SHOULDER_CENTER),
                rest_offset: Vec3::new(-shoulder_x, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-140.0, -90.0, -160.0), (140.0, 90.0, 90.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 1.15,
                bone_thickness: bone_t * 1.1,
            },
            // 9: Elbow_R
            Joint {
                name: "Elbow_R",
                parent: Some(joint_idx::SHOULDER_R),
                rest_offset: Vec3::new(0.0, upper_arm_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-145.0, 0.0, 0.0), (0.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            // 10: Wrist_R
            Joint {
                name: "Wrist_R",
                parent: Some(joint_idx::ELBOW_R),
                rest_offset: Vec3::new(0.0, forearm_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-45.0, -30.0, -45.0), (45.0, 30.0, 45.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.85,
                bone_thickness: bone_t * 0.9,
            },
            // 11: Hand_R
            Joint {
                name: "Hand_R",
                parent: Some(joint_idx::WRIST_R),
                rest_offset: Vec3::new(0.0, hand_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.85,
            },
            // 12: Hip_L
            Joint {
                name: "Hip_L",
                parent: Some(joint_idx::PELVIS),
                rest_offset: Vec3::new(hip_x, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-110.0, -45.0, -45.0), (70.0, 45.0, 60.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 1.15,
                bone_thickness: bone_t * 1.1,
            },
            // 13: Knee_L
            Joint {
                name: "Knee_L",
                parent: Some(joint_idx::HIP_L),
                rest_offset: Vec3::new(0.0, thigh_y, 0.0),
                local_rotation: Quat::IDENTITY,
                // Cerniera ginocchio: solo flessione indietro (asse X positivo)
                limits: AngleLimits::new_deg((0.0, 0.0, 0.0), (145.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            // 14: Ankle_L
            Joint {
                name: "Ankle_L",
                parent: Some(joint_idx::KNEE_L),
                rest_offset: Vec3::new(0.0, shin_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-45.0, 0.0, 0.0), (45.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.9,
                bone_thickness: bone_t * 0.95,
            },
            // 15: Foot_L
            Joint {
                name: "Foot_L",
                parent: Some(joint_idx::ANKLE_L),
                rest_offset: Vec3::new(0.0, foot_y, foot_z),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.9,
            },
            // 16: Hip_R
            Joint {
                name: "Hip_R",
                parent: Some(joint_idx::PELVIS),
                rest_offset: Vec3::new(-hip_x, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-110.0, -45.0, -60.0), (70.0, 45.0, 45.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 1.15,
                bone_thickness: bone_t * 1.1,
            },
            // 17: Knee_R
            Joint {
                name: "Knee_R",
                parent: Some(joint_idx::HIP_R),
                rest_offset: Vec3::new(0.0, thigh_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((0.0, 0.0, 0.0), (145.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            // 18: Ankle_R
            Joint {
                name: "Ankle_R",
                parent: Some(joint_idx::KNEE_R),
                rest_offset: Vec3::new(0.0, shin_y, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-45.0, 0.0, 0.0), (45.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.9,
                bone_thickness: bone_t * 0.95,
            },
            // 19: Foot_R
            Joint {
                name: "Foot_R",
                parent: Some(joint_idx::ANKLE_R),
                rest_offset: Vec3::new(0.0, foot_y, foot_z),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.9,
            },
        ];

        // 20: Ponytail (nodo aggiuntivo per il personaggio femminile)
        if !is_male {
            joints.push(Joint {
                name: "Ponytail",
                parent: Some(joint_idx::HEAD_CENTER),
                rest_offset: Vec3::new(0.0, 0.06, -0.11),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-60.0, -45.0, -45.0), (60.0, 45.0, 45.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.85,
                bone_thickness: 0.0,
            });
        }

        let mut skel = Self {
            kind,
            joints,
            root_translation,
            scale: 1.0,
        };
        skel.update_kinematics(Vec3::ZERO);
        skel
    }

    /// Modifica la scala del personaggio rispetto all'ambiente mantenendola in un intervallo sicuro
    pub fn adjust_scale(&mut self, delta: f32) {
        self.scale = (self.scale + delta).clamp(0.25, 3.5);
    }

    /// Imposta la rotazione locale di un nodo applicando i limiti DOF (in angoli di Eulero XYZ)
    pub fn set_joint_euler(&mut self, idx: usize, euler_xyz: Vec3) {
        if let Some(j) = self.joints.get_mut(idx) {
            let clamped = j.limits.clamp_euler(euler_xyz);
            j.local_rotation = Quat::from_euler(glam::EulerRot::XYZ, clamped.x, clamped.y, clamped.z);
        }
    }

    /// Resetta tutte le rotazioni alla I-Pose neutra
    pub fn reset_pose(&mut self) {
        for j in &mut self.joints {
            j.local_rotation = Quat::IDENTITY;
        }
    }

    /// Calcola la Cinematica Diretta (Forward Kinematics) dal nodo Pelvis (Root) alle foglie
    pub fn update_kinematics(&mut self, pelvis_offset: Vec3) {
        let s = self.scale;
        for i in 0..self.joints.len() {
            let local_mat = if i == joint_idx::PELVIS {
                // La posizione sul pavimento (root_translation) resta fissa nell'ambiente,
                // mentre l'altezza del bacino, i movimenti e tutto l'albero dei figli scalano di `s`
                let world_pos =
                    self.root_translation + (self.joints[i].rest_offset + pelvis_offset) * s;
                Mat4::from_scale_rotation_translation(
                    Vec3::splat(s),
                    self.joints[i].local_rotation,
                    world_pos,
                )
            } else {
                Mat4::from_rotation_translation(
                    self.joints[i].local_rotation,
                    self.joints[i].rest_offset,
                )
            };

            self.joints[i].world_matrix = match self.joints[i].parent {
                Some(parent_idx) => self.joints[parent_idx].world_matrix * local_mat,
                None => local_mat,
            };
        }
    }

    /// Genera tutti i segmenti GPU (ossa + snodi + testa + ancore di riconoscibilità + espressione)
    pub fn append_gpu_segments(
        &self,
        expression: Expression,
        out: &mut Vec<GpuSegmentInstance>,
    ) {
        let ink_black = [0.08, 0.08, 0.10, 1.0];
        let accent_dark = [0.16, 0.15, 0.18, 1.0];
        let s = self.scale;

        // 1. Ossa principali dello scheletro e snodi (puntini neri)
        for (i, joint) in self.joints.iter().enumerate() {
            let end_pos = joint.world_matrix.transform_point3(Vec3::ZERO);

            if let Some(parent_idx) = joint.parent {
                if joint.bone_thickness > 0.0 {
                    let start_pos = self.joints[parent_idx]
                        .world_matrix
                        .transform_point3(Vec3::ZERO);
                    out.push(GpuSegmentInstance {
                        start_and_radius: [
                            start_pos.x,
                            start_pos.y,
                            start_pos.z,
                            self.joints[parent_idx].joint_radius * s,
                        ],
                        end_and_thickness: [
                            end_pos.x,
                            end_pos.y,
                            end_pos.z,
                            joint.bone_thickness * s,
                        ],
                        color: ink_black,
                    });
                }
            }

            // Sfera-snodo anche per i nodi terminali
            if joint.joint_radius > 0.0 {
                out.push(GpuSegmentInstance {
                    start_and_radius: [end_pos.x, end_pos.y, end_pos.z, joint.joint_radius * s],
                    end_and_thickness: [end_pos.x, end_pos.y, end_pos.z, 0.0],
                    color: ink_black,
                });
            }

            // Piccoli triangoli/pettini geometrici per mani e piedi
            if i == joint_idx::HAND_L || i == joint_idx::HAND_R {
                let sign = if i == joint_idx::HAND_L { 1.0 } else { -1.0 };
                let m = joint.world_matrix;
                Self::push_local_line(
                    out,
                    m,
                    Vec3::ZERO,
                    Vec3::new(0.015 * sign, -0.025, 0.015),
                    0.004 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    m,
                    Vec3::ZERO,
                    Vec3::new(0.0, -0.03, 0.0),
                    0.004 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    m,
                    Vec3::ZERO,
                    Vec3::new(-0.012 * sign, -0.022, -0.012),
                    0.004 * s,
                    0.0,
                    ink_black,
                );
            }

            if i == joint_idx::FOOT_L || i == joint_idx::FOOT_R {
                // Chiude il triangolo piede tra caviglia, tallone e punta
                let ankle_pos = self.joints[joint.parent.unwrap()]
                    .world_matrix
                    .transform_point3(Vec3::ZERO);
                let heel_pos = self.joints[joint.parent.unwrap()]
                    .world_matrix
                    .transform_point3(Vec3::new(0.0, -0.04, -0.02));
                out.push(GpuSegmentInstance {
                    start_and_radius: [ankle_pos.x, ankle_pos.y, ankle_pos.z, 0.0],
                    end_and_thickness: [heel_pos.x, heel_pos.y, heel_pos.z, 0.005 * s],
                    color: ink_black,
                });
                out.push(GpuSegmentInstance {
                    start_and_radius: [heel_pos.x, heel_pos.y, heel_pos.z, 0.006 * s],
                    end_and_thickness: [end_pos.x, end_pos.y, end_pos.z, 0.0055 * s],
                    color: ink_black,
                });
            }
        }

        // 2. Testa sferoide geometrica (raggio 0.11)
        let head_mat = self.joints[joint_idx::HEAD_CENTER].world_matrix;
        let head_r = 0.11;
        let ring_steps = 20;
        // Cerchio principale (piano XY) + meridiani sottili per volume 3D filiforme
        for step_idx in 0..ring_steps {
            let a0 = (step_idx as f32 / ring_steps as f32) * std::f32::consts::TAU;
            let a1 = ((step_idx + 1) as f32 / ring_steps as f32) * std::f32::consts::TAU;

            // Profilo frontale XY
            let p0_xy = Vec3::new(a0.cos() * head_r, a0.sin() * head_r, 0.0);
            let p1_xy = Vec3::new(a1.cos() * head_r, a1.sin() * head_r, 0.0);
            Self::push_local_line(out, head_mat, p0_xy, p1_xy, 0.0055 * s, 0.0055 * s, ink_black);

            // Profilo sagittale YZ
            let p0_yz = Vec3::new(0.0, a0.sin() * head_r, a0.cos() * head_r);
            let p1_yz = Vec3::new(0.0, a1.sin() * head_r, a1.cos() * head_r);
            Self::push_local_line(out, head_mat, p0_yz, p1_yz, 0.0038 * s, 0.0038 * s, accent_dark);

            // Parallelo equatoriale XZ
            let p0_xz = Vec3::new(a0.cos() * head_r, 0.0, a0.sin() * head_r);
            let p1_xz = Vec3::new(a1.cos() * head_r, 0.0, a1.sin() * head_r);
            Self::push_local_line(out, head_mat, p0_xz, p1_xz, 0.0038 * s, 0.0038 * s, accent_dark);
        }

        // 3. Espressioni facciali (Occhi, Sopracciglia, Naso geometrico, Bocca)
        let face_z = head_r * 0.96;
        // Naso geometrico a piccolo prisma/angolo
        Self::push_local_line(
            out,
            head_mat,
            Vec3::new(0.0, 0.015, face_z),
            Vec3::new(0.0, -0.012, face_z + 0.032),
            0.0045 * s,
            0.005 * s,
            ink_black,
        );
        Self::push_local_line(
            out,
            head_mat,
            Vec3::new(0.0, -0.012, face_z + 0.032),
            Vec3::new(0.0, -0.018, face_z),
            0.0045 * s,
            0.0,
            ink_black,
        );

        match expression {
            Expression::Calm => {
                // Occhi: due punti neri
                Self::push_local_dot(out, head_mat, Vec3::new(0.038, 0.022, face_z), 0.011 * s, ink_black);
                Self::push_local_dot(out, head_mat, Vec3::new(-0.038, 0.022, face_z), 0.011 * s, ink_black);
                // Sopracciglia: linee dritte rilassate
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.022, 0.045, face_z),
                    Vec3::new(0.055, 0.043, face_z),
                    0.004 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.022, 0.045, face_z),
                    Vec3::new(-0.055, 0.043, face_z),
                    0.004 * s,
                    0.0,
                    ink_black,
                );
                // Bocca: tratto calmo leggermente curvo/spezzato
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.028, -0.045, face_z),
                    Vec3::new(0.0, -0.050, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.0, -0.050, face_z),
                    Vec3::new(0.028, -0.043, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
            }
            Expression::Angry => {
                // Occhi socchiusi a trattino
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.025, 0.020, face_z),
                    Vec3::new(0.052, 0.024, face_z),
                    0.0055 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.025, 0.020, face_z),
                    Vec3::new(-0.052, 0.024, face_z),
                    0.0055 * s,
                    0.0,
                    ink_black,
                );
                // Sopracciglia a V molto inclinate
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.015, 0.030, face_z + 0.005),
                    Vec3::new(0.060, 0.058, face_z),
                    0.0055 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.015, 0.030, face_z + 0.005),
                    Vec3::new(-0.060, 0.058, face_z),
                    0.0055 * s,
                    0.0,
                    ink_black,
                );
                // Bocca digrignata a zig-zag spigoloso
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.038, -0.055, face_z),
                    Vec3::new(-0.015, -0.040, face_z),
                    0.005 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.015, -0.040, face_z),
                    Vec3::new(0.015, -0.052, face_z),
                    0.005 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.015, -0.052, face_z),
                    Vec3::new(0.038, -0.042, face_z),
                    0.005 * s,
                    0.0,
                    ink_black,
                );
            }
            Expression::Surprised => {
                // Occhi spalancati
                Self::push_local_dot(out, head_mat, Vec3::new(0.038, 0.025, face_z), 0.016 * s, ink_black);
                Self::push_local_dot(out, head_mat, Vec3::new(-0.038, 0.025, face_z), 0.016 * s, ink_black);
                // Sopracciglia altissime ad arco spezzato
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.020, 0.062, face_z),
                    Vec3::new(0.058, 0.058, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.020, 0.062, face_z),
                    Vec3::new(-0.058, 0.058, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
                // Bocca a rombo/cerchietto aperto ("O")
                let m_pts = [
                    Vec3::new(0.0, -0.032, face_z),
                    Vec3::new(0.022, -0.050, face_z),
                    Vec3::new(0.0, -0.068, face_z),
                    Vec3::new(-0.022, -0.050, face_z),
                ];
                for k in 0..4 {
                    Self::push_local_line(
                        out,
                        head_mat,
                        m_pts[k],
                        m_pts[(k + 1) % 4],
                        0.0045 * s,
                        0.0045 * s,
                        ink_black,
                    );
                }
            }
            Expression::Smirk => {
                // Occhi: uno normale, uno strizzato a ">"
                Self::push_local_dot(out, head_mat, Vec3::new(0.038, 0.022, face_z), 0.011 * s, ink_black);
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.052, 0.030, face_z),
                    Vec3::new(-0.026, 0.022, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.026, 0.022, face_z),
                    Vec3::new(-0.052, 0.014, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
                // Sopracciglio asimmetrico alzato
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.020, 0.045, face_z),
                    Vec3::new(0.058, 0.060, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.020, 0.042, face_z),
                    Vec3::new(-0.055, 0.040, face_z),
                    0.0045 * s,
                    0.0,
                    ink_black,
                );
                // Ghigno beffardo obliquo
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.025, -0.052, face_z),
                    Vec3::new(0.015, -0.048, face_z),
                    0.005 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.015, -0.048, face_z),
                    Vec3::new(0.042, -0.030, face_z),
                    0.005 * s,
                    0.0,
                    ink_black,
                );
            }
        }

        // 4. Ancore Visive Specifiche (Maschile vs Femminile)
        let shoulder_mat = self.joints[joint_idx::SHOULDER_CENTER].world_matrix;
        let pelvis_mat = self.joints[joint_idx::PELVIS].world_matrix;

        match self.kind {
            CharacterKind::Male => {
                // ANCORA 1: Cappellino piatto a trapezio in cima alla testa
                let hat_pts = [
                    Vec3::new(-0.085, 0.095, 0.02),
                    Vec3::new(0.085, 0.095, 0.02),
                    Vec3::new(0.065, 0.145, 0.0),
                    Vec3::new(-0.065, 0.145, 0.0),
                ];
                for k in 0..4 {
                    Self::push_local_line(
                        out,
                        head_mat,
                        hat_pts[k],
                        hat_pts[(k + 1) % 4],
                        0.0055 * s,
                        0.006 * s,
                        ink_black,
                    );
                }
                // Visiera sporgente in avanti
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(-0.085, 0.095, 0.02),
                    Vec3::new(0.0, 0.090, 0.135),
                    0.005 * s,
                    0.0,
                    ink_black,
                );
                Self::push_local_line(
                    out,
                    head_mat,
                    Vec3::new(0.085, 0.095, 0.02),
                    Vec3::new(0.0, 0.090, 0.135),
                    0.005 * s,
                    0.0,
                    ink_black,
                );

                // ANCORA 2: Ciuffo di capelli a zig-zag spigolosi che spunta dal cappello
                let hair_zz = [
                    Vec3::new(0.055, 0.095, 0.05),
                    Vec3::new(0.115, 0.110, 0.07),
                    Vec3::new(0.075, 0.075, 0.06),
                    Vec3::new(0.125, 0.080, 0.08),
                    Vec3::new(0.080, 0.055, 0.05),
                ];
                for w in hair_zz.windows(2) {
                    Self::push_local_line(out, head_mat, w[0], w[1], 0.0045 * s, 0.0045 * s, ink_black);
                }

                // ANCORA 3: Pipa a "L" attaccata alla bocca
                let pipe_start = Vec3::new(0.025, -0.048, face_z);
                let pipe_corner = Vec3::new(0.065, -0.058, face_z + 0.055);
                let pipe_bowl = Vec3::new(0.065, -0.022, face_z + 0.055);
                Self::push_local_line(out, head_mat, pipe_start, pipe_corner, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, head_mat, pipe_corner, pipe_bowl, 0.008 * s, 0.009 * s, ink_black);

                // ANCORA 4: Sciarpa/fazzoletto al collo (due triangoli sovrapposti)
                let s0 = Vec3::new(-0.055, 0.025, 0.02);
                let s1 = Vec3::new(0.055, 0.025, 0.02);
                let s2 = Vec3::new(0.015, -0.065, 0.065);
                let s3 = Vec3::new(-0.035, -0.050, 0.055);
                Self::push_local_line(out, shoulder_mat, s0, s1, 0.0055 * s, 0.0055 * s, ink_black);
                Self::push_local_line(out, shoulder_mat, s1, s2, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, shoulder_mat, s2, s0, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, shoulder_mat, s0, s3, 0.0045 * s, 0.0045 * s, ink_black);
                Self::push_local_line(out, shoulder_mat, s3, s1, 0.0045 * s, 0.0045 * s, ink_black);
            }
            CharacterKind::Female => {
                // ANCORA 1: Grande fiocco/bandana angolare in cima alla testa (due triangoli a farfalla)
                let bow_c = Vec3::new(0.0, 0.112, 0.02);
                let bow_l1 = Vec3::new(0.085, 0.165, 0.01);
                let bow_l2 = Vec3::new(0.075, 0.095, 0.03);
                let bow_r1 = Vec3::new(-0.085, 0.165, 0.01);
                let bow_r2 = Vec3::new(-0.075, 0.095, 0.03);
                Self::push_local_line(out, head_mat, bow_c, bow_l1, 0.005 * s, 0.006 * s, ink_black);
                Self::push_local_line(out, head_mat, bow_l1, bow_l2, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, head_mat, bow_l2, bow_c, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, head_mat, bow_c, bow_r1, 0.005 * s, 0.006 * s, ink_black);
                Self::push_local_line(out, head_mat, bow_r1, bow_r2, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, head_mat, bow_r2, bow_c, 0.005 * s, 0.005 * s, ink_black);

                // ANCORA 2: Coda di cavallo alta e spigolosa (ancorata al nodo Ponytail 20 che oscilla!)
                if let Some(pony_joint) = self.joints.get(joint_idx::PONYTAIL) {
                    let pm = pony_joint.world_matrix;
                    let p_pts = [
                        Vec3::ZERO,
                        Vec3::new(0.03, 0.06, -0.06),
                        Vec3::new(-0.02, 0.01, -0.12),
                        Vec3::new(0.02, -0.06, -0.18),
                        Vec3::new(0.0, -0.13, -0.22),
                        Vec3::new(-0.025, -0.04, -0.13),
                        Vec3::ZERO,
                    ];
                    for w in p_pts.windows(2) {
                        Self::push_local_line(out, pm, w[0], w[1], 0.005 * s, 0.005 * s, ink_black);
                    }
                }

                // ANCORA 3: Colletto / bandana triangolare svasata
                let c0 = Vec3::new(0.0, 0.025, 0.03);
                let c_l = Vec3::new(0.075, -0.035, 0.04);
                let c_r = Vec3::new(-0.075, -0.035, 0.04);
                Self::push_local_line(out, shoulder_mat, c0, c_l, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, shoulder_mat, c0, c_r, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, shoulder_mat, c_l, c_r, 0.0045 * s, 0.0045 * s, ink_black);

                // ANCORA 4: Gonna geometrica trapezoidale ancorata a Pelvis
                let sk_top_l = Vec3::new(0.08, 0.0, 0.0);
                let sk_top_r = Vec3::new(-0.08, 0.0, 0.0);
                let sk_bot_lf = Vec3::new(0.135, -0.12, 0.045);
                let sk_bot_rf = Vec3::new(-0.135, -0.12, 0.045);
                let sk_bot_lb = Vec3::new(0.135, -0.12, -0.045);
                let sk_bot_rb = Vec3::new(-0.135, -0.12, -0.045);

                Self::push_local_line(out, pelvis_mat, sk_top_l, sk_bot_lf, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, pelvis_mat, sk_top_r, sk_bot_rf, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, pelvis_mat, sk_top_l, sk_bot_lb, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, pelvis_mat, sk_top_r, sk_bot_rb, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, pelvis_mat, sk_bot_lf, sk_bot_rf, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, pelvis_mat, sk_bot_lb, sk_bot_rb, 0.005 * s, 0.005 * s, ink_black);
                Self::push_local_line(out, pelvis_mat, sk_bot_lf, sk_bot_lb, 0.0045 * s, 0.0045 * s, ink_black);
                Self::push_local_line(out, pelvis_mat, sk_bot_rf, sk_bot_rb, 0.0045 * s, 0.0045 * s, ink_black);
            }
        }
    }

    fn push_local_line(
        out: &mut Vec<GpuSegmentInstance>,
        mat: Mat4,
        local_a: Vec3,
        local_b: Vec3,
        thickness: f32,
        start_radius: f32,
        color: [f32; 4],
    ) {
        let a = mat.transform_point3(local_a);
        let b = mat.transform_point3(local_b);
        out.push(GpuSegmentInstance {
            start_and_radius: [a.x, a.y, a.z, start_radius],
            end_and_thickness: [b.x, b.y, b.z, thickness],
            color,
        });
    }

    fn push_local_dot(
        out: &mut Vec<GpuSegmentInstance>,
        mat: Mat4,
        local_p: Vec3,
        radius: f32,
        color: [f32; 4],
    ) {
        let p = mat.transform_point3(local_p);
        out.push(GpuSegmentInstance {
            start_and_radius: [p.x, p.y, p.z, radius],
            end_and_thickness: [p.x, p.y, p.z, 0.0],
            color,
        });
    }
}
