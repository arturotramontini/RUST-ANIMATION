use crate::skeleton::{GpuSegmentInstance, SolidVertex};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const CORRIDOR_WIDTH_M: f64 = 2.5;
pub const WALL_THICKNESS_M: f64 = 0.5;
pub const WALL_HEIGHT_M: f32 = 2.5;
pub const CELL_PITCH_M: f64 = CORRIDOR_WIDTH_M + WALL_THICKNESS_M; // 3.0 metri
/// Raggio di ingombro FISSO del personaggio da fermo (indipendente dal fattore di ingrandimento `scale`!)
pub const FIXED_CHARACTER_COLLISION_RADIUS_M: f64 = 0.16;

/// Materiale visivo di un singolo blocco di muro del labirinto
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WallMaterial {
    #[default]
    Hedge,     // Siepe verde classica
    Brick,     // Mattoni terracotta
    Stone,     // Pietra grigia
    Wood,      // Legno caldo
    Sandstone, // Arenaria / tufo chiaro
    Slate,     // Ardesia scura
}

impl WallMaterial {
    pub fn from_index(idx: usize) -> Self {
        match idx % 6 {
            0 => Self::Hedge,
            1 => Self::Brick,
            2 => Self::Stone,
            3 => Self::Wood,
            4 => Self::Sandstone,
            _ => Self::Slate,
        }
    }

    /// Restituisce `(top_color, side_color_a, side_color_b, outline_color)`
    pub fn palette(&self) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
        match self {
            Self::Hedge => (
                [0.16, 0.38, 0.17, 1.0],
                [0.12, 0.30, 0.13, 1.0],
                [0.14, 0.33, 0.15, 1.0],
                [0.06, 0.16, 0.07, 1.0],
            ),
            Self::Brick => (
                [0.52, 0.24, 0.17, 1.0],
                [0.62, 0.27, 0.18, 1.0],
                [0.56, 0.23, 0.16, 1.0],
                [0.26, 0.10, 0.07, 1.0],
            ),
            Self::Stone => (
                [0.52, 0.54, 0.56, 1.0],
                [0.44, 0.46, 0.49, 1.0],
                [0.48, 0.50, 0.53, 1.0],
                [0.20, 0.21, 0.23, 1.0],
            ),
            Self::Wood => (
                [0.46, 0.30, 0.16, 1.0],
                [0.53, 0.35, 0.19, 1.0],
                [0.48, 0.31, 0.17, 1.0],
                [0.22, 0.13, 0.06, 1.0],
            ),
            Self::Sandstone => (
                [0.78, 0.69, 0.50, 1.0],
                [0.73, 0.63, 0.45, 1.0],
                [0.68, 0.59, 0.42, 1.0],
                [0.36, 0.30, 0.19, 1.0],
            ),
            Self::Slate => (
                [0.22, 0.25, 0.30, 1.0],
                [0.25, 0.29, 0.35, 1.0],
                [0.21, 0.24, 0.29, 1.0],
                [0.09, 0.10, 0.13, 1.0],
            ),
        }
    }
}

/// Figura geometrica dipinta su alcuni muri del labirinto
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometricShape {
    Circle,
    Triangle,
    Diamond,
    Hexagon,
    Star,
    ConcentricRings,
}

impl GeometricShape {
    pub fn from_index(idx: usize) -> Self {
        match idx % 6 {
            0 => Self::Circle,
            1 => Self::Triangle,
            2 => Self::Diamond,
            3 => Self::Hexagon,
            4 => Self::Star,
            _ => Self::ConcentricRings,
        }
    }
}

/// Dipinto geometrico applicato su una o entrambe le facce lunghe di un muro
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WallPainting {
    pub shape: GeometricShape,
    pub bg_color: [f32; 4],
    pub fg_color: [f32; 4],
    pub accent_color: [f32; 4],
    /// Bit 0 = faccia positiva (+Z o +X), Bit 1 = faccia negativa (-Z o -X)
    pub face_mask: u8,
}

/// Singolo blocco rettangolare (AABB 2D sul piano XZ + altezza variabile) di un muro del labirinto
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct HedgeWallBox {
    pub min_x: f64,
    pub max_x: f64,
    pub min_z: f64,
    pub max_z: f64,
    pub height: f32,
    #[serde(default)]
    pub wall_id: usize,
    #[serde(default)]
    pub material: WallMaterial,
    #[serde(default)]
    pub painting: Option<WallPainting>,
}

impl HedgeWallBox {
    /// Verifica se un punto `(px, pz)` con raggio `radius` collide con questo blocco di siepe
    pub fn collides_circle(&self, px: f64, pz: f64, radius: f64) -> bool {
        let closest_x = px.clamp(self.min_x, self.max_x);
        let closest_z = pz.clamp(self.min_z, self.max_z);
        let dx = px - closest_x;
        let dz = pz - closest_z;
        (dx * dx + dz * dz) < (radius * radius)
    }

    pub fn dist_sq_to_point(&self, px: f64, pz: f64) -> f64 {
        let closest_x = px.clamp(self.min_x, self.max_x);
        let closest_z = pz.clamp(self.min_z, self.max_z);
        let dx = px - closest_x;
        let dz = pz - closest_z;
        dx * dx + dz * dz
    }
}

/// Uscita sul perimetro del labirinto (possono essercene 1, 2, 3 o 4 a caso!)
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct MazeExit {
    pub cell_r: usize,
    pub cell_c: usize,
    /// Lato perimetrale: 'N', 'S', 'E', 'W'
    pub side: char,
    /// Centro della cella di uscita nel mondo
    pub world_pos: (f64, f64),
    /// Punto appena fuori dal varco dell'uscita
    pub outside_pos: (f64, f64),
}

/// Configurazione e geometria persistente del Labirinto di Siepi
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HedgeMaze {
    /// Se il labirinto è attivo e visibile nella scena
    pub enabled: bool,
    /// Se mostrare i contorni (spigoli) dei muri di siepe
    #[serde(default = "default_true_bool")]
    pub show_wall_outlines: bool,
    /// Se mostrare la traccia luminosa suggerita verso l'uscita (pulsante ON/OFF per pigri :) )
    #[serde(default)]
    pub show_exit_hint: bool,
    /// Se mostrare il semaforo/indicatore (rettangolino AZZURRO = la direzione presa può portare a un'uscita,
    /// ROSSO = vicolo cieco / ostacolo) + la distanza residua lungo il percorso fino all'uscita
    #[serde(default = "default_true_bool")]
    pub show_direction_exit_aid: bool,
    /// Lato Est-Ovest richiesto dall'utente in metri
    pub requested_width_ew_m: f64,
    /// Lato Nord-Sud richiesto dall'utente in metri
    pub requested_length_ns_m: f64,
    /// Numero effettivo di colonne di celle (corridoi Est-Ovest)
    pub cols: usize,
    /// Numero effettivo di righe di celle (corridoi Nord-Sud)
    pub rows: usize,
    /// Dimensioni effettive esterne del labirinto in metri (inclusi i muri perimetrali da 0.5m)
    pub actual_width_ew_m: f64,
    pub actual_length_ns_m: f64,
    /// Punto nel mondo (X, Z) in cui è stato generato l'ingresso/cella iniziale del labirinto
    /// (dove partono i personaggi!)
    pub start_anchor_pos: (f64, f64),
    /// Centro della prima uscita (mantenuto per retrocompatibilità JSON)
    pub exit_pos: (f64, f64),
    /// Lista di tutte le uscite generate casualmente (da 1 a 4 uscite!)
    #[serde(default)]
    pub exits: Vec<MazeExit>,
    /// Coordinate angolo Sud-Ovest esterno del labirinto
    #[serde(default)]
    pub origin_sw_pos: (f64, f64),
    /// Seme casuale usato per la generazione
    pub seed: u64,
    /// Numero di stanze ampie senza muri create casualmente in questo labirinto
    #[serde(default)]
    pub open_zones_count: usize,
    /// Dimensione massima in celle delle stanze create (per info UI)
    #[serde(default)]
    pub largest_room_desc: String,
    /// Numero approssimativo di percorsi alternativi validi verso le uscite
    #[serde(default = "default_one")]
    pub distinct_routes_count: usize,
    /// Griglia dei muri orizzontali (`rows + 1` x `cols`) per il calcolo del percorso suggerito
    #[serde(default)]
    pub h_walls: Vec<Vec<bool>>,
    /// Griglia dei muri verticali (`rows` x `cols + 1`) per il calcolo del percorso suggerito
    #[serde(default)]
    pub v_walls: Vec<Vec<bool>>,
    /// Lista dei blocchi AABB che compongono tutti i muri di siepe ortogonali
    pub walls: Vec<HedgeWallBox>,
}

