use crate::skeleton::{joint_idx, CharacterKind, Skeleton};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimMode {
    Idle,
    Walk,
    Run,
    Jump,
}

impl AnimMode {
    pub const ALL: [AnimMode; 4] = [
        AnimMode::Idle,
        AnimMode::Walk,
        AnimMode::Run,
        AnimMode::Jump,
    ];

    pub fn name(self) -> &'static str {
        match self {
            AnimMode::Idle => "1: Posa Riposo / Respiro (I-Pose)",
            AnimMode::Walk => "2: Camminata Tranquilla",
            AnimMode::Run => "3: Corsa Dinamica",
            AnimMode::Jump => "4: Salto / Esultanza",
        }
    }

    /// Velocità di avanzamento sul terreno in metri al secondo (1.0 unità = 1 metro)
    pub fn ground_speed_mps(self) -> f32 {
        match self {
            AnimMode::Idle => 0.0,
            AnimMode::Walk => 0.65,
            AnimMode::Run => 1.85,
            AnimMode::Jump => 0.90,
        }
    }
}

/// Applica l'animazione procedurale allo scheletro rispettando i gradi di libertà (DOF)
pub fn animate_skeleton(skel: &mut Skeleton, mode: AnimMode, time: f32, phase_offset: f32) {
    skel.reset_pose();
    let t = time + phase_offset;

    if skel.kind == CharacterKind::Dog {
        animate_dog(skel, mode, t);
        return;
    }

    let mut pelvis_offset = Vec3::ZERO;

    match mode {
        AnimMode::Idle => {
            let breath = (t * 2.2).sin();
            let slow_look = (t * 0.9).sin();

            pelvis_offset.y = breath * 0.006;

            skel.set_joint_euler(
                joint_idx::SHOULDER_CENTER,
                Vec3::new(breath * 0.04, slow_look * 0.08, 0.0),
            );
            skel.set_joint_euler(
                joint_idx::NECK,
                Vec3::new(-breath * 0.03, slow_look * 0.18, (t * 1.1).cos() * 0.05),
            );

            // Braccia rilassate lungo i fianchi con leggera apertura naturale
            skel.set_joint_euler(
                joint_idx::SHOULDER_L,
                Vec3::new(breath * 0.04, 0.0, 0.12 + breath * 0.02),
            );
            skel.set_joint_euler(joint_idx::ELBOW_L, Vec3::new(-0.18, 0.0, 0.0));

            skel.set_joint_euler(
                joint_idx::SHOULDER_R,
                Vec3::new(-breath * 0.04, 0.0, -0.12 - breath * 0.02),
            );
            skel.set_joint_euler(joint_idx::ELBOW_R, Vec3::new(-0.18, 0.0, 0.0));

            if skel.kind == CharacterKind::Female {
                skel.set_joint_euler(
                    joint_idx::PONYTAIL,
                    Vec3::new(breath * 0.08, slow_look * 0.12, 0.0),
                );
            }
        }
        AnimMode::Walk => {
            let w = t * 4.2;
            let s = w.sin();
            let c = w.cos();

            // Rimbalzo verticale a frequenza doppia (2 passi per ciclo)
            pelvis_offset.y = (w * 2.0).cos().abs() * 0.022 - 0.01;
            pelvis_offset.x = s * 0.012;

            // Torsione contrapposta busto / bacino
            skel.set_joint_euler(
                joint_idx::PELVIS,
                Vec3::new(0.04, -s * 0.12, c * 0.03),
            );
            skel.set_joint_euler(
                joint_idx::SHOULDER_CENTER,
                Vec3::new(0.06, s * 0.18, -c * 0.04),
            );
            skel.set_joint_euler(joint_idx::NECK, Vec3::new(-0.04, -s * 0.10, 0.0));

            // Gambe (Hip + Knee cerniera 1 DOF solo indietro >= 0)
            let hip_l_pitch = -s * 0.55;
            let hip_r_pitch = s * 0.55;
            let knee_l_bend = (c.max(0.0)) * 0.75 + 0.08;
            let knee_r_bend = ((-c).max(0.0)) * 0.75 + 0.08;

            skel.set_joint_euler(joint_idx::HIP_L, Vec3::new(hip_l_pitch, 0.0, 0.03));
            skel.set_joint_euler(joint_idx::KNEE_L, Vec3::new(knee_l_bend, 0.0, 0.0));
            skel.set_joint_euler(joint_idx::ANKLE_L, Vec3::new(-hip_l_pitch * 0.3, 0.0, 0.0));

            skel.set_joint_euler(joint_idx::HIP_R, Vec3::new(hip_r_pitch, 0.0, -0.03));
            skel.set_joint_euler(joint_idx::KNEE_R, Vec3::new(knee_r_bend, 0.0, 0.0));
            skel.set_joint_euler(joint_idx::ANKLE_R, Vec3::new(-hip_r_pitch * 0.3, 0.0, 0.0));

            // Braccia in controfase rispetto alle gambe
            skel.set_joint_euler(joint_idx::SHOULDER_L, Vec3::new(s * 0.45, 0.0, 0.14));
            skel.set_joint_euler(
                joint_idx::ELBOW_L,
                Vec3::new(-0.25 - ((-s).max(0.0)) * 0.45, 0.0, 0.0),
            );

            skel.set_joint_euler(joint_idx::SHOULDER_R, Vec3::new(-s * 0.45, 0.0, -0.14));
            skel.set_joint_euler(
                joint_idx::ELBOW_R,
                Vec3::new(-0.25 - (s.max(0.0)) * 0.45, 0.0, 0.0),
            );

            if skel.kind == CharacterKind::Female {
                skel.set_joint_euler(
                    joint_idx::PONYTAIL,
                    Vec3::new(0.15 + (w * 2.0).sin() * 0.18, -s * 0.22, 0.0),
                );
            }
        }
        AnimMode::Run => {
            let w = t * 8.5;
            let s = w.sin();
            let c = w.cos();

            // Fase aerea accentuata della corsa
            pelvis_offset.y = (w * 2.0).sin() * 0.045 + 0.01;
            pelvis_offset.z = c * 0.015;

            // Busto inclinato in avanti per lo slancio
            skel.set_joint_euler(
                joint_idx::PELVIS,
                Vec3::new(0.18, -s * 0.22, c * 0.06),
            );
            skel.set_joint_euler(
                joint_idx::SHOULDER_CENTER,
                Vec3::new(0.22, s * 0.32, -c * 0.06),
            );
            skel.set_joint_euler(joint_idx::NECK, Vec3::new(-0.25, -s * 0.18, 0.0));

            // Falcata ampia delle gambe
            let hip_l = -s * 1.05;
            let hip_r = s * 1.05;
            let knee_l = ((c + 0.3).max(0.0)) * 1.35 + 0.15;
            let knee_r = (((-c) + 0.3).max(0.0)) * 1.35 + 0.15;

            skel.set_joint_euler(joint_idx::HIP_L, Vec3::new(hip_l, 0.0, 0.04));
            skel.set_joint_euler(joint_idx::KNEE_L, Vec3::new(knee_l, 0.0, 0.0));
            skel.set_joint_euler(joint_idx::ANKLE_L, Vec3::new(-s * 0.4, 0.0, 0.0));

            skel.set_joint_euler(joint_idx::HIP_R, Vec3::new(hip_r, 0.0, -0.04));
            skel.set_joint_euler(joint_idx::KNEE_R, Vec3::new(knee_r, 0.0, 0.0));
            skel.set_joint_euler(joint_idx::ANKLE_R, Vec3::new(s * 0.4, 0.0, 0.0));

            // Braccia piegate a ~90 gradi che pompano energicamente
            skel.set_joint_euler(joint_idx::SHOULDER_L, Vec3::new(s * 0.95, 0.0, 0.22));
            skel.set_joint_euler(joint_idx::ELBOW_L, Vec3::new(-1.35 - c * 0.25, 0.0, 0.0));

            skel.set_joint_euler(joint_idx::SHOULDER_R, Vec3::new(-s * 0.95, 0.0, -0.22));
            skel.set_joint_euler(joint_idx::ELBOW_R, Vec3::new(-1.35 + c * 0.25, 0.0, 0.0));

            if skel.kind == CharacterKind::Female {
                // La coda di cavallo sventola con oscillazione secondaria vivace
                skel.set_joint_euler(
                    joint_idx::PONYTAIL,
                    Vec3::new(0.45 + (w * 2.0 - 0.6).sin() * 0.42, -s * 0.35, 0.0),
                );
            }
        }
        AnimMode::Jump => {
            let w = t * 3.4;
            let phase = w.sin(); // -1 (caricamento squat) -> +1 (apice salto in aria)
            let air = phase.max(0.0);
            let crouch = (-phase).max(0.0);

            pelvis_offset.y = air * 0.22 - crouch * 0.11;

            skel.set_joint_euler(
                joint_idx::SHOULDER_CENTER,
                Vec3::new(crouch * 0.35 - air * 0.18, 0.0, 0.0),
            );
            skel.set_joint_euler(
                joint_idx::NECK,
                Vec3::new(-crouch * 0.20 - air * 0.15, (t * 1.5).sin() * 0.12, 0.0),
            );

            // Braccia che si spalancano verso l'alto durante il salto
            let arm_lift = air * 2.35 - crouch * 0.4;
            skel.set_joint_euler(
                joint_idx::SHOULDER_L,
                Vec3::new(-arm_lift * 0.7, 0.0, 0.25 + air * 0.95),
            );
            skel.set_joint_euler(
                joint_idx::ELBOW_L,
                Vec3::new(-0.35 - crouch * 0.8 - air * 0.25, 0.0, 0.0),
            );

            skel.set_joint_euler(
                joint_idx::SHOULDER_R,
                Vec3::new(-arm_lift * 0.7, 0.0, -0.25 - air * 0.95),
            );
            skel.set_joint_euler(
                joint_idx::ELBOW_R,
                Vec3::new(-0.35 - crouch * 0.8 - air * 0.25, 0.0, 0.0),
            );

            // Gambe piegate nello squat e raccolte dinamicamente in volo
            let hip_bend = -crouch * 0.85 - air * 0.45;
            let knee_bend = crouch * 1.45 + air * 0.85;
            skel.set_joint_euler(joint_idx::HIP_L, Vec3::new(hip_bend, 0.0, air * 0.18));
            skel.set_joint_euler(joint_idx::KNEE_L, Vec3::new(knee_bend, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::ANKLE_L,
                Vec3::new(-crouch * 0.45 + air * 0.4, 0.0, 0.0),
            );

            skel.set_joint_euler(
                joint_idx::HIP_R,
                Vec3::new(hip_bend * 0.7, 0.0, -air * 0.18),
            );
            skel.set_joint_euler(joint_idx::KNEE_R, Vec3::new(knee_bend * 0.8, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::ANKLE_R,
                Vec3::new(-crouch * 0.45 + air * 0.4, 0.0, 0.0),
            );

            if skel.kind == CharacterKind::Female {
                skel.set_joint_euler(
                    joint_idx::PONYTAIL,
                    Vec3::new(0.25 - phase * 0.45, 0.0, 0.0),
                );
            }
        }
    }

    skel.update_kinematics(pelvis_offset);
}

/// Animazione procedurale quadrupede per il cagnolino stilizzato:
/// - Idle: respiro + scodinzolio allegro + testa che osserva curiosa
/// - Walk: passo/trotto quadrupede diagonale (ant. SX + post. DX in fase)
/// - Run: galoppo rapido con flessione della schiena e orecchie/coda tese
/// - Jump: balzo giocoso sulle zampe posteriori con scodinzolio veloce
fn animate_dog(skel: &mut Skeleton, mode: AnimMode, t: f32) {
    let mut pelvis_offset = Vec3::ZERO;

    match mode {
        AnimMode::Idle => {
            let breath = (t * 3.2).sin();
            let head_tilt = (t * 1.4).sin();
            let wag = (t * 9.5).sin();

            pelvis_offset.y = breath * 0.004;

            skel.set_joint_euler(
                joint_idx::SHOULDER_CENTER,
                Vec3::new(breath * 0.03, head_tilt * 0.05, 0.0),
            );
            // Il cagnolino inclina la testa in modo curioso
            skel.set_joint_euler(
                joint_idx::NECK,
                Vec3::new(breath * 0.04, head_tilt * 0.22, (t * 1.8).cos() * 0.14),
            );
            // Scodinzolio continuo
            skel.set_joint_euler(
                joint_idx::DOG_TAIL,
                Vec3::new(0.15, wag * 0.45, wag * 0.25),
            );
        }
        AnimMode::Walk => {
            // Trotto quadrupede diagonale:
            // Coppia diagonale A = Ant. Sinistra (SHOULDER_L) + Post. Destra (HIP_R)
            // Coppia diagonale B = Ant. Destra (SHOULDER_R) + Post. Sinistra (HIP_L)
            let w = t * 6.0;
            let s = w.sin();
            let c = w.cos();

            pelvis_offset.y = (w * 2.0).cos().abs() * 0.014 - 0.005;

            skel.set_joint_euler(
                joint_idx::PELVIS,
                Vec3::new(0.0, s * 0.06, c * 0.03),
            );
            skel.set_joint_euler(
                joint_idx::SHOULDER_CENTER,
                Vec3::new(0.0, -s * 0.08, -c * 0.03),
            );
            skel.set_joint_euler(
                joint_idx::NECK,
                Vec3::new((w * 2.0).sin() * 0.06, s * 0.08, 0.0),
            );

            // Anteriore SX (s) e Anteriore DX (-s)
            skel.set_joint_euler(joint_idx::SHOULDER_L, Vec3::new(-s * 0.48, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::ELBOW_L,
                Vec3::new((c.max(0.0)) * 0.55, 0.0, 0.0),
            );
            skel.set_joint_euler(joint_idx::SHOULDER_R, Vec3::new(s * 0.48, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::ELBOW_R,
                Vec3::new(((-c).max(0.0)) * 0.55, 0.0, 0.0),
            );

            // Posteriore SX (-s, opposto a Ant. SX) e Posteriore DX (s, in fase con Ant. SX)
            skel.set_joint_euler(joint_idx::HIP_L, Vec3::new(s * 0.48, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::KNEE_L,
                Vec3::new(-((-c).max(0.0)) * 0.55, 0.0, 0.0),
            );
            skel.set_joint_euler(joint_idx::HIP_R, Vec3::new(-s * 0.48, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::KNEE_R,
                Vec3::new(-(c.max(0.0)) * 0.55, 0.0, 0.0),
            );

            let wag = (t * 11.0).sin();
            skel.set_joint_euler(
                joint_idx::DOG_TAIL,
                Vec3::new(0.10, wag * 0.50, wag * 0.20),
            );
        }
        AnimMode::Run => {
            // Galoppo veloce: le zampe anteriori spingono insieme in controfase rispetto alle posteriori,
            // con la spina dorsale che si inarca e si distende!
            let w = t * 10.5;
            let s = w.sin();
            let c = w.cos();

            pelvis_offset.y = c.max(-0.3) * 0.038 + 0.01;
            pelvis_offset.z = s * 0.015;

            // Beccheggio del corpo e flessione della spina dorsale durante il galoppo
            skel.set_joint_euler(joint_idx::PELVIS, Vec3::new(-s * 0.22, 0.0, 0.0));
            skel.set_joint_euler(joint_idx::SHOULDER_CENTER, Vec3::new(s * 0.32, 0.0, 0.0));
            skel.set_joint_euler(joint_idx::NECK, Vec3::new(-s * 0.18 + 0.12, 0.0, 0.0));

            // Zampe anteriori (leggermente sfasate tra loro come nel galoppo vero)
            let front_l = (w + 0.25).sin();
            let front_r = (w - 0.25).sin();
            skel.set_joint_euler(joint_idx::SHOULDER_L, Vec3::new(-front_l * 0.85, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::ELBOW_L,
                Vec3::new(((w + 0.25).cos().max(0.0)) * 0.85, 0.0, 0.0),
            );
            skel.set_joint_euler(joint_idx::SHOULDER_R, Vec3::new(-front_r * 0.85, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::ELBOW_R,
                Vec3::new(((w - 0.25).cos().max(0.0)) * 0.85, 0.0, 0.0),
            );

            // Zampe posteriori in controfase rispetto alle anteriori
            let hind_l = (w + std::f32::consts::PI - 0.2).sin();
            let hind_r = (w + std::f32::consts::PI + 0.2).sin();
            skel.set_joint_euler(joint_idx::HIP_L, Vec3::new(-hind_l * 0.90, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::KNEE_L,
                Vec3::new(-((-hind_l).max(0.0)) * 0.75, 0.0, 0.0),
            );
            skel.set_joint_euler(joint_idx::HIP_R, Vec3::new(-hind_r * 0.90, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::KNEE_R,
                Vec3::new(-((-hind_r).max(0.0)) * 0.75, 0.0, 0.0),
            );

            // Coda tesa all'indietro che oscilla con la corsa
            skel.set_joint_euler(
                joint_idx::DOG_TAIL,
                Vec3::new(-0.35 + c * 0.25, (t * 14.0).sin() * 0.25, 0.0),
            );
        }
        AnimMode::Jump => {
            // Balzo giocoso: si impenna verso l'alto guardando i padroni e scodinzolando fortissimo!
            let w = t * 4.2;
            let phase = w.sin();
            let air = phase.max(0.0);
            let crouch = (-phase).max(0.0);

            pelvis_offset.y = air * 0.16 - crouch * 0.05;

            // Durante il salto solleva il petto verso l'alto (-pitch su Pelvis)
            skel.set_joint_euler(
                joint_idx::PELVIS,
                Vec3::new(-air * 0.55 + crouch * 0.18, 0.0, 0.0),
            );
            skel.set_joint_euler(
                joint_idx::SHOULDER_CENTER,
                Vec3::new(-air * 0.20 + crouch * 0.15, 0.0, 0.0),
            );
            skel.set_joint_euler(
                joint_idx::NECK,
                Vec3::new(air * 0.35 - crouch * 0.15, (t * 3.0).sin() * 0.15, 0.0),
            );

            // Zampe anteriori protese in avanti quando salta
            skel.set_joint_euler(
                joint_idx::SHOULDER_L,
                Vec3::new(-air * 0.85 + crouch * 0.45, 0.0, air * 0.15),
            );
            skel.set_joint_euler(joint_idx::ELBOW_L, Vec3::new(crouch * 0.75 + air * 0.35, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::SHOULDER_R,
                Vec3::new(-air * 0.85 + crouch * 0.45, 0.0, -air * 0.15),
            );
            skel.set_joint_euler(joint_idx::ELBOW_R, Vec3::new(crouch * 0.75 + air * 0.35, 0.0, 0.0));

            // Zampe posteriori estese nello slancio
            skel.set_joint_euler(
                joint_idx::HIP_L,
                Vec3::new(air * 0.75 - crouch * 0.55, 0.0, 0.0),
            );
            skel.set_joint_euler(joint_idx::KNEE_L, Vec3::new(-crouch * 0.85, 0.0, 0.0));
            skel.set_joint_euler(
                joint_idx::HIP_R,
                Vec3::new(air * 0.75 - crouch * 0.55, 0.0, 0.0),
            );
            skel.set_joint_euler(joint_idx::KNEE_R, Vec3::new(-crouch * 0.85, 0.0, 0.0));

            let wag = (t * 16.0).sin();
            skel.set_joint_euler(
                joint_idx::DOG_TAIL,
                Vec3::new(0.25, wag * 0.65, wag * 0.35),
            );
        }
    }

    skel.update_kinematics(pelvis_offset);
}
