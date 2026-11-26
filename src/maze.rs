use crate::skeleton::{GpuSegmentInstance, SolidVertex};
use serde::{Deserialize, Serialize};

pub const CORRIDOR_WIDTH_M: f64 = 2.5;
pub const WALL_THICKNESS_M: f64 = 0.5;
pub const WALL_HEIGHT_M: f32 = 2.5;
pub const CELL_PITCH_M: f64 = CORRIDOR_WIDTH_M + WALL_THICKNESS_M; // 3.0 metri

/// Singolo blocco rettangolare (AABB 2D sul piano XZ + altezza 2.5m) di un muro di siepe
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct HedgeWallBox {
    pub min_x: f64,
    pub max_x: f64,
    pub min_z: f64,
    pub max_z: f64,
    pub height: f32,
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
}

/// Configurazione e geometria persistente del Labirinto di Siepi
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HedgeMaze {
    /// Se il labirinto è attivo e visibile nella scena
    pub enabled: bool,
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
    /// Centro della cella di uscita (in alto a Nord)
    pub exit_pos: (f64, f64),
    /// Seme casuale usato per la generazione
    pub seed: u64,
    /// Lista dei blocchi AABB che compongono tutti i muri di siepe
    pub walls: Vec<HedgeWallBox>,
}