fn default_one() -> usize {
    1
}

fn default_true_bool() -> bool {
    true
}

impl Default for HedgeMaze {
    fn default() -> Self {
        let mut m = Self {
            enabled: true,
            show_wall_outlines: true,
            show_exit_hint: false,
            show_direction_exit_aid: true,
            requested_width_ew_m: 10.0,
            requested_length_ns_m: 10.0,
            cols: 3,
            rows: 3,
            actual_width_ew_m: 9.5,
            actual_length_ns_m: 9.5,
            start_anchor_pos: (0.0, 0.0),
            exit_pos: (0.0, 6.0),
            exits: Vec::new(),
            origin_sw_pos: (-4.75, -1.75),
            seed: 12345,
            open_zones_count: 0,
            largest_room_desc: String::new(),
            distinct_routes_count: 1,
            h_walls: Vec::new(),
            v_walls: Vec::new(),
            walls: Vec::new(),
        };
        m.generate((0.0, 0.0), 12345);
        m
    }
}

/// Semplice PRNG deterministico (SplitMix64) per generare labirinti riproducibili e salvabili in JSON
struct Rng64 {
    state: u64,
}

impl Rng64 {
    fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E3779B97F4A7C15),
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut z = self.state;
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }
}

impl HedgeMaze {
    /// Calcola il numero di celle (corridoi da 2.5m + muri da 0.5m) a partire dalla misura in metri
    pub fn meters_to_cells(meters: f64) -> usize {
        let clamped = meters.clamp(6.5, 180.0);
        let c = ((clamped - WALL_THICKNESS_M) / CELL_PITCH_M).round() as isize;
        c.clamp(2, 60) as usize
    }

