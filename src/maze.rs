use crate::skeleton::{GpuSegmentInstance, SolidVertex};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const CORRIDOR_WIDTH_M: f64 = 2.5;
pub const WALL_THICKNESS_M: f64 = 0.5;
pub const WALL_HEIGHT_M: f32 = 2.5;
pub const CELL_PITCH_M: f64 = CORRIDOR_WIDTH_M + WALL_THICKNESS_M; // 3.0 metri
/// Raggio di ingombro FISSO del personaggio da fermo (indipendente dal fattore di ingrandimento `scale`!)
pub const FIXED_CHARACTER_COLLISION_RADIUS_M: f64 = 0.16;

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
    /// Centro della cella di uscita (in alto a Nord)
    pub exit_pos: (f64, f64),
    /// Coordinate angolo Sud-Ovest esterno del labirinto
    #[serde(default)]
    pub origin_sw_pos: (f64, f64),
    /// Seme casuale usato per la generazione
    pub seed: u64,
    /// Numero di piazzette/zone ampie senza muri create casualmente in questo labirinto
    #[serde(default)]
    pub open_zones_count: usize,
    /// Numero approssimativo di percorsi alternativi validi verso l'uscita (1, 2 o 3)
    #[serde(default = "default_one")]
    pub distinct_routes_count: usize,
    /// Griglia dei muri orizzontali (`rows + 1` x `cols`) per il calcolo del percorso suggerito
    #[serde(default)]
    pub h_walls: Vec<Vec<bool>>,
    /// Griglia dei muri verticali (`rows` x `cols + 1`) per il calcolo del percorso suggerito
    #[serde(default)]
    pub v_walls: Vec<Vec<bool>>,
    /// Lista dei blocchi AABB che compongono tutti i muri di siepe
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
            origin_sw_pos: (-4.75, -1.75),
            seed: 12345,
            open_zones_count: 0,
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

    /// Genera un nuovo labirinto con:
    /// - corridoi di larghezza MINIMA 2,5 m (`CORRIDOR_WIDTH_M`)
    /// - muri di siepe spessi 0,5 m (`WALL_THICKNESS_M`) e alti 2,5 m (`WALL_HEIGHT_M`)
    /// - zone più ampie casuali senza muri interni (piazzette/radure di 5,5m x 5,5m o superiori)
    /// - da 1 a 3 percorsi validi per raggiungere l'uscita (scelti casualmente in base al seme)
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
        // Tiene traccia di quali incroci interni (r in 1..rows, c in 1..cols) appartengono a una "zona ampia"
        // così da non lasciare neanche il pilastrino centrale da 0.5m x 0.5m in mezzo alla piazzetta!
        let mut cleared_pillars = vec![vec![false; cols + 1]; rows + 1];

        let mut rng = Rng64::new(seed);
        let mut stack: Vec<(usize, usize)> = Vec::with_capacity(cols * rows);
        visited[start_r][start_c] = true;
        stack.push((start_r, start_c));

        // 1. Spanning Tree base (Recursive Backtracker / DFS) -> garantisce almeno 1 percorso tra Ingresso e Uscita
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

        // Apriamo l'ingresso a Sud della cella iniziale `(0, start_c)` e l'uscita a Nord di `(rows-1, exit_c)`
        h_walls[0][start_c] = false;
        h_walls[rows][exit_c] = false;

        // 2. CREAZIONE CASUALE DI "ZONE PIÙ AMPIE SENZA MURI" (Piazzette / Radure aperte):
        //    2,5 m è la larghezza minima di un percorso, ma scegliamo un numero casuale di zone 2x2 celle
        //    (5,5m x 5,5m completamente libere da muri interni e pilastri centrali!)
        self.open_zones_count = 0;
        if cols >= 3 && rows >= 3 {
            let total_cells = cols * rows;
            let max_zones = ((total_cells as f64) / 10.0).ceil().clamp(1.0, 18.0) as usize;
            let num_zones = rng.next_usize(max_zones + 1); // Da 0 fino a max_zones piazzette casuali
            for _ in 0..num_zones {
                let r = rng.next_usize(rows - 1); // 0..rows-1
                let c = rng.next_usize(cols - 1); // 0..cols-1
                // Rimuoviamo i 4 muri interni che separano le 4 celle (r,c), (r,c+1), (r+1,c), (r+1,c+1)
                v_walls[r][c + 1] = false;
                v_walls[r + 1][c + 1] = false;
                h_walls[r + 1][c] = false;
                h_walls[r + 1][c + 1] = false;
                cleared_pillars[r + 1][c + 1] = true;
                self.open_zones_count += 1;
            }
        }

        // 3. PERCORSI MULTIPLI CASUALI VERSO L'USCITA (1, 2 oppure 3 percorsi distinti!):
        //    A caso (in base al seme), lasciamo 1 solo percorso oppure apriamo varchi strategici
        //    per creare 2 o 3 percorsi alternativi validi dall'ingresso all'uscita.
        let desired_routes = 1 + rng.next_usize(3); // 1, 2 o 3
        self.distinct_routes_count = 1;

        if desired_routes > 1 && (cols * rows) >= 6 {
            // Raccogliamo tutti i muri interni ancora chiusi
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

            // Mescoliamo i muri candidati in modo deterministico
            for i in (1..closed_internal.len()).rev() {
                let j = rng.next_usize(i + 1);
                closed_internal.swap(i, j);
            }

            // Apriamo un numero di varchi interni sufficiente a creare i cicli/percorsi alternativi richiesti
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
            self.distinct_routes_count = desired_routes;
        } else if self.open_zones_count > 0 {
            // Anche una piazzetta 2x2 crea un anello alternativo se intercetta più rami
            self.distinct_routes_count = 2.min(desired_routes.max(1));
        }

        // Coordinate nel mondo:
        // Il centro della cella iniziale `(start_r = 0, start_c)` coincide con `start_anchor_pos`!
        let start_cell_local_x =
            WALL_THICKNESS_M + (start_c as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        let start_cell_local_z =
            WALL_THICKNESS_M + (start_r as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;

        let origin_x = start_anchor_pos.0 - start_cell_local_x;
        let origin_z = start_anchor_pos.1 - start_cell_local_z;
        self.origin_sw_pos = (origin_x, origin_z);

        let exit_local_x =
            WALL_THICKNESS_M + (exit_c as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        let exit_local_z =
            WALL_THICKNESS_M + (exit_r as f64) * CELL_PITCH_M + CORRIDOR_WIDTH_M * 0.5;
        self.exit_pos = (origin_x + exit_local_x, origin_z + exit_local_z);

        self.h_walls = h_walls.clone();
        self.v_walls = v_walls.clone();
        self.walls.clear();

        // 4. Costruiamo i muri orizzontali (Est-Ovest) unendo segmenti adiacenti sulla stessa riga `r`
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

        // 5. Costruiamo i muri verticali (Nord-Sud) unendo segmenti adiacenti sulla stessa colonna `c`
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
                    // Se alle estremità non è stato rimosso il pilastro per una piazzetta, includiamo il pilastro da 0.5m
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
                        self.walls.push(HedgeWallBox {
                            min_x: x0,
                            max_x: x1,
                            min_z: z0,
                            max_z: z1,
                            height: WALL_HEIGHT_M,
                        });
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

    /// Calcola con BFS il percorso più breve (lista di punti `(X, Z)` nel mondo)
    /// dalla posizione attuale `from_world_pos` fino all'uscita del labirinto!
    pub fn compute_shortest_path_to_exit(&self, from_world_pos: (f64, f64)) -> Vec<(f64, f64)> {
        if !self.enabled
            || self.cols == 0
            || self.rows == 0
            || self.h_walls.len() != self.rows + 1
            || self.v_walls.len() != self.rows
        {
            return Vec::new();
        }

        let (start_r, start_c) = self.world_to_clamped_cell(from_world_pos.0, from_world_pos.1);
        let exit_r = self.rows - 1;
        let exit_c = self.cols / 2;

        let mut visited = vec![vec![false; self.cols]; self.rows];
        let mut parent: Vec<Vec<Option<(usize, usize)>>> = vec![vec![None; self.cols]; self.rows];
        let mut queue: VecDeque<(usize, usize)> = VecDeque::new();

        visited[start_r][start_c] = true;
        queue.push_back((start_r, start_c));

        while let Some((cr, cc)) = queue.pop_front() {
            if cr == exit_r && cc == exit_c {
                break;
            }
            // Nord (r + 1): aperto se `!h_walls[cr + 1][cc]`
            if cr + 1 < self.rows && !self.h_walls[cr + 1][cc] && !visited[cr + 1][cc] {
                visited[cr + 1][cc] = true;
                parent[cr + 1][cc] = Some((cr, cc));
                queue.push_back((cr + 1, cc));
            }
            // Sud (r - 1): aperto se `!h_walls[cr][cc]`
            if cr > 0 && !self.h_walls[cr][cc] && !visited[cr - 1][cc] {
                visited[cr - 1][cc] = true;
                parent[cr - 1][cc] = Some((cr, cc));
                queue.push_back((cr - 1, cc));
            }
            // Est (c + 1): aperto se `!v_walls[cr][cc + 1]`
            if cc + 1 < self.cols && !self.v_walls[cr][cc + 1] && !visited[cr][cc + 1] {
                visited[cr][cc + 1] = true;
                parent[cr][cc + 1] = Some((cr, cc));
                queue.push_back((cr, cc + 1));
            }
            // Ovest (c - 1): aperto se `!v_walls[cr][cc]`
            if cc > 0 && !self.v_walls[cr][cc] && !visited[cr][cc - 1] {
                visited[cr][cc - 1] = true;
                parent[cr][cc - 1] = Some((cr, cc));
                queue.push_back((cr, cc - 1));
            }
        }

        if !visited[exit_r][exit_c] {
            return Vec::new();
        }

        let mut cells_rev = Vec::new();
        let mut cur = (exit_r, exit_c);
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
        // Aggiungiamo un ultimo punto appena fuori dal varco Nord dell'uscita
        pts.push((self.exit_pos.0, self.exit_pos.1 + CORRIDOR_WIDTH_M * 0.6));
        pts
    }

    /// Valuta se la direzione di marcia attuale `heading_yaw` dalla posizione `from_world_pos`
    /// può portare all'uscita del labirinto (senza dover tornare sui propri passi nella cella attuale)
    /// e calcola la distanza in metri per arrivare all'uscita!
    /// Restituisce `(può_portare_a_uscita, distanza_all_uscita_in_metri)`.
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

        let (cur_r, cur_c) = self.world_to_clamped_cell(from_world_pos.0, from_world_pos.1);
        let exit_r = self.rows - 1;
        let exit_c = self.cols / 2;

        // 1. Calcola la distanza lungo il percorso più breve dalla posizione attuale all'uscita
        let shortest_pts = self.compute_shortest_path_to_exit(from_world_pos);
        let mut shortest_dist_m = 0.0_f64;
        for pair in shortest_pts.windows(2) {
            let dx = pair[1].0 - pair[0].0;
            let dz = pair[1].1 - pair[0].1;
            shortest_dist_m += (dx * dx + dz * dz).sqrt();
        }

        // Se siamo già nella cella di uscita (o fuori a Nord) e puntiamo verso Nord (+/- 65°), siamo già diretti all'uscita!
        let (sin_y, cos_y) = (heading_yaw as f64).sin_cos();
        if cur_r == exit_r && cur_c == exit_c && cos_y > 0.35 {
            let dx = self.exit_pos.0 - from_world_pos.0;
            let dz = (self.exit_pos.1 + CORRIDOR_WIDTH_M * 0.5) - from_world_pos.1;
            return (true, (dx * dx + dz * dz).sqrt());
        }

        // Se proprio davanti (a 25 cm) c'è un muro di siepe che blocca il passaggio, la direzione attuale non è percorribile
        let (_, blocked_immediately) = self.resolve_movement(
            from_world_pos,
            sin_y * 0.25,
            cos_y * 0.25,
            heading_yaw as f64,
        );
        if blocked_immediately {
            return (false, shortest_dist_m);
        }

        // 2. Individuiamo quali delle 4 direzioni cardinali della cella `(cur_r, cur_c)` sono allineate
        //    con la direzione `heading_yaw` (prodotto scalare >= cos(60°) = 0.5, così copre sia 0° sia 45°!)
        let dirs: [(isize, isize, f64, f64, bool); 4] = [
            // Nord (r + 1): dir = (0, +1)
            (
                1,
                0,
                0.0,
                1.0,
                cur_r + 1 < self.rows && !self.h_walls[cur_r + 1][cur_c],
            ),
            // Sud (r - 1): dir = (0, -1)
            (
                -1,
                0,
                0.0,
                -1.0,
                cur_r > 0 && !self.h_walls[cur_r][cur_c],
            ),
            // Est (c + 1): dir = (+1, 0)
            (
                0,
                1,
                1.0,
                0.0,
                cur_c + 1 < self.cols && !self.v_walls[cur_r][cur_c + 1],
            ),
            // Ovest (c - 1): dir = (-1, 0)
            (
                0,
                -1,
                -1.0,
                0.0,
                cur_c > 0 && !self.v_walls[cur_r][cur_c],
            ),
        ];

        // Per ogni apertura allineata con `heading_yaw`, verifichiamo con una BFS che NON può ripassare
        // dalla cella attuale `(cur_r, cur_c)` se esiste un cammino semplice fino a `(exit_r, exit_c)`!
        // In questo modo:
        // - se il ramo imboccato porta all'uscita (anche tramite uno dei 2-3 percorsi alternativi!), è AZZURRO (true)
        // - se il ramo imboccato finisce in un vicolo cieco (o torna solo indietro), è ROSSO (false)!
        let mut best_forward_steps: Option<usize> = None;

        for &(dr, dc, dir_x, dir_z, is_open) in &dirs {
            let dot = sin_y * dir_x + cos_y * dir_z;
            if dot < 0.50 || !is_open {
                continue;
            }
            let nr = (cur_r as isize + dr) as usize;
            let nc = (cur_c as isize + dc) as usize;

            // BFS da `(nr, nc)` a `(exit_r, exit_c)` vietando di tornare su `(cur_r, cur_c)`
            let mut visited = vec![vec![false; self.cols]; self.rows];
            visited[cur_r][cur_c] = true; // blocca il ritorno indietro attraverso la cella attuale
            visited[nr][nc] = true;

            let mut queue: VecDeque<(usize, usize, usize)> = VecDeque::new();
            queue.push_back((nr, nc, 1));

            while let Some((r, c, steps)) = queue.pop_front() {
                if r == exit_r && c == exit_c {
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
            // Distanza stimata lungo il percorso valido imboccato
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
        self.walls
            .iter()
            .any(|w| w.collides_circle(px, pz, radius))
    }

    /// Risolve lo spostamento da `cur_pos` di `(dx, dz)` con:
    /// 1) Ingombro circolare FISSO (`FIXED_CHARACTER_COLLISION_RADIUS_M`, come da fermo a scala 1x)
    /// 2) Se il personaggio era già parzialmente sovrapposto a un muro (es. vicino a un bordo),
    ///    permette SEMPRE di muoversi se lo spostamento non aumenta la penetrazione verso quel muro!
    /// 3) Wall-sliding (scorrimento lungo il muro): se cammina in diagonale sfiorando una siepe,
    ///    scivola lungo la parete libera invece di bloccarsi completamente!
    /// Restituisce `(nuova_pos, bloccato_frontalmente)`.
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
                    let cur_closest_x = cx.clamp(w.min_x, w.max_x);
                    let cur_closest_z = cz.clamp(w.min_z, w.max_z);
                    let cur_d2 =
                        (cx - cur_closest_x).powi(2) + (cz - cur_closest_z).powi(2);

                    let next_closest_x = nx.clamp(w.min_x, w.max_x);
                    let next_closest_z = nz.clamp(w.min_z, w.max_z);
                    let next_d2 =
                        (nx - next_closest_x).powi(2) + (nz - next_closest_z).powi(2);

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
    /// per tutti i muri di siepe entro il raggio visibile attorno a `ref_world_pos`,
    /// più (se `self.show_exit_hint` è attivo) la traccia luminosa suggerita verso l'uscita!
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

        // TRACCIA SUGGERITA VERSO L'USCITA (se il pulsante/toggle `show_exit_hint` è attivo!)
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