impl Default for HedgeMaze {
    fn default() -> Self {
        let mut m = Self {
            enabled: true,
            requested_width_ew_m: 21.5,
            requested_length_ns_m: 21.5,
            cols: 7,
            rows: 7,
            actual_width_ew_m: 21.5,
            actual_length_ns_m: 21.5,
            start_anchor_pos: (0.0, 0.0),
            exit_pos: (0.0, 18.0),
            seed: 12345,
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

    /// Genera un nuovo labirinto perfetto (Recursive Backtracker / DFS) con:
    /// - corridoi larghi 2,5 m (`CORRIDOR_WIDTH_M`)
    /// - muri di siepe spessi 0,5 m (`WALL_THICKNESS_M`)
    /// - altezza muri 2,5 m (`WALL_HEIGHT_M`)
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
        let exit_c = cols / 2;
        let exit_r = rows - 1; // Uscita sul bordo Nord

        // Griglia dei muri:
        // - `h_walls[r][c]`: muro orizzontale (parallelo a Est-Ovest) sulla riga `r` (0..=rows) della colonna `c` (0..cols)
        // - `v_walls[r][c]`: muro verticale (parallelo a Nord-Sud) sulla riga `r` (0..rows) della colonna `c` (0..=cols)
        let mut h_walls = vec![vec![true; cols]; rows + 1];
        let mut v_walls = vec![vec![true; cols + 1]; rows];
        let mut visited = vec![vec![false; cols]; rows];

        let mut rng = Rng64::new(seed);
        let mut stack: Vec<(usize, usize)> = Vec::with_capacity(cols * rows);
        visited[start_r][start_c] = true;
        stack.push((start_r, start_c));

        while let Some(&(cr, cc)) = stack.last() {
            let mut neighbors: Vec<(usize, usize, char)> = Vec::with_capacity(4);
            // Nord (r + 1)
            if cr + 1 < rows && !visited[cr + 1][cc] {
                neighbors.push((cr + 1, cc, 'N'));
            }
            // Sud (r - 1)
            if cr > 0 && !visited[cr - 1][cc] {
                neighbors.push((cr - 1, cc, 'S'));
            }
            // Est (c + 1)
            if cc + 1 < cols && !visited[cr][cc + 1] {
                neighbors.push((cr, cc + 1, 'E'));
            }
            // Ovest (c - 1)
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

        // Apriamo l'ingresso a Sud della cella iniziale `(0, start_c)` e l'uscita a Nord di `(rows-1, exit_c)`
        h_walls[0][start_c] = false;
        h_walls[rows][exit_c] = false;

        // Coordinate nel mondo:
        // Il centro della cella iniziale `(start_r = 0, start_c)` coincide con `start_anchor_pos`!
        // Nella griglia locale del labirinto (dove l'angolo Sud-Ovest esterno è a (0, 0)):
        // - centro cella (r, c) ha:
        //   local_x = WALL_THICKNESS_M + c * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5
        //   local_z = WALL_THICKNESS_M + r * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5
        let start_cell_local_x =
            WALL_THICKNESS_M + (start_c as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        let start_cell_local_z =
            WALL_THICKNESS_M + (start_r as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;

        let origin_x = start_anchor_pos.0 - start_cell_local_x;
        let origin_z = start_anchor_pos.1 - start_cell_local_z;

        let exit_local_x =
            WALL_THICKNESS_M + (exit_c as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        let exit_local_z =
            WALL_THICKNESS_M + (exit_r as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        self.exit_pos = (origin_x + exit_local_x, origin_z + exit_local_z);

        self.walls.clear();

        // 1. Costruiamo i muri orizzontali (Est-Ovest) unendo segmenti adiacenti sulla stessa riga `r`
        for (r, row_walls) in h_walls.iter().enumerate() {
            let z0 = origin_z + (r as f64) * CELL_PITCH_M;
            let z1 = z0 + WALL_THICKNESS_M;
            let mut c = 0usize;
            while c < cols {
                if row_walls[c] {
                    let c_start = c;
                    while c + 1 < cols && row_walls[c + 1] {
                        c += 1;
                    }
                    let c_end = c;
                    // Include anche i pilastri d'angolo da 0.5m alle due estremità
                    let x0 = origin_x + (c_start as f64) * CELL_PITCH_M;
                    let x1 = origin_x + ((c_end + 1) as f64) * CELL_PITCH_M + WALL_THICKNESS_M;
                    self.walls.push(HedgeWallBox {
                        min_x: x0,
                        max_x: x1,
                        min_z: z0,
                        max_z: z1,
                        height: WALL_HEIGHT_M,
                    });
                }
                c += 1;
            }
        }

        // 2. Costruiamo i muri verticali (Nord-Sud) unendo segmenti adiacenti sulla stessa colonna `c`
        for c in 0..=cols {
            let x0 = origin_x + (c as f64) * CELL_PITCH_M;
            let x1 = x0 + WALL_THICKNESS_M;
            let mut r = 0usize;
            while r < rows {
                if v_walls[r][c] {
                    let r_start = r;
                    while r + 1 < rows && v_walls[r + 1][c] {
                        r += 1;
                    }
                    let r_end = r;
                    let z0 = origin_z + (r_start as f64) * CELL_PITCH_M;
                    let z1 = origin_z + ((r_end + 1) as f64) * CELL_PITCH_M + WALL_THICKNESS_M;
                    self.walls.push(HedgeWallBox {
                        min_x: x0,
                        max_x: x1,
                        min_z: z0,
                        max_z: z1,
                        height: WALL_HEIGHT_M,
                    });
                }
                r += 1;
            }
        }
    }

    /// Verifica se la posizione `(px, pz)` con raggio `radius` collide con almeno un muro di siepe
    pub fn check_collision(&self, px: f64, pz: f64, radius: f64) -> bool {
        if !self.enabled {
            return false;
        }
        self.walls
            .iter()
            .any(|w| w.collides_circle(px, pz, radius))
    }

    /// Genera i vertici 3D solidi (`out_solids`) e i bordi/spigoli sottili (`out_segments`)
    /// per tutti i muri di siepe entro il raggio visibile attorno a `ref_world_pos`
    pub fn append_gpu_geometry(
        &self,
        ref_world_pos: (f64, f64),
        out_segments: &mut Vec<GpuSegmentInstance>,
        out_solids: &mut Vec<SolidVertex>,
    ) {
        if !self.enabled {
            return;
        }

        // Mostriamo tutte le siepi entro 45m dalla telecamera/personaggio di riferimento
        let cull_radius = 45.0_f64;

        // Colori siepe bosso/alloro 3D:
        // - sommità più luminosa (verde foglia vivo)
        // - pareti laterali con leggera variazione organica per blocchi da ~1.5m
        let top_color = [0.16, 0.38, 0.17, 1.0];
        let side_color_a = [0.12, 0.30, 0.13, 1.0];
        let side_color_b = [0.14, 0.33, 0.15, 1.0];
        let edge_outline = [0.06, 0.16, 0.07, 1.0];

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

        for (idx, w) in self.walls.iter().enumerate() {
            // Culling rapido del blocco
            let cx = (w.min_x + w.max_x) * 0.5;
            let cz = (w.min_z + w.max_z) * 0.5;
            let half_lx = (w.max_x - w.min_x) * 0.5;
            let half_lz = (w.max_z - w.min_z) * 0.5;
            if (cx - ref_world_pos.0).abs() - half_lx > cull_radius
                || (cz - ref_world_pos.1).abs() - half_lz > cull_radius
            {
                continue;
            }

            let x0 = (w.min_x - ref_world_pos.0) as f32;
            let x1 = (w.max_x - ref_world_pos.0) as f32;
            let z0 = (w.min_z - ref_world_pos.1) as f32;
            let z1 = (w.max_z - ref_world_pos.1) as f32;
            let y0 = 0.0_f32;
            let y1 = w.height;

            let side_col = if idx % 2 == 0 {
                side_color_a
            } else {
                side_color_b
            };

            // Faccia superiore (Y = y1, normale +Y)
            push_quad(
                out_solids,
                [x0, y1, z1],
                [x1, y1, z1],
                [x1, y1, z0],
                [x0, y1, z0],
                [0.0, 1.0, 0.0],
                top_color,
            );

            // Faccia Nord (Z = z1, normale +Z)
            push_quad(
                out_solids,
                [x0, y0, z1],
                [x1, y0, z1],
                [x1, y1, z1],
                [x0, y1, z1],
                [0.0, 0.0, 1.0],
                side_col,
            );

            // Faccia Sud (Z = z0, normale -Z)
            push_quad(
                out_solids,
                [x1, y0, z0],
                [x0, y0, z0],
                [x0, y1, z0],
                [x1, y1, z0],
                [0.0, 0.0, -1.0],
                side_col,
            );

            // Faccia Est (X = x1, normale +X)
            push_quad(
                out_solids,
                [x1, y0, z1],
                [x1, y0, z0],
                [x1, y1, z0],
                [x1, y1, z1],
                [1.0, 0.0, 0.0],
                side_col,
            );

            // Faccia Ovest (X = x0, normale -X)
            push_quad(
                out_solids,
                [x0, y0, z0],
                [x0, y0, z1],
                [x0, y1, z1],
                [x0, y1, z0],
                [-1.0, 0.0, 0.0],
                side_col,
            );

            // Spigoli superiori e verticali sottili per far risaltare chiaramente la geometria 3D delle siepi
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
                // Bordo superiore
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
                // Spigolo verticale d'angolo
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

        // Indicatore luminoso verde-oro sulla cella di USCITA del labirinto (a Nord)
        let ex = (self.exit_pos.0 - ref_world_pos.0) as f32;
        let ez = (self.exit_pos.1 - ref_world_pos.1) as f32;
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
}