    /// Genera un nuovo labirinto ortogonale (senza muri a 45°) con:
    /// - corridoi di larghezza MINIMA 2,5 m (`CORRIDOR_WIDTH_M`)
    /// - muri di siepe spessi 0,5 m (`WALL_THICKNESS_M`) e alti 2,5 m (`WALL_HEIGHT_M`)
    /// - più stanze interne e anche stanze grandi (da 2x2 = 5,5m fino a 3x3 = 8,5m, 4x4 = 11,5m, 5x5 = 14,5m e 6x6 = 17,5m!)
    /// - da 1 a 4 uscite casuali sul perimetro (Nord, Est, Ovest) e percorsi multipli
    /// - linea rossa lungo il muro Nord
    /// - punto di partenza centrato su `start_anchor_pos` (dove partono i personaggi!)
    pub fn generate(&mut self, start_anchor_pos: (f64, f64), seed: u64) {
        self.cols = Self::meters_to_cells(self.requested_width_ew_m);
        self.rows = Self::meters_to_cells(self.requested_length_ns_m);
        self.actual_width_ew_m = self.cols as f64 * CELL_PITCH_M + WALL_THICKNESS_M;
        self.actual_length_ns_m = self.rows as f64 * CELL_PITCH_M + WALL_THICKNESS_M;
        self.start_anchor_pos = start_anchor_pos;
        self.seed = seed;
        self.enabled = true;

        let cols = self.cols;
        let rows = self.rows;
        let start_c = cols / 2;
        let start_r = 0usize; // Cella iniziale sul bordo Sud dove partono i personaggi

        let mut h_walls = vec![vec![true; cols]; rows + 1];
        let mut v_walls = vec![vec![true; cols + 1]; rows];
        let mut visited = vec![vec![false; cols]; rows];
        let mut cleared_pillars = vec![vec![false; cols + 1]; rows + 1];

        let mut rng = Rng64::new(seed);
        let mut stack: Vec<(usize, usize)> = Vec::with_capacity(cols * rows);
        visited[start_r][start_c] = true;
        stack.push((start_r, start_c));

        // 1. Spanning Tree base (Recursive Backtracker / DFS)
        while let Some(&(cr, cc)) = stack.last() {
            let mut neighbors: Vec<(usize, usize, char)> = Vec::with_capacity(4);
            if cr + 1 < rows && !visited[cr + 1][cc] {
                neighbors.push((cr + 1, cc, 'N'));
            }
            if cr > 0 && !visited[cr - 1][cc] {
                neighbors.push((cr - 1, cc, 'S'));
            }
            if cc + 1 < cols && !visited[cr][cc + 1] {
                neighbors.push((cr, cc + 1, 'E'));
            }
            if cc > 0 && !visited[cr][cc - 1] {
                neighbors.push((cr, cc - 1, 'W'));
            }

            if neighbors.is_empty() {
                stack.pop();
            } else {
                let pick = rng.next_usize(neighbors.len());
                let (nr, nc, dir) = neighbors[pick];
                match dir {
                    'N' => h_walls[cr + 1][cc] = false,
                    'S' => h_walls[cr][cc] = false,
                    'E' => v_walls[cr][cc + 1] = false,
                    'W' => v_walls[cr][cc] = false,
                    _ => {}
                }
                visited[nr][nc] = true;
                stack.push((nr, nc));
            }
        }

        // Apriamo l'ingresso a Sud della cella iniziale `(0, start_c)`
        h_walls[0][start_c] = false;

        // Coordinate nel mondo:
        // Il centro della cella iniziale `(start_r = 0, start_c)` coincide con `start_anchor_pos`!
        let start_cell_local_x =
            WALL_THICKNESS_M + (start_c as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        let start_cell_local_z =
            WALL_THICKNESS_M + (start_r as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;

        let origin_x = start_anchor_pos.0 - start_cell_local_x;
        let origin_z = start_anchor_pos.1 - start_cell_local_z;
        self.origin_sw_pos = (origin_x, origin_z);

        // 2. CREAZIONE CASUALE DI PIÙ STANZE E ANCHE STANZE GRANDI (senza muri interni né pilastri!)
        //    Dimensioni possibili adattate alla grandezza del labirinto:
        //    - 2x2 celle (5,5m x 5,5m)
        //    - 2x3 / 3x2 celle (5,5m x 8,5m)
        //    - 3x3 celle (8,5m x 8,5m)
        //    - 3x4 / 4x3 celle (8,5m x 11,5m)
        //    - 4x4 celle (11,5m x 11,5m)
        //    - 4x5 / 5x4 / 5x5 celle (fino a 14,5m x 14,5m)
        //    - 6x6 celle (17,5m x 17,5m nei labirinti molto grandi!)
        self.open_zones_count = 0;
        let mut max_room_area = 0usize;
        let mut max_room_dims = (0usize, 0usize);

        if cols >= 3 && rows >= 3 {
            let total_cells = cols * rows;
            let min_rooms = if total_cells >= 36 {
                3
            } else if total_cells >= 16 {
                2
            } else {
                1
            };
            let max_rooms = ((total_cells as f64) / 5.5).ceil().clamp(2.0, 32.0) as usize;
            let num_rooms = min_rooms + rng.next_usize(max_rooms.saturating_sub(min_rooms) + 1);

            let max_allowed_h = (rows.saturating_sub(1)).clamp(2, 6);
            let max_allowed_w = (cols.saturating_sub(1)).clamp(2, 6);

            for i in 0..num_rooms {
                // Garantiamo che almeno una stanza sia "grande" (vicina al massimo consentito dal labirinto)
                let (rh, rw) = if i == 0 && max_allowed_h >= 3 && max_allowed_w >= 3 {
                    let big_h = (max_allowed_h.min(5)).max(3);
                    let big_w = (max_allowed_w.min(5)).max(3);
                    (
                        (big_h - rng.next_usize(2)).max(2),
                        (big_w - rng.next_usize(2)).max(2),
                    )
                } else {
                    let h = 2 + rng.next_usize(max_allowed_h - 1);
                    let w = 2 + rng.next_usize(max_allowed_w - 1);
                    (h, w)
                };

                let rh = rh.min(rows).max(2);
                let rw = rw.min(cols).max(2);
                if rows < rh || cols < rw {
                    continue;
                }
                let r0 = rng.next_usize(rows - rh + 1);
                let c0 = rng.next_usize(cols - rw + 1);

                // Rimuoviamo tutti i muri interni e i pilastri interni della stanza `(r0..r0+rh, c0..c0+rw)`
                for r in r0..(r0 + rh) {
                    for c in c0..(c0 + rw - 1) {
                        v_walls[r][c + 1] = false;
                    }
                }
                for r in r0..(r0 + rh - 1) {
                    for c in c0..(c0 + rw) {
                        h_walls[r + 1][c] = false;
                    }
                }
                for r in (r0 + 1)..(r0 + rh) {
                    for c in (c0 + 1)..(c0 + rw) {
                        cleared_pillars[r][c] = true;
                    }
                }

                if rh * rw > max_room_area {
                    max_room_area = rh * rw;
                    max_room_dims = (rw, rh);
                }
                self.open_zones_count += 1;
            }
        }

        if max_room_area > 0 {
            let w_m = (max_room_dims.0 as f64) * CELL_PITCH_M - WALL_THICKNESS_M;
            let h_m = (max_room_dims.1 as f64) * CELL_PITCH_M - WALL_THICKNESS_M;
            self.largest_room_desc = format!("{:.1}x{:.1}m", w_m, h_m);
        } else {
            self.largest_room_desc = "-".to_string();
        }

        // 3. USCITE MULTIPLE CASUALI (1, 2, 3 oppure 4 uscite sul perimetro!)
        let num_exits = 1 + rng.next_usize(4); // 1, 2, 3 o 4 uscite a caso!
        let mut exit_candidates: Vec<(usize, usize, char)> = Vec::new();
        for c in 0..cols {
            exit_candidates.push((rows - 1, c, 'N'));
        }
        for r in 1..rows {
            exit_candidates.push((r, cols - 1, 'E'));
            exit_candidates.push((r, 0, 'W'));
        }
        for i in (1..exit_candidates.len()).rev() {
            let j = rng.next_usize(i + 1);
            exit_candidates.swap(i, j);
        }

        self.exits.clear();
        // Prima uscita sempre sul lato Nord
        let main_exit_c = cols / 2;
        h_walls[rows][main_exit_c] = false;
        let main_center = self.cell_center_world(rows - 1, main_exit_c);
        self.exits.push(MazeExit {
            cell_r: rows - 1,
            cell_c: main_exit_c,
            side: 'N',
            world_pos: main_center,
            outside_pos: (main_center.0, main_center.1 + CORRIDOR_WIDTH_M * 0.6),
        });
        self.exit_pos = main_center;

        for (er, ec, side) in exit_candidates {
            if self.exits.len() >= num_exits {
                break;
            }
            let too_close = self.exits.iter().any(|e| {
                let dr = (e.cell_r as isize - er as isize).abs();
                let dc = (e.cell_c as isize - ec as isize).abs();
                dr + dc < 2
            });
            if too_close {
                continue;
            }
            match side {
                'N' => h_walls[rows][ec] = false,
                'E' => v_walls[er][cols] = false,
                'W' => v_walls[er][0] = false,
                _ => {}
            }
            let center = self.cell_center_world(er, ec);
            let outside_pos = match side {
                'N' => (center.0, center.1 + CORRIDOR_WIDTH_M * 0.6),
                'E' => (center.0 + CORRIDOR_WIDTH_M * 0.6, center.1),
                'W' => (center.0 - CORRIDOR_WIDTH_M * 0.6, center.1),
                _ => (center.0, center.1 - CORRIDOR_WIDTH_M * 0.6),
            };
            self.exits.push(MazeExit {
                cell_r: er,
                cell_c: ec,
                side,
                world_pos: center,
                outside_pos,
            });
        }

        // 4. PERCORSI MULTIPLI CASUALI VERSO LE USCITE
        let desired_routes = (1 + rng.next_usize(3)).max(self.exits.len().min(3));
        self.distinct_routes_count = self.exits.len();

        if desired_routes > 1 && (cols * rows) >= 6 {
            let mut closed_internal: Vec<(bool, usize, usize)> = Vec::new();
            for r in 1..rows {
                for c in 0..cols {
                    if h_walls[r][c] {
                        closed_internal.push((true, r, c));
                    }
                }
            }
            for r in 0..rows {
                for c in 1..cols {
                    if v_walls[r][c] {
                        closed_internal.push((false, r, c));
                    }
                }
            }
            for i in (1..closed_internal.len()).rev() {
                let j = rng.next_usize(i + 1);
                closed_internal.swap(i, j);
            }

            let extra_loops = (desired_routes - 1) + (cols.min(rows) / 5);
            let mut opened = 0usize;
            for (is_h, r, c) in closed_internal {
                if opened >= extra_loops {
                    break;
                }
                if is_h {
                    h_walls[r][c] = false;
                } else {
                    v_walls[r][c] = false;
                }
                opened += 1;
            }
            self.distinct_routes_count = desired_routes.max(self.exits.len());
        }

        self.h_walls = h_walls.clone();
        self.v_walls = v_walls.clone();
        self.walls.clear();

        // Helper locali per generare altezze, materiali e dipinti geometrici casuali
        // ma coerenti (non tutti uguali, ma neanche tutti necessariamente diversi!)
        let mut prev_height = WALL_HEIGHT_M;
        let mut prev_material = WallMaterial::Hedge;
        let mut next_wall_id = 1usize;

        let pick_height_and_material =
            |rng: &mut Rng64, prev_h: &mut f32, prev_m: &mut WallMaterial| -> (f32, WallMaterial) {
                // 35% di probabilità di mantenere lo stesso materiale del muro precedente
                let mat = if rng.next_usize(100) < 35 {
                    *prev_m
                } else {
                    WallMaterial::from_index(rng.next_usize(6))
                };
                // 35% di probabilità di mantenere la stessa altezza del muro precedente
                let h = if rng.next_usize(100) < 35 {
                    *prev_h
                } else {
                    let tier = rng.next_usize(100);
                    let frac = (rng.next_usize(100) as f32) / 100.0;
                    if tier < 25 {
                        // Muro più basso (1.15m - 1.60m)
                        1.15 + frac * 0.45
                    } else if tier < 70 {
                        // Altezza standard (2.30m - 2.65m)
                        2.30 + frac * 0.35
                    } else {
                        // Muro più alto (3.10m - 4.20m)
                        3.10 + frac * 1.10
                    }
                };
                *prev_h = h;
                *prev_m = mat;
                (h, mat)
            };

        let maybe_painting =
            |rng: &mut Rng64, length_m: f64, height_m: f32| -> Option<WallPainting> {
                if length_m < 1.8 || height_m < 1.75 || rng.next_usize(100) >= 35 {
                    return None;
                }
                let bg_palettes: [[f32; 4]; 5] = [
                    [0.95, 0.92, 0.84, 1.0], // Avorio caldo
                    [0.14, 0.16, 0.22, 1.0], // Blu notte
                    [0.92, 0.88, 0.78, 1.0], // Pergamena
                    [0.18, 0.20, 0.19, 1.0], // Antracite
                    [0.88, 0.93, 0.95, 1.0], // Azzurro ghiaccio
                ];
                let fg_palettes: [[f32; 4]; 6] = [
                    [0.88, 0.22, 0.18, 1.0], // Rosso vermiglio
                    [0.18, 0.52, 0.86, 1.0], // Blu cobalto
                    [0.94, 0.68, 0.12, 1.0], // Giallo ocra/oro
                    [0.18, 0.68, 0.42, 1.0], // Verde smeraldo
                    [0.72, 0.26, 0.76, 1.0], // Viola
                    [0.95, 0.42, 0.16, 1.0], // Arancione
                ];
                let bg_idx = rng.next_usize(bg_palettes.len());
                let fg_idx = rng.next_usize(fg_palettes.len());
                let acc_idx = (fg_idx + 1 + rng.next_usize(fg_palettes.len() - 1)) % fg_palettes.len();
                let face_mask = match rng.next_usize(3) {
                    0 => 0b01,
                    1 => 0b10,
                    _ => 0b11,
                };
                Some(WallPainting {
                    shape: GeometricShape::from_index(rng.next_usize(6)),
                    bg_color: bg_palettes[bg_idx],
                    fg_color: fg_palettes[fg_idx],
                    accent_color: fg_palettes[acc_idx],
                    face_mask,
                })
            };

        // 5. Costruiamo i muri orizzontali (Est-Ovest) dividendoli in tratti di 1..3 celle
        //    così anche lungo lo stesso corridoio si possono alternare altezze e materiali diversi
        for (r, row_walls) in h_walls.iter().enumerate() {
            let z0 = origin_z + (r as f64) * CELL_PITCH_M;
            let z1 = z0 + WALL_THICKNESS_M;
            let mut c = 0usize;
            while c < cols {
                if row_walls[c] {
                    let c_start = c;
                    let max_run = 1 + rng.next_usize(3); // 1, 2 o 3 celle per tratto
                    while c + 1 < cols && row_walls[c + 1] && (c - c_start + 1) < max_run {
                        c += 1;
                    }
                    let c_end = c;
                    let x0 = if cleared_pillars[r][c_start] {
                        origin_x + (c_start as f64) * CELL_PITCH_M + WALL_THICKNESS_M
                    } else {
                        origin_x + (c_start as f64) * CELL_PITCH_M
                    };
                    let x1 = if cleared_pillars[r][c_end + 1] {
                        origin_x + ((c_end + 1) as f64) * CELL_PITCH_M
                    } else {
                        origin_x + ((c_end + 1) as f64) * CELL_PITCH_M + WALL_THICKNESS_M
                    };
                    if x1 > x0 + 0.01 {
                        let (height, material) =
                            pick_height_and_material(&mut rng, &mut prev_height, &mut prev_material);
                        let painting = maybe_painting(&mut rng, x1 - x0, height);
                        self.walls.push(HedgeWallBox {
                            min_x: x0,
                            max_x: x1,
                            min_z: z0,
                            max_z: z1,
                            height,
                            wall_id: next_wall_id,
                            material,
                            painting,
                        });
                        next_wall_id += 1;
                    }
                }
                c += 1;
            }
        }

        // 6. Costruiamo i muri verticali (Nord-Sud) dividendoli in tratti di 1..3 celle
        for c in 0..=cols {
            let x0 = origin_x + (c as f64) * CELL_PITCH_M;
            let x1 = x0 + WALL_THICKNESS_M;
            let mut r = 0usize;
            while r < rows {
                if v_walls[r][c] {
                    let r_start = r;
                    let max_run = 1 + rng.next_usize(3); // 1, 2 o 3 celle per tratto
                    while r + 1 < rows && v_walls[r + 1][c] && (r - r_start + 1) < max_run {
                        r += 1;
                    }
                    let r_end = r;
                    let z0 = if cleared_pillars[r_start][c] {
                        origin_z + (r_start as f64) * CELL_PITCH_M + WALL_THICKNESS_M
                    } else {
                        origin_z + (r_start as f64) * CELL_PITCH_M
                    };
                    let z1 = if cleared_pillars[r_end + 1][c] {
                        origin_z + ((r_end + 1) as f64) * CELL_PITCH_M
                    } else {
                        origin_z + ((r_end + 1) as f64) * CELL_PITCH_M + WALL_THICKNESS_M
                    };
                    if z1 > z0 + 0.01 {
                        let (height, material) =
                            pick_height_and_material(&mut rng, &mut prev_height, &mut prev_material);
                        let painting = maybe_painting(&mut rng, z1 - z0, height);
                        self.walls.push(HedgeWallBox {
                            min_x: x0,
                            max_x: x1,
                            min_z: z0,
                            max_z: z1,
                            height,
                            wall_id: next_wall_id,
                            material,
                            painting,
                        });
                        next_wall_id += 1;
                    }
                }
                r += 1;
            }
        }
    }

    /// Centro nel mondo `(X, Z)` della cella `(r, c)`
    pub fn cell_center_world(&self, r: usize, c: usize) -> (f64, f64) {
        let cx =
            self.origin_sw_pos.0 + WALL_THICKNESS_M + (c as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        let cz =
            self.origin_sw_pos.1 + WALL_THICKNESS_M + (r as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        (cx, cz)
    }

    /// Converte una posizione nel mondo `(wx, wz)` nella cella `(r, c)` più vicina del labirinto
    pub fn world_to_clamped_cell(&self, wx: f64, wz: f64) -> (usize, usize) {
        let rel_x = wx - (self.origin_sw_pos.0 + WALL_THICKNESS_M);
        let rel_z = wz - (self.origin_sw_pos.1 + WALL_THICKNESS_M);
        let c = (rel_x / CELL_PITCH_M).floor() as isize;
        let r = (rel_z / CELL_PITCH_M).floor() as isize;
        let cc = c.clamp(0, (self.cols.saturating_sub(1)) as isize) as usize;
        let rr = r.clamp(0, (self.rows.saturating_sub(1)) as isize) as usize;
        (rr, cc)
    }

    pub fn effective_exits(&self) -> Vec<MazeExit> {
        if !self.exits.is_empty() {
            self.exits.clone()
        } else if self.rows > 0 && self.cols > 0 {
            let er = self.rows - 1;
            let ec = self.cols / 2;
            let c = self.cell_center_world(er, ec);
            vec![MazeExit {
                cell_r: er,
                cell_c: ec,
                side: 'N',
                world_pos: c,
                outside_pos: (c.0, c.1 + CORRIDOR_WIDTH_M * 0.6),
            }]
        } else {
            Vec::new()
        }
    }

    /// Calcola con BFS il percorso più breve (lista di punti `(X, Z)` nel mondo)
    /// dalla posizione attuale `from_world_pos` fino alla PIÙ VICINA delle uscite del labirinto!
    pub fn compute_shortest_path_to_exit(&self, from_world_pos: (f64, f64)) -> Vec<(f64, f64)> {
        if !self.enabled
            || self.cols == 0
            || self.rows == 0
            || self.h_walls.len() != self.rows + 1
            || self.v_walls.len() != self.rows
        {
            return Vec::new();
        }

        let exits = self.effective_exits();
        if exits.is_empty() {
            return Vec::new();
        }

        let (start_r, start_c) = self.world_to_clamped_cell(from_world_pos.0, from_world_pos.1);

        let mut visited = vec![vec![false; self.cols]; self.rows];
        let mut parent: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; self.cols]; self.rows];
        let mut queue: VecDeque<(usize, usize)> = VecDeque::new();

        visited[start_r][start_c] = true;
        queue.push_back((start_r, start_c));

        let mut found_exit: Option<MazeExit> = None;

        while let Some((cr, cc)) = queue.pop_front() {
            if let Some(&ex) = exits.iter().find(|e| e.cell_r == cr && e.cell_c == cc) {
                found_exit = Some(ex);
                break;
            }
            if cr + 1 < self.rows && !self.h_walls[cr + 1][cc] && !visited[cr + 1][cc] {
                visited[cr + 1][cc] = true;
                parent[cr + 1][cc] = Some((cr, cc));
                queue.push_back((cr + 1, cc));
            }
            if cr > 0 && !self.h_walls[cr][cc] && !visited[cr - 1][cc] {
                visited[cr - 1][cc] = true;
                parent[cr - 1][cc] = Some((cr, cc));
                queue.push_back((cr - 1, cc));
            }
            if cc + 1 < self.cols && !self.v_walls[cr][cc + 1] && !visited[cr][cc + 1] {
                visited[cr][cc + 1] = true;
                parent[cr][cc + 1] = Some((cr, cc));
                queue.push_back((cr, cc + 1));
            }
            if cc > 0 && !self.v_walls[cr][cc] && !visited[cr][cc - 1] {
                visited[cr][cc - 1] = true;
                parent[cr][cc - 1] = Some((cr, cc));
                queue.push_back((cr, cc - 1));
            }
        }

        let target_exit = match found_exit {
            Some(ex) => ex,
            None => return Vec::new(),
        };

        let mut cells_rev = Vec::new();
        let mut cur = (target_exit.cell_r, target_exit.cell_c);
        cells_rev.push(cur);
        while cur != (start_r, start_c) {
            if let Some(p) = parent[cur.0][cur.1] {
                cur = p;
                cells_rev.push(cur);
            } else {
                break;
            }
        }
        cells_rev.reverse();

        let mut pts = Vec::with_capacity(cells_rev.len() + 2);
        pts.push(from_world_pos);
        for (r, c) in cells_rev {
            pts.push(self.cell_center_world(r, c));
        }
        pts.push(target_exit.outside_pos);
        pts
    }

    /// Calcola con BFS il percorso fino al punto `to_world_pos` cliccato nel mondo,
    /// oppure fino al punto raggiungibile più vicino se `to_world_pos` non è raggiungibile.
    /// Restituisce `(waypoints, exact_reachable)`.
    pub fn compute_path_to_point(
        &self,
        from_world_pos: (f64, f64),
        to_world_pos: (f64, f64),
    ) -> (Vec<(f64, f64)>, bool) {
        if !self.enabled
            || self.cols == 0
            || self.rows == 0
            || self.h_walls.len() != self.rows + 1
            || self.v_walls.len() != self.rows
        {
            return (vec![to_world_pos], true);
        }

        let (start_r, start_c) = self.world_to_clamped_cell(from_world_pos.0, from_world_pos.1);
        let (goal_r, goal_c) = self.world_to_clamped_cell(to_world_pos.0, to_world_pos.1);

        let mut visited = vec![vec![false; self.cols]; self.rows];
        let mut parent: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; self.cols]; self.rows];
        let mut queue: VecDeque<(usize, usize)> = VecDeque::new();

        visited[start_r][start_c] = true;
        queue.push_back((start_r, start_c));

        let mut best_cell = (start_r, start_c);
        let center0 = self.cell_center_world(start_r, start_c);
        let mut best_dist_sq =
            (center0.0 - to_world_pos.0).powi(2) + (center0.1 - to_world_pos.1).powi(2);

        let mut reached_goal = false;

        while let Some((cr, cc)) = queue.pop_front() {
            let c_pos = self.cell_center_world(cr, cc);
            let d2 = (c_pos.0 - to_world_pos.0).powi(2) + (c_pos.1 - to_world_pos.1).powi(2);
            if d2 < best_dist_sq {
                best_dist_sq = d2;
                best_cell = (cr, cc);
            }

            if cr == goal_r && cc == goal_c {
                reached_goal = true;
                break;
            }

            if cr + 1 < self.rows && !self.h_walls[cr + 1][cc] && !visited[cr + 1][cc] {
                visited[cr + 1][cc] = true;
                parent[cr + 1][cc] = Some((cr, cc));
                queue.push_back((cr + 1, cc));
            }
            if cr > 0 && !self.h_walls[cr][cc] && !visited[cr - 1][cc] {
                visited[cr - 1][cc] = true;
                parent[cr - 1][cc] = Some((cr, cc));
                queue.push_back((cr - 1, cc));
            }
            if cc + 1 < self.cols && !self.v_walls[cr][cc + 1] && !visited[cr][cc + 1] {
                visited[cr][cc + 1] = true;
                parent[cr][cc + 1] = Some((cr, cc));
                queue.push_back((cr, cc + 1));
            }
            if cc > 0 && !self.v_walls[cr][cc] && !visited[cr][cc - 1] {
                visited[cr][cc - 1] = true;
                parent[cr][cc - 1] = Some((cr, cc));
                queue.push_back((cr, cc - 1));
            }
        }

        let target_cell = if reached_goal {
            (goal_r, goal_c)
        } else {
            best_cell
        };

        let mut rev_cells = Vec::new();
        let mut cur = Some(target_cell);
        while let Some((r, c)) = cur {
            rev_cells.push((r, c));
            if r == start_r && c == start_c {
                break;
            }
            cur = parent[r][c];
        }
        rev_cells.reverse();

        let mut waypoints: Vec<(f64, f64)> = Vec::with_capacity(rev_cells.len() + 1);
        for &(r, c) in rev_cells.iter().skip(1) {
            waypoints.push(self.cell_center_world(r, c));
        }

        let min_x = self.origin_sw_pos.0;
        let max_x = self.origin_sw_pos.0 + self.actual_width_ew_m;
        let min_z = self.origin_sw_pos.1;
        let max_z = self.origin_sw_pos.1 + self.actual_length_ns_m;
        let clamped_goal = (
            to_world_pos.0.clamp(min_x + 0.25, max_x - 0.25),
            to_world_pos.1.clamp(min_z + 0.25, max_z - 0.25),
        );

        let exact_reachable = reached_goal
            && !self.check_collision(
                clamped_goal.0,
                clamped_goal.1,
                FIXED_CHARACTER_COLLISION_RADIUS_M + 0.04,
            );

        if exact_reachable {
            if !waypoints.is_empty() {
                waypoints.pop();
            }
            waypoints.push(clamped_goal);
        } else if waypoints.is_empty() {
            waypoints.push(self.cell_center_world(target_cell.0, target_cell.1));
        }

        (waypoints, exact_reachable)
    }

