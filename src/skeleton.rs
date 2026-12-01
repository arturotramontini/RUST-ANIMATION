use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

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
    pub const DOG_TAIL: usize = 20;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CharacterKind {
    Male,
    Female,
    Dog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expression {
    Calm,
    Angry,
    Surprised,
    Smirk,
}

impl Expression {
    pub const ALL: [Expression; 4] = [
        Expression::Calm,
        Expression::Angry,
        Expression::Surprised,
        Expression::Smirk,
    ];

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

/// Opzioni di rendering del personaggio
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RenderOptions {
    /// Mostra/nascondi i cerchi meridiani extra intorno alla sfera della testa
    pub show_head_meridians: bool,
    /// Mostra/nascondi la coda di cavallo della donna
    pub show_ponytail: bool,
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
    /// Raggio della sfera-snodo disegnata su questo nodo
    #[allow(dead_code)]
    pub joint_radius: f32,
    /// Spessore del segmento (cilindro) che collega il padre a questo nodo
    pub bone_thickness: f32,
}

/// Struttura per segmenti cilindrici e sfere snodo (Instanced Rendering)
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

/// Vertice 3D per le superfici piene (sfera mesh della testa, cappello, fiocco, sciarpa, gonna, piedi)
/// Renderizzato con Z-buffer attivo per occultare automaticamente tutto ciò che sta dietro!
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SolidVertex {
    pub world_pos: [f32; 3],
    pub world_normal: [f32; 3],
    pub color: [f32; 4],
}

pub struct Skeleton {
    pub kind: CharacterKind,
    pub joints: Vec<Joint>,
    /// Posizione locale nella formazione del gruppo (es. sinistra, destra, centro-avanti)
    pub root_translation: Vec3,
    /// Fattore di scala del personaggio rispetto all'ambiente (1.0 = dimensione standard)
    pub scale: f32,
    /// Angolo di direzione di marcia del gruppo attorno all'asse Y (in radianti, 0.0 = verso +Z)
    pub heading_yaw: f32,
}

impl Skeleton {
    pub fn new_male(root_translation: Vec3) -> Self {
        Self::build(CharacterKind::Male, root_translation)
    }

    pub fn new_female(root_translation: Vec3) -> Self {
        Self::build(CharacterKind::Female, root_translation)
    }

    pub fn new_dog(root_translation: Vec3) -> Self {
        Self::build_dog(root_translation)
    }

    /// Costruisce lo scheletro quadrupede del cagnolino stilizzato (21 nodi: 20 arti/corpo + 1 coda mobile)
    fn build_dog(root_translation: Vec3) -> Self {
        let bone_t = 0.0055;
        let joint_r = 0.0115;

        // Il cagnolino è orientato lungo +Z (verso la telecamera, leggermente di tre-quarti):
        // Pelvis (bacino posteriore) a (0.0, 0.20, -0.10), ShoulderCenter (petto anteriore) a +0.20 lungo Z
        let joints = vec![
            // 0: Pelvis (Bacino posteriore - Root)
            Joint {
                name: "Dog_Pelvis",
                parent: None,
                rest_offset: Vec3::new(0.0, 0.20, -0.10),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FREE,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 1.1,
                bone_thickness: 0.0,
            },
            // 1: ShoulderCenter (Petto anteriore: spina dorsale orizzontale lunga 0.21 lungo +Z)
            Joint {
                name: "Dog_Chest",
                parent: Some(joint_idx::PELVIS),
                rest_offset: Vec3::new(0.0, 0.01, 0.21),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-35.0, -35.0, -25.0), (35.0, 35.0, 25.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 1.1,
                bone_thickness: bone_t * 1.15,
            },
            // 2: Neck (Collo obliquo verso l'alto e in avanti)
            Joint {
                name: "Dog_Neck",
                parent: Some(joint_idx::SHOULDER_CENTER),
                rest_offset: Vec3::new(0.0, 0.065, 0.045),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-45.0, -55.0, -35.0), (45.0, 55.0, 35.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.85,
                bone_thickness: bone_t,
            },
            // 3: HeadCenter (Centro della sfera testa del cagnolino, raggio 0.062)
            Joint {
                name: "Dog_Head",
                parent: Some(joint_idx::NECK),
                rest_offset: Vec3::new(0.0, 0.048, 0.032),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: 0.0,
                bone_thickness: 0.0,
            },
            // 4..7: Zampa Anteriore Sinistra (Shoulder_L -> Elbow_L -> Wrist_L -> FrontPaw_L)
            Joint {
                name: "Dog_Shoulder_L",
                parent: Some(joint_idx::SHOULDER_CENTER),
                rest_offset: Vec3::new(0.048, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-110.0, -35.0, -35.0), (110.0, 35.0, 35.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Elbow_L",
                parent: Some(joint_idx::SHOULDER_L),
                rest_offset: Vec3::new(0.0, -0.095, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-120.0, 0.0, 0.0), (120.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.9,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Wrist_L",
                parent: Some(joint_idx::ELBOW_L),
                rest_offset: Vec3::new(0.0, -0.095, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-60.0, 0.0, 0.0), (60.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.8,
                bone_thickness: bone_t * 0.9,
            },
            Joint {
                name: "Dog_FrontPaw_L",
                parent: Some(joint_idx::WRIST_L),
                rest_offset: Vec3::new(0.0, -0.02, 0.038),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.85,
            },
            // 8..11: Zampa Anteriore Destra (Shoulder_R -> Elbow_R -> Wrist_R -> FrontPaw_R)
            Joint {
                name: "Dog_Shoulder_R",
                parent: Some(joint_idx::SHOULDER_CENTER),
                rest_offset: Vec3::new(-0.048, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-110.0, -35.0, -35.0), (110.0, 35.0, 35.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Elbow_R",
                parent: Some(joint_idx::SHOULDER_R),
                rest_offset: Vec3::new(0.0, -0.095, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-120.0, 0.0, 0.0), (120.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.9,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Wrist_R",
                parent: Some(joint_idx::ELBOW_R),
                rest_offset: Vec3::new(0.0, -0.095, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-60.0, 0.0, 0.0), (60.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.8,
                bone_thickness: bone_t * 0.9,
            },
            Joint {
                name: "Dog_FrontPaw_R",
                parent: Some(joint_idx::WRIST_R),
                rest_offset: Vec3::new(0.0, -0.02, 0.038),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.85,
            },
            // 12..15: Zampa Posteriore Sinistra (Hip_L -> Knee_L -> Ankle_L -> HindPaw_L)
            Joint {
                name: "Dog_Hip_L",
                parent: Some(joint_idx::PELVIS),
                rest_offset: Vec3::new(0.045, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-110.0, -35.0, -35.0), (110.0, 35.0, 35.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Knee_L",
                parent: Some(joint_idx::HIP_L),
                rest_offset: Vec3::new(0.0, -0.095, -0.015),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-120.0, 0.0, 0.0), (120.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.9,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Ankle_L",
                parent: Some(joint_idx::KNEE_L),
                rest_offset: Vec3::new(0.0, -0.085, 0.015),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-60.0, 0.0, 0.0), (60.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.8,
                bone_thickness: bone_t * 0.9,
            },
            Joint {
                name: "Dog_HindPaw_L",
                parent: Some(joint_idx::ANKLE_L),
                rest_offset: Vec3::new(0.0, -0.02, 0.038),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.85,
            },
            // 16..19: Zampa Posteriore Destra (Hip_R -> Knee_R -> Ankle_R -> HindPaw_R)
            Joint {
                name: "Dog_Hip_R",
                parent: Some(joint_idx::PELVIS),
                rest_offset: Vec3::new(-0.045, 0.0, 0.0),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-110.0, -35.0, -35.0), (110.0, 35.0, 35.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Knee_R",
                parent: Some(joint_idx::HIP_R),
                rest_offset: Vec3::new(0.0, -0.095, -0.015),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-120.0, 0.0, 0.0), (120.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.9,
                bone_thickness: bone_t,
            },
            Joint {
                name: "Dog_Ankle_R",
                parent: Some(joint_idx::KNEE_R),
                rest_offset: Vec3::new(0.0, -0.085, 0.015),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-60.0, 0.0, 0.0), (60.0, 0.0, 0.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.8,
                bone_thickness: bone_t * 0.9,
            },
            Joint {
                name: "Dog_HindPaw_R",
                parent: Some(joint_idx::ANKLE_R),
                rest_offset: Vec3::new(0.0, -0.02, 0.038),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::FIXED,
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.65,
                bone_thickness: bone_t * 0.85,
            },
            // 20: Dog_Tail (Coda mobile ancorata a Pelvis)
            Joint {
                name: "Dog_Tail",
                parent: Some(joint_idx::PELVIS),
                rest_offset: Vec3::new(0.0, 0.015, -0.02),
                local_rotation: Quat::IDENTITY,
                limits: AngleLimits::new_deg((-75.0, -75.0, -75.0), (75.0, 75.0, 75.0)),
                world_matrix: Mat4::IDENTITY,
                joint_radius: joint_r * 0.8,
                bone_thickness: bone_t * 0.9,
            },
        ];

        let mut skel = Self {
            kind: CharacterKind::Dog,
            joints,
            root_translation,
            scale: 1.0,
            heading_yaw: 0.0,
        };
        skel.update_kinematics(Vec3::ZERO);
        skel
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
                joint_radius: 0.0, // La testa è una sfera 3D con mesh piena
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
                joint_radius: 0.0,
                bone_thickness: 0.0,
            });
        }

        let mut skel = Self {
            kind,
            joints,
            root_translation,
            scale: 1.0,
            heading_yaw: 0.0,
        };
        skel.update_kinematics(Vec3::ZERO);
        skel
    }

    #[allow(dead_code)]
    pub fn adjust_scale(&mut self, delta: f32) {
        self.scale = (self.scale + delta).clamp(0.25, 3.5);
    }

    pub fn set_joint_euler(&mut self, idx: usize, euler_xyz: Vec3) {
        if let Some(j) = self.joints.get_mut(idx) {
            let clamped = j.limits.clamp_euler(euler_xyz);
            j.local_rotation =
                Quat::from_euler(glam::EulerRot::XYZ, clamped.x, clamped.y, clamped.z);
        }
    }

    pub fn reset_pose(&mut self) {
        for j in &mut self.joints {
            j.local_rotation = Quat::IDENTITY;
        }
    }

    pub fn update_kinematics(&mut self, pelvis_offset: Vec3) {
        let s = self.scale;
        let heading_rot = Quat::from_rotation_y(self.heading_yaw);

        for i in 0..self.joints.len() {
            let local_mat = if i == joint_idx::PELVIS {
                // `self.root_translation` è la posizione del personaggio nello spazio camera-relative (sul terreno),
                // mentre l'offset locale del bacino ruota secondo `self.heading_yaw` del singolo personaggio!
                let pelvis_local = (self.joints[i].rest_offset + pelvis_offset) * s;
                let world_pos = self.root_translation + heading_rot * pelvis_local;
                Mat4::from_scale_rotation_translation(
                    Vec3::splat(s),
                    heading_rot * self.joints[i].local_rotation,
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

    /// Genera:
    /// - `out_segments`: cilindri sottili (1/3) per le ossa/tratti e sfere sugli snodi
    /// - `out_solids`: mesh 3D con superfici piene (sfera testa + cappello/fiocco/sciarpa/gonna/piedi/coda)
    ///   che scrivono nello Z-buffer per nascondere automaticamente le parti posteriori!
    pub fn append_gpu_geometry(
        &self,
        expression: Expression,
        opts: RenderOptions,
        out_segments: &mut Vec<GpuSegmentInstance>,
        out_solids: &mut Vec<SolidVertex>,
    ) {
        // Palette per sfondo trasparente/nero:
        // - line_light: tratti chiari (ossa, contorni, dettagli sopra le superfici)
        // - head_surface: superficie piena della sfera della testa (grigio medio-scuro opaco che occulta il retro con lo Z-buffer
        //   e fa risaltare gli occhi/bocca chiari sulla parte anteriore!)
        // - prop_fill: riempimento superfici piene di cappello, fiocco, sciarpa, gonna, coda, piedi
        let line_light = [0.90, 0.91, 0.94, 1.0];
        let seg_start_idx = out_segments.len();
        let accent_line = [0.70, 0.72, 0.78, 1.0];
        let head_surface = [0.24, 0.26, 0.31, 1.0];
        let prop_fill = [0.34, 0.37, 0.44, 1.0];
        let prop_dark_fill = [0.20, 0.22, 0.27, 1.0];

        // Spessore dei tratti a 1/3
        let s = self.scale * (1.0 / 3.0);
        let s_dot = self.scale * 0.45;

        // 1. Ossa principali dello scheletro e snodi
        for (i, joint) in self.joints.iter().enumerate() {
            let end_pos = joint.world_matrix.transform_point3(Vec3::ZERO);

            if let Some(parent_idx) = joint.parent {
                if joint.bone_thickness > 0.0 {
                    let start_pos = self.joints[parent_idx]
                        .world_matrix
                        .transform_point3(Vec3::ZERO);
                    out_segments.push(GpuSegmentInstance {
                        start_and_radius: [start_pos.x, start_pos.y, start_pos.z, 0.0],
                        end_and_thickness: [
                            end_pos.x,
                            end_pos.y,
                            end_pos.z,
                            joint.bone_thickness * s,
                        ],
                        color: line_light,
                    });
                }
            }

            // Sferette alle articolazioni omesse per mantenere linee pulite

            // Mani: triangolo palmo pieno + dita sottili (per Uomo/Donna) oppure Zampette anteriori (per il Cane)
            if i == joint_idx::HAND_L || i == joint_idx::HAND_R {
                if self.kind == CharacterKind::Dog {
                    let wrist_mat = self.joints[joint.parent.unwrap()].world_matrix;
                    let wrist_local = Vec3::ZERO;
                    let heel_local = Vec3::new(0.0, -0.02, -0.01);
                    let toe_local = joint.rest_offset;
                    Self::push_solid_triangle_two_sided(
                        out_solids,
                        wrist_mat,
                        wrist_local,
                        heel_local,
                        toe_local,
                        prop_fill,
                    );
                    Self::push_local_line(
                        out_segments,
                        wrist_mat,
                        wrist_local,
                        heel_local,
                        0.0045 * s,
                        0.0,
                        line_light,
                    );
                    Self::push_local_line(
                        out_segments,
                        wrist_mat,
                        heel_local,
                        toe_local,
                        0.005 * s,
                        0.005 * s_dot,
                        line_light,
                    );
                } else {
                    let sign = if i == joint_idx::HAND_L { 1.0 } else { -1.0 };
                    let m = joint.world_matrix;
                    let h0 = Vec3::ZERO;
                    let h1 = Vec3::new(0.015 * sign, -0.025, 0.015);
                    let h2 = Vec3::new(0.0, -0.03, 0.0);
                    let h3 = Vec3::new(-0.012 * sign, -0.022, -0.012);

                    Self::push_solid_triangle_two_sided(out_solids, m, h0, h1, h2, prop_fill);
                    Self::push_solid_triangle_two_sided(out_solids, m, h0, h2, h3, prop_fill);

                    Self::push_local_line(out_segments, m, h0, h1, 0.004 * s, 0.0, line_light);
                    Self::push_local_line(out_segments, m, h0, h2, 0.004 * s, 0.0, line_light);
                    Self::push_local_line(out_segments, m, h0, h3, 0.004 * s, 0.0, line_light);
                }
            }

            // Piedi / Zampe posteriori: prisma/triangolo a superficie piena + bordo chiaro
            if i == joint_idx::FOOT_L || i == joint_idx::FOOT_R {
                let ankle_mat = self.joints[joint.parent.unwrap()].world_matrix;
                let ankle_local = Vec3::ZERO;
                let heel_y = if self.kind == CharacterKind::Dog {
                    -0.02
                } else {
                    -0.04
                };
                let heel_z = if self.kind == CharacterKind::Dog {
                    -0.01
                } else {
                    -0.02
                };
                let heel_local = Vec3::new(0.0, heel_y, heel_z);
                let toe_local = joint.rest_offset;

                // Superficie piena del piede
                Self::push_solid_triangle_two_sided(
                    out_solids,
                    ankle_mat,
                    ankle_local,
                    heel_local,
                    toe_local,
                    prop_fill,
                );

                // Contorno sottile del piede
                Self::push_local_line(
                    out_segments,
                    ankle_mat,
                    ankle_local,
                    heel_local,
                    0.005 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    ankle_mat,
                    heel_local,
                    toe_local,
                    0.0055 * s,
                    0.006 * s_dot,
                    line_light,
                );
            }
        }

        // Se è il Cagnolino, disegniamo la sua testa sferica + musetto a piramide + orecchie + collare + codina
        if self.kind == CharacterKind::Dog {
            self.append_dog_head_and_anchors(
                expression,
                opts,
                s,
                s_dot,
                line_light,
                accent_line,
                head_surface,
                prop_fill,
                prop_dark_fill,
                out_segments,
                out_solids,
            );
            return;
        }

        // 2. TESTA: Sfera 3D con mesh a superficie piena (raggio 0.11)
        // Scrive nello Z-buffer così qualunque cosa dietro la testa (o gli occhi quando vista da dietro!)
        // viene automaticamente nascosta!
        let head_mat = self.joints[joint_idx::HEAD_CENTER].world_matrix;
        let head_r = 0.11;
        Self::push_solid_sphere_mesh(out_solids, head_mat, head_r * 0.985, 16, 24, head_surface);

        // I 3 cerchi meridiani/equatore (XY verticale laterale, YZ verticale anteriore, XZ orizzontale)
        // sono tutti nascosti di default e attivabili solo con l'opzione [H]
        if opts.show_head_meridians {
            let ring_steps = 24;
            for step_idx in 0..ring_steps {
                let a0 = (step_idx as f32 / ring_steps as f32) * std::f32::consts::TAU;
                let a1 = ((step_idx + 1) as f32 / ring_steps as f32) * std::f32::consts::TAU;

                // Cerchio verticale laterale (piano XY)
                let p0_xy = Vec3::new(a0.cos() * head_r, a0.sin() * head_r, 0.0);
                let p1_xy = Vec3::new(a1.cos() * head_r, a1.sin() * head_r, 0.0);
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    p0_xy,
                    p1_xy,
                    0.0055 * s,
                    0.0055 * s,
                    line_light,
                );

                // Cerchio verticale anteriore/sagittale (piano YZ)
                let p0_yz = Vec3::new(0.0, a0.sin() * head_r, a0.cos() * head_r);
                let p1_yz = Vec3::new(0.0, a1.sin() * head_r, a1.cos() * head_r);
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    p0_yz,
                    p1_yz,
                    0.0038 * s,
                    0.0038 * s,
                    accent_line,
                );

                // Cerchio orizzontale/equatoriale (piano XZ)
                let p0_xz = Vec3::new(a0.cos() * head_r, 0.0, a0.sin() * head_r);
                let p1_xz = Vec3::new(a1.cos() * head_r, 0.0, a1.sin() * head_r);
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    p0_xz,
                    p1_xz,
                    0.0038 * s,
                    0.0038 * s,
                    accent_line,
                );
            }
        }

        // 3. Espressioni facciali adagiate sulla superficie anteriore della sfera della testa
        // (Quando ruoti la visuale dietro la testa, la sfera piena della testa le nasconde grazie allo Z-buffer!)
        let project_on_head = |x: f32, y: f32, extra_z: f32| -> Vec3 {
            let r_sq = (head_r * head_r - x * x - y * y).max(0.0001);
            Vec3::new(x, y, r_sq.sqrt() + extra_z)
        };

        // Naso geometrico (piccola piramide a superficie piena + spigolo chiaro)
        let n_top = project_on_head(0.0, 0.018, 0.002);
        let n_tip = project_on_head(0.0, -0.010, 0.032);
        let n_bot = project_on_head(0.0, -0.020, 0.002);
        let n_l = project_on_head(0.012, -0.014, 0.002);
        let n_r = project_on_head(-0.012, -0.014, 0.002);
        Self::push_solid_triangle_two_sided(out_solids, head_mat, n_top, n_l, n_tip, prop_fill);
        Self::push_solid_triangle_two_sided(out_solids, head_mat, n_top, n_tip, n_r, prop_fill);
        Self::push_solid_triangle_two_sided(out_solids, head_mat, n_l, n_bot, n_tip, prop_fill);
        Self::push_solid_triangle_two_sided(out_solids, head_mat, n_r, n_tip, n_bot, prop_fill);
        Self::push_local_line(
            out_segments,
            head_mat,
            n_top,
            n_tip,
            0.0045 * s,
            0.005 * s,
            line_light,
        );
        Self::push_local_line(
            out_segments,
            head_mat,
            n_tip,
            n_bot,
            0.0045 * s,
            0.0,
            line_light,
        );

        let f_eps = 0.0035;
        match expression {
            Expression::Calm => {
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_on_head(0.038, 0.022, f_eps),
                    0.011 * s_dot,
                    line_light,
                );
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_on_head(-0.038, 0.022, f_eps),
                    0.011 * s_dot,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.022, 0.045, f_eps),
                    project_on_head(0.055, 0.043, f_eps),
                    0.004 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.022, 0.045, f_eps),
                    project_on_head(-0.055, 0.043, f_eps),
                    0.004 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.028, -0.045, f_eps),
                    project_on_head(0.0, -0.050, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.0, -0.050, f_eps),
                    project_on_head(0.028, -0.043, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
            }
            Expression::Angry => {
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.025, 0.020, f_eps),
                    project_on_head(0.052, 0.024, f_eps),
                    0.0055 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.025, 0.020, f_eps),
                    project_on_head(-0.052, 0.024, f_eps),
                    0.0055 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.015, 0.030, f_eps),
                    project_on_head(0.060, 0.058, f_eps),
                    0.0055 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.015, 0.030, f_eps),
                    project_on_head(-0.060, 0.058, f_eps),
                    0.0055 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.038, -0.055, f_eps),
                    project_on_head(-0.015, -0.040, f_eps),
                    0.005 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.015, -0.040, f_eps),
                    project_on_head(0.015, -0.052, f_eps),
                    0.005 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.015, -0.052, f_eps),
                    project_on_head(0.038, -0.042, f_eps),
                    0.005 * s,
                    0.0,
                    line_light,
                );
            }
            Expression::Surprised => {
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_on_head(0.038, 0.025, f_eps),
                    0.016 * s_dot,
                    line_light,
                );
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_on_head(-0.038, 0.025, f_eps),
                    0.016 * s_dot,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.020, 0.062, f_eps),
                    project_on_head(0.058, 0.058, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.020, 0.062, f_eps),
                    project_on_head(-0.058, 0.058, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
                // Bocca a rombo pieno scuro + contorno chiaro
                let m_pts = [
                    project_on_head(0.0, -0.032, f_eps),
                    project_on_head(0.022, -0.050, f_eps),
                    project_on_head(0.0, -0.068, f_eps),
                    project_on_head(-0.022, -0.050, f_eps),
                ];
                Self::push_solid_quad_two_sided(
                    out_solids,
                    head_mat,
                    m_pts[0],
                    m_pts[1],
                    m_pts[2],
                    m_pts[3],
                    prop_dark_fill,
                );
                for k in 0..4 {
                    Self::push_local_line(
                        out_segments,
                        head_mat,
                        m_pts[k],
                        m_pts[(k + 1) % 4],
                        0.0045 * s,
                        0.0045 * s,
                        line_light,
                    );
                }
            }
            Expression::Smirk => {
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_on_head(0.038, 0.022, f_eps),
                    0.011 * s_dot,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.052, 0.030, f_eps),
                    project_on_head(-0.026, 0.022, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.026, 0.022, f_eps),
                    project_on_head(-0.052, 0.014, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.020, 0.045, f_eps),
                    project_on_head(0.058, 0.060, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.020, 0.042, f_eps),
                    project_on_head(-0.055, 0.040, f_eps),
                    0.0045 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(-0.025, -0.052, f_eps),
                    project_on_head(0.015, -0.048, f_eps),
                    0.005 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_on_head(0.015, -0.048, f_eps),
                    project_on_head(0.042, -0.030, f_eps),
                    0.005 * s,
                    0.0,
                    line_light,
                );
            }
        }

        // 4. Ancore Visive Specifiche (Maschile vs Femminile) con Superfici Piene + Contorni Sottili
        let shoulder_mat = self.joints[joint_idx::SHOULDER_CENTER].world_matrix;
        let pelvis_mat = self.joints[joint_idx::PELVIS].world_matrix;

        match self.kind {
            CharacterKind::Male => {
                // ANCORA 1: Cappellino piatto a trapezio 3D con superfici piene + visiera piena
                let h_bf_l = Vec3::new(-0.085, 0.095, 0.045);
                let h_bf_r = Vec3::new(0.085, 0.095, 0.045);
                let h_bb_l = Vec3::new(-0.085, 0.095, -0.045);
                let h_bb_r = Vec3::new(0.085, 0.095, -0.045);

                let h_tf_l = Vec3::new(-0.065, 0.145, 0.035);
                let h_tf_r = Vec3::new(0.065, 0.145, 0.035);
                let h_tb_l = Vec3::new(-0.065, 0.145, -0.035);
                let h_tb_r = Vec3::new(0.065, 0.145, -0.035);

                let visor_tip = Vec3::new(0.0, 0.090, 0.145);

                // Facce piene del cappello
                Self::push_solid_quad_two_sided(
                    out_solids, head_mat, h_bf_l, h_bf_r, h_tf_r, h_tf_l, prop_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids, head_mat, h_bb_r, h_bb_l, h_tb_l, h_tb_r, prop_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids, head_mat, h_bb_l, h_bf_l, h_tf_l, h_tb_l, prop_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids, head_mat, h_bf_r, h_bb_r, h_tb_r, h_tf_r, prop_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids, head_mat, h_tf_l, h_tf_r, h_tb_r, h_tb_l, prop_fill,
                );
                Self::push_solid_triangle_two_sided(
                    out_solids,
                    head_mat,
                    h_bf_l,
                    h_bf_r,
                    visor_tip,
                    prop_dark_fill,
                );

                // Spigoli chiari del cappello
                for (a, b) in [
                    (h_bf_l, h_bf_r),
                    (h_bf_r, h_tf_r),
                    (h_tf_r, h_tf_l),
                    (h_tf_l, h_bf_l),
                    (h_bf_l, visor_tip),
                    (h_bf_r, visor_tip),
                ] {
                    Self::push_local_line(
                        out_segments,
                        head_mat,
                        a,
                        b,
                        0.005 * s,
                        0.005 * s,
                        line_light,
                    );
                }

                // ANCORA 2: Ciuffo di capelli a triangoli pieni spigolosi
                let hz0 = Vec3::new(0.055, 0.095, 0.05);
                let hz1 = Vec3::new(0.118, 0.112, 0.07);
                let hz2 = Vec3::new(0.075, 0.075, 0.06);
                let hz3 = Vec3::new(0.128, 0.080, 0.08);
                let hz4 = Vec3::new(0.080, 0.055, 0.05);
                Self::push_solid_triangle_two_sided(
                    out_solids,
                    head_mat,
                    hz0,
                    hz1,
                    hz2,
                    prop_dark_fill,
                );
                Self::push_solid_triangle_two_sided(
                    out_solids,
                    head_mat,
                    hz2,
                    hz3,
                    hz4,
                    prop_dark_fill,
                );
                for w in [hz0, hz1, hz2, hz3, hz4].windows(2) {
                    Self::push_local_line(
                        out_segments,
                        head_mat,
                        w[0],
                        w[1],
                        0.0045 * s,
                        0.0045 * s,
                        line_light,
                    );
                }

                // ANCORA 3: Pipa a "L" attaccata alla bocca
                let pipe_start = project_on_head(0.025, -0.048, f_eps);
                let pipe_corner = Vec3::new(0.065, -0.058, head_r + 0.055);
                let pipe_bowl = Vec3::new(0.065, -0.022, head_r + 0.055);
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    pipe_start,
                    pipe_corner,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    pipe_corner,
                    pipe_bowl,
                    0.012 * s,
                    0.013 * s,
                    line_light,
                );

                // ANCORA 4: Sciarpa/fazzoletto al collo (due triangoli sovrapposti a superficie piena)
                let s0 = Vec3::new(-0.058, 0.025, 0.025);
                let s1 = Vec3::new(0.058, 0.025, 0.025);
                let s2 = Vec3::new(0.015, -0.068, 0.068);
                let s3 = Vec3::new(-0.038, -0.052, 0.058);
                Self::push_solid_triangle_two_sided(
                    out_solids,
                    shoulder_mat,
                    s0,
                    s1,
                    s2,
                    prop_fill,
                );
                Self::push_solid_triangle_two_sided(
                    out_solids,
                    shoulder_mat,
                    s0,
                    s3,
                    s1,
                    prop_dark_fill,
                );

                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    s0,
                    s1,
                    0.0055 * s,
                    0.0055 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    s1,
                    s2,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    s2,
                    s0,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    s0,
                    s3,
                    0.0045 * s,
                    0.0045 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    s3,
                    s1,
                    0.0045 * s,
                    0.0045 * s,
                    line_light,
                );
            }
            CharacterKind::Female => {
                // ANCORA 1: Grande fiocco/bandana angolare in cima alla testa (due triangoli pieni a farfalla)
                let bow_c = Vec3::new(0.0, 0.112, 0.025);
                let bow_l1 = Vec3::new(0.088, 0.168, 0.015);
                let bow_l2 = Vec3::new(0.078, 0.095, 0.035);
                let bow_r1 = Vec3::new(-0.088, 0.168, 0.015);
                let bow_r2 = Vec3::new(-0.078, 0.095, 0.035);

                Self::push_solid_triangle_two_sided(
                    out_solids, head_mat, bow_c, bow_l1, bow_l2, prop_fill,
                );
                Self::push_solid_triangle_two_sided(
                    out_solids, head_mat, bow_c, bow_r2, bow_r1, prop_fill,
                );

                Self::push_local_line(
                    out_segments,
                    head_mat,
                    bow_c,
                    bow_l1,
                    0.005 * s,
                    0.006 * s_dot,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    bow_l1,
                    bow_l2,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    bow_l2,
                    bow_c,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    bow_c,
                    bow_r1,
                    0.005 * s,
                    0.006 * s_dot,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    bow_r1,
                    bow_r2,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    bow_r2,
                    bow_c,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );

                // ANCORA 2: Coda di cavallo alta e spigolosa (OPZIONALE tramite tasto [P])
                if opts.show_ponytail {
                    if let Some(pony_joint) = self.joints.get(joint_idx::PONYTAIL) {
                        let pm = pony_joint.world_matrix;
                        let p0 = Vec3::ZERO;
                        let p1 = Vec3::new(0.03, 0.06, -0.06);
                        let p2 = Vec3::new(-0.02, 0.01, -0.12);
                        let p3 = Vec3::new(0.02, -0.06, -0.18);
                        let p4 = Vec3::new(0.0, -0.13, -0.22);
                        let p5 = Vec3::new(-0.025, -0.04, -0.13);

                        // Superfici piene dei segmenti spigolosi della coda
                        Self::push_solid_triangle_two_sided(
                            out_solids,
                            pm,
                            p0,
                            p1,
                            p2,
                            prop_dark_fill,
                        );
                        Self::push_solid_triangle_two_sided(out_solids, pm, p0, p2, p5, prop_fill);
                        Self::push_solid_triangle_two_sided(
                            out_solids,
                            pm,
                            p2,
                            p3,
                            p5,
                            prop_dark_fill,
                        );
                        Self::push_solid_triangle_two_sided(out_solids, pm, p3, p4, p5, prop_fill);

                        let p_pts = [p0, p1, p2, p3, p4, p5, p0];
                        for w in p_pts.windows(2) {
                            Self::push_local_line(
                                out_segments,
                                pm,
                                w[0],
                                w[1],
                                0.005 * s,
                                0.005 * s,
                                line_light,
                            );
                        }
                    }
                }

                // ANCORA 3: Colletto / bandana triangolare svasata a superficie piena
                let c0 = Vec3::new(0.0, 0.025, 0.03);
                let c_l = Vec3::new(0.075, -0.035, 0.045);
                let c_r = Vec3::new(-0.075, -0.035, 0.045);
                Self::push_solid_triangle_two_sided(
                    out_solids,
                    shoulder_mat,
                    c0,
                    c_l,
                    c_r,
                    prop_fill,
                );
                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    c0,
                    c_l,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    c0,
                    c_r,
                    0.005 * s,
                    0.005 * s,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    shoulder_mat,
                    c_l,
                    c_r,
                    0.0045 * s,
                    0.0045 * s,
                    line_light,
                );

                // ANCORA 4: Gonna geometrica trapezoidale 3D a superfici piene (occulta l'interno coscia con lo Z-buffer!)
                let sk_top_lf = Vec3::new(0.08, 0.0, 0.025);
                let sk_top_rf = Vec3::new(-0.08, 0.0, 0.025);
                let sk_top_lb = Vec3::new(0.08, 0.0, -0.025);
                let sk_top_rb = Vec3::new(-0.08, 0.0, -0.025);

                let sk_bot_lf = Vec3::new(0.135, -0.12, 0.050);
                let sk_bot_rf = Vec3::new(-0.135, -0.12, 0.050);
                let sk_bot_lb = Vec3::new(0.135, -0.12, -0.050);
                let sk_bot_rb = Vec3::new(-0.135, -0.12, -0.050);

                // 4 facce trapezoidali piene della gonna (fronte, retro, fianco sinistro, fianco destro) + chiusura superiore
                Self::push_solid_quad_two_sided(
                    out_solids, pelvis_mat, sk_top_rf, sk_top_lf, sk_bot_lf, sk_bot_rf, prop_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids, pelvis_mat, sk_top_lb, sk_top_rb, sk_bot_rb, sk_bot_lb, prop_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids,
                    pelvis_mat,
                    sk_top_lf,
                    sk_top_lb,
                    sk_bot_lb,
                    sk_bot_lf,
                    prop_dark_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids,
                    pelvis_mat,
                    sk_top_rb,
                    sk_top_rf,
                    sk_bot_rf,
                    sk_bot_rb,
                    prop_dark_fill,
                );
                Self::push_solid_quad_two_sided(
                    out_solids,
                    pelvis_mat,
                    sk_top_rf,
                    sk_top_lf,
                    sk_top_lb,
                    sk_top_rb,
                    prop_dark_fill,
                );

                // Spigoli chiari della gonna
                for (a, b) in [
                    (sk_top_lf, sk_bot_lf),
                    (sk_top_rf, sk_bot_rf),
                    (sk_top_lb, sk_bot_lb),
                    (sk_top_rb, sk_bot_rb),
                    (sk_bot_lf, sk_bot_rf),
                    (sk_bot_lb, sk_bot_rb),
                    (sk_bot_lf, sk_bot_lb),
                    (sk_bot_rf, sk_bot_rb),
                ] {
                    Self::push_local_line(
                        out_segments,
                        pelvis_mat,
                        a,
                        b,
                        0.0048 * s,
                        0.0048 * s,
                        line_light,
                    );
                }
            }
            CharacterKind::Dog => {}
        }

        // Rimuove eventuali pallini/sferette alle estremità dei segmenti dei personaggi
        let mut idx = seg_start_idx;
        while idx < out_segments.len() {
            if out_segments[idx].end_and_thickness[3] == 0.0 {
                out_segments.remove(idx);
            } else {
                out_segments[idx].start_and_radius[3] = 0.0;
                idx += 1;
            }
        }
    }

    /// Disegna la testa sferica 3D del cagnolino e le sue ancore visive:
    /// - Musetto piramidale sporgente a superficie piena + tartufo in punta
    /// - Orecchie triangolari geometriche a superficie piena
    /// - Occhi ed espressioni (inclusa linguetta quando è calmo/felice!)
    /// - Collare geometrico intorno al collo
    /// - Codina a lama/zig-zag che scodinzola sul nodo DOG_TAIL
    #[allow(clippy::too_many_arguments)]
    fn append_dog_head_and_anchors(
        &self,
        expression: Expression,
        opts: RenderOptions,
        s: f32,
        s_dot: f32,
        line_light: [f32; 4],
        accent_line: [f32; 4],
        head_surface: [f32; 4],
        prop_fill: [f32; 4],
        _prop_dark_fill: [f32; 4],
        out_segments: &mut Vec<GpuSegmentInstance>,
        out_solids: &mut Vec<SolidVertex>,
    ) {
        let head_mat = self.joints[joint_idx::HEAD_CENTER].world_matrix;
        let _neck_mat = self.joints[joint_idx::NECK].world_matrix;
        let head_r = 0.062;

        // 1. Sfera 3D piena per il cranio del cagnolino (con Z-buffer occlusion)
        Self::push_solid_sphere_mesh(out_solids, head_mat, head_r * 0.985, 14, 20, head_surface);

        if opts.show_head_meridians {
            let ring_steps = 20;
            for step_idx in 0..ring_steps {
                let a0 = (step_idx as f32 / ring_steps as f32) * std::f32::consts::TAU;
                let a1 = ((step_idx + 1) as f32 / ring_steps as f32) * std::f32::consts::TAU;
                let p0_xy = Vec3::new(a0.cos() * head_r, a0.sin() * head_r, 0.0);
                let p1_xy = Vec3::new(a1.cos() * head_r, a1.sin() * head_r, 0.0);
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    p0_xy,
                    p1_xy,
                    0.0045 * s,
                    0.0045 * s,
                    line_light,
                );

                let p0_yz = Vec3::new(0.0, a0.sin() * head_r, a0.cos() * head_r);
                let p1_yz = Vec3::new(0.0, a1.sin() * head_r, a1.cos() * head_r);
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    p0_yz,
                    p1_yz,
                    0.0032 * s,
                    0.0032 * s,
                    accent_line,
                );

                let p0_xz = Vec3::new(a0.cos() * head_r, 0.0, a0.sin() * head_r);
                let p1_xz = Vec3::new(a1.cos() * head_r, 0.0, a1.sin() * head_r);
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    p0_xz,
                    p1_xz,
                    0.0032 * s,
                    0.0032 * s,
                    accent_line,
                );
            }
        }

        // 3. ANCORA 2: Orecchie triangolari a punta / piegate ai lati della testa
        let ear_l_base1 = Vec3::new(0.032, 0.050, 0.005);
        let ear_l_base2 = Vec3::new(0.054, 0.026, -0.010);
        let ear_l_tip = Vec3::new(0.072, 0.095, 0.018);

        let ear_r_base1 = Vec3::new(-0.032, 0.050, 0.005);
        let ear_r_base2 = Vec3::new(-0.054, 0.026, -0.010);
        let ear_r_tip = Vec3::new(-0.072, 0.095, 0.018);

        Self::push_solid_triangle_two_sided(
            out_solids,
            head_mat,
            ear_l_base1,
            ear_l_base2,
            ear_l_tip,
            prop_fill,
        );
        Self::push_solid_triangle_two_sided(
            out_solids,
            head_mat,
            ear_r_base2,
            ear_r_base1,
            ear_r_tip,
            prop_fill,
        );

        for (a, b) in [
            (ear_l_base1, ear_l_tip),
            (ear_l_base2, ear_l_tip),
            (ear_l_base1, ear_l_base2),
            (ear_r_base1, ear_r_tip),
            (ear_r_base2, ear_r_tip),
            (ear_r_base1, ear_r_base2),
        ] {
            Self::push_local_line(
                out_segments,
                head_mat,
                a,
                b,
                0.0045 * s,
                0.0045 * s,
                line_light,
            );
        }

        // 4. Occhi ed espressioni del cagnolino
        let project_dog = |x: f32, y: f32, extra_z: f32| -> Vec3 {
            let r_sq = (head_r * head_r - x * x - y * y).max(0.0001);
            Vec3::new(x, y, r_sq.sqrt() + extra_z)
        };
        let eps = 0.003;

        match expression {
            Expression::Calm | Expression::Smirk => {
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_dog(0.024, 0.022, eps),
                    0.0085 * s_dot,
                    line_light,
                );
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_dog(-0.024, 0.022, eps),
                    0.0085 * s_dot,
                    line_light,
                );
            }
            Expression::Angry => {
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_dog(0.012, 0.024, eps),
                    project_dog(0.036, 0.036, eps),
                    0.0048 * s,
                    0.0,
                    line_light,
                );
                Self::push_local_line(
                    out_segments,
                    head_mat,
                    project_dog(-0.012, 0.024, eps),
                    project_dog(-0.036, 0.036, eps),
                    0.0048 * s,
                    0.0,
                    line_light,
                );
            }
            Expression::Surprised => {
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_dog(0.024, 0.024, eps),
                    0.0125 * s_dot,
                    line_light,
                );
                Self::push_local_dot(
                    out_segments,
                    head_mat,
                    project_dog(-0.024, 0.024, eps),
                    0.0125 * s_dot,
                    line_light,
                );
            }
        }

        // Naso del cane: semplice pallino solido attaccato alla sfera della testa
        Self::push_solid_sphere_mesh(
            out_solids,
            head_mat * Mat4::from_translation(Vec3::new(0.0, -0.005, head_r)),
            0.016,
            8,
            8,
            [0.12, 0.12, 0.14, 1.0],
        );
    }

    /// Costruisce una sfera 3D con mesh di triangoli pieni nello spazio del nodo `mat`
    fn push_solid_sphere_mesh(
        out: &mut Vec<SolidVertex>,
        mat: Mat4,
        radius: f32,
        stacks: u32,
        slices: u32,
        color: [f32; 4],
    ) {
        let sph_point = |st: u32, sl: u32| -> (Vec3, Vec3) {
            let phi = (st as f32 / stacks as f32) * std::f32::consts::PI;
            let theta = (sl as f32 / slices as f32) * std::f32::consts::TAU;
            let (sin_p, cos_p) = phi.sin_cos();
            let (sin_t, cos_t) = theta.sin_cos();
            let dir = Vec3::new(sin_p * cos_t, cos_p, sin_p * sin_t);
            let world_p = mat.transform_point3(dir * radius);
            let world_n = mat.transform_vector3(dir).normalize_or_zero();
            (world_p, world_n)
        };

        for st in 0..stacks {
            for sl in 0..slices {
                let (p00, n00) = sph_point(st, sl);
                let (p10, n10) = sph_point(st, sl + 1);
                let (p01, n01) = sph_point(st + 1, sl);
                let (p11, n11) = sph_point(st + 1, sl + 1);

                out.extend_from_slice(&[
                    SolidVertex {
                        world_pos: p00.to_array(),
                        world_normal: n00.to_array(),
                        color,
                    },
                    SolidVertex {
                        world_pos: p01.to_array(),
                        world_normal: n01.to_array(),
                        color,
                    },
                    SolidVertex {
                        world_pos: p10.to_array(),
                        world_normal: n10.to_array(),
                        color,
                    },
                    SolidVertex {
                        world_pos: p10.to_array(),
                        world_normal: n10.to_array(),
                        color,
                    },
                    SolidVertex {
                        world_pos: p01.to_array(),
                        world_normal: n01.to_array(),
                        color,
                    },
                    SolidVertex {
                        world_pos: p11.to_array(),
                        world_normal: n11.to_array(),
                        color,
                    },
                ]);
            }
        }
    }

    /// Aggiunge un triangolo pieno (visibile da entrambi i lati con normale corretta)
    fn push_solid_triangle_two_sided(
        out: &mut Vec<SolidVertex>,
        mat: Mat4,
        a_local: Vec3,
        b_local: Vec3,
        c_local: Vec3,
        color: [f32; 4],
    ) {
        let a = mat.transform_point3(a_local);
        let b = mat.transform_point3(b_local);
        let c = mat.transform_point3(c_local);
        let n = (b - a).cross(c - a).normalize_or_zero();
        let n_arr = n.to_array();
        let neg_n_arr = (-n).to_array();

        // Faccia frontale
        out.extend_from_slice(&[
            SolidVertex {
                world_pos: a.to_array(),
                world_normal: n_arr,
                color,
            },
            SolidVertex {
                world_pos: b.to_array(),
                world_normal: n_arr,
                color,
            },
            SolidVertex {
                world_pos: c.to_array(),
                world_normal: n_arr,
                color,
            },
            // Faccia posteriore
            SolidVertex {
                world_pos: a.to_array(),
                world_normal: neg_n_arr,
                color,
            },
            SolidVertex {
                world_pos: c.to_array(),
                world_normal: neg_n_arr,
                color,
            },
            SolidVertex {
                world_pos: b.to_array(),
                world_normal: neg_n_arr,
                color,
            },
        ]);
    }

    /// Aggiunge un quadrilatero pieno (diviso in 2 triangoli, visibile da entrambi i lati)
    fn push_solid_quad_two_sided(
        out: &mut Vec<SolidVertex>,
        mat: Mat4,
        a: Vec3,
        b: Vec3,
        c: Vec3,
        d: Vec3,
        color: [f32; 4],
    ) {
        Self::push_solid_triangle_two_sided(out, mat, a, b, c, color);
        Self::push_solid_triangle_two_sided(out, mat, a, c, d, color);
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
