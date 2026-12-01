use crate::skeleton::{GpuSegmentInstance, SolidVertex};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const CORRIDOR_WIDTH_M: f64 = 4.5;
pub const WALL_THICKNESS_M: f64 = 0.5;
pub const WALL_HEIGHT_M: f32 = 2.5;
pub const CELL_PITCH_M: f64 = CORRIDOR_WIDTH_M + WALL_THICKNESS_M; // 5.0 metri
/// Raggio di ingombro FISSO del personaggio da fermo (indipendente dal fattore di ingrandimento `scale`!)
pub const FIXED_CHARACTER_COLLISION_RADIUS_M: f64 = 0.16;

/// Materiale visivo di un singolo blocco di muro del labirinto
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WallMaterial {
    #[default]
    Hedge, // Siepe verde classica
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

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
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
    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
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

/// Entità autonoma di un quadro appeso a un muro del labirinto
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PaintingKind {
    #[default]
    Normal,
    Vortex,
    Treasure,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MazePainting {
    pub id: usize,
    /// ID del muro (`HedgeWallBox::wall_id`) su cui è appeso il quadro
    pub wall_id: usize,
    /// Dati visivi del dipinto
    pub painting: WallPainting,
    /// Valore in monete (da 10 a 1000)
    pub value: u32,
    /// Se il quadro è stato scoperto ed è visibile sul muro
    #[serde(default)]
    pub revealed: bool,
    /// Indice (0-based) del giocatore che possiede il quadro
    #[serde(default)]
    pub owner_player_idx: Option<usize>,
    #[serde(default)]
    pub kind: PaintingKind,
}

/// Tipo funzionale di un muro: solido normale, abbattibile oppure porta scorrevole
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum WallKind {
    #[default]
    Solid,
    Breakable {
        broken: bool,
    },
    SlidingDoor {
        locked: bool,
        open_progress: f32, // 0.0 = chiusa, 1.0 = completamente aperta
        target_open: bool,
        slide_vertical: bool, // false = scorre orizzontalmente lungo il muro, true = scorre verso l'alto
    },
}

/// Stanza chiusa (con muri abbattibili o porte scorrevoli) dotata di tappeto rosso sul pavimento
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ClosedRoom {
    pub r0: usize,
    pub c0: usize,
    pub rh: usize,
    pub rw: usize,
    pub min_x: f64,
    pub max_x: f64,
    pub min_z: f64,
    pub max_z: f64,
}

/// Chiave dorata raccolta sul terreno del labirinto per aprire le porte scorrevoli chiuse a chiave
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct MazeKey {
    pub pos: (f64, f64),
    pub collected: bool,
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
    #[serde(default)]
    pub kind: WallKind,
    /// Riferimento opzionale alla cella della griglia `(is_h, r, c)` per aggiornare il pathfinding quando si apre/abbatte
    #[serde(default)]
    pub grid_edge: Option<(bool, usize, usize)>,
}

impl HedgeWallBox {
    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    pub fn is_passable(&self) -> bool {
        match self.kind {
            WallKind::Solid => false,
            WallKind::Breakable { broken } => broken,
            WallKind::SlidingDoor { open_progress, .. } => open_progress >= 0.85,
        }
    }

    /// Verifica se un punto `(px, pz)` con raggio `radius` collide con questo blocco di muro
    pub fn collides_circle(&self, px: f64, pz: f64, radius: f64) -> bool {
        if self.is_passable() {
            return false;
        }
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
/// Operazione reversibile su muri (demolizione/costruzione) per Undo fino a 4 livelli
#[derive(Clone, Debug)]
pub enum WallUndoOp {
    Demolished(Vec<HedgeWallBox>),
    Built {
        wall_id: usize,
        grid_edge: Option<(bool, usize, usize)>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HedgeMaze {
    /// Se il labirinto è attivo e visibile nella scena
    pub enabled: bool,
    /// Se mostrare i contorni (spigoli) dei muri di siepe
    #[serde(default = "default_true_bool")]
    pub show_wall_outlines: bool,
    #[serde(default = "default_true_maze")]
    pub show_special_spheres: bool,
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
    /// Stanze chiuse con tappeto rosso (con muri abbattibili o porte scorrevoli)
    #[serde(default)]
    pub closed_rooms: Vec<ClosedRoom>,
    #[serde(default)]
    pub open_rooms: Vec<(f64, f64, f64, f64)>,
    /// Chiavi dorate posizionate nel labirinto
    #[serde(default)]
    pub keys: Vec<MazeKey>,
    /// Quadri autonomi appesi ai muri del labirinto
    #[serde(default)]
    pub paintings: Vec<MazePainting>,
    /// ID dei muri già visitati dai giocatori (per mostrare l'indicatore sul bordo superiore)
    #[serde(default)]
    pub visited_walls: Vec<usize>,
    /// Numero di chiavi attualmente possedute dal giocatore
    #[serde(default)]
    pub keys_collected: usize,
    /// Colore barra superiore porte/muri abbattibili in formato #RRGGBBAA
    #[serde(default = "default_bar_color_hex")]
    pub bar_color_hex: String,
    #[serde(default = "default_sphere_color_hex")]
    pub sphere_color_hex: String,
    /// Colore tappeto stanze in formato #RRGGBBAA
    #[serde(default = "default_carpet_color_hex")]
    pub carpet_color_hex: String,
    /// ID del muro evidenziato con barra blu scura dall'utente
    #[serde(skip)]
    pub highlighted_wall_id: Option<usize>,
    #[serde(skip)]
    pub highlight_unvisited_walls: bool,
    /// Stack Undo (max 4 livelli) per demolizione/costruzione muri
    #[serde(skip)]
    pub wall_undo_stack: Vec<WallUndoOp>,
}

//--------------------------------------
//
//
//
//
//
//
//
//
//
//
//
//
//
//
//
//
//
//blk
//--------------------------------------
fn default_bar_color_hex() -> String {
    "#297AF5FF".to_string()
}

fn default_sphere_color_hex() -> String {
    "#0F248CFF".to_string()
}

fn default_carpet_color_hex() -> String {
    "#C41E1EFF".to_string()
}

fn default_one() -> usize {
    1
}

fn default_true_bool() -> bool {
    true
}

fn default_true_maze() -> bool {
    true
}

impl Default for HedgeMaze {
    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    fn default() -> Self {
        let mut m = Self {
            enabled: true,
            show_wall_outlines: true,
            show_special_spheres: true,
            show_exit_hint: false,
            show_direction_exit_aid: true,
            requested_width_ew_m: 100.0,
            requested_length_ns_m: 100.0,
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
            closed_rooms: Vec::new(),
            open_rooms: Vec::new(),
            keys: Vec::new(),
            paintings: Vec::new(),
            visited_walls: Vec::new(),
            keys_collected: 0,
            bar_color_hex: default_bar_color_hex(),
            sphere_color_hex: default_sphere_color_hex(),
            carpet_color_hex: default_carpet_color_hex(),
            highlighted_wall_id: None,
            highlight_unvisited_walls: false,
            wall_undo_stack: Vec::new(),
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
    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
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
    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    //blk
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
    pub fn is_in_room(&self, pos: (f64, f64)) -> bool {
        self.closed_rooms.iter().any(|rm| {
            pos.0 >= rm.min_x && pos.0 <= rm.max_x && pos.1 >= rm.min_z && pos.1 <= rm.max_z
        }) || self.open_rooms.iter().any(|&(min_x, max_x, min_z, max_z)| {
            pos.0 >= min_x && pos.0 <= max_x && pos.1 >= min_z && pos.1 <= max_z
        })
    }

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
        self.open_rooms.clear();
        let mut max_room_area = 0usize;
        let mut max_room_dims = (0usize, 0usize);
        let mut created_rooms: Vec<(usize, usize, usize, usize)> = Vec::new();
        let mut open_cell_grid = vec![vec![false; cols]; rows];
        let mut open_cells_used = 0usize;

        if cols >= 3 && rows >= 3 {
            let total_cells = cols * rows;
            let max_open_cells = ((total_cells as f64) * 0.20).floor() as usize;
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

                let mut new_open_cells = 0usize;
                for r in r0..(r0 + rh) {
                    for c in c0..(c0 + rw) {
                        if !open_cell_grid[r][c] {
                            new_open_cells += 1;
                        }
                    }
                }
                if open_cells_used + new_open_cells > max_open_cells {
                    continue;
                }
                for r in r0..(r0 + rh) {
                    for c in c0..(c0 + rw) {
                        if !open_cell_grid[r][c] {
                            open_cell_grid[r][c] = true;
                            open_cells_used += 1;
                        }
                    }
                }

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
                created_rooms.push((r0, c0, rh, rw));
                let r_min_x = self.origin_sw_pos.0 + WALL_THICKNESS_M + (c0 as f64) * CELL_PITCH_M;
                let r_max_x = r_min_x + (rw as f64) * CELL_PITCH_M - WALL_THICKNESS_M;
                let r_min_z = self.origin_sw_pos.1 + WALL_THICKNESS_M + (r0 as f64) * CELL_PITCH_M;
                let r_max_z = r_min_z + (rh as f64) * CELL_PITCH_M - WALL_THICKNESS_M;
                self.open_rooms.push((r_min_x, r_max_x, r_min_z, r_max_z));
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

        // 4b. STANZE CHIUSE CASUALI (con tappeto rosso, muri abbattibili e/o porte scorrevoli con o senza chiave)
        self.closed_rooms.clear();
        self.keys.clear();
        self.keys_collected = 0;
        let mut h_special: Vec<Vec<Option<WallKind>>> = vec![vec![None; cols]; rows + 1];
        let mut v_special: Vec<Vec<Option<WallKind>>> = vec![vec![None; cols + 1]; rows];

        if cols >= 5 && rows >= 5 && !created_rooms.is_empty() {
            let mut locked_doors_count = 0usize;
            let max_closed_rooms = (created_rooms.len() / 2).clamp(1, 3);

            for &(r0, c0, rh, rw) in &created_rooms {
                if self.closed_rooms.len() >= max_closed_rooms {
                    break;
                }
                // Evita di chiudere la cella iniziale o una cella di uscita
                let contains_start =
                    start_r >= r0 && start_r < r0 + rh && start_c >= c0 && start_c < c0 + rw;
                let contains_exit = self.exits.iter().any(|e| {
                    e.cell_r >= r0 && e.cell_r < r0 + rh && e.cell_c >= c0 && e.cell_c < c0 + rw
                });
                let overlaps_existing = self.closed_rooms.iter().any(|rm| {
                    r0 < rm.r0 + rm.rh && r0 + rh > rm.r0 && c0 < rm.c0 + rm.rw && c0 + rw > rm.c0
                });
                if contains_start || contains_exit || overlaps_existing || rng.next_usize(100) >= 55
                {
                    continue;
                }

                // Salviamo lo stato precedente del perimetro della stanza nel caso servisse fare rollback
                let mut saved_edges: Vec<(bool, usize, usize, bool)> = Vec::new();
                for c in c0..(c0 + rw) {
                    saved_edges.push((true, r0, c, h_walls[r0][c]));
                    h_walls[r0][c] = true;
                    saved_edges.push((true, r0 + rh, c, h_walls[r0 + rh][c]));
                    h_walls[r0 + rh][c] = true;
                }
                for r in r0..(r0 + rh) {
                    saved_edges.push((false, r, c0, v_walls[r][c0]));
                    v_walls[r][c0] = true;
                    saved_edges.push((false, r, c0 + rw, v_walls[r][c0 + rw]));
                    v_walls[r][c0 + rw] = true;
                }

                // Verifica BFS che tutte le uscite restino raggiungibili dalla cella iniziale
                let mut vis = vec![vec![false; cols]; rows];
                let mut q = VecDeque::new();
                vis[start_r][start_c] = true;
                q.push_back((start_r, start_c));
                while let Some((cr, cc)) = q.pop_front() {
                    if cr + 1 < rows && !h_walls[cr + 1][cc] && !vis[cr + 1][cc] {
                        vis[cr + 1][cc] = true;
                        q.push_back((cr + 1, cc));
                    }
                    if cr > 0 && !h_walls[cr][cc] && !vis[cr - 1][cc] {
                        vis[cr - 1][cc] = true;
                        q.push_back((cr - 1, cc));
                    }
                    if cc + 1 < cols && !v_walls[cr][cc + 1] && !vis[cr][cc + 1] {
                        vis[cr][cc + 1] = true;
                        q.push_back((cr, cc + 1));
                    }
                    if cc > 0 && !v_walls[cr][cc] && !vis[cr][cc - 1] {
                        vis[cr][cc - 1] = true;
                        q.push_back((cr, cc - 1));
                    }
                }
                let all_exits_ok = self.exits.iter().all(|e| vis[e.cell_r][e.cell_c]);
                if !all_exits_ok {
                    for (is_h, er, ec, old_val) in saved_edges {
                        if is_h {
                            h_walls[er][ec] = old_val;
                        } else {
                            v_walls[er][ec] = old_val;
                        }
                    }
                    continue;
                }

                // Raccogliamo i lati perimetrali interni (che danno su altre celle raggiungibili)
                let mut portal_candidates: Vec<(bool, usize, usize)> = Vec::new();
                if r0 > 0 {
                    for c in c0..(c0 + rw) {
                        if vis[r0 - 1][c] {
                            portal_candidates.push((true, r0, c));
                        }
                    }
                }
                if r0 + rh < rows {
                    for c in c0..(c0 + rw) {
                        if vis[r0 + rh][c] {
                            portal_candidates.push((true, r0 + rh, c));
                        }
                    }
                }
                if c0 > 0 {
                    for r in r0..(r0 + rh) {
                        if vis[r][c0 - 1] {
                            portal_candidates.push((false, r, c0));
                        }
                    }
                }
                if c0 + rw < cols {
                    for r in r0..(r0 + rh) {
                        if vis[r][c0 + rw] {
                            portal_candidates.push((false, r, c0 + rw));
                        }
                    }
                }
                if portal_candidates.is_empty() {
                    for (is_h, er, ec, old_val) in saved_edges {
                        if is_h {
                            h_walls[er][ec] = old_val;
                        } else {
                            v_walls[er][ec] = old_val;
                        }
                    }
                    continue;
                }

                // Scegliamo 1 o 2 accessi speciali sul perimetro (muro abbattibile o porta scorrevole)
                let num_portals = if portal_candidates.len() >= 2 && rng.next_usize(100) < 45 {
                    2
                } else {
                    1
                };
                for p_idx in 0..num_portals {
                    let pick = rng.next_usize(portal_candidates.len());
                    let (is_h, pr, pc) = portal_candidates.swap_remove(pick);
                    let kind = if rng.next_usize(100) < 40 && p_idx == 0 {
                        WallKind::Breakable { broken: false }
                    } else {
                        let locked = rng.next_usize(100) < 50;
                        if locked {
                            locked_doors_count += 1;
                        }
                        let slide_vertical = rng.next_usize(2) == 0;
                        WallKind::SlidingDoor {
                            locked,
                            open_progress: 0.0,
                            target_open: false,
                            slide_vertical,
                        }
                    };
                    if is_h {
                        h_special[pr][pc] = Some(kind);
                    } else {
                        v_special[pr][pc] = Some(kind);
                    }
                }

                // Registriamo la stanza chiusa (pavimento con tappeto rosso!)
                let room_min_x = origin_x + (c0 as f64) * CELL_PITCH_M + WALL_THICKNESS_M;
                let room_max_x = origin_x + ((c0 + rw) as f64) * CELL_PITCH_M;
                let room_min_z = origin_z + (r0 as f64) * CELL_PITCH_M + WALL_THICKNESS_M;
                let room_max_z = origin_z + ((r0 + rh) as f64) * CELL_PITCH_M;
                self.closed_rooms.push(ClosedRoom {
                    r0,
                    c0,
                    rh,
                    rw,
                    min_x: room_min_x,
                    max_x: room_max_x,
                    min_z: room_min_z,
                    max_z: room_max_z,
                });
            }

            // Posizioniamo le chiavi dorate in celle raggiungibili dalla partenza!
            if locked_doors_count > 0 {
                let mut vis = vec![vec![false; cols]; rows];
                let mut q = VecDeque::new();
                vis[start_r][start_c] = true;
                q.push_back((start_r, start_c));
                let mut reachable_cells: Vec<(usize, usize)> = Vec::new();
                while let Some((cr, cc)) = q.pop_front() {
                    if (cr, cc) != (start_r, start_c) {
                        reachable_cells.push((cr, cc));
                    }
                    if cr + 1 < rows && !h_walls[cr + 1][cc] && !vis[cr + 1][cc] {
                        vis[cr + 1][cc] = true;
                        q.push_back((cr + 1, cc));
                    }
                    if cr > 0 && !h_walls[cr][cc] && !vis[cr - 1][cc] {
                        vis[cr - 1][cc] = true;
                        q.push_back((cr - 1, cc));
                    }
                    if cc + 1 < cols && !v_walls[cr][cc + 1] && !vis[cr][cc + 1] {
                        vis[cr][cc + 1] = true;
                        q.push_back((cr, cc + 1));
                    }
                    if cc > 0 && !v_walls[cr][cc] && !vis[cr][cc - 1] {
                        vis[cr][cc - 1] = true;
                        q.push_back((cr, cc - 1));
                    }
                }
                for _ in 0..locked_doors_count {
                    if reachable_cells.is_empty() {
                        break;
                    }
                    let pick = rng.next_usize(reachable_cells.len());
                    let (kr, kc) = reachable_cells.swap_remove(pick);
                    self.keys.push(MazeKey {
                        pos: self.cell_center_world(kr, kc),
                        collected: false,
                    });
                }
            }
        }

        self.h_walls = h_walls.clone();
        self.v_walls = v_walls.clone();
        self.walls.clear();
        self.paintings.clear();
        self.visited_walls.clear();

        // Helper locali per generare altezze, materiali e dipinti geometrici casuali
        // ma coerenti (non tutti uguali, ma neanche tutti necessariamente diversi!)
        let mut prev_height = WALL_HEIGHT_M;
        let mut prev_material = WallMaterial::Hedge;
        let mut next_wall_id = 1usize;

        let pick_height_and_material =
            |_rng: &mut Rng64,
             _prev_h: &mut f32,
             _prev_m: &mut WallMaterial|
             -> (f32, WallMaterial) { (2.45_f32, WallMaterial::Hedge) };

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
                let acc_idx =
                    (fg_idx + 1 + rng.next_usize(fg_palettes.len() - 1)) % fg_palettes.len();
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

        // 5. Costruiamo i muri orizzontali (Est-Ovest): campate tra pilastro c e pilastro c+1
        //    Ogni campata è lunga esattamente CORRIDOR_WIDTH_M (2.5m) e NON invade i pilastri!
        let mut h_wall_info: Vec<Vec<Option<(f32, WallMaterial)>>> =
            vec![vec![None; cols]; rows + 1];

        for r in 0..=rows {
            let z0 = origin_z + (r as f64) * CELL_PITCH_M;
            let z1 = z0 + WALL_THICKNESS_M;
            for c in 0..cols {
                if h_walls[r][c] {
                    let x0 = origin_x + (c as f64) * CELL_PITCH_M + WALL_THICKNESS_M;
                    let x1 = origin_x + ((c + 1) as f64) * CELL_PITCH_M;
                    let (height, material) = if let Some(special_kind) = h_special[r][c] {
                        match special_kind {
                            WallKind::SlidingDoor { .. } => (2.45_f32, WallMaterial::Slate),
                            WallKind::Breakable { .. } => (2.45_f32, WallMaterial::Brick),
                            WallKind::Solid => pick_height_and_material(
                                &mut rng,
                                &mut prev_height,
                                &mut prev_material,
                            ),
                        }
                    } else {
                        pick_height_and_material(&mut rng, &mut prev_height, &mut prev_material)
                    };
                    h_wall_info[r][c] = Some((height, material));

                    let _painting = if h_special[r][c].is_none() {
                        maybe_painting(&mut rng, x1 - x0, height)
                    } else {
                        None
                    };

                    self.walls.push(HedgeWallBox {
                        min_x: x0,
                        max_x: x1,
                        min_z: z0,
                        max_z: z1,
                        height,
                        wall_id: next_wall_id,
                        material,
                        painting: None,
                        kind: h_special[r][c].unwrap_or(WallKind::Solid),
                        grid_edge: Some((true, r, c)),
                    });
                    next_wall_id += 1;
                }
            }
        }

        // 6. Costruiamo i muri verticali (Nord-Sud): campate tra pilastro r e pilastro r+1
        let mut v_wall_info: Vec<Vec<Option<(f32, WallMaterial)>>> =
            vec![vec![None; cols + 1]; rows];

        for c in 0..=cols {
            let x0 = origin_x + (c as f64) * CELL_PITCH_M;
            let x1 = x0 + WALL_THICKNESS_M;
            for r in 0..rows {
                if v_walls[r][c] {
                    let z0 = origin_z + (r as f64) * CELL_PITCH_M + WALL_THICKNESS_M;
                    let z1 = origin_z + ((r + 1) as f64) * CELL_PITCH_M;
                    let (height, material) = if let Some(special_kind) = v_special[r][c] {
                        match special_kind {
                            WallKind::SlidingDoor { .. } => (2.45_f32, WallMaterial::Slate),
                            WallKind::Breakable { .. } => (2.45_f32, WallMaterial::Brick),
                            WallKind::Solid => pick_height_and_material(
                                &mut rng,
                                &mut prev_height,
                                &mut prev_material,
                            ),
                        }
                    } else {
                        pick_height_and_material(&mut rng, &mut prev_height, &mut prev_material)
                    };
                    v_wall_info[r][c] = Some((height, material));

                    let _painting = if v_special[r][c].is_none() {
                        maybe_painting(&mut rng, z1 - z0, height)
                    } else {
                        None
                    };

                    self.walls.push(HedgeWallBox {
                        min_x: x0,
                        max_x: x1,
                        min_z: z0,
                        max_z: z1,
                        height,
                        wall_id: next_wall_id,
                        material,
                        painting: None,
                        kind: v_special[r][c].unwrap_or(WallKind::Solid),
                        grid_edge: Some((false, r, c)),
                    });
                    next_wall_id += 1;
                }
            }
        }

        // 7. Costruiamo i pilastri d'angolo e di giunzione (0.5m x 0.5m):
        //    Un singolo pilastro disgiunto per ogni nodo (r, c) incidente con almeno un muro e non rimosso per stanze.
        //    ZERO sovrapposizioni: ogni pilastro occupa ESATTAMENTE lo spazio [c*3, c*3+0.5] x [r*3, r*3+0.5]!
        for r in 0..=rows {
            let z0 = origin_z + (r as f64) * CELL_PITCH_M;
            let z1 = z0 + WALL_THICKNESS_M;
            for c in 0..=cols {
                let mut incident: Vec<(f32, WallMaterial)> = Vec::with_capacity(4);
                if c > 0 {
                    if let Some(info) = h_wall_info[r][c - 1] {
                        incident.push(info);
                    }
                }
                if c < cols {
                    if let Some(info) = h_wall_info[r][c] {
                        incident.push(info);
                    }
                }
                if r > 0 {
                    if let Some(info) = v_wall_info[r - 1][c] {
                        incident.push(info);
                    }
                }
                if r < rows {
                    if let Some(info) = v_wall_info[r][c] {
                        incident.push(info);
                    }
                }

                if !incident.is_empty() {
                    let max_h = incident.iter().map(|(h, _)| *h).fold(0.0_f32, f32::max);
                    let best_mat = incident
                        .iter()
                        .find(|(h, _)| (*h - max_h).abs() < 1e-4)
                        .map(|(_, m)| *m)
                        .unwrap_or(incident[0].1);

                    let x0 = origin_x + (c as f64) * CELL_PITCH_M;
                    let x1 = x0 + WALL_THICKNESS_M;

                    self.walls.push(HedgeWallBox {
                        min_x: x0,
                        max_x: x1,
                        min_z: z0,
                        max_z: z1,
                        height: max_h,
                        wall_id: 0, // I pilastri d'angolo non hanno numerazione propria
                        material: best_mat,
                        painting: None,
                        kind: WallKind::Solid,
                        grid_edge: None,
                    });
                }
            }
        }

        // 8. Genera i quadri autonomi su un numero casuale di muri tra 1/10 e 1/4 del totale
        let mut eligible_walls: Vec<usize> = self
            .walls
            .iter()
            .enumerate()
            .filter_map(|(idx, w)| {
                let len = (w.max_x - w.min_x).max(w.max_z - w.min_z);
                if w.wall_id > 0 && w.kind == WallKind::Solid && len >= 1.8 && w.height >= 1.75 {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();
        if !eligible_walls.is_empty() {
            let min_p = (self.walls.len() / 10).max(1);
            let max_p = (self.walls.len() / 4).max(min_p);
            let target_count =
                (min_p + rng.next_usize(max_p - min_p + 1)).min(eligible_walls.len());
            for i in (1..eligible_walls.len()).rev() {
                let j = rng.next_usize(i + 1);
                eligible_walls.swap(i, j);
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
            for &w_idx in eligible_walls.iter().take(target_count) {
                let bg_idx = rng.next_usize(bg_palettes.len());
                let fg_idx = rng.next_usize(fg_palettes.len());
                let acc_idx =
                    (fg_idx + 1 + rng.next_usize(fg_palettes.len() - 1)) % fg_palettes.len();
                let face_mask = match rng.next_usize(3) {
                    0 => 0b01,
                    1 => 0b10,
                    _ => 0b11,
                };
                let paint = WallPainting {
                    shape: GeometricShape::from_index(rng.next_usize(6)),
                    bg_color: bg_palettes[bg_idx],
                    fg_color: fg_palettes[fg_idx],
                    accent_color: fg_palettes[acc_idx],
                    face_mask,
                };
                let value = (1 + rng.next_usize(100)) as u32 * 10;
                let wall_id = self.walls[w_idx].wall_id;
                self.walls[w_idx].painting = Some(paint);
                let kind_roll = rng.next_usize(100);
                let (kind, final_value) = if kind_roll < 15 {
                    (
                        PaintingKind::Vortex,
                        500 + (rng.next_usize(151) as u32) * 10,
                    )
                } else if kind_roll < 30 {
                    (
                        PaintingKind::Treasure,
                        2000 + (rng.next_usize(201) as u32) * 10,
                    )
                } else {
                    (PaintingKind::Normal, value)
                };
                self.paintings.push(MazePainting {
                    id: self.paintings.len() + 1,
                    wall_id,
                    painting: paint,
                    value: final_value,
                    revealed: false,
                    owner_player_idx: None,
                    kind,
                });
            }
        }
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Aggiorna raccolta chiavi e animazione delle porte scorrevoli, aprendo la griglia BFS quando percorribili
    pub fn update_doors_and_keys(&mut self, dt: f32, char_positions: &[(f64, f64)]) {
        if !self.enabled {
            return;
        }
        for k in &mut self.keys {
            if k.collected {
                continue;
            }
            for &(px, pz) in char_positions {
                let d2 = (k.pos.0 - px).powi(2) + (k.pos.1 - pz).powi(2);
                if d2 <= 0.75 * 0.75 {
                    k.collected = true;
                    self.keys_collected += 1;
                    break;
                }
            }
        }

        for w in &mut self.walls {
            let mut open_edge = None;
            let mut close_edge = None;
            if let WallKind::SlidingDoor {
                open_progress,
                target_open,
                ..
            } = &mut w.kind
            {
                let target = if *target_open { 1.0_f32 } else { 0.0_f32 };
                if (*open_progress - target).abs() > 0.001 {
                    let step = 1.8 * dt;
                    if *open_progress < target {
                        *open_progress = (*open_progress + step).min(target);
                    } else {
                        *open_progress = (*open_progress - step).max(target);
                    }
                }
                if *open_progress >= 0.85 {
                    open_edge = w.grid_edge;
                } else {
                    close_edge = w.grid_edge;
                }
            } else if let WallKind::Breakable { broken: true } = w.kind {
                open_edge = w.grid_edge;
            }

            if let Some((is_h, er, ec)) = open_edge {
                if is_h && er < self.h_walls.len() && ec < self.h_walls[er].len() {
                    self.h_walls[er][ec] = false;
                } else if !is_h && er < self.v_walls.len() && ec < self.v_walls[er].len() {
                    self.v_walls[er][ec] = false;
                }
            } else if let Some((is_h, er, ec)) = close_edge {
                if is_h && er < self.h_walls.len() && ec < self.h_walls[er].len() {
                    self.h_walls[er][ec] = true;
                } else if !is_h && er < self.v_walls.len() && ec < self.v_walls[er].len() {
                    self.v_walls[er][ec] = true;
                }
            }
        }
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Se c'è un muro/porta entro 1.8m da `pos`, restituisce l'angolo `heading_yaw` perpendicolare verso quel muro
    pub fn nearby_painting_wall_yaw(&self, pos: (f64, f64)) -> Option<f32> {
        if !self.enabled {
            return None;
        }
        let max_d2 = 1.8 * 1.8;
        let mut best: Option<(f64, bool, f64, f64)> = None;
        for w in &self.walls {
            let d2 = w.dist_sq_to_point(pos.0, pos.1);
            if d2 < max_d2 && best.map_or(true, |(bd2, _, _, _)| d2 < bd2) {
                let is_ew = (w.max_x - w.min_x) >= (w.max_z - w.min_z);
                let cx = (w.min_x + w.max_x) * 0.5;
                let cz = (w.min_z + w.max_z) * 0.5;
                best = Some((d2, is_ew, cx, cz));
            }
        }
        let (_, is_ew, cx, cz) = best?;
        let yaw = if is_ew {
            if pos.1 < cz {
                0.0
            } else {
                std::f32::consts::PI
            }
        } else if pos.0 < cx {
            std::f32::consts::FRAC_PI_2
        } else {
            3.0 * std::f32::consts::FRAC_PI_2
        };
        Some(yaw)
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Restituisce true se `pos` è all'interno del perimetro del labirinto (con margine `margin`)
    pub fn is_point_inside_bounds(&self, pos: (f64, f64), margin: f64) -> bool {
        if !self.enabled {
            return true;
        }
        let min_x = self.origin_sw_pos.0 + margin;
        let max_x = self.origin_sw_pos.0 + self.actual_width_ew_m - margin;
        let min_z = self.origin_sw_pos.1 + margin;
        let max_z = self.origin_sw_pos.1 + self.actual_length_ns_m - margin;
        pos.0 >= min_x && pos.0 <= max_x && pos.1 >= min_z && pos.1 <= max_z
    }

    /// Mantiene `pos` sempre all'interno del perimetro del labirinto (con margine `margin`)
    pub fn clamp_pos_inside(&self, pos: (f64, f64), margin: f64) -> (f64, f64) {
        if !self.enabled {
            return pos;
        }
        let min_x = self.origin_sw_pos.0 + margin;
        let max_x = (self.origin_sw_pos.0 + self.actual_width_ew_m - margin).max(min_x);
        let min_z = self.origin_sw_pos.1 + margin;
        let max_z = (self.origin_sw_pos.1 + self.actual_length_ns_m - margin).max(min_z);
        (pos.0.clamp(min_x, max_x), pos.1.clamp(min_z, max_z))
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Restituisce un punto calpestabile davanti al muro `wall_id` (`prefer_outer`: esterno vs interno rispetto al centro del labirinto)
    pub fn wall_target_point(&self, wall_id: usize, prefer_outer: bool) -> Option<(f64, f64)> {
        if wall_id == 0 {
            return None;
        }
        let w = self.walls.iter().find(|w| w.wall_id == wall_id)?;
        let cx = (w.min_x + w.max_x) * 0.5;
        let cz = (w.min_z + w.max_z) * 0.5;
        let offset = 0.65;
        let (p_a, p_b) = if (w.max_x - w.min_x) >= (w.max_z - w.min_z) {
            ((cx, w.min_z - offset), (cx, w.max_z + offset))
        } else {
            ((w.min_x - offset, cz), (w.max_x + offset, cz))
        };
        let maze_cx = self.origin_sw_pos.0 + self.actual_width_ew_m * 0.5;
        let maze_cz = self.origin_sw_pos.1 + self.actual_length_ns_m * 0.5;
        let d_a = (p_a.0 - maze_cx).powi(2) + (p_a.1 - maze_cz).powi(2);
        let d_b = (p_b.0 - maze_cx).powi(2) + (p_b.1 - maze_cz).powi(2);
        let (first, _second) = if prefer_outer {
            if d_a >= d_b {
                (p_a, p_b)
            } else {
                (p_b, p_a)
            }
        } else if d_a <= d_b {
            (p_a, p_b)
        } else {
            (p_b, p_a)
        };
        let rad = FIXED_CHARACTER_COLLISION_RADIUS_M + 0.04;
        let is_ew = (w.max_x - w.min_x) >= (w.max_z - w.min_z);
        let maze_cx = self.origin_sw_pos.0 + self.actual_width_ew_m * 0.5;
        let maze_cz = self.origin_sw_pos.1 + self.actual_length_ns_m * 0.5;
        let try_side = |use_outer: bool| -> Option<(f64, f64)> {
            for off in [0.65, 0.95, 1.25, 0.45] {
                let (pa, na, pb, nb) = if is_ew {
                    (
                        (cx, w.min_z - off),
                        (0.0, -1.0),
                        (cx, w.max_z + off),
                        (0.0, 1.0),
                    )
                } else {
                    (
                        (w.min_x - off, cz),
                        (-1.0, 0.0),
                        (w.max_x + off, cz),
                        (1.0, 0.0),
                    )
                };
                let dot_a = (cx - maze_cx) * na.0 + (cz - maze_cz) * na.1;
                let a_is_outer = if dot_a.abs() > 1e-4 {
                    dot_a > 0.0
                } else {
                    (na.0 + na.1) > 0.0
                };
                let _ = nb;
                let cand = if use_outer == a_is_outer { pa } else { pb };
                if self.is_point_inside_bounds(cand, 0.35)
                    && !self.check_collision(cand.0, cand.1, rad)
                {
                    return Some(cand);
                }
            }
            None
        };
        if let Some(pt) = try_side(prefer_outer) {
            Some(pt)
        } else if let Some(pt) = try_side(!prefer_outer) {
            Some(pt)
        } else {
            Some(self.clamp_pos_inside(first, 0.55))
        }
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Demolisce il muro più vicino entro 2.1m da `pos` solo se il personaggio è rivolto perpendicolarmente verso il muro
    pub fn demolish_nearest_wall(&mut self, pos: (f64, f64), yaw: f32) -> Result<bool, usize> {
        if !self.enabled {
            return Ok(false);
        }
        let max_d2 = 4.0 * 4.0;
        let (fx, fz) = ((yaw as f64).sin(), (yaw as f64).cos());
        let mut best_idx: Option<usize> = None;
        let mut best_d2 = max_d2;
        for (idx, w) in self.walls.iter().enumerate() {
            if matches!(w.kind, WallKind::SlidingDoor { .. }) {
                continue;
            }
            let d2 = w.dist_sq_to_point(pos.0, pos.1);
            if d2 < best_d2 {
                let is_ew = (w.max_x - w.min_x) >= (w.max_z - w.min_z);
                let (nx, nz) = if is_ew {
                    let cz = (w.min_z + w.max_z) * 0.5;
                    (0.0, if cz >= pos.1 { 1.0 } else { -1.0 })
                } else {
                    let cx = (w.min_x + w.max_x) * 0.5;
                    (if cx >= pos.0 { 1.0 } else { -1.0 }, 0.0)
                };
                if fx * nx + fz * nz >= 0.90 {
                    best_d2 = d2;
                    best_idx = Some(idx);
                }
            }
        }
        let Some(idx) = best_idx else {
            return Ok(false);
        };
        let wall_id = self.walls[idx].wall_id;
        if wall_id > 0 && self.paintings.iter().any(|p| p.wall_id == wall_id) {
            return Err(wall_id);
        }
        let removed = self.walls.remove(idx);
        let mut undone_boxes = vec![removed.clone()];
        if removed.wall_id > 0 {
            let mut i = 0;
            while i < self.walls.len() {
                let w = &self.walls[i];
                let touches = w.wall_id == 0
                    && w.min_x <= removed.max_x + 0.05
                    && w.max_x >= removed.min_x - 0.05
                    && w.min_z <= removed.max_z + 0.05
                    && w.max_z >= removed.min_z - 0.05;
                if touches {
                    undone_boxes.push(self.walls.remove(i));
                } else {
                    i += 1;
                }
            }
        }
        if let Some((is_h, er, ec)) = removed.grid_edge {
            if is_h && er < self.h_walls.len() && ec < self.h_walls[er].len() {
                self.h_walls[er][ec] = false;
            } else if !is_h && er < self.v_walls.len() && ec < self.v_walls[er].len() {
                self.v_walls[er][ec] = false;
            }
        }
        self.wall_undo_stack
            .push(WallUndoOp::Demolished(undone_boxes));
        if self.wall_undo_stack.len() > 4 {
            self.wall_undo_stack.remove(0);
        }
        Ok(true)
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Costruisce un muro standard sul bordo della cella davanti al personaggio (`pos`, `yaw`)
    pub fn build_standard_wall_ahead(&mut self, pos: (f64, f64), yaw: f32) -> bool {
        if !self.enabled || self.rows == 0 || self.cols == 0 {
            return false;
        }
        let (r, c) = self.world_to_clamped_cell(pos.0, pos.1);
        let (s, cs) = (yaw as f64).sin_cos();
        let (is_h, er, ec) = if s.abs() >= cs.abs() {
            if s > 0.0 {
                (false, r, c + 1)
            } else {
                (false, r, c)
            }
        } else if cs > 0.0 {
            (true, r + 1, c)
        } else {
            (true, r, c)
        };

        if is_h {
            if er >= self.h_walls.len() || ec >= self.h_walls[er].len() || self.h_walls[er][ec] {
                return false;
            }
            self.h_walls[er][ec] = true;
            let min_z = self.origin_sw_pos.1 + (er as f64) * CELL_PITCH_M;
            let max_z = min_z + WALL_THICKNESS_M;
            let corner_l_x = self.origin_sw_pos.0 + (ec as f64) * CELL_PITCH_M;
            let corner_r_x = self.origin_sw_pos.0 + ((ec + 1) as f64) * CELL_PITCH_M;
            let has_left_corner = self.walls.iter().any(|w| {
                w.min_x < corner_l_x + WALL_THICKNESS_M - 0.02
                    && w.max_x > corner_l_x + 0.02
                    && w.min_z < max_z - 0.02
                    && w.max_z > min_z + 0.02
            });
            let has_right_corner = self.walls.iter().any(|w| {
                w.min_x < corner_r_x + WALL_THICKNESS_M - 0.02
                    && w.max_x > corner_r_x + 0.02
                    && w.min_z < max_z - 0.02
                    && w.max_z > min_z + 0.02
            });
            let min_x = corner_l_x
                + if has_left_corner {
                    WALL_THICKNESS_M
                } else {
                    0.0
                };
            let max_x = corner_r_x
                + if has_right_corner {
                    0.0
                } else {
                    WALL_THICKNESS_M
                };
            let wall_id = self.walls.iter().map(|w| w.wall_id).max().unwrap_or(0) + 1;
            self.walls.push(HedgeWallBox {
                min_x,
                max_x,
                min_z,
                max_z,
                height: 2.45,
                wall_id,
                material: WallMaterial::Stone,
                painting: None,
                kind: WallKind::Solid,
                grid_edge: Some((true, er, ec)),
            });
            self.wall_undo_stack.push(WallUndoOp::Built {
                wall_id,
                grid_edge: Some((true, er, ec)),
            });
            if self.wall_undo_stack.len() > 4 {
                self.wall_undo_stack.remove(0);
            }
            true
        } else {
            if er >= self.v_walls.len() || ec >= self.v_walls[er].len() || self.v_walls[er][ec] {
                return false;
            }
            self.v_walls[er][ec] = true;
            let min_x = self.origin_sw_pos.0 + (ec as f64) * CELL_PITCH_M;
            let max_x = min_x + WALL_THICKNESS_M;
            let corner_b_z = self.origin_sw_pos.1 + (er as f64) * CELL_PITCH_M;
            let corner_t_z = self.origin_sw_pos.1 + ((er + 1) as f64) * CELL_PITCH_M;
            let has_bot_corner = self.walls.iter().any(|w| {
                w.min_z < corner_b_z + WALL_THICKNESS_M - 0.02
                    && w.max_z > corner_b_z + 0.02
                    && w.min_x < max_x - 0.02
                    && w.max_x > min_x + 0.02
            });
            let has_top_corner = self.walls.iter().any(|w| {
                w.min_z < corner_t_z + WALL_THICKNESS_M - 0.02
                    && w.max_z > corner_t_z + 0.02
                    && w.min_x < max_x - 0.02
                    && w.max_x > min_x + 0.02
            });
            let mut min_z = corner_b_z
                + if has_bot_corner {
                    WALL_THICKNESS_M
                } else {
                    0.0
                };
            let mut max_z = corner_t_z
                + if has_top_corner {
                    0.0
                } else {
                    WALL_THICKNESS_M
                };
            if (max_z - min_z) < 2.0 {
                let cz = (min_z + max_z) * 0.5;
                min_z = cz - 1.0;
                max_z = cz + 1.0;
            }
            let wall_id = self.walls.iter().map(|w| w.wall_id).max().unwrap_or(0) + 1;
            self.walls.push(HedgeWallBox {
                min_x,
                max_x,
                min_z,
                max_z,
                height: 2.45,
                wall_id,
                material: WallMaterial::Stone,
                painting: None,
                kind: WallKind::Solid,
                grid_edge: Some((false, er, ec)),
            });
            self.wall_undo_stack.push(WallUndoOp::Built {
                wall_id,
                grid_edge: Some((false, er, ec)),
            });
            if self.wall_undo_stack.len() > 4 {
                self.wall_undo_stack.remove(0);
            }
            true
        }
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Annulla l'ultima operazione di demolizione/costruzione muro (fino a 4 livelli)
    pub fn undo_wall_op(&mut self) -> bool {
        let Some(op) = self.wall_undo_stack.pop() else {
            return false;
        };
        match op {
            WallUndoOp::Demolished(boxes) => {
                for b in boxes {
                    if let Some((is_h, er, ec)) = b.grid_edge {
                        if is_h && er < self.h_walls.len() && ec < self.h_walls[er].len() {
                            self.h_walls[er][ec] = true;
                        } else if !is_h && er < self.v_walls.len() && ec < self.v_walls[er].len() {
                            self.v_walls[er][ec] = true;
                        }
                    }
                    self.walls.push(b);
                }
            }
            WallUndoOp::Built { wall_id, grid_edge } => {
                self.walls.retain(|w| w.wall_id != wall_id);
                if let Some((is_h, er, ec)) = grid_edge {
                    if is_h && er < self.h_walls.len() && ec < self.h_walls[er].len() {
                        self.h_walls[er][ec] = false;
                    } else if !is_h && er < self.v_walls.len() && ec < self.v_walls[er].len() {
                        self.v_walls[er][ec] = false;
                    }
                }
            }
        }
        true
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Converte una stringa esadecimale `#RRGGBBAA` (o `#RRGGBB`) in `[f32; 4]`
    pub fn parse_hex_rgba(s: &str, fallback: [f32; 4]) -> [f32; 4] {
        let hex = s.trim().trim_start_matches('#');
        if hex.len() == 8 {
            if let (Ok(r), Ok(g), Ok(b), Ok(a)) = (
                u8::from_str_radix(&hex[0..2], 16),
                u8::from_str_radix(&hex[2..4], 16),
                u8::from_str_radix(&hex[4..6], 16),
                u8::from_str_radix(&hex[6..8], 16),
            ) {
                return [
                    r as f32 / 255.0,
                    g as f32 / 255.0,
                    b as f32 / 255.0,
                    a as f32 / 255.0,
                ];
            }
        } else if hex.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&hex[0..2], 16),
                u8::from_str_radix(&hex[2..4], 16),
                u8::from_str_radix(&hex[4..6], 16),
            ) {
                return [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
            }
        }
        fallback
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Restituisce un eventuale messaggio di avviso se il personaggio è vicino a una porta
    pub fn nearby_door_prompt(&self, pos: (f64, f64)) -> Option<&'static str> {
        if !self.enabled {
            return None;
        }
        let max_d2 = 4.0 * 4.0;
        let mut best: Option<(f64, WallKind)> = None;

        for w in &self.walls {
            let is_interactive = matches!(
                w.kind,
                WallKind::Breakable { broken: false } | WallKind::SlidingDoor { .. }
            );
            if !is_interactive {
                continue;
            }
            let d2 = w.dist_sq_to_point(pos.0, pos.1);
            if d2 < max_d2 && best.map_or(true, |(bd2, _)| d2 < bd2) {
                best = Some((d2, w.kind));
            }
        }

        let (_, kind) = best?;
        match kind {
            WallKind::Breakable { broken: false } => {
                Some("🧱 Muro abbattibile: premi [Spazio] o [F] per abbattere")
            }
            WallKind::SlidingDoor {
                locked,
                target_open,
                ..
            } => {
                if locked {
                    if self.keys_collected > 0 {
                        Some("🔑 Porta chiusa: premi [Spazio] o [F] per sbloccare (1 chiave)")
                    } else {
                        Some("🔒 Porta chiusa: serve una chiave dorata!")
                    }
                } else if !target_open {
                    Some("🚪 Porta scorrevole: premi [Spazio] o [F] per aprire")
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Tenta di interagire (abbattere muro o aprire/chiudere porta scorrevole) vicino alla posizione `pos`
    pub fn try_interact_near(&mut self, pos: (f64, f64)) -> Option<&'static str> {
        if !self.enabled {
            return None;
        }
        let max_d2 = 4.0 * 4.0;
        let mut best_idx: Option<usize> = None;
        let mut best_d2 = max_d2;

        for (idx, w) in self.walls.iter().enumerate() {
            let is_interactive = matches!(
                w.kind,
                WallKind::Breakable { broken: false } | WallKind::SlidingDoor { .. }
            );
            if !is_interactive {
                continue;
            }
            let d2 = w.dist_sq_to_point(pos.0, pos.1);
            if d2 < best_d2 {
                best_d2 = d2;
                best_idx = Some(idx);
            }
        }

        let idx = best_idx?;
        let mut opened_edge = None;
        let msg = match &mut self.walls[idx].kind {
            WallKind::Breakable { broken } => {
                *broken = true;
                opened_edge = self.walls[idx].grid_edge;
                "Muro abbattuto!"
            }
            WallKind::SlidingDoor {
                locked,
                target_open,
                ..
            } => {
                if *locked {
                    if self.keys_collected > 0 {
                        self.keys_collected -= 1;
                        *locked = false;
                        *target_open = true;
                        "Porta sbloccata con chiave!"
                    } else {
                        "Porta chiusa: serve una chiave dorata!"
                    }
                } else {
                    *target_open = !*target_open;
                    if *target_open {
                        "Porta scorrevole aperta!"
                    } else {
                        "Porta scorrevole chiusa!"
                    }
                }
            }
            WallKind::Solid => return None,
        };

        if let Some((is_h, er, ec)) = opened_edge {
            if is_h && er < self.h_walls.len() && ec < self.h_walls[er].len() {
                self.h_walls[er][ec] = false;
            } else if !is_h && er < self.v_walls.len() && ec < self.v_walls[er].len() {
                self.v_walls[er][ec] = false;
            }
        }

        Some(msg)
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Centro nel mondo `(X, Z)` della cella `(r, c)`
    pub fn cell_center_world(&self, r: usize, c: usize) -> (f64, f64) {
        let cx = self.origin_sw_pos.0
            + WALL_THICKNESS_M
            + (c as f64) * CELL_PITCH_M
            + CORRIDOR_WIDTH_M * 0.5;
        let cz = self.origin_sw_pos.1
            + WALL_THICKNESS_M
            + (r as f64) * CELL_PITCH_M
            + CORRIDOR_WIDTH_M * 0.5;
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

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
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

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
    /// Calcola con BFS il percorso fino al punto `to_world_pos` cliccato nel mondo,
    /// oppure fino al punto raggiungibile più vicino se `to_world_pos` non è raggiungibile.
    /// Restituisce `(waypoints, exact_reachable)`.
    /// Verifica se il segmento tra `a` e `b` è libero da ostacoli (per tagliare i percorsi in diagonale)
    fn has_line_of_sight(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        let dx = b.0 - a.0;
        let dz = b.1 - a.1;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist < 1e-6 {
            return true;
        }
        let steps = (dist / 0.15).ceil().max(1.0) as usize;
        let radius = FIXED_CHARACTER_COLLISION_RADIUS_M + 0.04;
        for s in 1..=steps {
            let t = (s as f64) / (steps as f64);
            let px = a.0 + dx * t;
            let pz = a.1 + dz * t;
            if self.check_collision(px, pz, radius) {
                return false;
            }
        }
        true
    }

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
            to_world_pos.0.clamp(min_x - 2.0, max_x + 2.0),
            to_world_pos.1.clamp(min_z - 2.0, max_z + 2.0),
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
        }

        // String-pulling: taglia in diagonale i waypoint superflui quando c'è linea visiva libera dai muri
        if waypoints.len() > 1 {
            let mut smoothed = Vec::with_capacity(waypoints.len());
            let mut cur = from_world_pos;
            let mut i = 0;
            while i < waypoints.len() {
                let mut furthest = i;
                for j in (i + 1..waypoints.len()).rev() {
                    if self.has_line_of_sight(cur, waypoints[j]) {
                        furthest = j;
                        break;
                    }
                }
                smoothed.push(waypoints[furthest]);
                cur = waypoints[furthest];
                i = furthest + 1;
            }
            waypoints = smoothed;
        } else if waypoints.is_empty() {
            waypoints.push(self.cell_center_world(target_cell.0, target_cell.1));
        }

        (waypoints, exact_reachable)
    }

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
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

        if let Some(ex) = exits
            .iter()
            .find(|e| e.cell_r == cur_r && e.cell_c == cur_c)
        {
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
            (-1, 0, 0.0, -1.0, cur_r > 0 && !self.h_walls[cur_r][cur_c]),
            (
                0,
                1,
                1.0,
                0.0,
                cur_c + 1 < self.cols && !self.v_walls[cur_r][cur_c + 1],
            ),
            (0, -1, -1.0, 0.0, cur_c > 0 && !self.v_walls[cur_r][cur_c]),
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

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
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

    //--------------------------------------
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //
    //blk
    //--------------------------------------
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
            if self.show_special_spheres {
                for p in &self.paintings {
                    if !p.revealed && p.kind != PaintingKind::Normal {
                        if let Some(w) = self.walls.iter().find(|w| w.wall_id == p.wall_id) {
                            let cx_w = ((w.min_x + w.max_x) * 0.5 - ref_world_pos.0) as f32;
                            let cz_w = ((w.min_z + w.max_z) * 0.5 - ref_world_pos.1) as f32;
                            out_segments.push(GpuSegmentInstance {
                                start_and_radius: [cx_w, WALL_HEIGHT_M + 0.32, cz_w, 0.32],
                                end_and_thickness: [cx_w, WALL_HEIGHT_M + 0.322, cz_w, 0.32],
                                color: Self::parse_hex_rgba(
                                    &self.sphere_color_hex,
                                    [0.06, 0.14, 0.55, 1.0],
                                ),
                            });
                        }
                    }
                }
            }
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
                let p0 = face_pt(
                    origin,
                    right,
                    cu + radius * a0.cos(),
                    cv + radius * a0.sin(),
                );
                let p1 = face_pt(
                    origin,
                    right,
                    cu + radius * a1.cos(),
                    cv + radius * a1.sin(),
                );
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
                                num: usize,
                                is_outer: bool| {
            let s = format!("{} {}", num, if is_outer { "E" } else { "I" });
            let digits = s.as_bytes();
            let digit_w = 0.13_f32;
            let digit_h = 0.22_f32;
            let gap = 0.045_f32;
            let stroke = 0.026_f32;
            let total_w =
                (digits.len() as f32) * digit_w + ((digits.len().saturating_sub(1)) as f32) * gap;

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

            // Spostamento netto in avanti per i segmenti delle cifre (elimina z-fighting)
            let fg_origin = [
                origin[0] + normal[0] * 0.012,
                origin[1],
                origin[2] + normal[2] * 0.012,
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
                    b'E' => 0b1111001,
                    b'I' => 0,
                    _ => 0,
                };
                let x_left = cu - total_w * 0.5 + (di as f32) * (digit_w + gap);
                let x_right = x_left + digit_w;
                let y_bot = cv - digit_h * 0.5;
                let y_mid = cv;
                let y_top = cv + digit_h * 0.5;

                if ch == b'I' {
                    let x_mid = (x_left + x_right) * 0.5;
                    push_face_quad(solids, fg_origin, right, normal, x_left, y_top - stroke, x_right, y_top, digit_col);
                    push_face_quad(solids, fg_origin, right, normal, x_left, y_bot, x_right, y_bot + stroke, digit_col);
                    push_face_quad(solids, fg_origin, right, normal, x_mid - stroke * 0.5, y_bot, x_mid + stroke * 0.5, y_top, digit_col);
                }

                if mask & (1 << 0) != 0 {
                    push_face_quad(
                        solids,
                        fg_origin,
                        right,
                        normal,
                        x_left,
                        y_top - stroke,
                        x_right,
                        y_top,
                        digit_col,
                    );
                }
                if mask & (1 << 1) != 0 {
                    push_face_quad(
                        solids,
                        fg_origin,
                        right,
                        normal,
                        x_right - stroke,
                        y_mid - stroke * 0.5,
                        x_right,
                        y_top,
                        digit_col,
                    );
                }
                if mask & (1 << 2) != 0 {
                    push_face_quad(
                        solids,
                        fg_origin,
                        right,
                        normal,
                        x_right - stroke,
                        y_bot,
                        x_right,
                        y_mid + stroke * 0.5,
                        digit_col,
                    );
                }
                if mask & (1 << 3) != 0 {
                    push_face_quad(
                        solids,
                        fg_origin,
                        right,
                        normal,
                        x_left,
                        y_bot,
                        x_right,
                        y_bot + stroke,
                        digit_col,
                    );
                }
                if mask & (1 << 4) != 0 {
                    push_face_quad(
                        solids,
                        fg_origin,
                        right,
                        normal,
                        x_left,
                        y_bot,
                        x_left + stroke,
                        y_mid + stroke * 0.5,
                        digit_col,
                    );
                }
                if mask & (1 << 5) != 0 {
                    push_face_quad(
                        solids,
                        fg_origin,
                        right,
                        normal,
                        x_left,
                        y_mid - stroke * 0.5,
                        x_left + stroke,
                        y_top,
                        digit_col,
                    );
                }
                if mask & (1 << 6) != 0 {
                    push_face_quad(
                        solids,
                        fg_origin,
                        right,
                        normal,
                        x_left,
                        y_mid - stroke * 0.5,
                        x_right,
                        y_mid + stroke * 0.5,
                        digit_col,
                    );
                }
            }
        };

        // 0. Tappeto rosso sul pavimento delle stanze chiuse (anche quando porta aperta / muro abbattuto!)
        //    Il bordo dorato e il centro rosso sono tassellati in aree contigue disgiunte (senza alcuna
        //    sovrapposizione geometrica) ad una quota netta (Y = 0.035m) sopra il terreno: zero z-fighting!
        let y_carpet = 0.005_f32;
        let _border_w = 0.12_f32;
        let pad = 0.08_f32;
        let _carpet_gold = [0.86, 0.68, 0.22, 1.0];
        let carpet_red = [0.68, 0.08, 0.11, 1.0];

        for room in &self.closed_rooms {
            let rx0 = (room.min_x - ref_world_pos.0) as f32;
            let rx1 = (room.max_x - ref_world_pos.0) as f32;
            let rz0 = (room.min_z - ref_world_pos.1) as f32;
            let rz1 = (room.max_z - ref_world_pos.1) as f32;
            let rcx = (rx0 + rx1) * 0.5;
            let rcz = (rz0 + rz1) * 0.5;
            if rcx.abs() > cull_radius as f32 || rcz.abs() > cull_radius as f32 {
                continue;
            }

            let x_out0 = rx0 + pad;
            let x_out1 = rx1 - pad;
            let z_out0 = rz0 + pad;
            let z_out1 = rz1 - pad;

            if x_out1 > x_out0 && z_out1 > z_out0 {
                // Tappeto
                let carpet_col = Self::parse_hex_rgba(&self.carpet_color_hex, carpet_red);
                push_quad(
                    out_solids,
                    [x_out0, y_carpet, z_out1],
                    [x_out1, y_carpet, z_out1],
                    [x_out1, y_carpet, z_out0],
                    [x_out0, y_carpet, z_out0],
                    [0.0, 1.0, 0.0],
                    carpet_col,
                );
            } else {
                // Stanza piccola: tappeto rosso semplice
                push_quad(
                    out_solids,
                    [x_out0, y_carpet, z_out1],
                    [x_out1, y_carpet, z_out1],
                    [x_out1, y_carpet, z_out0],
                    [x_out0, y_carpet, z_out0],
                    [0.0, 1.0, 0.0],
                    carpet_red,
                );
            }
        }

        // 0b. Chiavi dorate visibili sul terreno
        for k in &self.keys {
            if k.collected {
                continue;
            }
            let kx = (k.pos.0 - ref_world_pos.0) as f32;
            let kz = (k.pos.1 - ref_world_pos.1) as f32;
            if kx.abs() > cull_radius as f32 || kz.abs() > cull_radius as f32 {
                continue;
            }
            let gold = [1.0, 0.84, 0.12, 1.0];
            // Testa della chiave (sfera dorata più grande)
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [kx - 0.22, 0.42, kz, 0.18],
                end_and_thickness: [kx - 0.22, 0.42, kz, 0.0],
                color: gold,
            });
            // Stelo della chiave
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [kx - 0.18, 0.42, kz, 0.045],
                end_and_thickness: [kx + 0.34, 0.42, kz, 0.045],
                color: gold,
            });
            // Dente della chiave
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [kx + 0.26, 0.42, kz, 0.035],
                end_and_thickness: [kx + 0.26, 0.26, kz, 0.035],
                color: gold,
            });
            // Fascio verticale dorato per individuarla facilmente anche dall'alto
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [kx, 0.02, kz, 0.03],
                end_and_thickness: [kx, 1.45, kz, 0.015],
                color: [1.0, 0.92, 0.45, 0.85],
            });
        }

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

            let mut x0 = (w.min_x - ref_world_pos.0) as f32;
            let mut x1 = (w.max_x - ref_world_pos.0) as f32;
            let mut z0 = (w.min_z - ref_world_pos.1) as f32;
            let mut z1 = (w.max_z - ref_world_pos.1) as f32;
            let mut y0 = 0.0_f32;
            let mut y1 = w.height;

            let (mut top_color, mut side_color_a, mut side_color_b, mut edge_outline) =
                w.material.palette();

            match w.kind {
                WallKind::Solid => {
                    if w.material == WallMaterial::Stone {
                        top_color = [1.0, 1.0, 1.0, -2.0];
                        side_color_a = [1.0, 1.0, 1.0, -2.0];
                        side_color_b = [1.0, 1.0, 1.0, -2.0];
                    }
                }
                WallKind::Breakable { broken } => {
                    if broken {
                        // Macerie basse a terra dopo l'abbattimento
                        y1 = 0.12;
                        top_color = [0.42, 0.22, 0.16, 1.0];
                        side_color_a = [0.36, 0.18, 0.13, 1.0];
                        side_color_b = [0.32, 0.16, 0.12, 1.0];
                    } else {
                        // Muro abbattibile: texture mattoni (alpha < 0.0 attiva la brick_tex nello shader)
                        top_color = [0.68, 0.34, 0.20, 1.0];
                        side_color_a = [1.0, 1.0, 1.0, -1.0];
                        side_color_b = [1.0, 1.0, 1.0, -1.0];
                        edge_outline = [0.95, 0.65, 0.15, 1.0];
                    }
                }
                WallKind::SlidingDoor {
                    locked,
                    open_progress,
                    slide_vertical,
                    ..
                } => {
                    // Riduciamo lo spessore della porta (0.20m invece di 0.25m) per evitare sfarfallio nei muri
                    let is_ew_door = (x1 - x0) >= (z1 - z0);
                    if is_ew_door {
                        z0 += 0.025;
                        z1 -= 0.025;
                    } else {
                        x0 += 0.025;
                        x1 -= 0.025;
                    }
                    if locked {
                        // Porta scorrevole chiusa a chiave: metallo scuro + bordi dorati
                        top_color = [0.65, 0.48, 0.12, 1.0];
                        side_color_a = [0.22, 0.20, 0.28, 1.0];
                        side_color_b = [0.26, 0.23, 0.32, 1.0];
                        edge_outline = [0.98, 0.80, 0.18, 1.0];
                    } else {
                        // Porta scorrevole libera: acciaio azzurro-grigio
                        top_color = [0.32, 0.48, 0.62, 1.0];
                        side_color_a = [0.24, 0.38, 0.52, 1.0];
                        side_color_b = [0.28, 0.42, 0.56, 1.0];
                        edge_outline = [0.55, 0.85, 0.98, 1.0];
                    }
                    if slide_vertical {
                        let lift = open_progress * (w.height - 0.12);
                        y0 += lift;
                        y1 += lift;
                    } else {
                        let len_x = x1 - x0;
                        let len_z = z1 - z0;
                        if len_x >= len_z {
                            let shift = open_progress * (len_x - 0.08);
                            x0 += shift;
                            x1 += shift;
                        } else {
                            let shift = open_progress * (len_z - 0.08);
                            z0 += shift;
                            z1 += shift;
                        }
                    }
                }
            }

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

            // Barra rossa/blu 3D (0.1m x 0.2m x lunghezza muro) sopra muri abbattibili, porte scorrevoli o muro evidenziato
            let is_highlighted = self.highlighted_wall_id == Some(w.wall_id) && w.wall_id > 0;
            let is_interactive_bar = matches!(
                w.kind,
                WallKind::Breakable { broken: false } | WallKind::SlidingDoor { .. }
            );
            let is_unvisited_bar =
                self.highlight_unvisited_walls && w.wall_id > 0 && !self.visited_walls.contains(&w.wall_id);
            if is_highlighted || is_interactive_bar || is_unvisited_bar {
                let bar_h = if is_highlighted { 0.14_f32 } else { 0.10_f32 };
                let bar_w = if is_highlighted { 0.24_f32 } else { 0.20_f32 };
                let is_ew = (x1 - x0) >= (z1 - z0);
                let (bx0, bx1, bz0, bz1) = if is_ew {
                    (x0, x1, z1 - bar_w, z1)
                } else {
                    (x1 - bar_w, x1, z0, z1)
                };
                let by0 = y1;
                let by1 = y1 + bar_h;
                let bar_col = if is_highlighted {
                    [1.0, 0.94, 0.45, 1.0]
                } else if is_interactive_bar {
                    Self::parse_hex_rgba(&self.bar_color_hex, [0.16, 0.48, 0.96, 1.0])
                } else {
                    [0.89, 0.26, 0.20, 1.0]
                };
                push_quad(
                    out_solids,
                    [bx0, by1, bz1],
                    [bx1, by1, bz1],
                    [bx1, by1, bz0],
                    [bx0, by1, bz0],
                    [0.0, 1.0, 0.0],
                    bar_col,
                );
                push_quad(
                    out_solids,
                    [bx0, by0, bz1],
                    [bx1, by0, bz1],
                    [bx1, by1, bz1],
                    [bx0, by1, bz1],
                    [0.0, 0.0, 1.0],
                    bar_col,
                );
                push_quad(
                    out_solids,
                    [bx1, by0, bz0],
                    [bx0, by0, bz0],
                    [bx0, by1, bz0],
                    [bx1, by1, bz0],
                    [0.0, 0.0, -1.0],
                    bar_col,
                );
                push_quad(
                    out_solids,
                    [bx1, by0, bz1],
                    [bx1, by0, bz0],
                    [bx1, by1, bz0],
                    [bx1, by1, bz1],
                    [1.0, 0.0, 0.0],
                    bar_col,
                );
                push_quad(
                    out_solids,
                    [bx0, by0, bz0],
                    [bx0, by0, bz1],
                    [bx0, by1, bz1],
                    [bx0, by1, bz0],
                    [-1.0, 0.0, 0.0],
                    bar_col,
                );
            }

            // Dettagli visivi ravvicinati (numerazione muro + eventuali dipinti geometrici + simboli porte/muri abbattibili)
            let is_broken = matches!(w.kind, WallKind::Breakable { broken: true });
            let is_near_detail =
                !is_broken && dist_x <= detail_cull_radius && dist_z <= detail_cull_radius;
            if is_near_detail {
                let len_x = x1 - x0;
                let len_z = z1 - z0;
                let is_horizontal = len_x >= len_z;
                let face_len = if is_horizontal { len_x } else { len_z };
                let wall_h = y1 - y0;
                let wall_num = if w.wall_id > 0 { w.wall_id } else { idx + 1 };

                // Definiamo le due facce lunghe del muro: (origin, right, normal, bit_flag)
                // Spostiamo la base delle decorazioni di +0.028m (2.8 cm) per staccarla nettamente dal muro
                let faces: [([f32; 3], [f32; 3], [f32; 3], u8); 2] = if is_horizontal {
                    [
                        ([x0, y0, z1 + 0.028], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0b01),
                        (
                            [x1, y0, z0 - 0.028],
                            [-1.0, 0.0, 0.0],
                            [0.0, 0.0, -1.0],
                            0b10,
                        ),
                    ]
                } else {
                    [
                        (
                            [x1 + 0.028, y0, z1],
                            [0.0, 0.0, -1.0],
                            [1.0, 0.0, 0.0],
                            0b01,
                        ),
                        (
                            [x0 - 0.028, y0, z0],
                            [0.0, 0.0, 1.0],
                            [-1.0, 0.0, 0.0],
                            0b10,
                        ),
                    ]
                };

                let is_visited_wall = w.wall_id > 0 && self.visited_walls.contains(&w.wall_id);
                let visited_bar_col = if self.paintings.iter().any(|p| p.wall_id == w.wall_id) {
                    [0.06, 0.38, 0.68, 1.0] // Azzurro più scuro se il muro ha un quadro
                } else {
                    [0.15, 0.85, 0.95, 1.0] // Azzurro chiaro se il muro è vuoto
                };
                if is_visited_wall {
                    // Barra ciano anche sulla faccia superiore del muro (visibile dall'alto)
                    let top_y = y1 + 0.012;
                    let col = visited_bar_col;
                    let n = [0.0, 1.0, 0.0];
                    let base = out_solids.len();
                    let _ = base;
                    out_solids.push(SolidVertex {
                        world_pos: [x0 as f32, top_y, z0 as f32],
                        world_normal: n,
                        color: col,
                    });
                    out_solids.push(SolidVertex {
                        world_pos: [x0 as f32, top_y, z1 as f32],
                        world_normal: n,
                        color: col,
                    });
                    out_solids.push(SolidVertex {
                        world_pos: [x1 as f32, top_y, z1 as f32],
                        world_normal: n,
                        color: col,
                    });
                    out_solids.push(SolidVertex {
                        world_pos: [x0 as f32, top_y, z0 as f32],
                        world_normal: n,
                        color: col,
                    });
                    out_solids.push(SolidVertex {
                        world_pos: [x1 as f32, top_y, z1 as f32],
                        world_normal: n,
                        color: col,
                    });
                    out_solids.push(SolidVertex {
                        world_pos: [x1 as f32, top_y, z0 as f32],
                        world_normal: n,
                        color: col,
                    });
                }
                for &(f_orig, f_right, f_norm, _bit_flag) in &faces {
                    // Indicatore sul bordo superiore se il muro è già stato visitato
                    if is_visited_wall && face_len >= 0.6 {
                        push_face_quad(
                            out_solids,
                            f_orig,
                            f_right,
                            f_norm,
                            0.04,
                            (y1 - 0.055).max(0.05),
                            face_len - 0.04,
                            y1 + 0.01,
                            visited_bar_col,
                        );
                    }
                    // Dipinto geometrico al centro della faccia: visibile solo se scoperto (`revealed == true`)
                    let painting_entry = self
                        .paintings
                        .iter()
                        .find(|p| p.wall_id == w.wall_id)
                        .map(|p| (p.painting, p.value, p.revealed, p.owner_player_idx, p.kind));
                    if let Some((paint, paint_value, revealed, owner_idx, paint_kind)) =
                        painting_entry
                    {
                        if self.show_special_spheres
                            && !revealed
                            && paint_kind != PaintingKind::Normal
                        {
                            // Sfera viola discreta (32 cm) appoggiata al centro del bordo superiore del muro
                            let cx_w = ((x0 + x1) * 0.5) as f32;
                            let cz_w = ((z0 + z1) * 0.5) as f32;
                            out_segments.push(GpuSegmentInstance {
                                start_and_radius: [cx_w, y1 + 0.32, cz_w, 0.32],
                                end_and_thickness: [cx_w, y1 + 0.322, cz_w, 0.32],
                                color: Self::parse_hex_rgba(
                                    &self.sphere_color_hex,
                                    [0.06, 0.14, 0.55, 1.0],
                                ),
                            });
                        }
                        if revealed && face_len >= 1.5 && y1 >= 1.65 {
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
                                f_orig[0] + f_norm[0] * 0.008,
                                f_orig[1],
                                f_orig[2] + f_norm[2] * 0.008,
                            ];
                            let bg_col = if paint_kind == PaintingKind::Vortex {
                                [0.96, 0.96, 0.96, 1.0]
                            } else {
                                paint.bg_color
                            };
                            push_face_quad(
                                out_solids,
                                canvas_orig,
                                f_right,
                                f_norm,
                                p_cu - p_half_w,
                                p_cv - p_half_h,
                                p_cu + p_half_w,
                                p_cv + p_half_h,
                                bg_col,
                            );

                            if paint_kind == PaintingKind::Vortex {
                                // 3 cerchi/anelli neri concentrici su sfondo bianco
                                let r_max = p_half_w.min(p_half_h) * 0.85;
                                let rings: [(f32, [f32; 4]); 5] = [
                                    (r_max * 1.00, [0.05, 0.05, 0.07, 1.0]),
                                    (r_max * 0.78, [0.96, 0.96, 0.96, 1.0]),
                                    (r_max * 0.58, [0.05, 0.05, 0.07, 1.0]),
                                    (r_max * 0.38, [0.96, 0.96, 0.96, 1.0]),
                                    (r_max * 0.20, [0.05, 0.05, 0.07, 1.0]),
                                ];
                                for (ri, &(rr, rcol)) in rings.iter().enumerate() {
                                    let off = 0.016 + (ri as f32) * 0.004;
                                    let r_orig = [
                                        f_orig[0] + f_norm[0] * off,
                                        f_orig[1],
                                        f_orig[2] + f_norm[2] * off,
                                    ];
                                    push_face_quad(
                                        out_solids,
                                        r_orig,
                                        f_right,
                                        f_norm,
                                        p_cu - rr,
                                        p_cv - rr,
                                        p_cu + rr,
                                        p_cv + rr,
                                        rcol,
                                    );
                                }
                            } else {
                                // Figura geometrica principale + dettaglio interno
                                let fig_orig = [
                                    f_orig[0] + f_norm[0] * 0.016,
                                    f_orig[1],
                                    f_orig[2] + f_norm[2] * 0.016,
                                ];
                                let acc_orig = [
                                    f_orig[0] + f_norm[0] * 0.024,
                                    f_orig[1],
                                    f_orig[2] + f_norm[2] * 0.024,
                                ];
                                let r_fig = p_half_w.min(p_half_h) * 0.72;
                                match paint.shape {
                                    GeometricShape::Circle => {
                                        push_face_ngon(
                                            out_solids,
                                            fig_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig,
                                            20,
                                            0.0,
                                            paint.fg_color,
                                        );
                                        push_face_ngon(
                                            out_solids,
                                            acc_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig * 0.45,
                                            16,
                                            0.0,
                                            paint.accent_color,
                                        );
                                    }
                                    GeometricShape::Triangle => {
                                        push_face_ngon(
                                            out_solids,
                                            fig_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv - r_fig * 0.12,
                                            r_fig * 1.05,
                                            3,
                                            std::f32::consts::FRAC_PI_2,
                                            paint.fg_color,
                                        );
                                        push_face_ngon(
                                            out_solids,
                                            acc_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv + r_fig * 0.05,
                                            r_fig * 0.48,
                                            3,
                                            -std::f32::consts::FRAC_PI_2,
                                            paint.accent_color,
                                        );
                                    }
                                    GeometricShape::Diamond => {
                                        push_face_ngon(
                                            out_solids,
                                            fig_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig,
                                            4,
                                            0.0,
                                            paint.fg_color,
                                        );
                                        push_face_ngon(
                                            out_solids,
                                            acc_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig * 0.52,
                                            4,
                                            std::f32::consts::FRAC_PI_4,
                                            paint.accent_color,
                                        );
                                    }
                                    GeometricShape::Hexagon => {
                                        push_face_ngon(
                                            out_solids,
                                            fig_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig,
                                            6,
                                            0.0,
                                            paint.fg_color,
                                        );
                                        push_face_ngon(
                                            out_solids,
                                            acc_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig * 0.48,
                                            6,
                                            std::f32::consts::FRAC_PI_6,
                                            paint.accent_color,
                                        );
                                    }
                                    GeometricShape::Star => {
                                        push_face_ngon(
                                            out_solids,
                                            fig_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig,
                                            3,
                                            std::f32::consts::FRAC_PI_2,
                                            paint.fg_color,
                                        );
                                        push_face_ngon(
                                            out_solids,
                                            fig_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig,
                                            3,
                                            -std::f32::consts::FRAC_PI_2,
                                            paint.fg_color,
                                        );
                                        push_face_ngon(
                                            out_solids,
                                            acc_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig * 0.35,
                                            12,
                                            0.0,
                                            paint.accent_color,
                                        );
                                    }
                                    GeometricShape::ConcentricRings => {
                                        push_face_ngon(
                                            out_solids,
                                            fig_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig,
                                            20,
                                            0.0,
                                            paint.fg_color,
                                        );
                                        let mid_orig = [
                                            f_orig[0] + f_norm[0] * 0.020,
                                            f_orig[1],
                                            f_orig[2] + f_norm[2] * 0.020,
                                        ];
                                        push_face_ngon(
                                            out_solids,
                                            mid_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig * 0.66,
                                            18,
                                            0.0,
                                            paint.bg_color,
                                        );
                                        push_face_ngon(
                                            out_solids,
                                            acc_orig,
                                            f_right,
                                            f_norm,
                                            p_cu,
                                            p_cv,
                                            r_fig * 0.36,
                                            16,
                                            0.0,
                                            paint.accent_color,
                                        );
                                    }
                                }

                                // Valore in monete (in basso a destra) e numero giocatore (in basso a sinistra)
                            }
                            let lum = 0.2126 * paint.bg_color[0]
                                + 0.7152 * paint.bg_color[1]
                                + 0.0722 * paint.bg_color[2];
                            let txt_col = if lum > 0.5 {
                                [0.08, 0.08, 0.10, 1.0]
                            } else {
                                [0.96, 0.94, 0.86, 1.0]
                            };
                            let txt_orig = [
                                f_orig[0] + f_norm[0] * 0.028,
                                f_orig[1],
                                f_orig[2] + f_norm[2] * 0.028,
                            ];
                            let digit_h = 0.085_f32;
                            let digit_w = 0.048_f32;
                            let stroke = 0.013_f32;
                            let gap = 0.018_f32;
                            let base_y = (p_cv - p_half_h) + 0.035;

                            let draw_digits =
                                |out: &mut Vec<SolidVertex>,
                                 s: &str,
                                 mut cur_x: f32,
                                 right_align: bool| {
                                    let chars: Vec<char> = if right_align {
                                        s.chars().rev().collect()
                                    } else {
                                        s.chars().collect()
                                    };
                                    for ch in chars {
                                        if right_align {
                                            cur_x -= digit_w;
                                        }
                                        if let Some(d) = ch.to_digit(10) {
                                            let segs: u8 = match d {
                                                0 => 0b0111111,
                                                1 => 0b0000110,
                                                2 => 0b1011011,
                                                3 => 0b1001111,
                                                4 => 0b1100110,
                                                5 => 0b1101101,
                                                6 => 0b1111101,
                                                7 => 0b0000111,
                                                8 => 0b1111111,
                                                9 => 0b1101111,
                                                _ => 0,
                                            };
                                            let half_h = digit_h * 0.5;
                                            if (segs & 0b0000001) != 0 {
                                                push_face_quad(
                                                    out,
                                                    txt_orig,
                                                    f_right,
                                                    f_norm,
                                                    cur_x,
                                                    base_y + digit_h - stroke,
                                                    cur_x + digit_w,
                                                    base_y + digit_h,
                                                    txt_col,
                                                );
                                            }
                                            if (segs & 0b0000010) != 0 {
                                                push_face_quad(
                                                    out,
                                                    txt_orig,
                                                    f_right,
                                                    f_norm,
                                                    cur_x + digit_w - stroke,
                                                    base_y + half_h,
                                                    cur_x + digit_w,
                                                    base_y + digit_h,
                                                    txt_col,
                                                );
                                            }
                                            if (segs & 0b0000100) != 0 {
                                                push_face_quad(
                                                    out,
                                                    txt_orig,
                                                    f_right,
                                                    f_norm,
                                                    cur_x + digit_w - stroke,
                                                    base_y,
                                                    cur_x + digit_w,
                                                    base_y + half_h,
                                                    txt_col,
                                                );
                                            }
                                            if (segs & 0b0001000) != 0 {
                                                push_face_quad(
                                                    out,
                                                    txt_orig,
                                                    f_right,
                                                    f_norm,
                                                    cur_x,
                                                    base_y,
                                                    cur_x + digit_w,
                                                    base_y + stroke,
                                                    txt_col,
                                                );
                                            }
                                            if (segs & 0b0010000) != 0 {
                                                push_face_quad(
                                                    out,
                                                    txt_orig,
                                                    f_right,
                                                    f_norm,
                                                    cur_x,
                                                    base_y,
                                                    cur_x + stroke,
                                                    base_y + half_h,
                                                    txt_col,
                                                );
                                            }
                                            if (segs & 0b0100000) != 0 {
                                                push_face_quad(
                                                    out,
                                                    txt_orig,
                                                    f_right,
                                                    f_norm,
                                                    cur_x,
                                                    base_y + half_h,
                                                    cur_x + stroke,
                                                    base_y + digit_h,
                                                    txt_col,
                                                );
                                            }
                                            if (segs & 0b1000000) != 0 {
                                                push_face_quad(
                                                    out,
                                                    txt_orig,
                                                    f_right,
                                                    f_norm,
                                                    cur_x,
                                                    base_y + half_h - stroke * 0.5,
                                                    cur_x + digit_w,
                                                    base_y + half_h + stroke * 0.5,
                                                    txt_col,
                                                );
                                            }
                                        }
                                        if right_align {
                                            cur_x -= gap;
                                        } else {
                                            cur_x += digit_w + gap;
                                        }
                                    }
                                };

                            draw_digits(
                                out_solids,
                                &paint_value.to_string(),
                                (p_cu + p_half_w) - 0.035,
                                true,
                            );
                            if let Some(p_idx) = owner_idx {
                                draw_digits(
                                    out_solids,
                                    &(p_idx + 1).to_string(),
                                    (p_cu - p_half_w) + 0.035,
                                    false,
                                );
                            }
                        }
                    }

                    // Simbolo visivo per muri abbattibili e porte scorrevoli
                    match w.kind {
                        WallKind::Breakable { broken: false } if face_len >= 1.0 => {
                            // La texture mattoni viene applicata direttamente dal fragment shader
                        }
                        WallKind::SlidingDoor { locked, .. } if face_len >= 1.0 => {
                            let cu = face_len * 0.5;
                            let cv = wall_h * 0.45;
                            let badge_col = if locked {
                                [0.98, 0.80, 0.14, 1.0] // Lucchetto dorato
                            } else {
                                [0.40, 0.90, 1.0, 1.0] // Maniglia azzurra
                            };
                            let sym_orig = [
                                f_orig[0] + f_norm[0] * 0.010,
                                f_orig[1],
                                f_orig[2] + f_norm[2] * 0.010,
                            ];
                            push_face_quad(
                                out_solids,
                                sym_orig,
                                f_right,
                                f_norm,
                                cu - 0.12,
                                cv - 0.24,
                                cu + 0.12,
                                cv + 0.24,
                                badge_col,
                            );
                        }
                        _ => {}
                    }

                    // Numerazione visibile del muro (in alto al centro della faccia, senza sovrapporsi ai dipinti)
                    // Disegnata solo sui muri veri e propri di corridoio, non sui pilastri d'angolo
                    if w.wall_id > 0 && face_len >= 1.2 {
                        let num_origin = [
                            f_orig[0] + f_norm[0] * 0.008,
                            f_orig[1],
                            f_orig[2] + f_norm[2] * 0.008,
                        ];
                        let num_y = (wall_h - 0.26).clamp(0.45, 2.15);
                        let maze_cx = self.origin_sw_pos.0 + self.actual_width_ew_m * 0.5;
                        let maze_cz = self.origin_sw_pos.1 + self.actual_length_ns_m * 0.5;
                        let dot = ((cx - maze_cx) as f32) * f_norm[0]
                            + ((cz - maze_cz) as f32) * f_norm[2];
                        let is_outer = if dot.abs() > 1e-4 {
                            dot > 0.0
                        } else {
                            (f_norm[0] + f_norm[2]) > 0.0
                        };
                        push_wall_number(
                            out_solids,
                            num_origin,
                            f_right,
                            f_norm,
                            face_len * 0.5,
                            num_y,
                            wall_num,
                            is_outer,
                        );
                    }
                }
            }

            if self.show_wall_outlines {
                let edge_t = -0.00085;
                let corners_top = [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]];
                let corners_bot = [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]];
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
        let north_x1 = (self.origin_sw_pos.0 + self.actual_width_ew_m - ref_world_pos.0) as f32;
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