    /// Valuta se la direzione di marcia attuale `heading_yaw` dalla posizione `from_world_pos`
    /// può portare a una qualsiasi delle uscite del labirinto (senza dover tornare indietro dalla cella attuale)
    /// e calcola la distanza in metri per arrivare all'uscita!
    pub fn evaluate_direction_to_exit(
        &self,
        from_world_pos: (f64, f64),
        heading_yaw: f32,
    ) -> (bool, f64) {
        if !self.enabled
            || self.cols == 0
            || self.rows == 0
            || self.h_walls.len() != self.rows + 1
            || self.v_walls.len() != self.rows
        {
            let dx = self.exit_pos.0 - from_world_pos.0;
            let dz = self.exit_pos.1 - from_world_pos.1;
            return (true, (dx * dx + dz * dz).sqrt());
        }

        let exits = self.effective_exits();
        let (cur_r, cur_c) = self.world_to_clamped_cell(from_world_pos.0, from_world_pos.1);

        let shortest_pts = self.compute_shortest_path_to_exit(from_world_pos);
        let mut shortest_dist_m = 0.0_f64;
        for pair in shortest_pts.windows(2) {
            let dx = pair[1].0 - pair[0].0;
            let dz = pair[1].1 - pair[0].1;
            shortest_dist_m += (dx * dx + dz * dz).sqrt();
        }

        let (sin_y, cos_y) = (heading_yaw as f64).sin_cos();

        if let Some(ex) = exits.iter().find(|e| e.cell_r == cur_r && e.cell_c == cur_c) {
            let (out_dx, out_dz) = match ex.side {
                'N' => (0.0, 1.0),
                'S' => (0.0, -1.0),
                'E' => (1.0, 0.0),
                'W' => (-1.0, 0.0),
                _ => (0.0, 1.0),
            };
            if sin_y * out_dx + cos_y * out_dz > 0.35 {
                let dx = ex.outside_pos.0 - from_world_pos.0;
                let dz = ex.outside_pos.1 - from_world_pos.1;
                return (true, (dx * dx + dz * dz).sqrt());
            }
        }

        let (_, blocked_immediately) = self.resolve_movement(
            from_world_pos,
            sin_y * 0.25,
            cos_y * 0.25,
            heading_yaw as f64,
        );
        if blocked_immediately {
            return (false, shortest_dist_m);
        }

        let dirs: [(isize, isize, f64, f64, bool); 4] = [
            (
                1,
                0,
                0.0,
                1.0,
                cur_r + 1 < self.rows && !self.h_walls[cur_r + 1][cur_c],
            ),
            (
                -1,
                0,
                0.0,
                -1.0,
                cur_r > 0 && !self.h_walls[cur_r][cur_c],
            ),
            (
                0,
                1,
                1.0,
                0.0,
                cur_c + 1 < self.cols && !self.v_walls[cur_r][cur_c + 1],
            ),
            (
                0,
                -1,
                -1.0,
                0.0,
                cur_c > 0 && !self.v_walls[cur_r][cur_c],
            ),
        ];

        let mut best_forward_steps: Option<usize> = None;

        for &(dr, dc, dir_x, dir_z, is_open) in &dirs {
            let dot = sin_y * dir_x + cos_y * dir_z;
            if dot < 0.50 || !is_open {
                continue;
            }
            let nr = (cur_r as isize + dr) as usize;
            let nc = (cur_c as isize + dc) as usize;

            let mut visited = vec![vec![false; self.cols]; self.rows];
            visited[cur_r][cur_c] = true;
            visited[nr][nc] = true;

            let mut queue: VecDeque<(usize, usize, usize)> = VecDeque::new();
            queue.push_back((nr, nc, 1));

            while let Some((r, c, steps)) = queue.pop_front() {
                if exits.iter().any(|e| e.cell_r == r && e.cell_c == c) {
                    best_forward_steps = Some(
                        best_forward_steps
                            .map(|prev| prev.min(steps))
                            .unwrap_or(steps),
                    );
                    break;
                }
                if r + 1 < self.rows && !self.h_walls[r + 1][c] && !visited[r + 1][c] {
                    visited[r + 1][c] = true;
                    queue.push_back((r + 1, c, steps + 1));
                }
                if r > 0 && !self.h_walls[r][c] && !visited[r - 1][c] {
                    visited[r - 1][c] = true;
                    queue.push_back((r - 1, c, steps + 1));
                }
                if c + 1 < self.cols && !self.v_walls[r][c + 1] && !visited[r][c + 1] {
                    visited[r][c + 1] = true;
                    queue.push_back((r, c + 1, steps + 1));
                }
                if c > 0 && !self.v_walls[r][c] && !visited[r][c - 1] {
                    visited[r][c - 1] = true;
                    queue.push_back((r, c - 1, steps + 1));
                }
            }
        }

        if let Some(steps) = best_forward_steps {
            let cur_center = self.cell_center_world(cur_r, cur_c);
            let dist_to_center = ((from_world_pos.0 - cur_center.0).powi(2)
                + (from_world_pos.1 - cur_center.1).powi(2))
            .sqrt();
            let forward_dist_m =
                (steps as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5 - dist_to_center * 0.5;
            (true, forward_dist_m.max(shortest_dist_m))
        } else {
            (false, shortest_dist_m)
        }
    }

    #[allow(dead_code)]
    /// Verifica se la posizione `(px, pz)` con raggio `radius` collide con almeno un muro di siepe
    pub fn check_collision(&self, px: f64, pz: f64, radius: f64) -> bool {
        if !self.enabled {
            return false;
        }
        self.walls.iter().any(|w| w.collides_circle(px, pz, radius))
    }

    /// Risolve lo spostamento da `cur_pos` di `(dx, dz)` con ingombro fisso da fermo e wall-sliding.
    pub fn resolve_movement(
        &self,
        cur_pos: (f64, f64),
        dx: f64,
        dz: f64,
        heading_yaw: f64,
    ) -> ((f64, f64), bool) {
        if !self.enabled {
            return ((cur_pos.0 + dx, cur_pos.1 + dz), false);
        }

        let r = FIXED_CHARACTER_COLLISION_RADIUS_M;

        let is_step_blocked = |cx: f64, cz: f64, nx: f64, nz: f64| -> bool {
            for w in &self.walls {
                if w.collides_circle(nx, nz, r) {
                    let cur_d2 = w.dist_sq_to_point(cx, cz);
                    let next_d2 = w.dist_sq_to_point(nx, nz);
                    if next_d2 < cur_d2 - 1e-9 {
                        return true;
                    }
                }
            }
            false
        };

        let probe_x = cur_pos.0 + heading_yaw.sin() * 0.06;
        let probe_z = cur_pos.1 + heading_yaw.cos() * 0.06;

        if dx.abs() < 1e-9 && dz.abs() < 1e-9 {
            let blocked_front = is_step_blocked(cur_pos.0, cur_pos.1, probe_x, probe_z);
            return (cur_pos, blocked_front);
        }

        let full_x = cur_pos.0 + dx;
        let full_z = cur_pos.1 + dz;
        if !is_step_blocked(cur_pos.0, cur_pos.1, full_x, full_z) {
            return ((full_x, full_z), false);
        }

        let can_slide_x =
            dx.abs() > 1e-7 && !is_step_blocked(cur_pos.0, cur_pos.1, full_x, cur_pos.1);
        let can_slide_z =
            dz.abs() > 1e-7 && !is_step_blocked(cur_pos.0, cur_pos.1, cur_pos.0, full_z);

        if can_slide_x && (!can_slide_z || dx.abs() >= dz.abs()) {
            return ((full_x, cur_pos.1), false);
        }
        if can_slide_z {
            return ((cur_pos.0, full_z), false);
        }

        (cur_pos, true)
    }

    /// Genera i vertici 3D solidi (`out_solids`) e i bordi/spigoli sottili (`out_segments`)
    /// per tutti i muri di siepe, la linea ROSSA lungo il muro Nord,
    /// i fari di tutte le uscite e la traccia gialla suggerita verso l'uscita più vicina.
    pub fn append_gpu_geometry(
        &self,
        ref_world_pos: (f64, f64),
        out_segments: &mut Vec<GpuSegmentInstance>,
        out_solids: &mut Vec<SolidVertex>,
    ) {
        if !self.enabled {
            return;
        }

        let cull_radius = 650.0_f64;
        let detail_cull_radius = 130.0_f64;

        let push_quad = |solids: &mut Vec<SolidVertex>,
                         p0: [f32; 3],
                         p1: [f32; 3],
                         p2: [f32; 3],
                         p3: [f32; 3],
                         normal: [f32; 3],
                         color: [f32; 4]| {
            solids.extend_from_slice(&[
                SolidVertex {
                    world_pos: p0,
                    world_normal: normal,
                    color,
                },
                SolidVertex {
                    world_pos: p1,
                    world_normal: normal,
                    color,
                },
                SolidVertex {
                    world_pos: p2,
                    world_normal: normal,
                    color,
                },
                SolidVertex {
                    world_pos: p0,
                    world_normal: normal,
                    color,
                },
                SolidVertex {
                    world_pos: p2,
                    world_normal: normal,
                    color,
                },
                SolidVertex {
                    world_pos: p3,
                    world_normal: normal,
                    color,
                },
            ]);
        };

        let push_tri = |solids: &mut Vec<SolidVertex>,
                        p0: [f32; 3],
                        p1: [f32; 3],
                        p2: [f32; 3],
                        normal: [f32; 3],
                        color: [f32; 4]| {
            solids.extend_from_slice(&[
                SolidVertex {
                    world_pos: p0,
                    world_normal: normal,
                    color,
                },
                SolidVertex {
                    world_pos: p1,
                    world_normal: normal,
                    color,
                },
                SolidVertex {
                    world_pos: p2,
                    world_normal: normal,
                    color,
                },
            ]);
        };

        let face_pt = |origin: [f32; 3], right: [f32; 3], u: f32, v: f32| -> [f32; 3] {
            [
                origin[0] + right[0] * u,
                origin[1] + v,
                origin[2] + right[2] * u,
            ]
        };

        let push_face_quad = |solids: &mut Vec<SolidVertex>,
                              origin: [f32; 3],
                              right: [f32; 3],
                              normal: [f32; 3],
                              u0: f32,
                              v0: f32,
                              u1: f32,
                              v1: f32,
                              color: [f32; 4]| {
            push_quad(
                solids,
                face_pt(origin, right, u0, v0),
                face_pt(origin, right, u1, v0),
                face_pt(origin, right, u1, v1),
                face_pt(origin, right, u0, v1),
                normal,
                color,
            );
        };

        let push_face_ngon = |solids: &mut Vec<SolidVertex>,
                              origin: [f32; 3],
                              right: [f32; 3],
                              normal: [f32; 3],
                              cu: f32,
                              cv: f32,
                              radius: f32,
                              sides: usize,
                              rot_rad: f32,
                              color: [f32; 4]| {
            let center = face_pt(origin, right, cu, cv);
            for i in 0..sides {
                let a0 = rot_rad + (i as f32) * std::f32::consts::TAU / (sides as f32);
                let a1 = rot_rad + ((i + 1) as f32) * std::f32::consts::TAU / (sides as f32);
                let p0 = face_pt(origin, right, cu + radius * a0.cos(), cv + radius * a0.sin());
                let p1 = face_pt(origin, right, cu + radius * a1.cos(), cv + radius * a1.sin());
                push_tri(solids, center, p0, p1, normal, color);
            }
        };

        // Disegna un numero intero (es. 1..999) centrato in `(cu, cv)` sulla faccia del muro
        let push_wall_number = |solids: &mut Vec<SolidVertex>,
                                origin: [f32; 3],
                                right: [f32; 3],
                                normal: [f32; 3],
                                cu: f32,
                                cv: f32,
                                num: usize| {
            let s = num.to_string();
            let digits = s.as_bytes();
            let digit_w = 0.13_f32;
            let digit_h = 0.22_f32;
            let gap = 0.045_f32;
            let stroke = 0.026_f32;
            let total_w = (digits.len() as f32) * digit_w
                + ((digits.len().saturating_sub(1)) as f32) * gap;

            // Targhetta scura di sfondo per garantire massima leggibilità su qualsiasi materiale
            let pad_x = 0.065_f32;
            let pad_y = 0.05_f32;
            push_face_quad(
                solids,
                origin,
                right,
                normal,
                cu - total_w * 0.5 - pad_x,
                cv - digit_h * 0.5 - pad_y,
                cu + total_w * 0.5 + pad_x,
                cv + digit_h * 0.5 + pad_y,
                [0.10, 0.11, 0.13, 1.0],
            );

            // Spostamento leggermente più esterno per i segmenti delle cifre
            let fg_origin = [
                origin[0] + normal[0] * 0.003,
                origin[1],
                origin[2] + normal[2] * 0.003,
            ];
            let digit_col = [0.98, 0.94, 0.72, 1.0];

            // Maschera 7-segmenti: bit 0=top, 1=top-right, 2=bot-right, 3=bot, 4=bot-left, 5=top-left, 6=mid
            for (di, &ch) in digits.iter().enumerate() {
                let mask: u8 = match ch {
                    b'0' => 0b0111111,
                    b'1' => 0b0000110,
                    b'2' => 0b1011011,
                    b'3' => 0b1001111,
                    b'4' => 0b1100110,
                    b'5' => 0b1101101,
                    b'6' => 0b1111101,
                    b'7' => 0b0000111,
                    b'8' => 0b1111111,
                    b'9' => 0b1101111,
                    _ => 0,
                };
                let x_left = cu - total_w * 0.5 + (di as f32) * (digit_w + gap);
                let x_right = x_left + digit_w;
                let y_bot = cv - digit_h * 0.5;
                let y_mid = cv;
                let y_top = cv + digit_h * 0.5;

                if mask & (1 << 0) != 0 {
                    push_face_quad(solids, fg_origin, right, normal, x_left, y_top - stroke, x_right, y_top, digit_col);
                }
                if mask & (1 << 1) != 0 {
                    push_face_quad(solids, fg_origin, right, normal, x_right - stroke, y_mid - stroke * 0.5, x_right, y_top, digit_col);
                }
                if mask & (1 << 2) != 0 {
                    push_face_quad(solids, fg_origin, right, normal, x_right - stroke, y_bot, x_right, y_mid + stroke * 0.5, digit_col);
                }
                if mask & (1 << 3) != 0 {
                    push_face_quad(solids, fg_origin, right, normal, x_left, y_bot, x_right, y_bot + stroke, digit_col);
                }
                if mask & (1 << 4) != 0 {
                    push_face_quad(solids, fg_origin, right, normal, x_left, y_bot, x_left + stroke, y_mid + stroke * 0.5, digit_col);
                }
                if mask & (1 << 5) != 0 {
                    push_face_quad(solids, fg_origin, right, normal, x_left, y_mid - stroke * 0.5, x_left + stroke, y_top, digit_col);
                }
                if mask & (1 << 6) != 0 {
                    push_face_quad(solids, fg_origin, right, normal, x_left, y_mid - stroke * 0.5, x_right, y_mid + stroke * 0.5, digit_col);
                }
            }
        };

        // 1. Muri del labirinto (altezze variabili, materiali diversi, dipinti geometrici e numerazione visibile)
        for (idx, w) in self.walls.iter().enumerate() {
            let cx = (w.min_x + w.max_x) * 0.5;
            let cz = (w.min_z + w.max_z) * 0.5;
            let half_lx = (w.max_x - w.min_x) * 0.5;
            let half_lz = (w.max_z - w.min_z) * 0.5;
            let dist_x = (cx - ref_world_pos.0).abs() - half_lx;
            let dist_z = (cz - ref_world_pos.1).abs() - half_lz;
            if dist_x > cull_radius || dist_z > cull_radius {
                continue;
            }

            let x0 = (w.min_x - ref_world_pos.0) as f32;
            let x1 = (w.max_x - ref_world_pos.0) as f32;
            let z0 = (w.min_z - ref_world_pos.1) as f32;
            let z1 = (w.max_z - ref_world_pos.1) as f32;
            let y0 = 0.0_f32;
            let y1 = w.height;

            let (top_color, side_color_a, side_color_b, edge_outline) = w.material.palette();
            let side_col = if idx % 2 == 0 {
                side_color_a
            } else {
                side_color_b
            };

            push_quad(
                out_solids,
                [x0, y1, z1],
                [x1, y1, z1],
                [x1, y1, z0],
                [x0, y1, z0],
                [0.0, 1.0, 0.0],
                top_color,
            );
            push_quad(
                out_solids,
                [x0, y0, z1],
                [x1, y0, z1],
                [x1, y1, z1],
                [x0, y1, z1],
                [0.0, 0.0, 1.0],
                side_col,
            );
            push_quad(
                out_solids,
                [x1, y0, z0],
                [x0, y0, z0],
                [x0, y1, z0],
                [x1, y1, z0],
                [0.0, 0.0, -1.0],
                side_col,
            );
            push_quad(
                out_solids,
                [x1, y0, z1],
                [x1, y0, z0],
                [x1, y1, z0],
                [x1, y1, z1],
                [1.0, 0.0, 0.0],
                side_col,
            );
            push_quad(
                out_solids,
                [x0, y0, z0],
                [x0, y0, z1],
                [x0, y1, z1],
                [x0, y1, z0],
                [-1.0, 0.0, 0.0],
                side_col,
            );

            // Dettagli visivi ravvicinati (numerazione muro + eventuali dipinti geometrici)
            let is_near_detail = dist_x <= detail_cull_radius && dist_z <= detail_cull_radius;
            if is_near_detail {
                let len_x = x1 - x0;
                let len_z = z1 - z0;
                let is_horizontal = len_x >= len_z;
                let face_len = if is_horizontal { len_x } else { len_z };
                let wall_num = if w.wall_id > 0 { w.wall_id } else { idx + 1 };

                // Definiamo le due facce lunghe del muro: (origin, right, normal, bit_flag)
                let faces: [([f32; 3], [f32; 3], [f32; 3], u8); 2] = if is_horizontal {
                    [
                        ([x0, 0.0, z1 + 0.012], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0b01),
                        ([x1, 0.0, z0 - 0.012], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], 0b10),
                    ]
                } else {
                    [
                        ([x1 + 0.012, 0.0, z1], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], 0b01),
                        ([x0 - 0.012, 0.0, z0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], 0b10),
                    ]
                };

                for &(f_orig, f_right, f_norm, bit_flag) in &faces {
                    // Dipinto geometrico al centro della faccia (se presente e abbastanza spazioso)
                    if let Some(paint) = w.painting {
                        if (paint.face_mask & bit_flag) != 0 && face_len >= 1.5 && y1 >= 1.65 {
                            let p_cu = face_len * 0.5;
                            let p_cv = (y1 * 0.45).clamp(0.75, 1.45);
                            let p_half_w = ((face_len - 0.6) * 0.35).clamp(0.42, 0.75);
                            let p_half_h = ((y1 - 0.7) * 0.32).clamp(0.38, 0.62);

                            // Cornice esterna
                            push_face_quad(
                                out_solids,
                                f_orig,
                                f_right,
                                f_norm,
                                p_cu - p_half_w - 0.04,
                                p_cv - p_half_h - 0.04,
                                p_cu + p_half_w + 0.04,
                                p_cv + p_half_h + 0.04,
                                [0.18, 0.14, 0.10, 1.0],
                            );
                            // Tela di sfondo
                            let canvas_orig = [
                                f_orig[0] + f_norm[0] * 0.004,
                                f_orig[1],
                                f_orig[2] + f_norm[2] * 0.004,
                            ];
                            push_face_quad(
                                out_solids,
                                canvas_orig,
                                f_right,
                                f_norm,
                                p_cu - p_half_w,
                                p_cv - p_half_h,
                                p_cu + p_half_w,
                                p_cv + p_half_h,
                                paint.bg_color,
                            );

                            // Figura geometrica principale + dettaglio interno
                            let fig_orig = [
                                f_orig[0] + f_norm[0] * 0.008,
                                f_orig[1],
                                f_orig[2] + f_norm[2] * 0.008,
                            ];
                            let acc_orig = [
                                f_orig[0] + f_norm[0] * 0.011,
                                f_orig[1],
                                f_orig[2] + f_norm[2] * 0.011,
                            ];
                            let r_fig = p_half_w.min(p_half_h) * 0.72;
                            match paint.shape {
                                GeometricShape::Circle => {
                                    push_face_ngon(out_solids, fig_orig, f_right, f_norm, p_cu, p_cv, r_fig, 20, 0.0, paint.fg_color);
                                    push_face_ngon(out_solids, acc_orig, f_right, f_norm, p_cu, p_cv, r_fig * 0.45, 16, 0.0, paint.accent_color);
                                }
                                GeometricShape::Triangle => {
                                    push_face_ngon(out_solids, fig_orig, f_right, f_norm, p_cu, p_cv - r_fig * 0.12, r_fig * 1.05, 3, std::f32::consts::FRAC_PI_2, paint.fg_color);
                                    push_face_ngon(out_solids, acc_orig, f_right, f_norm, p_cu, p_cv + r_fig * 0.05, r_fig * 0.48, 3, -std::f32::consts::FRAC_PI_2, paint.accent_color);
                                }
                                GeometricShape::Diamond => {
                                    push_face_ngon(out_solids, fig_orig, f_right, f_norm, p_cu, p_cv, r_fig, 4, 0.0, paint.fg_color);
                                    push_face_ngon(out_solids, acc_orig, f_right, f_norm, p_cu, p_cv, r_fig * 0.52, 4, std::f32::consts::FRAC_PI_4, paint.accent_color);
                                }
                                GeometricShape::Hexagon => {
                                    push_face_ngon(out_solids, fig_orig, f_right, f_norm, p_cu, p_cv, r_fig, 6, 0.0, paint.fg_color);
                                    push_face_ngon(out_solids, acc_orig, f_right, f_norm, p_cu, p_cv, r_fig * 0.48, 6, std::f32::consts::FRAC_PI_6, paint.accent_color);
                                }
                                GeometricShape::Star => {
                                    push_face_ngon(out_solids, fig_orig, f_right, f_norm, p_cu, p_cv, r_fig, 3, std::f32::consts::FRAC_PI_2, paint.fg_color);
                                    push_face_ngon(out_solids, fig_orig, f_right, f_norm, p_cu, p_cv, r_fig, 3, -std::f32::consts::FRAC_PI_2, paint.fg_color);
                                    push_face_ngon(out_solids, acc_orig, f_right, f_norm, p_cu, p_cv, r_fig * 0.35, 12, 0.0, paint.accent_color);
                                }
                                GeometricShape::ConcentricRings => {
                                    push_face_ngon(out_solids, fig_orig, f_right, f_norm, p_cu, p_cv, r_fig, 20, 0.0, paint.fg_color);
                                    let mid_orig = [
                                        f_orig[0] + f_norm[0] * 0.010,
                                        f_orig[1],
                                        f_orig[2] + f_norm[2] * 0.010,
                                    ];
                                    push_face_ngon(out_solids, mid_orig, f_right, f_norm, p_cu, p_cv, r_fig * 0.66, 18, 0.0, paint.bg_color);
                                    push_face_ngon(out_solids, acc_orig, f_right, f_norm, p_cu, p_cv, r_fig * 0.36, 16, 0.0, paint.accent_color);
                                }
                            }
                        }
                    }

                    // Numerazione visibile del muro (in alto al centro della faccia, senza sovrapporsi ai dipinti)
                    if face_len >= 0.45 {
                        let num_origin = [
                            f_orig[0] + f_norm[0] * 0.004,
                            f_orig[1],
                            f_orig[2] + f_norm[2] * 0.004,
                        ];
                        let num_y = (y1 - 0.26).clamp(0.45, 2.15);
                        push_wall_number(
                            out_solids,
                            num_origin,
                            f_right,
                            f_norm,
                            face_len * 0.5,
                            num_y,
                            wall_num,
                        );
                    }
                }
            }

            if self.show_wall_outlines {
                let edge_t = -0.00085;
                let corners_top = [
                    [x0, y1, z0],
                    [x1, y1, z0],
                    [x1, y1, z1],
                    [x0, y1, z1],
                ];
                let corners_bot = [
                    [x0, y0, z0],
                    [x1, y0, z0],
                    [x1, y0, z1],
                    [x0, y0, z1],
                ];
                for i in 0..4 {
                    let next = (i + 1) % 4;
                    out_segments.push(GpuSegmentInstance {
                        start_and_radius: [
                            corners_top[i][0],
                            corners_top[i][1],
                            corners_top[i][2],
                            0.0,
                        ],
                        end_and_thickness: [
                            corners_top[next][0],
                            corners_top[next][1],
                            corners_top[next][2],
                            edge_t,
                        ],
                        color: edge_outline,
                    });
                    out_segments.push(GpuSegmentInstance {
                        start_and_radius: [
                            corners_bot[i][0],
                            corners_bot[i][1],
                            corners_bot[i][2],
                            0.0,
                        ],
                        end_and_thickness: [
                            corners_top[i][0],
                            corners_top[i][1],
                            corners_top[i][2],
                            edge_t,
                        ],
                        color: edge_outline,
                    });
                }
            }
        }

        // 2. LINEA ROSSA CHE COSTEGGIA IL MURO A NORD (così si vede immediatamente dove sta il Nord!)
        //    Disegniamo una striscia 3D rossa brillante larga 24 cm a terra subito all'esterno del muro Nord
        //    più una linea cilindrica rossa lungo tutta la lunghezza Est-Ovest del muro Nord!
        let north_x0 = (self.origin_sw_pos.0 - ref_world_pos.0) as f32;
        let north_x1 =
            (self.origin_sw_pos.0 + self.actual_width_ew_m - ref_world_pos.0) as f32;
        let north_wall_outer_z =
            (self.origin_sw_pos.1 + self.actual_length_ns_m - ref_world_pos.1) as f32;
        let strip_z0 = north_wall_outer_z + 0.08;
        let strip_z1 = north_wall_outer_z + 0.32;
        let north_red = [0.98, 0.15, 0.15, 1.0];

        push_quad(
            out_solids,
            [north_x0, 0.035, strip_z1],
            [north_x1, 0.035, strip_z1],
            [north_x1, 0.035, strip_z0],
            [north_x0, 0.035, strip_z0],
            [0.0, 1.0, 0.0],
            north_red,
        );
        out_segments.push(GpuSegmentInstance {
            start_and_radius: [north_x0, 0.05, strip_z0 + 0.12, 0.05],
            end_and_thickness: [north_x1, 0.05, strip_z0 + 0.12, -0.0022],
            color: north_red,
        });

        // 3. Indicatori luminosi verde-oro su TUTTE le uscite del labirinto (1..4 uscite!)
        for ex_item in self.effective_exits() {
            let ex = (ex_item.world_pos.0 - ref_world_pos.0) as f32;
            let ez = (ex_item.world_pos.1 - ref_world_pos.1) as f32;
            if ex.abs() <= cull_radius as f32 && ez.abs() <= cull_radius as f32 {
                let beacon_col = [0.35, 0.95, 0.55, 1.0];
                out_segments.push(GpuSegmentInstance {
                    start_and_radius: [ex, 0.0, ez, 0.04],
                    end_and_thickness: [ex, 2.8, ez, 0.012],
                    color: beacon_col,
                });
                out_segments.push(GpuSegmentInstance {
                    start_and_radius: [ex, 2.8, ez, 0.09],
                    end_and_thickness: [ex, 2.8, ez, 0.0],
                    color: beacon_col,
                });
            }
        }

        // 4. TRACCIA GIALLA SUGGERITA VERSO L'USCITA PIÙ VICINA (se `show_exit_hint` è attivo)
        if self.show_exit_hint {
            let hint_pts = self.compute_shortest_path_to_exit(ref_world_pos);
            let hint_col = [1.0, 0.92, 0.15, 1.0]; // Giallo brillante
            let y_hint = 0.065_f32;
            for pair in hint_pts.windows(2) {
                let x0 = (pair[0].0 - ref_world_pos.0) as f32;
                let z0 = (pair[0].1 - ref_world_pos.1) as f32;
                let x1 = (pair[1].0 - ref_world_pos.0) as f32;
                let z1 = (pair[1].1 - ref_world_pos.1) as f32;
                out_segments.push(GpuSegmentInstance {
                    start_and_radius: [x0, y_hint, z0, 0.018],
                    end_and_thickness: [x1, y_hint, z1, 0.0085],
                    color: hint_col,
                });
            }
        }
    }
}
