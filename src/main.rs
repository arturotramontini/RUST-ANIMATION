mod animation;
mod maze;
mod skeleton;

use animation::{animate_skeleton, AnimMode};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use maze::{HedgeMaze, CORRIDOR_WIDTH_M, WALL_HEIGHT_M, WALL_THICKNESS_M};
use serde::{Deserialize, Serialize};
use skeleton::{
    CharacterKind, Expression, GpuSegmentInstance, RenderOptions, Skeleton, SolidVertex,
};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;
use winit::{
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Event, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::Window,
};

const TARGET_FPS: u32 = 20;
const FRAME_DURATION: Duration = Duration::from_millis(1000 / TARGET_FPS as u64); // 50 ms (20 FPS)
const ROLLING_WINDOW: usize = 25;
const STATE_FILE_PATH: &str = "app_state.json";

fn app_data_dir() -> std::path::PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let dir = std::path::PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("RustAnimation");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    std::path::PathBuf::from(".")
}

// ============================================================================
// STATO PERSISTENTE IN JSON (Stato del gioco + Posizione/Dimensione finestre)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlTarget {
    All,
    Character(usize),
}

impl ControlTarget {
    pub fn label(self) -> &'static str {
        match self {
            ControlTarget::All => "Tutti insieme (Gruppo)",
            ControlTarget::Character(0) => "Solo Uomo",
            ControlTarget::Character(1) => "Solo Donna",
            ControlTarget::Character(2) => "Solo Cane",
            ControlTarget::Character(_) => "Personaggio",
        }
    }
}

fn default_steps_available() -> u32 {
    200
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CharacterState {
    pub name: String,
    pub kind: CharacterKind,
    pub visible: bool,
    pub world_pos: (f64, f64),
    pub default_offset: (f64, f64),
    pub heading_yaw: f32,
    pub scale: f32,
    pub anim_mode: AnimMode,
    pub expression: Expression,
    pub phase_offset: f32,
    /// Proprietà Tappa 2/3: flag se il personaggio ha un ostacolo davanti che ne blocca l'avanzamento
    pub blocked_by_obstacle: bool,
    /// Proprietà Tappa 3: punti del Filo di Arianna lasciati sul terreno
    pub ariadne_trail: Vec<(f64, f64)>,
    /// Flag per attivare/disattivare il Filo di Arianna per questo personaggio
    #[serde(default = "default_true")]
    pub ariadne_enabled: bool,
    /// Flag per lasciare cadere i sassolini segnalatori sul sentiero
    #[serde(default = "default_true")]
    pub drop_pebbles: bool,
    /// Flag per raccogliere i sassolini dal sentiero quando ci passa sopra
    #[serde(default)]
    pub collect_pebbles: bool,
    /// Percorso automatico (click-to-move) verso il punto cliccato col mouse
    #[serde(skip)]
    pub auto_path: VecDeque<(f64, f64)>,
    /// Nickname opzionale del giocatore
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub steps_taken: u32,
    #[serde(default = "default_steps_available")]
    pub steps_available: u32,
    #[serde(skip)]
    pub step_dist_accum: f64,
    /// ID del muro scelto tramite casella di testo per la mossa di turno
    #[serde(skip)]
    pub target_wall_id: Option<usize>,
    #[serde(default)]
    pub target_wall_bet: Option<char>,
}

fn default_true() -> bool {
    true
}

/// Sassolino segnalatore lasciato sul sentiero (permane anche quando il Filo di Arianna si riavvolge!)
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PathPebble {
    pub pos: (f64, f64),
    pub owner_kind: CharacterKind,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct FloatingWinRect {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub open: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CameraViewState {
    pub cam_yaw: f32,
    pub cam_pitch: f32,
    pub cam_dist: f32,
    pub cam_pan_offset: [f32; 3],
    pub cam_centered_on_maze: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MoveReportEntry {
    pub timestamp: String,
    pub is_active_mover: bool,
    pub player: String,
    pub total_steps_coins: u32,
    pub delta: i64,
    pub total_value: i64,
    pub path_steps: u32,
    pub duration_secs: f32,
    pub wall_visited: String,
    pub painting_type: String,
    pub painting_value: String,
    pub gamble_outcome: String,
    pub bonus_penalty: String,
    pub notes: String,
    #[serde(default)]
    pub is_separator: bool,
}

fn format_timestamp_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Conversione semplice UTC -> YYYY-MM-DD HH:MM:SS
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    // Algoritmo civile da giorni Unix (1970-01-01)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, m, d, hour, min, sec
    )
}

fn build_markdown_report(app_state: &AppState) -> String {
    let mut md = String::new();
    md.push_str("# Report Partita Labirinto\n\n");
    md.push_str("## Informazioni Comuni\n");
    md.push_str(&format!(
        "- **Data esportazione (UTC):** {}\n",
        format_timestamp_now()
    ));
    md.push_str(&format!(
        "- **Labirinto:** `{}` | Dimensioni: `{} x {}` | Muri: `{}` | Quadri: `{}`\n",
        app_state.save_name,
        app_state.maze.cols,
        app_state.maze.rows,
        app_state.maze.walls.len(),
        app_state.maze.paintings.len()
    ));
    let players_summary: Vec<String> = app_state
        .characters
        .iter()
        .filter(|c| c.visible)
        .map(|c| {
            if c.nickname.trim().is_empty() {
                format!("{} (`{}` passi)", c.name, c.steps_available)
            } else {
                format!(
                    "{} [{}] (`{}` passi)",
                    c.name,
                    c.nickname.trim(),
                    c.steps_available
                )
            }
        })
        .collect();
    md.push_str(&format!(
        "- **Giocatori:** {}\n\n",
        players_summary.join(", ")
    ));

    md.push_str("## Storico delle Mosse\n\n");
    let headers = [
        "Data/Ora",
        "*",
        "Giocatore",
        "Passi fatti",
        "Passi disponibili",
        "+/-",
        "Durata Mossa",
        "Muro",
        "Tipo Quadro",
        "Valore",
        "Totale",
        "Azzardo Quadro (+/-)",
        "Bonus / Penalità",
        "Note / Evento",
    ];
    let mut rows: Vec<[String; 14]> = Vec::with_capacity(app_state.move_history.len());
    for entry in app_state.move_history.iter().rev() {
        if entry.is_separator {
            rows.push([
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ]);
            continue;
        }
        let delta_str = if entry.delta > 0 {
            format!("+{}", entry.delta)
        } else {
            format!("{}", entry.delta)
        };
        let notes_clean = entry.notes.replace('|', "/").replace('\n', " ");
        rows.push([
            entry.timestamp.clone(),
            if entry.is_active_mover {
                "*".to_string()
            } else {
                " ".to_string()
            },
            entry.player.clone(),
            entry.path_steps.to_string(),
            entry.total_steps_coins.to_string(),
            delta_str,
            format!("{:.1} s", entry.duration_secs),
            entry.wall_visited.clone(),
            entry.painting_type.clone(),
            entry.painting_value.clone(),
            entry.total_value.to_string(),
            entry.gamble_outcome.clone(),
            entry.bonus_penalty.clone(),
            notes_clean,
        ]);
    }

    let mut widths: [usize; 14] = headers.map(|h| h.chars().count().max(3));
    for row in &rows {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell.chars().count());
        }
    }

    let format_row = |cells: &[&str; 14]| -> String {
        let mut line = String::from("|");
        for (i, cell) in cells.iter().enumerate() {
            let len = cell.chars().count();
            let pad = widths[i].saturating_sub(len);
            line.push(' ');
            line.push_str(cell);
            for _ in 0..pad {
                line.push(' ');
            }
            line.push_str(" |");
        }
        line.push('\n');
        line
    };

    md.push_str(&format_row(&headers));
    let mut sep_line = String::from("|");
    for w in widths {
        sep_line.push(' ');
        for _ in 0..w {
            sep_line.push('-');
        }
        sep_line.push_str(" |");
    }
    sep_line.push('\n');
    md.push_str(&sep_line);

    for row in &rows {
        let refs: [&str; 14] = [
            &row[0], &row[1], &row[2], &row[3], &row[4], &row[5], &row[6], &row[7], &row[8],
            &row[9], &row[10], &row[11], &row[12], &row[13],
        ];
        md.push_str(&format_row(&refs));
    }
    md
}

fn build_html_report(app_state: &AppState) -> String {
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"it\">\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str("<title>Report Partita Labirinto</title>\n<style>\n");
    html.push_str("body { font-family: -apple-system, BlinkMacSystemFont, sans-serif; margin: 24px; background: #fafafa; color: #222; }\n");
    html.push_str(
        "table { border-collapse: collapse; width: 100%; font-size: 13px; background: #fff; }\n",
    );
    html.push_str("th, td { border: 1px solid #d0d7de; padding: 6px 10px; text-align: left; }\n");
    html.push_str("th { background: #24292f; color: #fff; position: sticky; top: 0; }\n");
    html.push_str("tr.uomo { background-color: #e8f4fd; color: #0d2b45; }\n");
    html.push_str("tr.donna { background-color: #fce8f3; color: #450d2b; }\n");
    html.push_str("tr.altro { background-color: #f6f8fa; color: #24292f; }\n");
    html.push_str("</style>\n</head>\n<body>\n");
    html.push_str("<h1>Report Partita Labirinto</h1>\n");
    html.push_str(&format!(
        "<p><strong>Labirinto:</strong> {} | <strong>Dimensioni:</strong> {} x {} | <strong>Muri:</strong> {} | <strong>Quadri:</strong> {} | <strong>Aggiornato (UTC):</strong> {}</p>\n",
        app_state.save_name,
        app_state.maze.cols,
        app_state.maze.rows,
        app_state.maze.walls.len(),
        app_state.maze.paintings.len(),
        format_timestamp_now()
    ));
    html.push_str("<table>\n<thead><tr>");
    for h in [
        "Data/Ora",
        "*",
        "Giocatore",
        "Passi fatti",
        "Passi disponibili",
        "+/-",
        "Durata Mossa",
        "Muro",
        "Tipo Quadro",
        "Valore",
        "Totale",
        "Azzardo Quadro (+/-)",
        "Bonus / Penalità",
        "Note / Evento",
    ] {
        html.push_str(&format!("<th>{}</th>", h));
    }
    html.push_str("</tr></thead>\n<tbody>\n");
    for entry in app_state.move_history.iter().rev() {
        if entry.is_separator {
            html.push_str("<tr class=\"altro\"><td colspan=\"14\">&nbsp;</td></tr>\n");
            continue;
        }
        let lower = entry.player.to_lowercase();
        let row_class = if entry.player.starts_with('2') || lower.contains("donna") {
            "donna"
        } else if entry.player.starts_with('1') || lower.contains("uomo") {
            "uomo"
        } else {
            "altro"
        };
        let delta_str = if entry.delta > 0 {
            format!("+{}", entry.delta)
        } else {
            format!("{}", entry.delta)
        };
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        html.push_str(&format!(
            "<tr class=\"{}\"><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.1} s</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            row_class,
            esc(&entry.timestamp),
            if entry.is_active_mover { "*" } else { "&nbsp;" },
            esc(&entry.player),
            entry.path_steps,
            entry.total_steps_coins,
            delta_str,
            entry.duration_secs,
            esc(&entry.wall_visited),
            esc(&entry.painting_type),
            esc(&entry.painting_value),
            entry.total_value,
            esc(&entry.gamble_outcome),
            esc(&entry.bonus_penalty),
            esc(&entry.notes)
        ));
    }
    html.push_str("</tbody>\n</table>\n</body>\n</html>\n");
    html
}

fn write_live_markdown_report(app_state: &AppState) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    static PREV_MD_CHECKED: AtomicBool = AtomicBool::new(false);
    static PREV_MD_ARCHIVE: Mutex<Option<String>> = Mutex::new(None);

    let safe_name = if app_state.save_name.trim().is_empty() {
        "labirinto"
    } else {
        app_state.save_name.trim()
    };
    let default_dir = std::env::var("HOME")
        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let live_md_path = default_dir.join(format!("report_{}.md", safe_name));

    if !PREV_MD_CHECKED.swap(true, Ordering::SeqCst) && live_md_path.exists() {
        let tmp_path = default_dir.join(format!("report_{}.md.tmp", safe_name));
        if std::fs::copy(&live_md_path, &tmp_path).is_ok() {
            if let Ok(prev_content) = std::fs::read_to_string(&tmp_path) {
                if !prev_content.trim().is_empty() {
                    if let Ok(mut guard) = PREV_MD_ARCHIVE.lock() {
                        *guard = Some(prev_content);
                    }
                }
            }
            let _ = std::fs::remove_file(&tmp_path);
        }
    }

    let mut md = build_markdown_report(app_state);
    if let Ok(guard) = PREV_MD_ARCHIVE.lock() {
        if let Some(ref prev) = *guard {
            md.push_str(
                "\n\n---\n\n### ⏸️ Sessione precedente (prima dell'interruzione/riavvio)\n\n",
            );
            md.push_str(prev);
        }
    }
    let _ = std::fs::write(&live_md_path, md);

    let live_html_path = default_dir.join(format!("report_{}.html", safe_name));
    let html = build_html_report(app_state);
    let _ = std::fs::write(&live_html_path, html);
}

fn export_markdown_report(app_state: &AppState) -> Result<Option<std::path::PathBuf>, String> {
    let md = build_markdown_report(app_state);

    let safe_name = if app_state.save_name.trim().is_empty() {
        "labirinto"
    } else {
        app_state.save_name.trim()
    };

    let unique_path = |base_path: std::path::PathBuf| -> std::path::PathBuf {
        if !base_path.exists() {
            return base_path;
        }
        let parent = base_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let stem = base_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("report");
        let ext = base_path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("md");
        let mut idx = 1usize;
        loop {
            let candidate = parent.join(format!("{}_{}.{}", stem, idx, ext));
            if !candidate.exists() {
                return candidate;
            }
            idx += 1;
        }
    };

    let default_dir = std::env::var("HOME")
        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let default_path = unique_path(default_dir.join(format!("report_{}.md", safe_name)));
    let default_filename = default_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("report.md");

    let script = format!(
        "POSIX path of (choose file name with prompt \"Esporta Report Labirinto\" default location (path to downloads folder) default name \"{}\")",
        default_filename.replace('"', "\\\"")
    );
    let output = std::process::Command::new("osascript")
        .arg("-e")
        .arg(&script)
        .output()
        .map_err(|e| format!("Impossibile aprire Finder: {}", e))?;

    if !output.status.success() {
        // L'utente ha premuto Annulla nel dialogo del Finder
        return Ok(None);
    }

    let chosen = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if chosen.is_empty() {
        return Ok(None);
    }
    let path = unique_path(std::path::PathBuf::from(chosen));
    std::fs::write(&path, &md).map_err(|e| format!("Errore scrittura report: {}", e))?;

    // Scrive/sovrascrive anche il file base senza suffisso nella stessa cartella per l'aggiornamento live nell'editor
    if let Some(parent) = path.parent() {
        let live_path = parent.join(format!("report_{}.md", safe_name));
        if live_path != path {
            let _ = std::fs::write(&live_path, &md);
        }
    }

    Ok(Some(path))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub main_window_pos: Option<[i32; 2]>,
    pub main_window_size: [f32; 2],

    // Posizione e dimensione delle finestre egui flottanti
    pub gpu_win: FloatingWinRect,
    pub perf_win: FloatingWinRect,
    pub chars_win: FloatingWinRect,
    #[serde(default = "default_maze_win")]
    pub maze_win: FloatingWinRect,
    #[serde(default = "default_game_win")]
    pub game_win: FloatingWinRect,
    #[serde(default = "default_goto_wall_win")]
    pub goto_wall_win: FloatingWinRect,
    #[serde(default)]
    pub player_wins: Vec<FloatingWinRect>,

    // Stato del Labirinto di Siepi (Tappa 2)
    #[serde(default)]
    pub maze: HedgeMaze,

    // Sassolini segnalatori lasciati sui sentieri esplorati (Tappa 3)
    #[serde(default)]
    pub pebbles: Vec<PathPebble>,
    #[serde(default = "default_true")]
    pub show_ariadne_threads: bool,
    #[serde(default = "default_true")]
    pub show_pebbles: bool,
    /// Flag ON/OFF per visualizzare una freccia di servizio poco davanti al personaggio
    /// che indica la direzione di movimento (molto utile quando il personaggio è piccolo/zoom-out)
    #[serde(default = "default_true")]
    pub show_direction_arrow: bool,
    #[serde(default)]
    pub show_player_beacon: bool,
    #[serde(default = "default_true")]
    pub show_hover_wall_id: bool,
    #[serde(default)]
    pub player_views: Vec<CameraViewState>,
    #[serde(default = "default_steps_available")]
    pub min_steps_budget: u32,
    /// Flag ON/OFF per visualizzare il parallelepipedo di ingombro di ciascun personaggio
    #[serde(default)]
    pub show_bounding_boxes: bool,
    /// Flag ON/OFF per visualizzare il cerchio di collisione alla base di ciascun personaggio
    #[serde(default)]
    pub show_collision_circles: bool,

    // Stato globale della scena e opzioni di rendering
    pub characters: Vec<CharacterState>,
    pub active_target: ControlTarget,
    pub move_all_together: bool,
    #[serde(default = "default_speed_multiplier")]
    pub speed_multiplier: f32,
    pub paused: bool,
    pub show_grid: bool,
    pub show_grass_tiles: bool,
    pub use_msaa: bool,
    pub render_opts: RenderOptions,
    pub origin_pos: (f64, f64),
    #[serde(default)]
    pub origin_is_set: bool,

    // Stato telecamera orbitale 3D
    pub cam_yaw: f32,
    pub cam_pitch: f32,
    pub cam_dist: f32,
    pub cam_pan_offset: [f32; 3],
    /// Se true, mantiene il centro della visuale ancorato al centro del labirinto (attivato dal pulsante Vista Labirinto 95%)
    #[serde(default)]
    pub cam_centered_on_maze: bool,
    /// Marcatore visivo sul terreno del punto cliccato col mouse (click-to-move)
    #[serde(skip)]
    pub click_move_marker: Option<(f64, f64)>,
    /// Nome file per salvataggio/caricamento rapido in `saves/<nome>.json`
    #[serde(default = "default_save_name")]
    pub save_name: String,
    #[serde(skip)]
    pub save_status_msg: Option<String>,
    #[serde(default)]
    pub goto_wall_id: String,
    #[serde(default)]
    pub goto_wall_outer: bool,
    /// Indice (0-based) del giocatore di turno
    #[serde(default)]
    pub current_turn_player_idx: usize,
    /// Messaggio dell'ultimo evento di turno
    #[serde(skip)]
    pub last_turn_event: Option<String>,
    /// Richiede il focus sulla casella 'Vai a Muro #' al cambio turno
    #[serde(skip)]
    pub focus_goto_wall: bool,
    /// Cambio turno ritardato (prossimo giocatore, secondi rimanenti) dopo aver raggiunto il muro
    #[serde(skip)]
    pub pending_turn_switch: Option<(usize, f32)>,
    /// Storico delle mosse per il report Markdown
    #[serde(skip)]
    pub move_history: Vec<MoveReportEntry>,
    /// Percorso minimo calcolato one-shot con il tasto [M] (vuoto = nessuna traccia)
    #[serde(skip)]
    pub cached_mouse_path_hint: Vec<(f64, f64)>,
    /// Ultima posizione del mouse proiettata sul piano XZ del labirinto
    #[serde(skip)]
    pub hover_world_pos: Option<(f64, f64)>,
    /// Casella di testo dedicata per suggerire il percorso verso un muro (vuota = mouse)
    #[serde(default)]
    pub hint_wall_id: String,
    /// Angolo di Roll dimostrativo (in gradi) per il widget aeroplanino
    #[serde(skip)]
    pub demo_roll_deg: f32,
}

fn default_save_name() -> String {
    "labirinto_1".to_string()
}

fn default_speed_multiplier() -> f32 {
    1.0
}

fn default_maze_win() -> FloatingWinRect {
    FloatingWinRect {
        pos: [2.625, 129.8125],
        size: [255.21875, 34.6875],
        open: true,
    }
}

fn default_game_win() -> FloatingWinRect {
    FloatingWinRect {
        pos: [27.125, 640.6875],
        size: [202.875, 95.6875],
        open: true,
    }
}

fn default_goto_wall_win() -> FloatingWinRect {
    FloatingWinRect {
        pos: [23.5, 956.1875],
        size: [197.375, 91.6875],
        open: true,
    }
}

impl Default for AppState {
    fn default() -> Self {
        use std::cell::Cell;
        thread_local! {
            static IN_DEFAULT: Cell<bool> = const { Cell::new(false) };
        }
        if IN_DEFAULT.with(|f| f.replace(true)) {
            return Self::hardcoded_default();
        }
        let mut res = serde_json::from_str::<AppState>(include_str!("default_app_state.json"))
            .unwrap_or_else(|_| Self::hardcoded_default());
        IN_DEFAULT.with(|f| f.set(false));
        res.maze.requested_width_ew_m = 100.0;
        res.maze.requested_length_ns_m = 100.0;
        res.maze.generate(res.maze.start_anchor_pos, res.maze.seed);
        res.set_top_down_maze_view(1210, 1098);
        res
    }
}

impl AppState {
    fn hardcoded_default() -> Self {
        Self {
            main_window_pos: Some([1036, 295]),
            main_window_size: [1638.0, 1084.0],
            gpu_win: FloatingWinRect {
                pos: [396.375, 0.0],
                size: [1210.125, 1098.0],
                open: true,
            },
            perf_win: FloatingWinRect {
                pos: [3.5, 25.5625],
                size: [283.21875, 34.6875],
                open: true,
            },
            chars_win: FloatingWinRect {
                pos: [2.625, 73.8125],
                size: [262.78125, 34.6875],
                open: true,
            },
            maze_win: default_maze_win(),
            game_win: default_game_win(),
            goto_wall_win: default_goto_wall_win(),
            player_wins: Vec::new(),
            maze: HedgeMaze::default(),
            pebbles: Vec::new(),
            show_ariadne_threads: true,
            show_pebbles: true,
            show_direction_arrow: true,
            show_player_beacon: false,
            show_hover_wall_id: true,
            player_views: Vec::new(),
            min_steps_budget: 200,
            show_bounding_boxes: false,
            show_collision_circles: false,
            characters: vec![
                CharacterState {
                    name: "Uomo".to_string(),
                    kind: CharacterKind::Male,
                    visible: true,
                    world_pos: (-0.42, -0.05),
                    default_offset: (-0.42, -0.05),
                    heading_yaw: 0.0,
                    scale: 1.0,
                    anim_mode: AnimMode::Walk,
                    expression: Expression::Calm,
                    phase_offset: 0.0,
                    blocked_by_obstacle: false,
                    ariadne_trail: vec![(-0.42, -0.05)],
                    ariadne_enabled: true,
                    drop_pebbles: true,
                    collect_pebbles: false,
                    auto_path: VecDeque::new(),
                    nickname: String::new(),
                    steps_taken: 0,
                    steps_available: 20,
                    step_dist_accum: 0.0,
                    target_wall_id: None,
                    target_wall_bet: None,
                },
                CharacterState {
                    name: "Donna".to_string(),
                    kind: CharacterKind::Female,
                    visible: true,
                    world_pos: (0.42, -0.05),
                    default_offset: (0.42, -0.05),
                    heading_yaw: 0.0,
                    scale: 1.0,
                    anim_mode: AnimMode::Walk,
                    expression: Expression::Calm,
                    phase_offset: 0.85,
                    blocked_by_obstacle: false,
                    ariadne_trail: vec![(0.42, -0.05)],
                    ariadne_enabled: true,
                    drop_pebbles: true,
                    collect_pebbles: false,
                    auto_path: VecDeque::new(),
                    nickname: String::new(),
                    steps_taken: 0,
                    steps_available: 20,
                    step_dist_accum: 0.0,
                    target_wall_id: None,
                    target_wall_bet: None,
                },
                CharacterState {
                    name: "Cane".to_string(),
                    kind: CharacterKind::Dog,
                    visible: true,
                    world_pos: (0.0, 0.22),
                    default_offset: (0.0, 0.22),
                    heading_yaw: 0.0,
                    scale: 1.0,
                    anim_mode: AnimMode::Walk,
                    expression: Expression::Calm,
                    phase_offset: 0.42,
                    blocked_by_obstacle: false,
                    ariadne_trail: vec![(0.0, 0.22)],
                    ariadne_enabled: true,
                    drop_pebbles: true,
                    collect_pebbles: false,
                    auto_path: VecDeque::new(),
                    nickname: String::new(),
                    steps_taken: 0,
                    steps_available: 20,
                    step_dist_accum: 0.0,
                    target_wall_id: None,
                    target_wall_bet: None,
                },
            ],
            active_target: ControlTarget::All,
            move_all_together: true,
            speed_multiplier: 1.0,
            paused: false,
            show_grid: true,
            show_grass_tiles: true,
            use_msaa: true,
            render_opts: RenderOptions {
                show_head_meridians: false,
                show_ponytail: true,
            },
            origin_pos: (0.0, 0.0),
            origin_is_set: true,
            cam_yaw: std::f32::consts::PI,
            cam_pitch: std::f32::consts::FRAC_PI_2,
            cam_dist: 90.0,
            cam_pan_offset: [0.0, 0.0, 0.0],
            cam_centered_on_maze: true,
            click_move_marker: None,
            save_name: default_save_name(),
            save_status_msg: None,
            goto_wall_id: String::new(),
            goto_wall_outer: false,
            current_turn_player_idx: 0,
            last_turn_event: None,
            focus_goto_wall: false,
            pending_turn_switch: None,
            move_history: Vec::new(),
            cached_mouse_path_hint: Vec::new(),
            hover_world_pos: None,
            hint_wall_id: String::new(),
            demo_roll_deg: 0.0,
        }
    }
}

const FOV_Y_RAD: f32 = 42.0 * (std::f32::consts::PI / 180.0);
/// Limite massimo di pitch della telecamera: 98° (~1.7104 rad), quindi arriva a 90° (perfetta perpendicolarità dall'alto) e anche un po' oltre!
const MAX_CAM_PITCH_RAD: f32 = 1.7104;
const MIN_CAM_PITCH_RAD: f32 = 0.05; // ~3° sopra il piano orizzontale

impl AppState {
    /// Limiti dinamici di zoom (`cam_dist`) calcolati in base alla finestra GPU e alle dimensioni del labirinto:
    /// - `min_dist` (zoom-in limitato a 10 metri sulla finestra GPU): non scende sotto la distanza in cui la finestra GPU mostra 10 metri (evitando di finire contro la mesh grigia del personaggio!)
    /// - `max_dist` (zoom-out): permette di vedere un'area pari ad almeno 1,2 volte l'intero labirinto!
    pub fn zoom_limits(&self, vp_w: u32, vp_h: u32) -> (f32, f32) {
        let aspect = (vp_w.max(1) as f32 / vp_h.max(1) as f32).max(0.25);
        let tan_half_fov_y = (FOV_Y_RAD * 0.5).tan(); // ~0.383864
        let tan_half_fov_x = tan_half_fov_y * aspect;

        // 1. Zoom-in minimo limitato a 1.0 metro (distanza telecamera)
        let min_dist = 1.0_f32;

        // 2. Zoom-out massimo: area inquadrata >= 1,2 volte l'intero labirinto
        let ref_pos = self.reference_world_pos();
        let maze_w = (self.maze.actual_width_ew_m as f32).max(10.0);
        let maze_l = (self.maze.actual_length_ns_m as f32).max(10.0);
        let maze_cx = (self.maze.origin_sw_pos.0 + self.maze.actual_width_ew_m * 0.5) as f32;
        let maze_cz = (self.maze.origin_sw_pos.1 + self.maze.actual_length_ns_m * 0.5) as f32;
        let offset_x = if self.cam_centered_on_maze {
            0.0
        } else {
            (ref_pos.0 as f32 - maze_cx).abs()
        };
        let offset_z = if self.cam_centered_on_maze {
            0.0
        } else {
            (ref_pos.1 as f32 - maze_cz).abs()
        };

        let req_half_w = (maze_w * 0.5 + offset_x) * 1.25;
        let req_half_l = (maze_l * 0.5 + offset_z) * 1.25;
        let req_half_span = req_half_w.max(req_half_l).max(maze_w.max(maze_l) * 1.2);

        let max_dist_y = req_half_span / tan_half_fov_y + WALL_HEIGHT_M;
        let max_dist_x = req_half_span / tan_half_fov_x + WALL_HEIGHT_M;
        let max_dist = max_dist_x.max(max_dist_y).max(min_dist + 5.0);

        (min_dist, max_dist)
    }

    /// Imposta la telecamera perfettamente perpendicolare dall'alto (90°, Nord con linea rossa in alto)
    /// centrata sull'intero labirinto e con uno zoom che sfrutta il 95% della dimensione della finestra GPU!
    pub fn set_top_down_fit_maze_95(&mut self, vp_w: u32, vp_h: u32) {
        let aspect = (vp_w.max(1) as f32 / vp_h.max(1) as f32).max(0.25);
        let tan_half_fov_y = (FOV_Y_RAD * 0.5).tan();
        let tan_half_fov_x = tan_half_fov_y * aspect;

        // Dimensioni del labirinto (includendo i ~0.35m della linea rossa a Nord)
        let maze_w = (self.maze.actual_width_ew_m as f32).max(4.0);
        let maze_l = (self.maze.actual_length_ns_m as f32 + 0.35).max(4.0);

        // Con `cam_yaw = PI` e `cam_pitch = PI/2` (90° dall'alto):
        // - Nord (+Z, linea rossa) è in ALTO nella finestra GPU (asse verticale Y dello schermo)
        // - Larghezza Est-Ovest è sull'asse orizzontale X dello schermo
        // Calcoliamo la distanza dalla sommità dei muri (`WALL_HEIGHT_M`) affinché il labirinto occupi il 95% (0.95)
        let d_top_y = (maze_l * 0.5) / (0.95 * tan_half_fov_y);
        let d_top_x = (maze_w * 0.5) / (0.95 * tan_half_fov_x);
        let desired_dist = d_top_x.max(d_top_y) + WALL_HEIGHT_M;

        self.cam_centered_on_maze = true;
        self.cam_yaw = std::f32::consts::PI; // Nord in alto!
        self.cam_pitch = std::f32::consts::FRAC_PI_2; // 90° esatti dall'alto!

        let (min_d, max_d) = self.zoom_limits(vp_w, vp_h);
        self.cam_dist = desired_dist.clamp(min_d, max_d);

        let ref_pos = self.reference_world_pos();
        let maze_cx = (self.maze.origin_sw_pos.0 + self.maze.actual_width_ew_m * 0.5) as f32;
        let maze_cz = (self.maze.origin_sw_pos.1 + self.maze.actual_length_ns_m * 0.5) as f32;
        self.cam_pan_offset = [maze_cx - ref_pos.0 as f32, 0.0, maze_cz - ref_pos.1 as f32];
    }
    pub fn current_camera_view(&self) -> CameraViewState {
        CameraViewState {
            cam_yaw: self.cam_yaw,
            cam_pitch: self.cam_pitch,
            cam_dist: self.cam_dist,
            cam_pan_offset: self.cam_pan_offset,
            cam_centered_on_maze: self.cam_centered_on_maze,
        }
    }

    pub fn apply_camera_view(&mut self, view: &CameraViewState) {
        self.cam_yaw = view.cam_yaw;
        self.cam_pitch = view.cam_pitch;
        self.cam_dist = view.cam_dist;
        self.cam_pan_offset = view.cam_pan_offset;
        self.cam_centered_on_maze = view.cam_centered_on_maze;
    }

    pub fn switch_player_view(&mut self, old_idx: usize, new_idx: usize) {
        self.goto_wall_id.clear();
        if old_idx == new_idx {
            return;
        }
        let cur = self.current_camera_view();
        let needed = old_idx.max(new_idx) + 1;
        while self.player_views.len() < needed {
            self.player_views.push(cur.clone());
        }
        self.player_views[old_idx] = cur;
        let target_view = self.player_views[new_idx].clone();
        self.apply_camera_view(&target_view);
    }

    pub fn record_player_step(&mut self, idx: usize, moved_dist: f64) -> Option<usize> {
        if moved_dist <= 0.0001
            || idx >= self.characters.len()
            || self.characters[idx].kind == CharacterKind::Dog
            || idx != self.current_turn_player_idx
        {
            return None;
        }
        self.characters[idx].step_dist_accum += moved_dist;
        let mut pending_next = None;
        while self.characters[idx].step_dist_accum >= 0.75 {
            self.characters[idx].step_dist_accum -= 0.75;
            let is_run = self.characters[idx].anim_mode == AnimMode::Run;
            let cost: u32 = if is_run { 2 } else { 1 };
            let recharge: u32 = if is_run { 1 } else { 2 };
            self.characters[idx].steps_taken += cost;
            self.characters[idx].steps_available =
                self.characters[idx].steps_available.saturating_sub(cost);
            for j in 0..self.characters.len() {
                if j != idx
                    && self.characters[j].visible
                    && self.characters[j].kind != CharacterKind::Dog
                {
                    self.characters[j].steps_available += recharge;
                }
            }
            if self.characters[idx].steps_available < 10 {
                self.characters[idx].auto_path.clear();
                self.characters[idx].target_wall_id = None;
                let min_budget = self.min_steps_budget.max(1);
                self.characters[idx].steps_available =
                    self.characters[idx].steps_available.max(min_budget);
                let len = self.characters.len();
                let mut next_idx = (idx + 1) % len;
                for step in 1..=len {
                    let cand = (idx + step) % len;
                    if self.characters[cand].visible
                        && self.characters[cand].kind != CharacterKind::Dog
                    {
                        next_idx = cand;
                        break;
                    }
                }
                if next_idx != idx {
                    self.last_turn_event = Some(format!(
                        "⏸️ Passi esauriti (<10) per Giocatore {}! Ricaricati a {} — cambio turno tra 3s...",
                        idx + 1,
                        self.characters[idx].steps_available
                    ));
                    pending_next = Some(next_idx);
                }
                break;
            }
        }
        pending_next
    }

    pub fn active_turn_pos_yaw(&self) -> ((f64, f64), f32) {
        let idx = match self.active_target {
            ControlTarget::Character(i) => i,
            ControlTarget::All => self.current_turn_player_idx,
        };
        if let Some(ch) = self.characters.get(idx) {
            (ch.world_pos, ch.heading_yaw)
        } else {
            (self.reference_world_pos(), self.reference_heading_yaw())
        }
    }

    pub fn set_top_down_maze_view(&mut self, vp_w: u32, vp_h: u32) {
        self.cam_centered_on_maze = true;
        self.cam_pitch = std::f32::consts::FRAC_PI_2;
        self.cam_yaw = std::f32::consts::PI;
        let (_, max_d) = self.zoom_limits(vp_w, vp_h);
        self.cam_dist = max_d * 0.75;
        self.cam_pan_offset = [0.0, 0.0, 0.0];
    }

    pub fn load_or_default() -> Box<Self> {
        let path_buf = app_data_dir().join(STATE_FILE_PATH);
        let path = path_buf.as_path();
        if path.exists() {
            match std::fs::read_to_string(path) {
                Ok(json) => match serde_json::from_str::<Box<AppState>>(&json) {
                    Ok(mut state) => {
                        if state.characters.len() < 3 {
                            state.characters = Self::default().characters;
                        }
                        // Garantisce che la finestra GPU e Labirinto siano sempre aperte all'avvio
                        state.gpu_win.open = true;
                        state.maze_win.open = true;
                        // Se un labirinto non è presente (o è di una versione precedente senza griglia h_walls/v_walls),
                        // lo rigeneriamo automaticamente con lo stesso seme e punto iniziale
                        if state.maze.walls.is_empty()
                            || state.maze.h_walls.is_empty()
                            || state.maze.v_walls.is_empty()
                        {
                            if state.maze.walls.is_empty() {
                                state.maze.requested_width_ew_m = 10.0;
                                state.maze.requested_length_ns_m = 10.0;
                            }
                            let start_pos = if state.maze.walls.is_empty() {
                                state.reference_world_pos()
                            } else {
                                state.maze.start_anchor_pos
                            };
                            state.maze.generate(start_pos, state.maze.seed.max(12345));
                        }
                        // Se l'origine non è fissata, la fissiamo di default all'ingresso del labirinto
                        if !state.origin_is_set {
                            state.origin_pos = state.maze.start_anchor_pos;
                            state.origin_is_set = true;
                        }
                        println!(" Stato caricato da '{}'", STATE_FILE_PATH);
                        return state;
                    }
                    Err(e) => {
                        eprintln!(
                            " Avviso: errore parsing '{}': {} (uso default)",
                            STATE_FILE_PATH, e
                        );
                    }
                },
                Err(e) => {
                    eprintln!(
                        " Avviso: impossibile leggere '{}': {} (uso default)",
                        STATE_FILE_PATH, e
                    );
                }
            }
        }
        let mut state = Box::new(Self::default());
        let saves_dir = app_data_dir().join("saves");
        let saves_empty = std::fs::read_dir(&saves_dir)
            .map(|mut d| d.next().is_none())
            .unwrap_or(true);
        if saves_empty {
            state.save_to_file();
            state.save_to_named_file();
        }
        state
    }

    pub fn save_to_file(&self) {
        let path = app_data_dir().join(STATE_FILE_PATH);
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    eprintln!(" Errore salvataggio '{}': {}", path.display(), e);
                } else {
                    println!(" Stato salvato in '{}'", path.display());
                }
            }
            Err(e) => {
                eprintln!(" Errore serializzazione JSON: {}", e);
            }
        }
    }

    fn named_save_path(name: &str) -> String {
        let clean = name.trim();
        let base = if clean.is_empty() {
            "labirinto_1"
        } else {
            clean
        };
        let file_name = if base.ends_with(".json") {
            base.to_string()
        } else {
            format!("{}.json", base)
        };
        app_data_dir()
            .join("saves")
            .join(file_name)
            .to_string_lossy()
            .into_owned()
    }

    pub fn save_to_named_file(&mut self) {
        let path = Self::named_save_path(&self.save_name);
        let saves_dir = app_data_dir().join("saves");
        if let Err(e) = std::fs::create_dir_all(&saves_dir) {
            self.save_status_msg = Some(format!("Errore cartella saves: {}", e));
            return;
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => match std::fs::write(&path, json) {
                Ok(_) => self.save_status_msg = Some(format!("Salvato: {}", path)),
                Err(e) => self.save_status_msg = Some(format!("Errore scrittura: {}", e)),
            },
            Err(e) => self.save_status_msg = Some(format!("Errore JSON: {}", e)),
        }
    }

    pub fn load_from_named_file(&mut self) {
        let path = Self::named_save_path(&self.save_name);
        let cur_name = self.save_name.clone();
        match std::fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str::<AppState>(&json) {
                Ok(mut loaded) => {
                    loaded.save_name = cur_name;
                    loaded.save_status_msg = Some(format!("Caricato: {}", path));
                    *self = loaded;
                }
                Err(e) => self.save_status_msg = Some(format!("Errore JSON: {}", e)),
            },
            Err(e) => self.save_status_msg = Some(format!("Non trovato ({}): {}", path, e)),
        }
    }

    /// Centro di riferimento nel mondo (sul piano XZ) seguito dalla telecamera e usato dalla bussola:
    /// - Se comandiamo un singolo personaggio -> la posizione di quel personaggio
    /// - Se comandiamo "Tutti insieme" -> il baricentro dei personaggi visibili (o di tutti se nessuno Ã¨ visibile)
    pub fn reference_world_pos(&self) -> (f64, f64) {
        if self.maze.enabled {
            if let Some(c) = self.characters.get(self.current_turn_player_idx) {
                if c.visible && c.kind != CharacterKind::Dog {
                    return (
                        c.world_pos.0 - c.default_offset.0,
                        c.world_pos.1 - c.default_offset.1,
                    );
                }
            }
            if let Some(c) = self
                .characters
                .iter()
                .find(|c| c.visible && c.kind != CharacterKind::Dog)
            {
                return (
                    c.world_pos.0 - c.default_offset.0,
                    c.world_pos.1 - c.default_offset.1,
                );
            }
        }
        match self.active_target {
            ControlTarget::Character(idx) => self
                .characters
                .get(idx)
                .map(|c| {
                    (
                        c.world_pos.0 - c.default_offset.0,
                        c.world_pos.1 - c.default_offset.1,
                    )
                })
                .unwrap_or((0.0, 0.0)),
            ControlTarget::All => {
                if let Some((gx, gz)) = self.click_move_marker {
                    if let Some(best) =
                        self.characters.iter().filter(|c| c.visible).min_by(|a, b| {
                            let da = (a.world_pos.0 - gx).powi(2) + (a.world_pos.1 - gz).powi(2);
                            let db = (b.world_pos.0 - gx).powi(2) + (b.world_pos.1 - gz).powi(2);
                            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                        })
                    {
                        return (
                            best.world_pos.0 - best.default_offset.0,
                            best.world_pos.1 - best.default_offset.1,
                        );
                    }
                }
                let mut sum_x = 0.0;
                let mut sum_z = 0.0;
                let mut count = 0usize;
                for c in &self.characters {
                    if c.visible {
                        sum_x += c.world_pos.0 - c.default_offset.0;
                        sum_z += c.world_pos.1 - c.default_offset.1;
                        count += 1;
                    }
                }
                if count > 0 {
                    (sum_x / count as f64, sum_z / count as f64)
                } else if !self.characters.is_empty() {
                    let c = &self.characters[0];
                    (
                        c.world_pos.0 - c.default_offset.0,
                        c.world_pos.1 - c.default_offset.1,
                    )
                } else {
                    (0.0, 0.0)
                }
            }
        }
    }

    /// Direzione di marcia mostrata dall'ago della bussola
    pub fn reference_heading_yaw(&self) -> f32 {
        match self.active_target {
            ControlTarget::Character(idx) => self
                .characters
                .get(idx)
                .map(|c| c.heading_yaw)
                .unwrap_or(0.0),
            ControlTarget::All => self
                .characters
                .iter()
                .find(|c| c.visible)
                .or_else(|| self.characters.first())
                .map(|c| c.heading_yaw)
                .unwrap_or(0.0),
        }
    }

    pub fn set_target_anim_mode(&mut self, mode: AnimMode) {
        match self.active_target {
            ControlTarget::All => {
                for c in &mut self.characters {
                    c.anim_mode = mode;
                }
            }
            ControlTarget::Character(idx) => {
                if let Some(c) = self.characters.get_mut(idx) {
                    c.anim_mode = mode;
                }
            }
        }
    }

    pub fn set_target_expression(&mut self, expr: Expression) {
        match self.active_target {
            ControlTarget::All => {
                for c in &mut self.characters {
                    c.expression = expr;
                }
            }
            ControlTarget::Character(idx) => {
                if let Some(c) = self.characters.get_mut(idx) {
                    c.expression = expr;
                }
            }
        }
    }

    pub fn is_dog_active(&self) -> bool {
        match self.active_target {
            ControlTarget::Character(idx) => self
                .characters
                .get(idx)
                .map_or(false, |c| c.kind == CharacterKind::Dog),
            ControlTarget::All => self
                .characters
                .iter()
                .filter(|c| c.visible)
                .all(|c| c.kind == CharacterKind::Dog),
        }
    }

    pub fn rotate_target_heading(&mut self, delta_yaw: f32) {
        match self.active_target {
            ControlTarget::All => {
                // Ruotiamo anche la posizione relativa nel gruppo se i personaggi marciano in formazione
                let center = self.reference_world_pos();
                let (s, c_cos) = (delta_yaw as f64).sin_cos();
                for ch in &mut self.characters {
                    ch.heading_yaw = (ch.heading_yaw + delta_yaw).rem_euclid(std::f32::consts::TAU);
                    let rx = ch.world_pos.0 - center.0;
                    let rz = ch.world_pos.1 - center.1;
                    // Rotazione attorno all'asse Y (+X = Est, +Z = Nord): yaw=0 -> +Z, yaw=90 -> +X
                    let nx = rx * c_cos + rz * s;
                    let nz = -rx * s + rz * c_cos;
                    ch.world_pos = (center.0 + nx, center.1 + nz);
                }
            }
            ControlTarget::Character(idx) => {
                if let Some(ch) = self.characters.get_mut(idx) {
                    ch.heading_yaw = (ch.heading_yaw + delta_yaw).rem_euclid(std::f32::consts::TAU);
                }
            }
        }
    }

    /// Ruota il target forzando l'angolo al multiplo di 45° (FRAC_PI_4) successivo (dir > 0) o precedente (dir < 0)
    pub fn rotate_target_heading_snap_45(&mut self, dir: i32) {
        let cur = match self.active_target {
            ControlTarget::All => self
                .characters
                .first()
                .map(|c| c.heading_yaw)
                .unwrap_or(0.0),
            ControlTarget::Character(idx) => self
                .characters
                .get(idx)
                .map(|c| c.heading_yaw)
                .unwrap_or(0.0),
        };
        let step = std::f32::consts::FRAC_PI_4;
        let idx = if dir >= 0 {
            ((cur / step) + 0.001).floor() + 1.0
        } else {
            ((cur / step) - 0.001).ceil() - 1.0
        };
        let target = (idx * step).rem_euclid(std::f32::consts::TAU);
        let delta = (target - cur + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        self.rotate_target_heading(delta);
    }
}

// ============================================================================
// STRUTTURE GPU E TEXTURE
// ============================================================================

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
    ref_xz: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct HudVertex {
    pos_ndc: [f32; 2],
    /// uv.x < 0.0 => colore pieno solido; uv.x >= 0.0 => campionamento texture del Font Atlas "Courier New"
    uv: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct LineVertex {
    world_pos: [f32; 3],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GroundVertex {
    local_pos: [f32; 3],
    /// Coordinate in unitÃ  di piastrelle da 0.25m (1.0 UV = 1 piastrella da 0.25m x 0.25m)
    tile_uv: [f32; 2],
}

/// Texture offscreen per la vista 3D GPU ospitata dentro la finestra flottante `egui::Window`
struct OffscreenGpuViewport {
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    color_view_1x: wgpu::TextureView,
    msaa_color_view_4x: wgpu::TextureView,
    depth_view_1x: wgpu::TextureView,
    depth_view_4x: wgpu::TextureView,
    egui_tex_id: egui::TextureId,
}

impl OffscreenGpuViewport {
    fn new(
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        let w = width.clamp(64, 4096);
        let h = height.clamp(64, 4096);
        let (color_view_1x, msaa_color_view_4x, depth_view_1x, depth_view_4x) =
            Self::create_views(device, w, h, format);

        let egui_tex_id =
            egui_renderer.register_native_texture(device, &color_view_1x, wgpu::FilterMode::Linear);

        Self {
            width: w,
            height: h,
            format,
            color_view_1x,
            msaa_color_view_4x,
            depth_view_1x,
            depth_view_4x,
            egui_tex_id,
        }
    }

    fn create_views(
        device: &wgpu::Device,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
    ) -> (
        wgpu::TextureView,
        wgpu::TextureView,
        wgpu::TextureView,
        wgpu::TextureView,
    ) {
        let color_tex_1x = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Viewport 3D Offscreen Color 1x"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view_1x = color_tex_1x.create_view(&wgpu::TextureViewDescriptor::default());

        let msaa_tex_4x = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Viewport 3D Offscreen MSAA 4x"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 4,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_color_view_4x = msaa_tex_4x.create_view(&wgpu::TextureViewDescriptor::default());

        let create_depth = |samples: u32| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Viewport 3D Offscreen Depth"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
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

        let depth_view_1x = create_depth(1);
        let depth_view_4x = create_depth(4);

        (
            color_view_1x,
            msaa_color_view_4x,
            depth_view_1x,
            depth_view_4x,
        )
    }

    fn ensure_size(
        &mut self,
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        desired_w: u32,
        desired_h: u32,
    ) {
        let w = desired_w.clamp(64, 4096);
        let h = desired_h.clamp(64, 4096);
        if w == self.width && h == self.height {
            return;
        }
        self.width = w;
        self.height = h;
        let (c1, c4, d1, d4) = Self::create_views(device, w, h, self.format);
        self.color_view_1x = c1;
        self.msaa_color_view_4x = c4;
        self.depth_view_1x = d1;
        self.depth_view_4x = d4;
        egui_renderer.update_egui_texture_from_wgpu_texture(
            device,
            &self.color_view_1x,
            wgpu::FilterMode::Linear,
            self.egui_tex_id,
        );
    }
}

/// Genera una texture 128x128 RGBA8 seamlessly tileable che rappresenta una piastrella d'erba da 0.25m x 0.25m
fn generate_grass_tile_texture_rgba8() -> (u32, u32, Vec<u8>) {
    let w = 128u32;
    let h = 128u32;
    let mut pixels = vec![0u8; (w * h * 4) as usize];

    let hash2d = |x: i32, y: i32, seed: u32| -> u32 {
        let ux = (x.rem_euclid(w as i32)) as u32;
        let uy = (y.rem_euclid(h as i32)) as u32;
        let mut n = ux
            .wrapping_mul(374761393)
            .wrapping_add(uy.wrapping_mul(668265263))
            .wrapping_add(seed.wrapping_mul(1442695041));
        n = (n ^ (n >> 13)).wrapping_mul(1274126177);
        n ^ (n >> 16)
    };

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mut sum = 0u32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    sum += hash2d(x + dx, y + dy, 17) & 0xFF;
                }
            }
            let noise = (sum / 9) as i32 - 128;
            let r = (28 + (noise * 6) / 128).clamp(16, 55) as u8;
            let g = (58 + (noise * 14) / 128).clamp(38, 95) as u8;
            let b = (30 + (noise * 6) / 128).clamp(18, 58) as u8;

            let idx = ((y as u32 * w + x as u32) * 4) as usize;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = 242;
        }
    }

    let mut set_blade_px = |x: i32, y: i32, col: [u8; 3]| {
        let wx = x.rem_euclid(w as i32) as u32;
        let wy = y.rem_euclid(h as i32) as u32;
        let idx = ((wy * w + wx) * 4) as usize;
        pixels[idx] = col[0];
        pixels[idx + 1] = col[1];
        pixels[idx + 2] = col[2];
        pixels[idx + 3] = 250;
    };

    for i in 0..145u32 {
        let h1 = hash2d(i as i32, (i * 7) as i32, 101);
        let h2 = hash2d((i * 13) as i32, (i * 3) as i32, 211);
        let bx = (h1 % w) as i32;
        let by = (h2 % h) as i32;
        let blade_h = 6 + ((h1 >> 8) % 8) as i32;
        let lean = (((h2 >> 8) % 7) as i32) - 3;

        let variant = (h1 >> 16) % 3;
        for step in 0..blade_h {
            let t = step as f32 / blade_h as f32;
            let px = bx + ((lean as f32 * t * t).round() as i32);
            let py = by - step;
            let (r, g, b) = match variant {
                0 => (
                    (36.0 + t * 28.0) as u8,
                    (78.0 + t * 52.0) as u8,
                    (38.0 + t * 22.0) as u8,
                ),
                1 => (
                    (44.0 + t * 34.0) as u8,
                    (86.0 + t * 58.0) as u8,
                    (36.0 + t * 20.0) as u8,
                ),
                _ => (
                    (30.0 + t * 22.0) as u8,
                    (68.0 + t * 44.0) as u8,
                    (34.0 + t * 18.0) as u8,
                ),
            };
            set_blade_px(px, py, [r, g, b]);
            if step < 3 {
                set_blade_px(
                    px + 1,
                    py,
                    [
                        r.saturating_sub(6),
                        g.saturating_sub(10),
                        b.saturating_sub(6),
                    ],
                );
            }
        }
    }

    (w, h, pixels)
}

/// Calcola la semi-estensione del terreno (in celle da 0.25m) centrata sull'Origine
/// in modo che copra l'intera finestra GPU 3D (in base a distanza telecamera, aspect ratio della finestra GPU e distanza dall'Origine)
fn compute_origin_ground_half_cells(
    ref_world_pos: (f64, f64),
    origin_pos: (f64, f64),
    cam_dist: f32,
    cam_pan_offset: [f32; 3],
    vp_w: u32,
    vp_h: u32,
) -> i32 {
    let aspect = (vp_w.max(1) as f32 / vp_h.max(1) as f32).max(1.0);
    // Copertura del frustum della finestra GPU a distanza `cam_dist` (inclusa inclinazione della visuale)
    let view_radius_m = (cam_dist * aspect * 1.65).max(22.0) as f64;
    let dist_from_origin = (ref_world_pos.0 - origin_pos.0)
        .abs()
        .max((ref_world_pos.1 - origin_pos.1).abs());
    let pan_reach = (cam_pan_offset[0].abs().max(cam_pan_offset[2].abs())) as f64;
    let needed_extent_m = (dist_from_origin + pan_reach + view_radius_m).clamp(25.0, 900.0);
    // Arrotondiamo a multipli di 4 celle (1.0 metro)
    let cells = ((needed_extent_m / 0.25).ceil() as i32 + 3) & !3;
    cells.clamp(100, 3600)
}

/// Costruisce i 6 vertici (2 triangoli) del tappeto erboso CENTRATO SULL'ORIGINE (`origin_pos`)
/// ed esteso a coprire l'intera finestra GPU!
fn build_grass_ground_quad(
    ref_world_pos: (f64, f64),
    origin_pos: (f64, f64),
    half_cells: i32,
) -> [GroundVertex; 6] {
    let step: f64 = 0.25;
    let extent = half_cells as f32 * step as f32;

    // Posizione dell'Origine nello spazio camera-relative (dove `ref_world_pos` è a (0,0))
    let cx = (origin_pos.0 - ref_world_pos.0) as f32;
    let cz = (origin_pos.1 - ref_world_pos.1) as f32;

    // Allineamento delle piastrelle d'erba da 0.25m ancorato esattamente all'Origine (0.0 UV sull'Origine!)
    let half_tiles = half_cells as f32;
    let u_min = -half_tiles;
    let u_max = half_tiles;
    let v_min = -half_tiles;
    let v_max = half_tiles;

    let y = -0.0015;
    let p00 = GroundVertex {
        local_pos: [cx - extent, y, cz - extent],
        tile_uv: [u_min, v_min],
    };
    let p10 = GroundVertex {
        local_pos: [cx + extent, y, cz - extent],
        tile_uv: [u_max, v_min],
    };
    let p11 = GroundVertex {
        local_pos: [cx + extent, y, cz + extent],
        tile_uv: [u_max, v_max],
    };
    let p01 = GroundVertex {
        local_pos: [cx - extent, y, cz + extent],
        tile_uv: [u_min, v_max],
    };

    [p00, p01, p10, p10, p01, p11]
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

/// Font Atlas GPU per "Courier New" (usato sulla GPU per la Bussola e le 4 Distanze)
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

        let base_size_px = 48.0_f32;
        let atlas_width = 512u32;
        let atlas_height = 512u32;
        let mut atlas_r8 = vec![0u8; (atlas_width * atlas_height) as usize];
        let mut glyphs = [GlyphInfo::default(); 128];

        let line_metrics =
            font.horizontal_line_metrics(base_size_px)
                .unwrap_or(fontdue::LineMetrics {
                    ascent: base_size_px * 0.8,
                    descent: -base_size_px * 0.2,
                    line_gap: 0.0,
                    new_line_size: base_size_px,
                });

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
                HudVertex {
                    pos_ndc: p00,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p10,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p11,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p00,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p11,
                    uv: solid_uv,
                    color: bg,
                },
                HudVertex {
                    pos_ndc: p01,
                    uv: solid_uv,
                    color: bg,
                },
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

fn format_dist_1dec(meters: f64) -> String {
    if meters >= 1000.0 {
        format!("{:.1}km", meters / 1000.0)
    } else {
        format!("{:.1}m", meters)
    }
}

/// Costruisce la bussola grafica 2D in basso a destra nella vista GPU con le 4 distanze dall'Origine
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
    let push_tri = |verts: &mut Vec<HudVertex>,
                    p0: (f32, f32),
                    p1: (f32, f32),
                    p2: (f32, f32),
                    col: [f32; 4]| {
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

    let push_thick_seg =
        |verts: &mut Vec<HudVertex>, a: (f32, f32), b: (f32, f32), half_t: f32, col: [f32; 4]| {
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

    let (cam_dx, cam_dy) = dir_to_2d(cam_yaw);
    let cam_marker = (cx + cam_dx * (radius * 0.98), cy + cam_dy * (radius * 0.98));
    let cam_perp = (-cam_dy * 4.5 * scale_factor, cam_dx * 4.5 * scale_factor);
    push_tri(
        out,
        (cx + cam_dx * (radius * 0.85), cy + cam_dy * (radius * 0.85)),
        (cam_marker.0 + cam_perp.0, cam_marker.1 + cam_perp.1),
        (cam_marker.0 - cam_perp.0, cam_marker.1 - cam_perp.1),
        [0.45, 0.72, 0.95, 0.90],
    );

    let (hx, hy) = dir_to_2d(heading_yaw);
    let (px, py) = (-hy, hx);
    let tip_fwd = (cx + hx * (radius * 0.70), cy + hy * (radius * 0.70));
    let tip_back = (cx - hx * (radius * 0.42), cy - hy * (radius * 0.42));
    let wing_w = 6.8 * scale_factor;
    let wing_l = (cx + px * wing_w, cy + py * wing_w);
    let wing_r = (cx - px * wing_w, cy - py * wing_w);

    push_tri(out, tip_fwd, wing_l, wing_r, needle_fwd_col);
    push_tri(out, tip_back, wing_r, wing_l, needle_back_col);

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

    let dist_font_px = 18.5 * scale_factor;
    let active_col = [0.94, 0.95, 0.98, 1.0];
    let zero_col = [0.64, 0.67, 0.73, 0.88];
    let pill_bg = Some([0.0, 0.0, 0.0, 0.58]);

    // NORD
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

    // SUD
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

    // EST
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

    // OVEST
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

/// Disegna nell'overlay GPU (in alto a sinistra dentro la finestra GPU 3D) l'indicatore/aiuto direzione uscita:
/// - Rettangolino AZZURRO se la direzione presa può portare a un'uscita
/// - Rettangolino ROSSO se la direzione presa porta a un vicolo cieco / ostacolo
/// - Distanza in metri per arrivare all'uscita
fn append_hud_direction_exit_aid(
    atlas: &CourierFontAtlas,
    screen_w: f32,
    screen_h: f32,
    scale_factor: f32,
    can_reach_exit: bool,
    dist_to_exit_m: f64,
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
    let mut push_rect = |x0: f32, y0: f32, x1: f32, y1: f32, col: [f32; 4]| {
        let p00 = to_ndc(x0, y0);
        let p10 = to_ndc(x1, y0);
        let p11 = to_ndc(x1, y1);
        let p01 = to_ndc(x0, y1);
        out.extend_from_slice(&[
            HudVertex {
                pos_ndc: p00,
                uv: solid_uv,
                color: col,
            },
            HudVertex {
                pos_ndc: p10,
                uv: solid_uv,
                color: col,
            },
            HudVertex {
                pos_ndc: p11,
                uv: solid_uv,
                color: col,
            },
            HudVertex {
                pos_ndc: p00,
                uv: solid_uv,
                color: col,
            },
            HudVertex {
                pos_ndc: p11,
                uv: solid_uv,
                color: col,
            },
            HudVertex {
                pos_ndc: p01,
                uv: solid_uv,
                color: col,
            },
        ]);
    };

    let font_px = 18.5 * scale_factor;
    let status_word = if can_reach_exit {
        "USCITA POSSIBILE"
    } else {
        "VICOLO CIECO / BLOCCO"
    };
    let label = format!(" {} | Dist. Uscita: {:.1}m", status_word, dist_to_exit_m);
    let text_w = atlas.measure_text_width(&label, font_px);

    let margin_left = 18.0 * scale_factor;
    let margin_top = 20.0 * scale_factor;
    let rect_size = 24.0 * scale_factor;
    let panel_h = 36.0 * scale_factor;
    let y_top = screen_h - margin_top;
    let y_bot = y_top - panel_h;
    let x_left = margin_left;
    let x_right = x_left + rect_size + 16.0 * scale_factor + text_w + 14.0 * scale_factor;

    // Sfondo scuro semitrasparente del pannellino
    push_rect(x_left, y_bot, x_right, y_top, [0.05, 0.06, 0.08, 0.82]);

    // Rettangolino segnalatore: AZZURRO se la direzione porta a un'uscita, ROSSO altrimenti!
    let indicator_col = if can_reach_exit {
        [0.18, 0.78, 0.98, 1.0] // Azzurro brillante
    } else {
        [0.96, 0.22, 0.22, 1.0] // Rosso vivo
    };
    let pad = 6.0 * scale_factor;
    let rx0 = x_left + pad;
    let ry0 = y_bot + pad;
    let rx1 = rx0 + rect_size;
    let ry1 = y_top - pad;

    // Bordo chiaro sottile intorno al rettangolino + riempimento azzurro/rosso
    let b = 1.5 * scale_factor;
    push_rect(rx0 - b, ry0 - b, rx1 + b, ry1 + b, [0.92, 0.94, 0.98, 0.95]);
    push_rect(rx0, ry0, rx1, ry1, indicator_col);

    // Testo stato + distanza all'uscita
    let text_col = if can_reach_exit {
        [0.65, 0.92, 1.0, 1.0]
    } else {
        [1.0, 0.70, 0.70, 1.0]
    };
    atlas.append_text(
        &label,
        screen_w,
        screen_h,
        rx1 + 8.0 * scale_factor,
        y_bot + 6.0 * scale_factor,
        font_px,
        text_col,
        None,
        out,
    );
}

fn build_combined_template_mesh() -> (Vec<TemplateVertex>, Vec<u16>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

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

const ARIADNE_STEP_M: f64 = 0.22;
const ARIADNE_REWIND_RADIUS_M: f64 = 0.34;
const PEBBLE_MIN_SPACING_M: f64 = 0.85;
const PEBBLE_PICKUP_RADIUS_M: f64 = 0.48;

impl CharacterState {
    /// Colore distintivo del Filo di Arianna per questo personaggio
    pub fn ariadne_color(&self) -> [f32; 4] {
        match self.kind {
            CharacterKind::Male => [0.98, 0.36, 0.32, 1.0], // Rosso-Corallo vivo per Uomo
            CharacterKind::Female => [0.28, 0.88, 0.98, 1.0], // Ciano-Azzurro brillante per Donna
            CharacterKind::Dog => [0.98, 0.78, 0.24, 1.0],  // Oro-Ambra per Cane
        }
    }

    /// Lunghezza totale in metri del Filo di Arianna attualmente srotolato
    pub fn ariadne_length_m(&self) -> f64 {
        if self.ariadne_trail.is_empty() {
            return 0.0;
        }
        let mut total = 0.0;
        for w in self.ariadne_trail.windows(2) {
            let dx = w[1].0 - w[0].0;
            let dz = w[1].1 - w[0].1;
            total += (dx * dx + dz * dz).sqrt();
        }
        if let Some(&last) = self.ariadne_trail.last() {
            let dx = self.world_pos.0 - last.0;
            let dz = self.world_pos.1 - last.1;
            total += (dx * dx + dz * dz).sqrt();
        }
        total
    }

    /// Aggiorna il Filo di Arianna mentre il personaggio si muove in `pos`:
    /// - Se il personaggio torna sui suoi passi (si avvicina a un nodo precedente della propria traccia),
    ///   il filo si RIAVVOLGE automaticamente tagliando la coda fino a quel punto!
    /// - Se avanza verso terreno nuovo oltre `ARIADNE_STEP_M`, srotola un nuovo nodo.
    pub fn update_ariadne_trail(&mut self) {
        if !self.ariadne_enabled {
            return;
        }
        let pos = self.world_pos;
        if self.ariadne_trail.is_empty() {
            self.ariadne_trail.push(pos);
            return;
        }

        // 1. Controllo riavvolgimento (backtracking):
        //    Cerchiamo il nodo più antico (indice minore) entro `ARIADNE_REWIND_RADIUS_M`
        let len = self.ariadne_trail.len();
        if len >= 2 {
            let rewind_r2 = ARIADNE_REWIND_RADIUS_M * ARIADNE_REWIND_RADIUS_M;
            let mut rewind_to: Option<usize> = None;
            for i in 0..(len - 1) {
                let p = self.ariadne_trail[i];
                let dx = pos.0 - p.0;
                let dz = pos.1 - p.1;
                if dx * dx + dz * dz <= rewind_r2 {
                    rewind_to = Some(i);
                    break;
                }
            }
            if let Some(cut_idx) = rewind_to {
                self.ariadne_trail.truncate(cut_idx + 1);
                return;
            }

            // Controlliamo anche se il personaggio sta camminando all'indietro lungo l'ultimo segmento
            // `(prev -> last)`: se la distanza da `prev` diminuisce sotto la lunghezza del segmento, riavvolge `last`!
            let prev = self.ariadne_trail[len - 2];
            let last = self.ariadne_trail[len - 1];
            let seg_dx = last.0 - prev.0;
            let seg_dz = last.1 - prev.1;
            let seg_len_sq = seg_dx * seg_dx + seg_dz * seg_dz;
            let to_pos_dx = pos.0 - prev.0;
            let to_pos_dz = pos.1 - prev.1;
            let dist_prev_sq = to_pos_dx * to_pos_dx + to_pos_dz * to_pos_dz;
            if dist_prev_sq + 0.004 < seg_len_sq {
                self.ariadne_trail.pop();
                return;
            }
        }

        // 2. Srotolamento: se ci siamo allontanati dall'ultimo nodo di almeno `ARIADNE_STEP_M`, aggiungiamo un nodo
        if let Some(&last) = self.ariadne_trail.last() {
            let dx = pos.0 - last.0;
            let dz = pos.1 - last.1;
            if dx * dx + dz * dz >= ARIADNE_STEP_M * ARIADNE_STEP_M {
                self.ariadne_trail.push(pos);
            }
        }
    }
}

/// Disegna in 3D sul terreno:
/// - il **Filo di Arianna** di ciascun personaggio visibile (con il suo colore distintivo, riavvolgibile)
/// - i **Sassolini Segnalatori** lasciati sui sentieri già esplorati
fn append_ariadne_threads_and_pebbles(
    app_state: &AppState,
    ref_world_pos: (f64, f64),
    out_segments: &mut Vec<GpuSegmentInstance>,
) {
    let cull_radius = 225.0_f64;

    // 1. Filo di Arianna per ciascun personaggio
    if app_state.show_ariadne_threads {
        for (idx, ch) in app_state.characters.iter().enumerate() {
            if !ch.visible || !ch.ariadne_enabled || ch.ariadne_trail.is_empty() {
                continue;
            }
            let color = ch.ariadne_color();
            // Leggero offset verticale distinto per ciascun personaggio (2.2 cm .. 3.0 cm da terra)
            let y_thread = 0.022 + (idx as f32) * 0.004;
            let thread_thickness = 0.0045;
            let knot_radius = 0.0075;

            // Piccola spola/ancora sul punto iniziale del filo
            let first = ch.ariadne_trail[0];
            let fx = (first.0 - ref_world_pos.0) as f32;
            let fz = (first.1 - ref_world_pos.1) as f32;
            if (fx as f64).abs() <= cull_radius && (fz as f64).abs() <= cull_radius {
                out_segments.push(GpuSegmentInstance {
                    start_and_radius: [fx, y_thread, fz, 0.016],
                    end_and_thickness: [fx, y_thread + 0.07, fz, 0.0035],
                    color,
                });
            }

            // Segmenti del filo lungo la traccia
            for pair in ch.ariadne_trail.windows(2) {
                let p0 = pair[0];
                let p1 = pair[1];
                if (p0.0 - ref_world_pos.0).abs() > cull_radius
                    && (p1.0 - ref_world_pos.0).abs() > cull_radius
                {
                    continue;
                }
                if (p0.1 - ref_world_pos.1).abs() > cull_radius
                    && (p1.1 - ref_world_pos.1).abs() > cull_radius
                {
                    continue;
                }
                let x0 = (p0.0 - ref_world_pos.0) as f32;
                let z0 = (p0.1 - ref_world_pos.1) as f32;
                let x1 = (p1.0 - ref_world_pos.0) as f32;
                let z1 = (p1.1 - ref_world_pos.1) as f32;

                out_segments.push(GpuSegmentInstance {
                    start_and_radius: [x0, y_thread, z0, knot_radius],
                    end_and_thickness: [x1, y_thread, z1, thread_thickness],
                    color,
                });
            }

            // Ultimo tratto elastico dall'ultimo nodo fino ai piedi del personaggio
            if let Some(&last) = ch.ariadne_trail.last() {
                let x0 = (last.0 - ref_world_pos.0) as f32;
                let z0 = (last.1 - ref_world_pos.1) as f32;
                let x1 = (ch.world_pos.0 - ref_world_pos.0) as f32;
                let z1 = (ch.world_pos.1 - ref_world_pos.1) as f32;
                out_segments.push(GpuSegmentInstance {
                    start_and_radius: [x0, y_thread, z0, knot_radius],
                    end_and_thickness: [x1, y_thread, z1, thread_thickness],
                    color,
                });
            }
        }
    }

    // 2. Sassolini segnalatori sui sentieri esplorati
    if app_state.show_pebbles {
        for (p_idx, pebble) in app_state.pebbles.iter().enumerate() {
            let dx = pebble.pos.0 - ref_world_pos.0;
            let dz = pebble.pos.1 - ref_world_pos.1;
            if dx.abs() > cull_radius || dz.abs() > cull_radius {
                continue;
            }
            let px = dx as f32;
            let pz = dz as f32;

            // Colore del sassolino: pietra chiara con sfumatura legata al personaggio che l'ha lasciato
            let stone_col = match pebble.owner_kind {
                CharacterKind::Male => [0.92, 0.78, 0.68, 1.0],
                CharacterKind::Female => [0.75, 0.90, 0.95, 1.0],
                CharacterKind::Dog => [0.95, 0.88, 0.62, 1.0],
            };
            let accent_col = match pebble.owner_kind {
                CharacterKind::Male => [0.98, 0.42, 0.36, 1.0],
                CharacterKind::Female => [0.32, 0.88, 0.98, 1.0],
                CharacterKind::Dog => [0.98, 0.78, 0.25, 1.0],
            };

            // Disegniamo un piccolo mucchietto di 3 sassolini 3D sul sentiero così sono ben visibili sull'erba
            let angle = (p_idx as f32) * 1.7;
            let (s, c) = angle.sin_cos();
            let o1 = (px + c * 0.024, pz + s * 0.024);
            let o2 = (px - s * 0.022, pz + c * 0.022);

            // Sassolino centrale principale
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [px, 0.020, pz, 0.024],
                end_and_thickness: [px, 0.020, pz, 0.0],
                color: stone_col,
            });
            // Gemma/segno colorato sopra il sassolino centrale
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [px, 0.036, pz, 0.011],
                end_and_thickness: [px, 0.036, pz, 0.0],
                color: accent_col,
            });
            // Due sassolini minori accanto
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [o1.0, 0.014, o1.1, 0.016],
                end_and_thickness: [o1.0, 0.014, o1.1, 0.0],
                color: stone_col,
            });
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [o2.0, 0.013, o2.1, 0.014],
                end_and_thickness: [o2.0, 0.013, o2.1, 0.0],
                color: stone_col,
            });
        }
    }

    // 3. Freccia di servizio poco davanti al personaggio per indicare la direzione del movimento
    //    (indipendente dallo scheletro del personaggio e ben visibile anche quando il personaggio è piccolo!)
    if app_state.show_player_beacon {
        let target_idx = match app_state.active_target {
            ControlTarget::Character(idx) => idx,
            ControlTarget::All => app_state.current_turn_player_idx,
        };
        if let Some(ch) = app_state.characters.get(target_idx).filter(|c| c.visible) {
            let cx = (ch.world_pos.0 - ref_world_pos.0) as f32;
            let cz = (ch.world_pos.1 - ref_world_pos.1) as f32;
            let (beacon_col, ring_col) = match target_idx {
                0 => ([1.0, 0.85, 0.05, 1.0], [1.0, 0.15, 0.65, 1.0]), // Giocatore 1: Oro + Fucsia
                1 => ([0.15, 0.95, 0.45, 1.0], [1.0, 0.50, 0.05, 1.0]), // Giocatore 2: Verde + Arancione
                _ => ([0.75, 0.30, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]),
            };
            // Colonna verticale alta 18m ben visibile anche dall'alto
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [cx, 0.0, cz, 0.25],
                end_and_thickness: [cx, 18.0, cz, 0.25],
                color: beacon_col,
            });
            // Croce/mirino largo sul pavimento e in cima alla colonna
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [cx - 1.6, 0.12, cz, 0.18],
                end_and_thickness: [cx + 1.6, 0.12, cz, 0.18],
                color: ring_col,
            });
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [cx, 0.12, cz - 1.6, 0.18],
                end_and_thickness: [cx, 0.12, cz + 1.6, 0.18],
                color: ring_col,
            });
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [cx - 1.3, 18.2, cz, 0.25],
                end_and_thickness: [cx + 1.3, 18.2, cz, 0.25],
                color: ring_col,
            });
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [cx, 18.2, cz - 1.3, 0.25],
                end_and_thickness: [cx, 18.2, cz + 1.3, 0.25],
                color: ring_col,
            });
            // Segnalatore distinto (ciano/blu) per il muro di destinazione scelto
            let target_wid = ch.target_wall_id.or(app_state.maze.highlighted_wall_id);
            if let Some(wid) = target_wid {
                if let Some(w) = app_state.maze.walls.iter().find(|w| w.wall_id == wid) {
                    let wx = ((w.min_x + w.max_x) * 0.5 - ref_world_pos.0) as f32;
                    let wz = ((w.min_z + w.max_z) * 0.5 - ref_world_pos.1) as f32;
                    let wall_col = [0.1, 0.85, 1.0, 1.0];
                    let wall_top_col = [0.0, 0.45, 1.0, 1.0];
                    out_segments.push(GpuSegmentInstance {
                        start_and_radius: [wx, 0.0, wz, 0.20],
                        end_and_thickness: [wx, 15.0, wz, 0.20],
                        color: wall_col,
                    });
                    // X diagonale in cima per distinguerlo dalla croce del giocatore
                    out_segments.push(GpuSegmentInstance {
                        start_and_radius: [wx - 1.1, 15.2, wz - 1.1, 0.22],
                        end_and_thickness: [wx + 1.1, 15.2, wz + 1.1, 0.22],
                        color: wall_top_col,
                    });
                    out_segments.push(GpuSegmentInstance {
                        start_and_radius: [wx - 1.1, 15.2, wz + 1.1, 0.22],
                        end_and_thickness: [wx + 1.1, 15.2, wz - 1.1, 0.22],
                        color: wall_top_col,
                    });
                }
            }
        }
    }

    if app_state.show_direction_arrow {
        for (idx, ch) in app_state.characters.iter().enumerate() {
            if !ch.visible {
                continue;
            }
            let is_controlled = match app_state.active_target {
                ControlTarget::All => true,
                ControlTarget::Character(active_idx) => {
                    app_state.move_all_together || idx == active_idx
                }
            };
            if !is_controlled {
                continue;
            }

            let cx = (ch.world_pos.0 - ref_world_pos.0) as f32;
            let cz = (ch.world_pos.1 - ref_world_pos.1) as f32;
            if (cx as f64).abs() > cull_radius || (cz as f64).abs() > cull_radius {
                continue;
            }

            // Direzione di marcia sul piano XZ (+X = Est = sin(yaw), +Z = Nord = cos(yaw))
            let (sin_y, cos_y) = ch.heading_yaw.sin_cos();
            let fwd_x = sin_y;
            let fwd_z = cos_y;
            // Vettore laterale destro per le alette della punta della freccia
            let right_x = cos_y;
            let right_z = -sin_y;

            // La freccia ha una dimensione minima fissa generosa sul terreno (così anche con personaggio piccolo
            // o zoom-out molto ampio si vede benissimo da che parte punta!)
            let s_vis = ch.scale.max(0.85);
            let y_arrow = 0.045_f32;
            let start_dist = 0.24 * s_vis; // Poco davanti ai piedi del personaggio
            let shaft_len = 0.52 * s_vis; // Lunghezza asta della freccia
            let head_back = 0.20 * s_vis; // Rientro delle due alette della punta
            let head_wing = 0.16 * s_vis; // Semi-apertura laterale della punta

            let base_x = cx + fwd_x * start_dist;
            let base_z = cz + fwd_z * start_dist;
            let tip_x = cx + fwd_x * (start_dist + shaft_len);
            let tip_z = cz + fwd_z * (start_dist + shaft_len);

            let wing_base_x = tip_x - fwd_x * head_back;
            let wing_base_z = tip_z - fwd_z * head_back;
            let wing_l_x = wing_base_x - right_x * head_wing;
            let wing_l_z = wing_base_z - right_z * head_wing;
            let wing_r_x = wing_base_x + right_x * head_wing;
            let wing_r_z = wing_base_z + right_z * head_wing;

            let arrow_col = ch.ariadne_color();
            let shaft_thick = 0.010;
            let wing_thick = 0.011;

            // Asta principale della freccia
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [base_x, y_arrow, base_z, 0.014],
                end_and_thickness: [tip_x, y_arrow, tip_z, shaft_thick],
                color: arrow_col,
            });
            // Aletta sinistra della punta
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [tip_x, y_arrow, tip_z, 0.016],
                end_and_thickness: [wing_l_x, y_arrow, wing_l_z, wing_thick],
                color: arrow_col,
            });
            // Aletta destra della punta
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [tip_x, y_arrow, tip_z, 0.016],
                end_and_thickness: [wing_r_x, y_arrow, wing_r_z, wing_thick],
                color: arrow_col,
            });
            // Traversina di chiusura della punta (rende il triangolo della freccia ancora più leggibile dall'alto)
            out_segments.push(GpuSegmentInstance {
                start_and_radius: [wing_l_x, y_arrow, wing_l_z, 0.012],
                end_and_thickness: [wing_r_x, y_arrow, wing_r_z, shaft_thick * 0.85],
                color: arrow_col,
            });
        }
    }
}

/// Disegna la griglia del terreno CENTRATA SULL'ORIGINE (`origin_pos`) ed estesa a coprire la finestra GPU
fn append_origin_centered_ground_grid(
    ref_world_pos: (f64, f64),
    origin_pos: (f64, f64),
    cam_pan_offset: [f32; 3],
    half_cells: i32,
    show_grid: bool,
    out: &mut Vec<GpuSegmentInstance>,
    line_out: &mut Vec<LineVertex>,
) {
    let grid_minor_color = [0.025, 0.028, 0.036, 1.0];
    let _grid_major_color = [0.075, 0.082, 0.105, 1.0];
    let axis_ew_color = [0.28, 0.11, 0.11, 1.0];
    let axis_ns_color = [0.11, 0.20, 0.32, 1.0];
    let origin_beacon_color = [0.95, 0.78, 0.32, 1.0];

    let step: f32 = 0.25;
    let extent = half_cells as f32 * step;

    // Centro della griglia = Origine fissata (`origin_pos`) espressa rispetto a `ref_world_pos`
    let rel_origin_x = (origin_pos.0 - ref_world_pos.0) as f32;
    let rel_origin_z = (origin_pos.1 - ref_world_pos.1) as f32;

    if show_grid {
        let min_x = rel_origin_x - extent;
        let max_x = rel_origin_x + extent;
        let min_z = rel_origin_z - extent;
        let max_z = rel_origin_z + extent;

        // Assi X e Z del centro di pan/orbita (cam_pan_offset) con colori distinti
        let center_x_color = [1.0, 0.25, 0.85, 0.90];
        let center_z_color = [0.15, 0.95, 1.0, 0.90];
        let px = cam_pan_offset[0];
        let pz = cam_pan_offset[2];
        line_out.push(LineVertex {
            world_pos: [min_x, 0.004, pz],
            color: center_x_color,
        });
        line_out.push(LineVertex {
            world_pos: [max_x, 0.004, pz],
            color: center_x_color,
        });
        line_out.push(LineVertex {
            world_pos: [px, 0.004, min_z],
            color: center_z_color,
        });
        line_out.push(LineVertex {
            world_pos: [px, 0.004, max_z],
            color: center_z_color,
        });

        for i in -half_cells..=half_cells {
            if i.rem_euclid(4) != 0 {
                continue;
            }
            let is_origin_axis = i == 0;
            let offset = i as f32 * step;

            // Linea parallela a Est-Ovest (varia lungo Z attorno a `rel_origin_z`)
            let local_z = rel_origin_z + offset;
            let col_ew = if is_origin_axis {
                axis_ew_color
            } else {
                grid_minor_color
            };
            line_out.push(LineVertex {
                world_pos: [min_x, 0.002, local_z],
                color: col_ew,
            });
            line_out.push(LineVertex {
                world_pos: [max_x, 0.002, local_z],
                color: col_ew,
            });

            // Linea parallela a Nord-Sud (varia lungo X attorno a `rel_origin_x`)
            let local_x = rel_origin_x + offset;
            let col_ns = if is_origin_axis {
                axis_ns_color
            } else {
                grid_minor_color
            };
            line_out.push(LineVertex {
                world_pos: [local_x, 0.002, min_z],
                color: col_ns,
            });
            line_out.push(LineVertex {
                world_pos: [local_x, 0.002, max_z],
                color: col_ns,
            });
        }
    }

    // Indicatore/paletto giallo dell'Origine sempre al centro della griglia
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

#[allow(deprecated)]
fn main() {
    let mut app_state = AppState::load_or_default();

    let event_loop = EventLoop::new().expect("Impossibile creare l'EventLoop");
    let mut win_attrs = Window::default_attributes()
        .with_title(format!(
            "Rust + Metal 3D Stick-Figure Lab + egui | Tappa 1  -  ( v{} )",
            env!("CARGO_PKG_VERSION")
        ))
        .with_inner_size(LogicalSize::new(
            app_state.main_window_size[0] as f64,
            app_state.main_window_size[1] as f64,
        ));
    if let Some([wx, wy]) = app_state.main_window_pos {
        win_attrs = win_attrs.with_position(LogicalPosition::new(wx as f64, wy as f64));
    }

    let window = Arc::new(
        event_loop
            .create_window(win_attrs)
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
    println!(
        " GPU Attiva : {} ({:?})",
        adapter.get_info().name,
        adapter.get_info().backend
    );
    println!(
        " Frame Rate : {} FPS fissi (budget 50.0 ms/frame)",
        TARGET_FPS
    );
    println!(
        " Stato JSON : '{}' (auto-caricato e auto-salvato all'uscita)",
        STATE_FILE_PATH
    );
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

    let size = window.inner_size();
    let surface_caps = surface.get_capabilities(&adapter);
    let surface_format = surface_caps
        .formats
        .iter()
        .copied()
        .find(|f| f.is_srgb())
        .unwrap_or(surface_caps.formats[0]);

    let alpha_mode = surface_caps.alpha_modes[0];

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

    // Inizializzazione egui + egui-winit + egui-wgpu
    let egui_ctx = egui::Context::default();
    let mut visuals = egui::Visuals::dark();
    visuals.window_shadow.blur = 12;
    egui_ctx.set_visuals(visuals);

    let egui_viewport_id = egui_ctx.viewport_id();
    let mut egui_state = egui_winit::State::new(
        egui_ctx.clone(),
        egui_viewport_id,
        &window,
        Some(window.scale_factor() as f32),
        None,
        None,
    );
    let mut egui_renderer = egui_wgpu::Renderer::new(&device, config.format, None, 1, false);

    // Viewport GPU Offscreen mostrato dentro la finestra flottante egui
    let mut gpu_viewport = OffscreenGpuViewport::new(
        &device,
        &mut egui_renderer,
        (app_state.gpu_win.size[0] as u32).max(320),
        (app_state.gpu_win.size[1] as u32).max(240),
        config.format,
    );

    // Costruisce il Font Atlas di Courier New per la Bussola e le 4 Distanze in GPU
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

    let hud_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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

    // Texture d'Erba procedurale tileable per piastrelle da 0.25m x 0.25m
    let (grass_w, grass_h, grass_rgba8) = generate_grass_tile_texture_rgba8();
    let grass_texture = device.create_texture_with_data(
        &queue,
        &wgpu::TextureDescriptor {
            label: Some("Grass Tile 0.25m Texture"),
            size: wgpu::Extent3d {
                width: grass_w,
                height: grass_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &grass_rgba8,
    );
    let grass_texture_view = grass_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let grass_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("Grass Tile Repeat Sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let grass_bind_group_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Grass Texture Bind Group Layout"),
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

    let grass_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Grass Texture Bind Group"),
        layout: &grass_bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&grass_texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&grass_sampler),
            },
        ],
    });

    let brick_img: &[u8] = include_bytes!("../assets/brick_128x128.rgba");
    let stone_img: &[u8] = include_bytes!("../assets/stone_128x128.rgba");
    let mut wall_atlas = Vec::with_capacity(brick_img.len() + stone_img.len());
    wall_atlas.extend_from_slice(brick_img);
    wall_atlas.extend_from_slice(stone_img);
    let (brick_w, brick_h) = (128u32, 256u32);
    let brick_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Brick Wall Texture"),
        size: wgpu::Extent3d {
            width: brick_w,
            height: brick_h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &brick_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &wall_atlas,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * brick_w),
            rows_per_image: Some(brick_h),
        },
        wgpu::Extent3d {
            width: brick_w,
            height: brick_h,
            depth_or_array_layers: 1,
        },
    );
    let brick_texture_view = brick_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let brick_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Brick Texture Bind Group"),
        layout: &grass_bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&brick_texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&grass_sampler),
            },
        ],
    });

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

    let max_instances = 16_384usize;
    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuSegmentInstance Buffer"),
        size: (max_instances * std::mem::size_of::<GpuSegmentInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let max_line_vertices = 16384usize;
    let line_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Line Vertex Buffer"),
        size: (max_line_vertices * std::mem::size_of::<LineVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let max_solid_vertices = 524_288usize;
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

    let ground_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Grass Ground Vertex Buffer"),
        size: (6 * std::mem::size_of::<GroundVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let camera_uniform = CameraUniform {
        view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        camera_pos: [0.0, 0.6, 2.0, 1.0],
        ref_xz: [0.0, 0.0, 0.0, 0.0],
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

    let ground_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Ground Grass Pipeline Layout"),
        bind_group_layouts: &[&camera_bind_group_layout, &grass_bind_group_layout],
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

        let ground_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Ground Grass Pipeline"),
            layout: Some(&ground_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_ground"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GroundVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x2,
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_ground"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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
                bias: wgpu::DepthBiasState {
                    constant: 4,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample,
            multiview: None,
            cache: None,
        });

        let solid_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Solid Mesh Pipeline"),
            layout: Some(&ground_pipeline_layout),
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

        let line_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Line List Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_line"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x4,
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_line"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            multiview: None,
            cache: None,
        });

        (ground_pipe, solid_pipe, instanced_pipe, hud_pipe, line_pipe)
    };

    let (
        ground_pipeline_1x,
        solid_pipeline_1x,
        render_pipeline_1x,
        hud_pipeline_1x,
        line_pipeline_1x,
    ) = create_pipelines_for_samples(1);
    let (
        ground_pipeline_4x,
        solid_pipeline_4x,
        render_pipeline_4x,
        hud_pipeline_4x,
        line_pipeline_4x,
    ) = create_pipelines_for_samples(4);

    // Scheletri 3D associati ai personaggi in `app_state.characters`
    let mut skeletons: Vec<Skeleton> = app_state
        .characters
        .iter()
        .map(|c| match c.kind {
            CharacterKind::Male => Skeleton::new_male(Vec3::ZERO),
            CharacterKind::Female => Skeleton::new_female(Vec3::ZERO),
            CharacterKind::Dog => Skeleton::new_dog(Vec3::ZERO),
        })
        .collect();

    let mut next_frame_deadline = Instant::now();
    let mut last_frame = Instant::now();
    let mut anim_time: f32 = 0.0;
    let mut prep_times_ms: VecDeque<f64> = VecDeque::with_capacity(ROLLING_WINDOW);
    let mut fps_measured: f64 = TARGET_FPS as f64;
    let mut frame_intervals_ms: VecDeque<f64> = VecDeque::with_capacity(ROLLING_WINDOW);

    // Stato dei tasti freccia premuti per il controllo in tempo reale del movimento e della rotazione
    let mut arrow_up_held = false;
    let mut arrow_down_held = false;
    let mut arrow_left_held = false;
    let mut arrow_right_held = false;
    let mut show_help_window = false;
    let mut confirm_new_maze_modal = false;
    let mut hover_wall_id: Option<usize> = None;
    let mut last_hover_wall_check = std::time::Instant::now();
    let mut pending_turn_switch: Option<(usize, std::time::Instant)> = None;
    let mut special_painting_toast: Option<(String, std::time::Instant)> = None;
    let mut last_move_instant = std::time::Instant::now();
    let mut auto_path_paused = false;
    let mut goto_wall_has_focus = false;
    let mut prev_active_player_idx = match app_state.active_target {
        ControlTarget::Character(idx) => idx,
        ControlTarget::All => app_state.current_turn_player_idx,
    };
    let mut show_exit_confirm = false;
    let mut exit_action: Option<bool> = None;
    let mut overlap_check_timer = 0.0_f32;
    let mut overlap_escape_target: Option<(usize, (f64, f64))> = None;

    let mut instances: Vec<GpuSegmentInstance> = Vec::with_capacity(max_instances);
    let mut solid_vertices: Vec<SolidVertex> = Vec::with_capacity(max_solid_vertices);
    let mut line_vertices: Vec<LineVertex> = Vec::with_capacity(max_line_vertices);
    let mut hud_vertices: Vec<HudVertex> = Vec::with_capacity(max_hud_vertices);

    event_loop
        .run(move |event, elwt| {
            if let Some(save_before_exit) = exit_action.take() {
                if save_before_exit {
                    let sf = window.scale_factor();
                    let inner = window.inner_size().to_logical::<f32>(sf);
                    app_state.main_window_size = [inner.width, inner.height];
                    if let Ok(pos) = window.outer_position() {
                        let lpos = pos.to_logical::<i32>(sf);
                        app_state.main_window_pos = Some([lpos.x, lpos.y]);
                    }
                    app_state.save_to_file();
                }
                elwt.exit();
                return;
            }
            match event {
            Event::WindowEvent { event, window_id } if window_id == window.id() => {
                // Passiamo prima l'evento a egui_state
                let egui_resp = egui_state.on_window_event(&window, &event);

                match event {
                    WindowEvent::CloseRequested => {
                        show_exit_confirm = true;
                    }
                    WindowEvent::Moved(phys_pos) => {
                        let sf = window.scale_factor();
                        let lpos = phys_pos.to_logical::<i32>(sf);
                        app_state.main_window_pos = Some([lpos.x, lpos.y]);
                    }
                    WindowEvent::Resized(new_size) => {
                        if new_size.width > 0 && new_size.height > 0 {
                            config.width = new_size.width;
                            config.height = new_size.height;
                            surface.configure(&device, &config);
                            let sf = window.scale_factor();
                            let logical = new_size.to_logical::<f32>(sf);
                            app_state.main_window_size = [logical.width, logical.height];
                        }
                    }
                    WindowEvent::MouseWheel { delta, .. } if !egui_resp.consumed => {
                        let scroll = match delta {
                            MouseScrollDelta::LineDelta(_, y) => y * 0.55,
                            MouseScrollDelta::PixelDelta(pos) => pos.y as f32 * 0.012,
                        };
                        let (min_d, max_d) =
                            app_state.zoom_limits(gpu_viewport.width, gpu_viewport.height);
                        let zoom_step = scroll * (app_state.cam_dist * 0.12).max(0.35);
                        app_state.cam_dist = (app_state.cam_dist - zoom_step).clamp(min_d, max_d);
                    }
                    WindowEvent::Focused(false) => {
                        arrow_up_held = false;
                        arrow_down_held = false;
                        arrow_left_held = false;
                        arrow_right_held = false;
                    }
                    WindowEvent::KeyboardInput { event, .. } => {
                        let is_pressed = event.state == ElementState::Pressed;
                        if let PhysicalKey::Code(code) = event.physical_key {
                            // I tasti freccia controllano SEMPRE il movimento e la rotazione del personaggio/gruppo
                            // (anche se una finestra egui ha il focus!)
                            match code {
                                KeyCode::ArrowUp => {
                                    arrow_up_held = is_pressed;
                                }
                                KeyCode::ArrowDown => {
                                    if is_pressed && !arrow_down_held && !event.repeat {
                                        // Alla prima pressione di Freccia GIÙ: ruota subito di 180 gradi (PI radianti)
                                        // e poi avanza in quella nuova direzione finché resta premuto!
                                        app_state.rotate_target_heading(std::f32::consts::PI);
                                    }
                                    arrow_down_held = is_pressed;
                                }
                                KeyCode::ArrowLeft => {
                                    // Solo alla transizione di pressione: ruota SOLO il giocatore di turno di +45°
                                    if is_pressed && !arrow_left_held && !event.repeat {
                                        let len = app_state.characters.len();
                                        if len > 0 {
                                            let t_idx = app_state.current_turn_player_idx % len;
                                            let step = std::f32::consts::FRAC_PI_4;
                                            let snapped = (app_state.characters[t_idx].heading_yaw / step).round() * step + step;
                                            app_state.characters[t_idx].heading_yaw = snapped.rem_euclid(std::f32::consts::TAU);
                                        }
                                    }
                                    arrow_left_held = is_pressed;
                                }
                                KeyCode::ArrowRight => {
                                    // Solo alla transizione di pressione: ruota SOLO il giocatore di turno di -45°
                                    if is_pressed && !arrow_right_held && !event.repeat {
                                        let len = app_state.characters.len();
                                        if len > 0 {
                                            let t_idx = app_state.current_turn_player_idx % len;
                                            let step = std::f32::consts::FRAC_PI_4;
                                            let snapped = (app_state.characters[t_idx].heading_yaw / step).round() * step - step;
                                            app_state.characters[t_idx].heading_yaw = snapped.rem_euclid(std::f32::consts::TAU);
                                        }
                                    }
                                    arrow_right_held = is_pressed;
                                }
                                _ => {}
                            }

                            let is_goto_wall_edit_key = matches!(
                                code,
                                KeyCode::Digit0
                                    | KeyCode::Digit1
                                    | KeyCode::Digit2
                                    | KeyCode::Digit3
                                    | KeyCode::Digit4
                                    | KeyCode::Digit5
                                    | KeyCode::Digit6
                                    | KeyCode::Digit7
                                    | KeyCode::Digit8
                                    | KeyCode::Digit9
                                    | KeyCode::Numpad0
                                    | KeyCode::Numpad1
                                    | KeyCode::Numpad2
                                    | KeyCode::Numpad3
                                    | KeyCode::Numpad4
                                    | KeyCode::Numpad5
                                    | KeyCode::Numpad6
                                    | KeyCode::Numpad7
                                    | KeyCode::Numpad8
                                    | KeyCode::Numpad9
                                    | KeyCode::KeyI
                                    | KeyCode::KeyE
                                    | KeyCode::Minus
                                    | KeyCode::Equal
                                    | KeyCode::NumpadAdd
                                    | KeyCode::NumpadSubtract
                                    | KeyCode::Backspace
                                    | KeyCode::Delete
                                    | KeyCode::Enter
                                    | KeyCode::NumpadEnter
                            );
                            if is_pressed
                                && (!egui_ctx.wants_keyboard_input()
                                    || (goto_wall_has_focus && !is_goto_wall_edit_key))
                            {
                                match code {
                                    KeyCode::Escape => {
                                        if show_exit_confirm {
                                            show_exit_confirm = false;
                                        } else if show_help_window {
                                            show_help_window = false;
                                        } else {
                                            show_exit_confirm = true;
                                        }
                                    }
                                    // I tasti 1, 2, 3, 4 definiscono il tipo di movimento selezionato
                                    // ma NON lo fanno partire da soli (parte solo tenendo premuto Freccia SU o Freccia GIÙ;
                                    // con 1 = Idle il personaggio resta comunque fermo)
                                    KeyCode::Digit1 => {
                                        app_state.set_target_anim_mode(AnimMode::Idle);
                                    }
                                    KeyCode::Digit2 => {
                                        app_state.set_target_anim_mode(AnimMode::Walk);
                                    }
                                    KeyCode::Digit3 => {
                                        app_state.set_target_anim_mode(AnimMode::Run);
                                    }
                                    KeyCode::Digit4 => {
                                        app_state.set_target_anim_mode(AnimMode::Jump);
                                    }
                                    KeyCode::KeyE => {
                                        let next_expr = app_state
                                            .characters
                                            .first()
                                            .map(|c| c.expression.next())
                                            .unwrap_or(Expression::Calm);
                                        app_state.set_target_expression(next_expr);
                                    }
                                    KeyCode::KeyU => {
                                        if let Some(c) = app_state.characters.get_mut(0) {
                                            c.scale = (c.scale + 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyJ => {
                                        if let Some(c) = app_state.characters.get_mut(0) {
                                            c.scale = (c.scale - 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyI => {
                                        if let Some(c) = app_state.characters.get_mut(1) {
                                            c.scale = (c.scale + 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyK => {
                                        if let Some(c) = app_state.characters.get_mut(1) {
                                            c.scale = (c.scale - 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyO => {
                                        if let Some(c) = app_state.characters.get_mut(2) {
                                            c.scale = (c.scale + 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::KeyL => {
                                        if let Some(c) = app_state.characters.get_mut(2) {
                                            c.scale = (c.scale - 0.10).clamp(0.25, 3.5);
                                        }
                                    }
                                    KeyCode::Digit0 => {
                                        for c in &mut app_state.characters {
                                            c.scale = 1.0;
                                        }
                                    }
                                    KeyCode::KeyP => {
                                        let idx = app_state.current_turn_player_idx;
                                        if idx < app_state.characters.len()
                                            && pending_turn_switch.is_none()
                                        {
                                            app_state.characters[idx].auto_path.clear();
                                            app_state.characters[idx].target_wall_id = None;
                                            let len = app_state.characters.len();
                                            let mut next_idx = (idx + 1) % len;
                                            for step in 1..=len {
                                                let cand = (idx + step) % len;
                                                if app_state.characters[cand].visible
                                                    && app_state.characters[cand].kind != CharacterKind::Dog
                                                {
                                                    next_idx = cand;
                                                    break;
                                                }
                                            }
                                            if next_idx != idx {
                                                app_state.last_turn_event = Some(format!(
                                                    "🛑 Percorso interrotto (P) da Giocatore {}! Turno a Giocatore {} tra 3s...",
                                                    idx + 1,
                                                    next_idx + 1
                                                ));
                                                pending_turn_switch =
                                                    Some((next_idx, std::time::Instant::now()));
                                            }
                                        }
                                    }
                                    KeyCode::KeyH => {
                                        show_help_window = !show_help_window;
                                    }
                                    KeyCode::KeyC => {
                                        let shift_held = egui_ctx.input(|i| i.modifiers.shift);
                                        if shift_held {
                                            app_state.set_top_down_maze_view(
                                                gpu_viewport.width,
                                                gpu_viewport.height,
                                            );
                                        } else {
                                            app_state.cam_centered_on_maze = false;
                                            let heading = match app_state.active_target {
                                                ControlTarget::All => app_state
                                                    .characters
                                                    .first()
                                                    .map(|c| c.heading_yaw)
                                                    .unwrap_or(0.0),
                                                ControlTarget::Character(idx) => app_state
                                                    .characters
                                                    .get(idx)
                                                    .map(|c| c.heading_yaw)
                                                    .unwrap_or(0.0),
                                            };
                                            app_state.cam_yaw = heading + std::f32::consts::PI;
                                            app_state.cam_pitch = 0.28;
                                            app_state.cam_dist = 6.5;
                                            app_state.cam_pan_offset = [0.0, 0.85, 0.0];
                                        }
                                    }
                                    KeyCode::Space => {
                                        let idx = app_state.current_turn_player_idx;
                                        if idx < app_state.characters.len()
                                            && !app_state.characters[idx].auto_path.is_empty()
                                        {
                                            auto_path_paused = !auto_path_paused;
                                        } else {
                                            let ref_pos = app_state.reference_world_pos();
                                            if let Some(msg) = app_state.maze.try_interact_near(ref_pos) {
                                                special_painting_toast = Some((
                                                    msg.to_string(),
                                                    std::time::Instant::now(),
                                                ));
                                            }
                                        }
                                    }
                                    KeyCode::KeyF => {
                                        let ref_pos = app_state.reference_world_pos();
                                        if let Some(msg) = app_state.maze.try_interact_near(ref_pos) {
                                            special_painting_toast = Some((
                                                msg.to_string(),
                                                std::time::Instant::now(),
                                            ));
                                        }
                                    }
                                    KeyCode::KeyM => {
                                        if !app_state.cached_mouse_path_hint.is_empty() {
                                            app_state.cached_mouse_path_hint.clear();
                                        } else if app_state.maze.enabled {
                                            let len = app_state.characters.len();
                                            if len > 0 {
                                                let turn_idx = app_state.current_turn_player_idx % len;
                                                if app_state.characters[turn_idx].visible
                                                    && app_state.characters[turn_idx].kind != CharacterKind::Dog
                                                {
                                                    let ch_pos = app_state.characters[turn_idx].world_pos;
                                                    let trimmed = app_state.hint_wall_id.trim();
                                                    let waypoints: Option<Vec<(f64, f64)>> = if trimmed.is_empty()
                                                        || trimmed == "0"
                                                        || trimmed.eq_ignore_ascii_case("m")
                                                    {
                                                        if let Some(hover_pt) = app_state.hover_world_pos {
                                                            Some(app_state.maze.compute_path_to_point(ch_pos, hover_pt).0)
                                                        } else {
                                                            special_painting_toast = Some((
                                                                "⚠️ Posizione mouse non rilevata nel labirinto.".to_string(),
                                                                std::time::Instant::now(),
                                                            ));
                                                            None
                                                        }
                                                    } else {
                                                        let last_ch = trimmed.chars().last();
                                                        let (num_str, force_outer) = match last_ch {
                                                            Some('e') | Some('E') => (&trimmed[..trimmed.len() - 1], Some(true)),
                                                            Some('i') | Some('I') => (&trimmed[..trimmed.len() - 1], Some(false)),
                                                            _ => (trimmed, None),
                                                        };
                                                        if let Ok(wall_id) = num_str.trim().parse::<usize>() {
                                                            match force_outer {
                                                                Some(outer) => app_state
                                                                    .maze
                                                                    .wall_target_point(wall_id, outer)
                                                                    .map(|pt| app_state.maze.compute_path_to_point(ch_pos, pt).0),
                                                                None => {
                                                                    let pi = app_state.maze.wall_target_point(wall_id, false);
                                                                    let po = app_state.maze.wall_target_point(wall_id, true);
                                                                    match (pi, po) {
                                                                        (Some(a), Some(b)) => {
                                                                            let pa = app_state.maze.compute_path_to_point(ch_pos, a).0;
                                                                            let pb = app_state.maze.compute_path_to_point(ch_pos, b).0;
                                                                            let len_pts = |pts: &[(f64, f64)]| -> f64 {
                                                                                let mut tot = 0.0;
                                                                                let mut prev = ch_pos;
                                                                                for &p in pts {
                                                                                    tot += ((p.0 - prev.0).powi(2) + (p.1 - prev.1).powi(2)).sqrt();
                                                                                    prev = p;
                                                                                }
                                                                                tot
                                                                            };
                                                                            if len_pts(&pa) <= len_pts(&pb) { Some(pa) } else { Some(pb) }
                                                                        }
                                                                        (Some(a), None) | (None, Some(a)) => {
                                                                            Some(app_state.maze.compute_path_to_point(ch_pos, a).0)
                                                                        }
                                                                        (None, None) => None,
                                                                    }
                                                                }
                                                            }
                                                        } else {
                                                            None
                                                        }
                                                    };
                                                    if let Some(wps) = waypoints {
                                                        let mut full = Vec::with_capacity(wps.len() + 1);
                                                        full.push(ch_pos);
                                                        full.extend(wps);
                                                        app_state.cached_mouse_path_hint = full;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    KeyCode::KeyX => {
                                        if !app_state.is_dog_active() {
                                            let (ref_pos, ref_yaw) = app_state.active_turn_pos_yaw();
                                            if let Err(wall_id) = app_state.maze.demolish_nearest_wall(ref_pos, ref_yaw) {
                                                special_painting_toast = Some((
                                                    format!(
                                                        "🖼️ Muro #{} protetto!\nContiene un quadro e non può essere demolito.",
                                                        wall_id
                                                    ),
                                                    std::time::Instant::now(),
                                                ));
                                            }
                                        }
                                    }
                                    KeyCode::KeyB => {
                                        if !app_state.is_dog_active() {
                                            let ref_pos = app_state.reference_world_pos();
                                            let yaw = match app_state.active_target {
                                                ControlTarget::All => app_state
                                                    .characters
                                                    .first()
                                                    .map(|c| c.heading_yaw)
                                                    .unwrap_or(0.0),
                                                ControlTarget::Character(idx) => app_state
                                                    .characters
                                                    .get(idx)
                                                    .map(|c| c.heading_yaw)
                                                    .unwrap_or(0.0),
                                            };
                                            app_state.maze.build_standard_wall_ahead(ref_pos, yaw);
                                        }
                                    }
                                    KeyCode::KeyA => {
                                        app_state.cam_yaw -= 0.10;
                                    }
                                    KeyCode::KeyD => {
                                        app_state.cam_yaw += 0.10;
                                    }
                                    KeyCode::KeyW => {
                                        let (min_d, max_d) = app_state
                                            .zoom_limits(gpu_viewport.width, gpu_viewport.height);
                                        let step = (app_state.cam_dist * 0.08).max(0.30);
                                        app_state.cam_dist =
                                            (app_state.cam_dist - step).clamp(min_d, max_d);
                                    }
                                    KeyCode::KeyS => {
                                        let (min_d, max_d) = app_state
                                            .zoom_limits(gpu_viewport.width, gpu_viewport.height);
                                        let step = (app_state.cam_dist * 0.08).max(0.30);
                                        app_state.cam_dist =
                                            (app_state.cam_dist + step).clamp(min_d, max_d);
                                    }
                                    KeyCode::KeyQ => {
                                        app_state.rotate_target_heading(-0.10);
                                    }
                                    KeyCode::KeyZ => {
                                        app_state.rotate_target_heading(0.10);
                                    }
                                    KeyCode::KeyN => {
                                        app_state.origin_pos = app_state
                                            .hover_world_pos
                                            .unwrap_or_else(|| app_state.reference_world_pos());
                                        app_state.origin_is_set = true;
                                    }
                                    KeyCode::KeyR => {
                                        app_state.cam_centered_on_maze = false;
                                        app_state.cam_yaw = 0.28;
                                        app_state.cam_pitch = 0.34;
                                        app_state.cam_dist = 14.0;
                                        app_state.cam_pan_offset = [0.0, 0.52, 0.0];
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    WindowEvent::RedrawRequested => {
                        let prep_start = Instant::now();

                        let raw_dt = (prep_start - last_frame).as_secs_f64();
                        if raw_dt > 0.0001 {
                            let interval_ms = raw_dt * 1000.0;
                            if frame_intervals_ms.len() == ROLLING_WINDOW {
                                frame_intervals_ms.pop_front();
                            }
                            frame_intervals_ms.push_back(interval_ms);
                            let avg_interval = frame_intervals_ms.iter().sum::<f64>()
                                / frame_intervals_ms.len() as f64;
                            if avg_interval > 0.1 {
                                fps_measured = 1000.0 / avg_interval;
                            }
                        }

                        let dt = (raw_dt as f32).min(0.1);
                        last_frame = prep_start;

                        // Il movimento parte/continua SOLO mentre si tiene premuto Freccia SU o Freccia GIÙ
                        // (Freccia SINISTRA e Freccia DESTRA ruotano a scatti di 45° alla transizione di pressione)
                        app_state.paused = false;
                        let move_key_active = arrow_up_held || arrow_down_held;
                        anim_time += dt;

                        // 2. Avanzamento dei personaggi sul terreno + Controllo collisioni con i Muri (Punto 3)
                        //    Aggiorniamo anche la raccolta chiavi e l'animazione delle porte scorrevoli
                        let char_positions: Vec<(f64, f64)> = app_state
                            .characters
                            .iter()
                            .filter(|c| c.visible)
                            .map(|c| c.world_pos)
                            .collect();
                        app_state.maze.update_doors_and_keys(dt, &char_positions);
                        //    Usiamo un ingombro fisso da fermo (indipendente dallo scale) + scorrimento lungo i muri (wall-sliding)
                        if move_key_active {
                            app_state.click_move_marker = None;
                            for idx in 0..app_state.characters.len() {
                                let should_move = match app_state.active_target {
                                    ControlTarget::All => true,
                                    ControlTarget::Character(active_idx) => {
                                        app_state.move_all_together || idx == active_idx
                                    }
                                };
                                let visible = app_state.characters[idx].visible;
                                if !should_move || !visible {
                                    app_state.characters[idx].blocked_by_obstacle = false;
                                    continue;
                                }
                                app_state.characters[idx].auto_path.clear();

                                let kind_mult = match app_state.characters[idx].kind {
                                    CharacterKind::Male => 1.0,
                                    CharacterKind::Female => 1.1,
                                    CharacterKind::Dog => 1.2,
                                };
                                let speed_mps =
                                    app_state.characters[idx].anim_mode.ground_speed_mps() as f64
                                        * (app_state.speed_multiplier as f64)
                                        * kind_mult;
                                let step_dist = speed_mps * (dt as f64);
                                let yaw = app_state.characters[idx].heading_yaw as f64;
                                let cur_pos = app_state.characters[idx].world_pos;

                                let dx = yaw.sin() * step_dist;
                                let dz = yaw.cos() * step_dist;
                                let (mut new_pos, mut blocked) =
                                    app_state.maze.resolve_movement(cur_pos, dx, dz, yaw);
                                if blocked {
                                    // Se perpendicolare a un muro, prova a girarsi leggermente (±35°) per scorrere oltre
                                    let angle_35 = 35.0_f64.to_radians();
                                    for sign in [1.0_f64, -1.0_f64] {
                                        let alt_yaw = yaw + sign * angle_35;
                                        let (alt_pos, alt_blocked) = app_state.maze.resolve_movement(
                                            cur_pos,
                                            alt_yaw.sin() * step_dist,
                                            alt_yaw.cos() * step_dist,
                                            alt_yaw,
                                        );
                                        if !alt_blocked {
                                            new_pos = alt_pos;
                                            blocked = false;
                                            app_state.characters[idx].heading_yaw =
                                                (alt_yaw as f32).rem_euclid(std::f32::consts::TAU);
                                            break;
                                        }
                                    }
                                }

                                app_state.characters[idx].blocked_by_obstacle = blocked;
                                if blocked {
                                    app_state.characters[idx].heading_yaw =
                                        (app_state.characters[idx].heading_yaw + std::f32::consts::FRAC_PI_4)
                                            .rem_euclid(std::f32::consts::TAU);
                                }

                                if !blocked && (new_pos.0 != cur_pos.0 || new_pos.1 != cur_pos.1) {
                                    app_state.characters[idx].world_pos = new_pos;
                                    // Aggiorna il Filo di Arianna individuale (srotola o riavvolge se torna sui suoi passi!)
                                    app_state.characters[idx].update_ariadne_trail();

                                    // Gestione Sassolini Segnalatori:
                                    // - Se "Raccogli dal sentiero" è attivo, raccoglie i sassolini entro `PEBBLE_PICKUP_RADIUS_M`
                                    // - Se "Lascia cadere sul sentiero" è attivo, deposita un sassolino se non ce n'è già uno vicino
                                    let collect = app_state.characters[idx].collect_pebbles;
                                    let drop = app_state.characters[idx].drop_pebbles;
                                    let kind = app_state.characters[idx].kind;

                                    if collect {
                                        let r2 = PEBBLE_PICKUP_RADIUS_M * PEBBLE_PICKUP_RADIUS_M;
                                        app_state.pebbles.retain(|p| {
                                            let pdx = p.pos.0 - new_pos.0;
                                            let pdz = p.pos.1 - new_pos.1;
                                            (pdx * pdx + pdz * pdz) > r2
                                        });
                                    } else if drop {
                                        let min_d2 =
                                            PEBBLE_MIN_SPACING_M * PEBBLE_MIN_SPACING_M;
                                        let any_close = app_state.pebbles.iter().any(|p| {
                                            let pdx = p.pos.0 - new_pos.0;
                                            let pdz = p.pos.1 - new_pos.1;
                                            (pdx * pdx + pdz * pdz) < min_d2
                                        });
                                        if !any_close {
                                            app_state.pebbles.push(PathPebble {
                                                pos: new_pos,
                                                owner_kind: kind,
                                            });
                                        }
                                    }
                                }
                            }
                        } else {
                            // Cammino automatico verso il punto cliccato col mouse (click-to-move)
                            let mut any_auto_walking = false;
                            for idx in 0..app_state.characters.len() {
                                if !app_state.characters[idx].visible {
                                    app_state.characters[idx].auto_path.clear();
                                    app_state.characters[idx].blocked_by_obstacle = false;
                                    continue;
                                }
                                if let Some(&target_wp) = app_state.characters[idx].auto_path.front() {
                                    let cur_pos = app_state.characters[idx].world_pos;
                                    let wx = target_wp.0 - cur_pos.0;
                                    let wz = target_wp.1 - cur_pos.1;
                                    let dist = (wx * wx + wz * wz).sqrt();

                                    if dist < 0.12 {
                                        app_state.characters[idx].auto_path.pop_front();
                                        if !app_state.characters[idx].auto_path.is_empty() {
                                            any_auto_walking = true;
                                        } else {
                                            if let Some(wall_id) = app_state.characters[idx].target_wall_id.take() {
                                                if !app_state.maze.visited_walls.contains(&wall_id) {
                                                    app_state.maze.visited_walls.push(wall_id);
                                                }
                                                let in_room = app_state.maze.is_in_room(
                                                    app_state.characters[idx].world_pos,
                                                );
                                                let cur_player_coins: i64 = app_state
                                                    .maze
                                                    .paintings
                                                    .iter()
                                                    .filter(|pt| pt.revealed && pt.owner_player_idx == Some(idx))
                                                    .map(|pt| {
                                                        if pt.kind == crate::maze::PaintingKind::Vortex {
                                                            -(pt.value as i64)
                                                        } else {
                                                            pt.value as i64
                                                        }
                                                    })
                                                    .sum();
                                                let steps_before = app_state.characters[idx].steps_available;
                                                let mut report_painting_type = "-".to_string();
                                                let mut report_painting_value = "-".to_string();
                                                let mut report_gamble = "N/A".to_string();
                                                let mut report_bonus = "-".to_string();
                                                if let Some(p) = app_state
                                                    .maze
                                                    .paintings
                                                    .iter_mut()
                                                    .find(|p| p.wall_id == wall_id)
                                                {
                                                    if !p.revealed {
                                                        let bet = app_state.characters[idx].target_wall_bet.take();
                                                        let bet_won = (bet == Some('+')
                                                            && p.kind == crate::maze::PaintingKind::Treasure)
                                                            || (bet == Some('-')
                                                                && p.kind == crate::maze::PaintingKind::Vortex);
                                                        report_painting_type = match p.kind {
                                                            crate::maze::PaintingKind::Normal => "Normale".to_string(),
                                                            crate::maze::PaintingKind::Treasure => "Speciale (Tesoro)".to_string(),
                                                            crate::maze::PaintingKind::Vortex => "Speciale (Vortice)".to_string(),
                                                        };
                                                        report_gamble = match bet {
                                                            Some(c) => format!("{} ({})", c, if bet_won { "Vinto" } else { "Perso" }),
                                                            None => "N/A".to_string(),
                                                        };
                                                        p.revealed = true;
                                                        p.owner_player_idx = Some(idx);
                                                        let is_special = p.kind != crate::maze::PaintingKind::Normal;
                                                        match p.kind {
                                                            crate::maze::PaintingKind::Vortex => {
                                                                if bet_won {
                                                                    p.kind = crate::maze::PaintingKind::Treasure;
                                                                    p.value = 3000;
                                                                    app_state.characters[idx].steps_available += 3000;
                                                                } else {
                                                                    p.value = (cur_player_coins.max(0) as u32) / 2;
                                                                    app_state.characters[idx].steps_available =
                                                                        app_state.min_steps_budget.max(1);
                                                                }
                                                            }
                                                            crate::maze::PaintingKind::Treasure => {
                                                                if bet_won {
                                                                    p.value += 3000;
                                                                    app_state.characters[idx].steps_available += 4000;
                                                                } else {
                                                                    app_state.characters[idx].steps_available += 1000;
                                                                }
                                                                for j in 0..app_state.characters.len() {
                                                                    if j != idx
                                                                        && app_state.characters[j].visible
                                                                        && app_state.characters[j].kind != CharacterKind::Dog
                                                                    {
                                                                        app_state.characters[j].steps_available =
                                                                            app_state.characters[j].steps_available.saturating_sub(200);
                                                                    }
                                                                }
                                                            }
                                                            crate::maze::PaintingKind::Normal => {
                                                                app_state.characters[idx].steps_available += 200;
                                                            }
                                                        }
                                                        if is_special {
                                                            let msg = if bet_won {
                                                                format!(
                                                                    "🎯 SCOMMESSA VINTA!\nGiocatore {}: +3000 monete e +3000 passi bonus!",
                                                                    idx + 1
                                                                )
                                                            } else if p.kind == crate::maze::PaintingKind::Vortex {
                                                                format!(
                                                                    "🌪️ VORTICE SUCCHIA SOLDI!\nGiocatore {}: -{} monete (metà!), passi resettati a {}!",
                                                                    idx + 1,
                                                                    p.value,
                                                                    app_state.characters[idx].steps_available
                                                                )
                                                            } else {
                                                                format!(
                                                                    "💎 QUADRO DI VALORE!\nGiocatore {}: +{} monete, +1000 passi | Altri: -200 passi!",
                                                                    idx + 1,
                                                                    p.value
                                                                )
                                                            };
                                                            special_painting_toast = Some((msg, std::time::Instant::now()));
                                                        }
                                                        if in_room {
                                                            p.value += 500;
                                                            app_state.characters[idx].steps_available += 100;
                                                            for j in 0..app_state.characters.len() {
                                                                if j != idx
                                                                    && app_state.characters[j].visible
                                                                    && app_state.characters[j].kind != CharacterKind::Dog
                                                                {
                                                                    app_state.characters[j].steps_available += 10;
                                                                }
                                                            }
                                                            app_state.last_turn_event = Some(format!(
                                                                "Giocatore {} ha scoperto il quadro #{} in una STANZA ({} monete, +300 passi, +10 passi agli altri)!",
                                                                idx + 1,
                                                                p.id,
                                                                p.value
                                                            ));
                                                        } else {
                                                            app_state.last_turn_event = Some(format!(
                                                                "Giocatore {} ha scoperto il quadro #{} ({} monete, +200 passi)!",
                                                                idx + 1,
                                                                p.id,
                                                                p.value
                                                            ));
                                                        }
                                                        report_painting_value = p.value.to_string();
                                                    } else {
                                                        let owner_num = p.owner_player_idx.map(|o| o + 1).unwrap_or(0);
                                                        app_state.last_turn_event = Some(format!(
                                                            "Muro #{}: il quadro #{} appartiene già al Giocatore {}.",
                                                            wall_id, p.id, owner_num
                                                        ));
                                                    }
                                                } else {
                                                    app_state.characters[idx].steps_available =
                                                        app_state.characters[idx]
                                                            .steps_available
                                                            .saturating_sub(10);
                                                    app_state.last_turn_event = Some(format!(
                                                        "Muro #{}: nessun quadro nascosto (-10 passi).",
                                                        wall_id
                                                    ));
                                                    report_bonus = "-10 passi".to_string();
                                                }
                                                let steps_after = app_state.characters[idx].steps_available;
                                                let delta = steps_after as i64 - steps_before as i64;
                                                if report_bonus == "-" && delta != 0 {
                                                    report_bonus = if delta > 0 {
                                                        format!("+{} passi", delta)
                                                    } else {
                                                        format!("{} passi", delta)
                                                    };
                                                }
                                                let duration_secs = last_move_instant.elapsed().as_secs_f32();
                                                last_move_instant = std::time::Instant::now();
                                                let total_value: i64 = app_state
                                                    .maze
                                                    .paintings
                                                    .iter()
                                                    .filter(|pt| pt.revealed && pt.owner_player_idx == Some(idx))
                                                    .map(|pt| pt.value as i64)
                                                    .sum();
                                                let ts_now = format_timestamp_now();
                                                if !app_state.move_history.is_empty() {
                                                    app_state.move_history.push(MoveReportEntry {
                                                        timestamp: String::new(),
                                                        is_active_mover: false,
                                                        player: String::new(),
                                                        total_steps_coins: 0,
                                                        delta: 0,
                                                        total_value: 0,
                                                        path_steps: 0,
                                                        duration_secs: 0.0,
                                                        wall_visited: String::new(),
                                                        painting_type: String::new(),
                                                        painting_value: String::new(),
                                                        gamble_outcome: String::new(),
                                                        bonus_penalty: String::new(),
                                                        notes: String::new(),
                                                        is_separator: true,
                                                    });
                                                }
                                                for j in (0..app_state.characters.len()).rev() {
                                                    if !app_state.characters[j].visible
                                                        || app_state.characters[j].kind == CharacterKind::Dog
                                                    {
                                                        continue;
                                                    }
                                                    let nick = app_state.characters[j].nickname.trim();
                                                    let p_label = if nick.is_empty() {
                                                        format!("{}", j + 1)
                                                    } else {
                                                        format!("{}: {}", j + 1, nick)
                                                    };
                                                    if j == idx {
                                                        app_state.move_history.push(MoveReportEntry {
                                                            timestamp: ts_now.clone(),
                                                            is_active_mover: true,
                                                            player: p_label,
                                                            total_steps_coins: steps_after,
                                                            delta,
                                                            total_value,
                                                            path_steps: app_state.characters[idx].steps_taken,
                                                            duration_secs,
                                                            wall_visited: format!("{}", wall_id),
                                                            painting_type: report_painting_type.clone(),
                                                            painting_value: report_painting_value.clone(),
                                                            gamble_outcome: report_gamble.clone(),
                                                            bonus_penalty: report_bonus.clone(),
                                                            notes: app_state.last_turn_event.clone().unwrap_or_default(),
                                                            is_separator: false,
                                                        });
                                                    } else {
                                                        let other_value: i64 = app_state
                                                            .maze
                                                            .paintings
                                                            .iter()
                                                            .filter(|pt| pt.revealed && pt.owner_player_idx == Some(j))
                                                            .map(|pt| pt.value as i64)
                                                            .sum();
                                                        app_state.move_history.push(MoveReportEntry {
                                                            timestamp: ts_now.clone(),
                                                            is_active_mover: false,
                                                            player: p_label,
                                                            total_steps_coins: app_state.characters[j].steps_available,
                                                            delta: 0,
                                                            total_value: other_value,
                                                            path_steps: app_state.characters[j].steps_taken,
                                                            duration_secs: 0.0,
                                                            wall_visited: "-".to_string(),
                                                            painting_type: "-".to_string(),
                                                            painting_value: "-".to_string(),
                                                            gamble_outcome: "N/A".to_string(),
                                                            bonus_penalty: "-".to_string(),
                                                            notes: "Aggiornamento quote turno".to_string(),
                                                            is_separator: false,
                                                        });
                                                    }
                                                }
                                                write_live_markdown_report(&app_state);
                                                // Passa il turno al giocatore umano successivo visibile dopo 2 secondi
                                                let len = app_state.characters.len();
                                                if len > 0 {
                                                    for step in 1..=len {
                                                        let next_idx = (idx + step) % len;
                                                        if app_state.characters[next_idx].visible
                                                            && app_state.characters[next_idx].kind != CharacterKind::Dog
                                                        {
                                                            app_state.pending_turn_switch = Some((next_idx, 2.0));
                                                            break;
                                                        }
                                                    }
                                                }
                                            }
                                            if let Some(paint_yaw) = app_state
                                                .maze
                                                .nearby_painting_wall_yaw(app_state.characters[idx].world_pos)
                                            {
                                                app_state.characters[idx].heading_yaw = paint_yaw;
                                            }
                                        }
                                        app_state.characters[idx].blocked_by_obstacle = false;
                                        continue;
                                    }

                                    any_auto_walking = true;
                                    let yaw = wx.atan2(wz);
                                    app_state.characters[idx].heading_yaw = yaw as f32;

                                    let kind_mult = match app_state.characters[idx].kind {
                                        CharacterKind::Male => 1.0,
                                        CharacterKind::Female => 1.1,
                                        CharacterKind::Dog => 1.2,
                                    };
                                    let speed_mps =
                                        app_state.characters[idx].anim_mode.ground_speed_mps()
                                            as f64
                                            * (app_state.speed_multiplier as f64)
                                            * kind_mult;
                                    let step_dist = (speed_mps * (dt as f64)).min(dist);
                                    let dx = (wx / dist) * step_dist;
                                    let dz = (wz / dist) * step_dist;

                                    let (mut new_pos, mut blocked) =
                                        app_state.maze.resolve_movement(cur_pos, dx, dz, yaw);
                                    // Se un altro personaggio in movimento è davanti e più vicino alla meta, scarta di lato per evitare stalli
                                    let my_dist_sq = (cur_pos.0 - target_wp.0).powi(2)
                                        + (cur_pos.1 - target_wp.1).powi(2);
                                    let yielding_to_other = app_state
                                        .characters
                                        .iter()
                                        .enumerate()
                                        .any(|(j, other)| {
                                            j != idx
                                                && other.visible
                                                && !other.auto_path.is_empty()
                                                && ((other.world_pos.0 - new_pos.0).powi(2)
                                                    + (other.world_pos.1 - new_pos.1).powi(2))
                                                    < 1.05_f64 * 1.05_f64
                                                && ((other.world_pos.0 - target_wp.0).powi(2)
                                                    + (other.world_pos.1 - target_wp.1).powi(2))
                                                    < my_dist_sq
                                        });
                                    if yielding_to_other {
                                        let (side_pos, side_blocked) = app_state
                                            .maze
                                            .resolve_movement(cur_pos, -dz * 0.65, dx * 0.65, yaw);
                                        if !side_blocked {
                                            new_pos = side_pos;
                                            blocked = false;
                                        }
                                    }
                                    let near_final_goal = app_state.characters[idx].auto_path.len() == 1 && dist < 1.5;
                                    let too_close_to_stationary = (app_state.characters[idx].kind != CharacterKind::Dog || near_final_goal)
                                        && app_state
                                        .characters
                                        .iter()
                                        .enumerate()
                                        .any(|(j, other)| {
                                            j != idx
                                                && other.visible
                                                && other.kind != CharacterKind::Dog
                                                && (other.auto_path.is_empty() || near_final_goal)
                                                && ((other.world_pos.0 - new_pos.0).powi(2)
                                                    + (other.world_pos.1 - new_pos.1).powi(2))
                                                    < 1.05_f64 * 1.05_f64
                                        });
                                    let moved_dist = ((new_pos.0 - cur_pos.0).powi(2)
                                        + (new_pos.1 - cur_pos.1).powi(2))
                                    .sqrt();
                                    if let Some(next_idx) = app_state.record_player_step(idx, moved_dist) {
                                        if pending_turn_switch.is_none() {
                                            pending_turn_switch = Some((next_idx, std::time::Instant::now()));
                                        }
                                    }

                                    if too_close_to_stationary && !near_final_goal {
                                        // Aggira lateralmente il personaggio fermo invece di fermarsi
                                        let perp_x = -dz / dist;
                                        let perp_z = dx / dist;
                                        let mut steered = None;
                                        let steer_step = (moved_dist * 3.5).max(0.35);
                                        for sign in [1.0_f64, -1.0_f64] {
                                            let s_dx = (dx / dist * 0.4 + perp_x * sign * 1.25) * steer_step;
                                            let s_dz = (dz / dist * 0.4 + perp_z * sign * 1.25) * steer_step;
                                            let (s_pos, s_blocked) = app_state.maze.resolve_movement(
                                                cur_pos,
                                                s_dx,
                                                s_dz,
                                                yaw,
                                            );
                                            let still_close = app_state.characters.iter().enumerate().any(|(j, other)| {
                                                j != idx
                                                    && other.visible
                                                    && other.kind != CharacterKind::Dog
                                                    && ((other.world_pos.0 - s_pos.0).powi(2)
                                                        + (other.world_pos.1 - s_pos.1).powi(2))
                                                        < 1.05_f64 * 1.05_f64
                                            });
                                            if !s_blocked && !still_close {
                                                steered = Some(s_pos);
                                                break;
                                            }
                                        }
                                        if let Some(s_pos) = steered {
                                            app_state.characters[idx].world_pos = s_pos;
                                            app_state.characters[idx].blocked_by_obstacle = false;
                                        } else {
                                            app_state.characters[idx].world_pos = new_pos;
                                            app_state.characters[idx].blocked_by_obstacle = false;
                                        }
                                    } else if too_close_to_stationary || (blocked && moved_dist < 0.002) {
                                        // Si ferma prima di sovrapporsi a un personaggio già fermo o se bloccato
                                        app_state.characters[idx].auto_path.clear();
                                        app_state.characters[idx].blocked_by_obstacle = blocked && !too_close_to_stationary;
                                        if blocked && !too_close_to_stationary {
                                            app_state.characters[idx].auto_path.clear();
                                            app_state.characters[idx].target_wall_id = None;
                                            app_state.characters[idx].heading_yaw =
                                                (app_state.characters[idx].heading_yaw + std::f32::consts::FRAC_PI_2)
                                                    .rem_euclid(std::f32::consts::TAU);
                                            if app_state.characters[idx].kind == CharacterKind::Dog {
                                                let turn_idx = app_state
                                                    .current_turn_player_idx
                                                    .min(app_state.characters.len().saturating_sub(1));
                                                if app_state.characters.get(turn_idx).map_or(false, |c| {
                                                    c.visible && c.kind != CharacterKind::Dog
                                                }) {
                                                    let goal = app_state.characters[turn_idx].world_pos;
                                                    let (d_path, _) = app_state
                                                        .maze
                                                        .compute_path_to_point(app_state.characters[idx].world_pos, goal);
                                                    app_state.characters[idx].auto_path = d_path.into();
                                                }
                                            }
                                        }
                                        if let Some(paint_yaw) = app_state
                                            .maze
                                            .nearby_painting_wall_yaw(app_state.characters[idx].world_pos)
                                        {
                                            app_state.characters[idx].heading_yaw = paint_yaw;
                                        }
                                    } else {
                                        app_state.characters[idx].blocked_by_obstacle = false;
                                        app_state.characters[idx].world_pos = new_pos;
                                        app_state.characters[idx].update_ariadne_trail();

                                        let collect = app_state.characters[idx].collect_pebbles;
                                        let drop = app_state.characters[idx].drop_pebbles;
                                        let kind = app_state.characters[idx].kind;

                                        if collect {
                                            let r2 = PEBBLE_PICKUP_RADIUS_M * PEBBLE_PICKUP_RADIUS_M;
                                            app_state.pebbles.retain(|p| {
                                                let pdx = p.pos.0 - new_pos.0;
                                                let pdz = p.pos.1 - new_pos.1;
                                                (pdx * pdx + pdz * pdz) > r2
                                            });
                                        } else if drop {
                                            let min_d2 =
                                                PEBBLE_MIN_SPACING_M * PEBBLE_MIN_SPACING_M;
                                            let any_close = app_state.pebbles.iter().any(|p| {
                                                let pdx = p.pos.0 - new_pos.0;
                                                let pdz = p.pos.1 - new_pos.1;
                                                (pdx * pdx + pdz * pdz) < min_d2
                                            });
                                            if !any_close {
                                                app_state.pebbles.push(PathPebble {
                                                    pos: new_pos,
                                                    owner_kind: kind,
                                                });
                                            }
                                        }
                                    }
                                } else {
                                    let yaw = app_state.characters[idx].heading_yaw as f64;
                                    let cur_pos = app_state.characters[idx].world_pos;
                                    let (_, blocked) =
                                        app_state.maze.resolve_movement(cur_pos, 0.0, 0.0, yaw);
                                    app_state.characters[idx].blocked_by_obstacle = blocked;
                                if blocked {
                                    app_state.characters[idx].heading_yaw =
                                        (app_state.characters[idx].heading_yaw + std::f32::consts::FRAC_PI_4)
                                            .rem_euclid(std::f32::consts::TAU);
                                }
                                }
                            }
                            if !any_auto_walking {
                                app_state.click_move_marker = None;
                            }
                        }

                        // Se il Cane è vicino a Uomo/Donna (o sovrapposto), cerca una direzione libera dai muri finché esce dagli ingombri
                        if let Some(dog_idx) = app_state
                            .characters
                            .iter()
                            .position(|c| c.visible && c.kind == CharacterKind::Dog)
                        {
                            let dog_pos = app_state.characters[dog_idx].world_pos;
                            let near_human = app_state.characters.iter().find(|c| {
                                c.visible
                                    && c.kind != CharacterKind::Dog
                                    && (((c.world_pos.0 - dog_pos.0).powi(2)
                                        + (c.world_pos.1 - dog_pos.1).powi(2))
                                        < 0.95_f64 * 0.95_f64
                                        || ((!c.auto_path.is_empty() || move_key_active)
                                            && ((c.world_pos.0 - dog_pos.0).powi(2)
                                                + (c.world_pos.1 - dog_pos.1).powi(2))
                                                < 1.25_f64 * 1.25_f64))
                            });
                            if let Some(human) = near_human {
                                let hy = human.heading_yaw as f64;
                                let base_angle = (-hy.sin()).atan2(-hy.cos());
                                let step = 1.8 * (dt as f64);
                                let mut best_pos = None;
                                let mut best_clearance = -1.0_f64;
                                for k in 0..8 {
                                    let ang = base_angle + (k as f64) * std::f64::consts::FRAC_PI_4;
                                    let (sx, sz) = ang.sin_cos();
                                    let (cand, blocked) = app_state.maze.resolve_movement(
                                        dog_pos,
                                        sx * step,
                                        sz * step,
                                        ang,
                                    );
                                    if !blocked {
                                        let min_d2 = app_state
                                            .characters
                                            .iter()
                                            .filter(|c| c.visible && c.kind != CharacterKind::Dog)
                                            .map(|c| {
                                                (c.world_pos.0 - cand.0).powi(2)
                                                    + (c.world_pos.1 - cand.1).powi(2)
                                            })
                                            .fold(f64::MAX, f64::min);
                                        if min_d2 > best_clearance {
                                            best_clearance = min_d2;
                                            best_pos = Some((cand, ang as f32));
                                        }
                                    }
                                }
                                if let Some((new_pos, new_yaw)) = best_pos {
                                    app_state.characters[dog_idx].world_pos = new_pos;
                                    app_state.characters[dog_idx].heading_yaw = new_yaw;
                                }
                            }
                        }

                        // Controllo ogni 500ms della condizione di sovrapposizione:
                        // se esiste, sceglie un personaggio alla volta e lo muove fuori dalla sovrapposizione/ostacolo
                        overlap_check_timer += dt;
                        if overlap_check_timer >= 0.5 {
                            overlap_check_timer = 0.0;
                            if overlap_escape_target.is_none() {
                                let n_chars = app_state.characters.len();
                                let min_sep = 0.95_f64;
                                'find_overlap: for i in 0..n_chars {
                                    if !app_state.characters[i].visible {
                                        continue;
                                    }
                                    for j in (i + 1)..n_chars {
                                        if !app_state.characters[j].visible {
                                            continue;
                                        }
                                        let p_i = app_state.characters[i].world_pos;
                                        let p_j = app_state.characters[j].world_pos;
                                        let dx = p_j.0 - p_i.0;
                                        let dz = p_j.1 - p_i.1;
                                        let dist = (dx * dx + dz * dz).sqrt();
                                        if dist < min_sep {
                                            let (nx, nz) = if dist < 1e-6 {
                                                (1.0, 0.0)
                                            } else {
                                                (dx / dist, dz / dist)
                                            };
                                            overlap_escape_target = Some((j, (nx, nz)));
                                            break 'find_overlap;
                                        }
                                    }
                                }
                            }
                        }

                        if let Some((esc_idx, (nx, nz))) = overlap_escape_target {
                            if esc_idx < app_state.characters.len() && app_state.characters[esc_idx].visible {
                                let cur_pos = app_state.characters[esc_idx].world_pos;
                                let step = 1.2 * (dt as f64);
                                let yaw = nx.atan2(nz);
                                let (new_pos, blocked) = app_state.maze.resolve_movement(
                                    cur_pos,
                                    nx * step,
                                    nz * step,
                                    yaw,
                                );
                                if blocked {
                                    // Se bloccato da un muro, ruota la direzione di fuga di 45°
                                    let (s45, c45) = std::f64::consts::FRAC_PI_4.sin_cos();
                                    overlap_escape_target = Some((
                                        esc_idx,
                                        (nx * c45 - nz * s45, nx * s45 + nz * c45),
                                    ));
                                } else {
                                    app_state.characters[esc_idx].world_pos = new_pos;
                                    app_state.characters[esc_idx].heading_yaw = yaw as f32;
                                }
                                // Verifica se è uscito dalla sovrapposizione
                                let still_overlapping = app_state.characters.iter().enumerate().any(|(k, other)| {
                                    k != esc_idx
                                        && other.visible
                                        && ((other.world_pos.0 - app_state.characters[esc_idx].world_pos.0).powi(2)
                                            + (other.world_pos.1 - app_state.characters[esc_idx].world_pos.1).powi(2))
                                            < 0.95_f64 * 0.95_f64
                                });
                                if !still_overlapping {
                                    overlap_escape_target = None;
                                }
                            } else {
                                overlap_escape_target = None;
                            }
                        }

                        // Separazione tra personaggi visibili per evitare sovrapposizioni
                        let n_chars = app_state.characters.len();
                        let min_sep = 0.95_f64;
                        for i in 0..n_chars {
                            if !app_state.characters[i].visible {
                                continue;
                            }
                            for j in (i + 1)..n_chars {
                                if !app_state.characters[j].visible {
                                    continue;
                                }
                                let p_i = app_state.characters[i].world_pos;
                                let p_j = app_state.characters[j].world_pos;
                                let dx = p_j.0 - p_i.0;
                                let dz = p_j.1 - p_i.1;
                                let dist = (dx * dx + dz * dz).sqrt();
                                if dist < min_sep {
                                    let (nx, nz) = if dist < 1e-6 {
                                        (1.0, 0.0)
                                    } else {
                                        (dx / dist, dz / dist)
                                    };
                                    let push = (min_sep - dist) * 0.5;
                                    let yaw_i = app_state.characters[i].heading_yaw as f64;
                                    let yaw_j = app_state.characters[j].heading_yaw as f64;
                                    let (new_i, _) = app_state.maze.resolve_movement(
                                        p_i,
                                        -nx * push,
                                        -nz * push,
                                        yaw_i,
                                    );
                                    let (new_j, _) = app_state.maze.resolve_movement(
                                        p_j,
                                        nx * push,
                                        nz * push,
                                        yaw_j,
                                    );
                                    app_state.characters[i].world_pos = new_i;
                                    app_state.characters[j].world_pos = new_j;
                                }
                            }
                        }
                        for ch in &mut app_state.characters {
                            if ch.visible {
                                ch.world_pos = app_state.maze.clamp_pos_inside(ch.world_pos, 0.55);
                            }
                        }
                        if let Some((next_idx, ref mut rem)) = app_state.pending_turn_switch {
                            *rem -= dt;
                            if *rem <= 0.0 {
                                app_state.current_turn_player_idx = next_idx;
                                app_state.focus_goto_wall = true;
                                app_state.cam_centered_on_maze = false;
                                app_state.cam_pan_offset = [0.0, 0.0, 0.0];
                                app_state.pending_turn_switch = None;
                                // Il cane si muove verso il nuovo giocatore di turno
                                let next_pos = app_state.characters[next_idx].world_pos;
                                for dog_idx in 0..app_state.characters.len() {
                                    if app_state.characters[dog_idx].visible
                                        && app_state.characters[dog_idx].kind == CharacterKind::Dog
                                    {
                                        let dog_pos = app_state.characters[dog_idx].world_pos;
                                        let (d_path, _) = app_state
                                            .maze
                                            .compute_path_to_point(dog_pos, next_pos);
                                        app_state.characters[dog_idx].auto_path = d_path.into();
                                    }
                                }
                            }
                        }

                        let ref_world_pos = app_state.reference_world_pos();
                        let ref_heading_yaw = app_state.reference_heading_yaw();
                        // Se la camera è stata ancorata al centro del labirinto (tramite il pulsante Vista 95%),
                        // aggiorniamo `cam_pan_offset` così il labirinto resta fermo al centro della finestra GPU anche mentre cammini!
                        if app_state.cam_centered_on_maze {
                            let maze_cx = (app_state.maze.origin_sw_pos.0
                                + app_state.maze.actual_width_ew_m * 0.5)
                                as f32;
                            let maze_cz = (app_state.maze.origin_sw_pos.1
                                + app_state.maze.actual_length_ns_m * 0.5)
                                as f32;
                            app_state.cam_pan_offset = [
                                maze_cx - ref_world_pos.0 as f32,
                                0.0,
                                maze_cz - ref_world_pos.1 as f32,
                            ];
                        }
                        // Applichiamo sempre i limiti di zoom dinamici:
                        // - min_dist: limitato a 10 metri sulla finestra GPU
                        // - max_dist: almeno 1.2 volte l'intero labirinto
                        let (min_zoom_dist, max_zoom_dist) =
                            app_state.zoom_limits(gpu_viewport.width, gpu_viewport.height);
                        app_state.cam_dist =
                            app_state.cam_dist.clamp(min_zoom_dist, max_zoom_dist);
                        app_state.cam_pitch = app_state
                            .cam_pitch
                            .clamp(MIN_CAM_PITCH_RAD, MAX_CAM_PITCH_RAD);

                        // Valuta se la direzione presa può portare o meno a un'uscita + distanza all'uscita
                        let (can_reach_exit, dist_to_exit_m) = app_state
                            .maze
                            .evaluate_direction_to_exit(ref_world_pos, ref_heading_yaw);

                        let ground_half_cells = compute_origin_ground_half_cells(
                            ref_world_pos,
                            app_state.origin_pos,
                            app_state.cam_dist,
                            app_state.cam_pan_offset,
                            gpu_viewport.width,
                            gpu_viewport.height,
                        );

                        // 3. Aggiorna la cinematica 3D e genera la geometria GPU per terreno (centrato sull'Origine), Labirinto di Siepi e personaggi visibili
                        instances.clear();
                        solid_vertices.clear();
                        line_vertices.clear();

                        append_origin_centered_ground_grid(
                            ref_world_pos,
                            app_state.origin_pos,
                            app_state.cam_pan_offset,
                            ground_half_cells,
                            app_state.show_grid,
                            &mut instances,
                            &mut line_vertices,
                        );

                        // Aggiunge i Muri di Siepe 3D del Labirinto (altezza 2.5m, spessore 0.5m, corridoi 2.5m)
                        app_state.maze.append_gpu_geometry(
                            ref_world_pos,
                            &mut instances,
                            &mut solid_vertices,
                        );
                        if app_state.cached_mouse_path_hint.len() >= 2 && app_state.maze.enabled {
                            let mut prev = app_state.cached_mouse_path_hint[0];
                            for &wp in app_state.cached_mouse_path_hint.iter().skip(1) {
                                let p0 = [
                                    (prev.0 - ref_world_pos.0) as f32,
                                    0.12,
                                    (prev.1 - ref_world_pos.1) as f32,
                                    0.06,
                                ];
                                let p1 = [
                                    (wp.0 - ref_world_pos.0) as f32,
                                    0.12,
                                    (wp.1 - ref_world_pos.1) as f32,
                                    0.06,
                                ];
                                instances.push(GpuSegmentInstance {
                                    start_and_radius: p0,
                                    end_and_thickness: p1,
                                    color: [0.15, 0.90, 1.0, 1.0],
                                });
                                prev = wp;
                            }
                        }

                        // Marcatore visivo della destinazione cliccata col mouse (click-to-move)
                        if let Some((mx, mz)) = app_state.click_move_marker {
                            let rx = (mx - ref_world_pos.0) as f32;
                            let rz = (mz - ref_world_pos.1) as f32;
                            let marker_col = [0.20, 0.85, 1.0, 1.0];
                            instances.push(GpuSegmentInstance {
                                start_and_radius: [rx, 0.04, rz, 0.035],
                                end_and_thickness: [rx, 0.75, rz, 0.015],
                                color: marker_col,
                            });
                            instances.push(GpuSegmentInstance {
                                start_and_radius: [rx, 0.75, rz, 0.075],
                                end_and_thickness: [rx, 0.75, rz, 0.0],
                                color: marker_col,
                            });
                            instances.push(GpuSegmentInstance {
                                start_and_radius: [rx - 0.28, 0.04, rz, 0.015],
                                end_and_thickness: [rx + 0.28, 0.04, rz, 0.012],
                                color: marker_col,
                            });
                            instances.push(GpuSegmentInstance {
                                start_and_radius: [rx, 0.04, rz - 0.28, 0.015],
                                end_and_thickness: [rx, 0.04, rz + 0.28, 0.012],
                                color: marker_col,
                            });
                        }

                        // Aggiunge il Filo di Arianna individuale riavvolgibile e i Sassolini Segnalatori (Tappa 3)
                        append_ariadne_threads_and_pebbles(
                            &app_state,
                            ref_world_pos,
                            &mut instances,
                        );

                        for (idx, ch) in app_state.characters.iter().enumerate() {
                            if !ch.visible {
                                continue;
                            }
                            if let Some(skel) = skeletons.get_mut(idx) {
                                // Posizione relativa al punto di riferimento della telecamera (`ref_world_pos`)
                                let rel_x = (ch.world_pos.0 - ref_world_pos.0) as f32;
                                let rel_z = (ch.world_pos.1 - ref_world_pos.1) as f32;
                                skel.root_translation = Vec3::new(rel_x, 0.0, rel_z);
                                skel.scale = ch.scale;
                                skel.heading_yaw = ch.heading_yaw;

                                let is_active_mover = match app_state.active_target {
                                    ControlTarget::All => true,
                                    ControlTarget::Character(active_idx) => {
                                        app_state.move_all_together || idx == active_idx
                                    }
                                };
                                // L'animazione di movimento (Walk/Run/Jump) è attiva mentre si tiene premuto Freccia SU/GIÙ
                                // oppure mentre il personaggio sta seguendo un percorso click-to-move!
                                let is_auto_walking = !ch.auto_path.is_empty();
                                let effective_mode = if ((move_key_active && is_active_mover)
                                    || is_auto_walking)
                                    && !ch.blocked_by_obstacle
                                {
                                    ch.anim_mode
                                } else {
                                    AnimMode::Idle
                                };

                                let char_anim_time = if effective_mode == AnimMode::Idle {
                                    anim_time
                                } else {
                                    anim_time * app_state.speed_multiplier
                                };
                                animate_skeleton(
                                    skel,
                                    effective_mode,
                                    char_anim_time,
                                    ch.phase_offset,
                                );
                                skel.append_gpu_geometry(
                                    ch.expression,
                                    app_state.render_opts,
                                    &mut instances,
                                    &mut solid_vertices,
                                );

                                if app_state.show_bounding_boxes {
                                    let hw = 0.25 * ch.scale;
                                    let hh = if ch.kind == CharacterKind::Dog {
                                        0.95 * ch.scale
                                    } else {
                                        1.75 * ch.scale
                                    };
                                    let x0 = rel_x - hw;
                                    let x1 = rel_x + hw;
                                    let z0 = rel_z - hw;
                                    let z1 = rel_z + hw;
                                    let y0 = 0.04_f32;
                                    let y1 = hh;
                                    let bcol = ch.ariadne_color();
                                    let edges = [
                                        ([x0, y0, z0], [x1, y0, z0]),
                                        ([x1, y0, z0], [x1, y0, z1]),
                                        ([x1, y0, z1], [x0, y0, z1]),
                                        ([x0, y0, z1], [x0, y0, z0]),
                                        ([x0, y1, z0], [x1, y1, z0]),
                                        ([x1, y1, z0], [x1, y1, z1]),
                                        ([x1, y1, z1], [x0, y1, z1]),
                                        ([x0, y1, z1], [x0, y1, z0]),
                                        ([x0, y0, z0], [x0, y1, z0]),
                                        ([x1, y0, z0], [x1, y1, z0]),
                                        ([x1, y0, z1], [x1, y1, z1]),
                                        ([x0, y0, z1], [x0, y1, z1]),
                                    ];
                                    for (a, b) in edges {
                                        line_vertices.push(LineVertex { world_pos: a, color: bcol });
                                        line_vertices.push(LineVertex { world_pos: b, color: bcol });
                                    }
                                }

                                if app_state.show_collision_circles {
                                    let r_wall = maze::FIXED_CHARACTER_COLLISION_RADIUS_M as f32;
                                    let r_sep = 0.475_f32; // Metà della distanza minima tra personaggi (0.95m)
                                    let segs = 24usize;
                                    let ccol_wall = [0.25, 0.95, 0.55, 1.0];
                                    let ccol_sep = [1.0, 0.72, 0.20, 1.0];
                                    for s_idx in 0..segs {
                                        let a0 = (s_idx as f32 / segs as f32) * std::f32::consts::TAU;
                                        let a1 = ((s_idx + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                                        // Cerchio interno (verde): collisione con i muri
                                        line_vertices.push(LineVertex {
                                            world_pos: [rel_x + a0.cos() * r_wall, 0.045, rel_z + a0.sin() * r_wall],
                                            color: ccol_wall,
                                        });
                                        line_vertices.push(LineVertex {
                                            world_pos: [rel_x + a1.cos() * r_wall, 0.045, rel_z + a1.sin() * r_wall],
                                            color: ccol_wall,
                                        });
                                        // Cerchio esterno (arancione): distanza minima tra personaggi
                                        line_vertices.push(LineVertex {
                                            world_pos: [rel_x + a0.cos() * r_sep, 0.045, rel_z + a0.sin() * r_sep],
                                            color: ccol_sep,
                                        });
                                        line_vertices.push(LineVertex {
                                            world_pos: [rel_x + a1.cos() * r_sep, 0.045, rel_z + a1.sin() * r_sep],
                                            color: ccol_sep,
                                        });
                                    }
                                }
                            }
                        }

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
                        if app_state.show_grass_tiles {
                            let ground_quad = build_grass_ground_quad(
                                ref_world_pos,
                                app_state.origin_pos,
                                ground_half_cells,
                            );
                            queue.write_buffer(
                                &ground_vertex_buffer,
                                0,
                                bytemuck::cast_slice(&ground_quad),
                            );
                        }

                        // Media mobile sugli ultimi 25 frame del tempo di preparazione
                        let avg_ms = if prep_times_ms.is_empty() {
                            0.0
                        } else {
                            prep_times_ms.iter().sum::<f64>() / prep_times_ms.len() as f64
                        };
                        let last_ms = prep_times_ms.back().copied().unwrap_or(0.0);

                        // 3. Costruiamo l'interfaccia egui con le finestre flottanti!
                        let raw_input = egui_state.take_egui_input(&window);
                        let mut desired_vp_size = (gpu_viewport.width, gpu_viewport.height);
                        let scale_factor = window.scale_factor() as f32;

                        let full_output = egui_ctx.run(raw_input, |ctx| {
                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 1: FPS & Tempi di Preparazione
                            // ------------------------------------------------------------
                            let perf_win = egui::Window::new("⏱ FPS & Tempi (GPU Metal)")
                                .default_open(false)
                                .id(egui::Id::new("win_perf_stats"))
                                .default_pos(app_state.perf_win.pos)
                                .default_size(app_state.perf_win.size)
                                .resizable(true);

                            if let Some(resp) = perf_win.show(ctx, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Target: {} FPS ({:.1} FPS reali)",
                                            TARGET_FPS, fps_measured
                                        ))
                                        .strong()
                                        .color(egui::Color32::from_rgb(110, 235, 160)),
                                    );
                                    if move_key_active {
                                        ui.label(
                                            egui::RichText::new("[IN MARCIA]")
                                                .strong()
                                                .color(egui::Color32::from_rgb(100, 220, 255)),
                                        );
                                    } else {
                                        ui.label(
                                            egui::RichText::new("[FERMO: Usa Freccia SU/GIÙ]")
                                                .small()
                                                .color(egui::Color32::from_rgb(200, 200, 210)),
                                        );
                                    }
                                });
                                ui.separator();

                                egui::Grid::new("perf_metrics_grid")
                                    .num_columns(2)
                                    .spacing([12.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label("Prep Media (25 frame):");
                                        ui.label(
                                            egui::RichText::new(format!("{:.3} ms", avg_ms))
                                                .monospace()
                                                .strong(),
                                        );
                                        ui.end_row();

                                        ui.label("Ultimo frame:");
                                        ui.label(
                                            egui::RichText::new(format!("{:.3} ms", last_ms))
                                                .monospace(),
                                        );
                                        ui.end_row();

                                        ui.label("Budget 20 FPS:");
                                        ui.label(
                                            egui::RichText::new("50.000 ms").monospace().weak(),
                                        );
                                        ui.end_row();

                                        ui.label("Viewport GPU 3D:");
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} x {} px",
                                                gpu_viewport.width, gpu_viewport.height
                                            ))
                                            .monospace(),
                                        );
                                        ui.end_row();
                                    });

                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(&mut app_state.use_msaa, "MSAA 4x");
                                    ui.checkbox(&mut app_state.show_grid, "Griglia [G]");
                                    ui.checkbox(&mut app_state.show_grass_tiles, "Erba [T]");
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(
                                        &mut app_state.render_opts.show_ponytail,
                                        "Coda Donna [P]",
                                    );

                                });

                                ui.separator();
                                ui.horizontal(|ui| {
                                    if ui.button("💾 Salva Stato JSON").clicked() {
                                        app_state.save_to_file();
                                    }
                                    if ui.button("📄 Esporta Report (.md)").clicked() {
                                        match export_markdown_report(&app_state) {
                                            Ok(Some(path)) => {
                                                app_state.save_status_msg = Some(format!(
                                                    "Report salvato: {}",
                                                    path.display()
                                                ));
                                            }
                                            Ok(None) => {
                                                app_state.save_status_msg =
                                                    Some("Esportazione annullata.".to_string());
                                            }
                                            Err(err) => {
                                                app_state.save_status_msg = Some(err);
                                            }
                                        }
                                    }
                                    if ui
                                        .button("🔄 Reset 1° Avvio")
                                        .on_hover_text("Elimina app_state.json e saves/ e ripristina i default di fabbrica")
                                        .clicked()
                                    {
                                        let dir = app_data_dir();
                                        let _ = std::fs::remove_file(dir.join(STATE_FILE_PATH));
                                        let _ = std::fs::remove_dir_all(dir.join("saves"));
                                        *app_state = AppState::default();
                                        app_state.save_to_file();
                                        app_state.save_to_named_file();
                                    }
                                    ui.label(
                                        egui::RichText::new("Premi [H] per la guida tasti")
                                            .small(),
                                    );
                                });
                            }) {
                                app_state.perf_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.perf_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }

                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 2: Personaggi, Visibilità e Movimento
                            // ------------------------------------------------------------
                            let chars_win = egui::Window::new("👥 Personaggi & Visibilità")
                                .default_open(false)
                                .id(egui::Id::new("win_characters"))
                                .default_pos(app_state.chars_win.pos)
                                .default_size(app_state.chars_win.size)
                                .resizable(true);

                            if let Some(resp) = chars_win.show(ctx, |ui| {
                                ui.label(
                                    egui::RichText::new("Spunte Visibilità Personaggi:")
                                        .strong(),
                                );
                                for idx in 0..app_state.characters.len() {
                                    ui.horizontal(|ui| {
                                        let ch = &mut app_state.characters[idx];
                                        ui.checkbox(&mut ch.visible, &ch.name);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "({:+.1}m E, {:+.1}m N)",
                                                ch.world_pos.0 - app_state.origin_pos.0,
                                                ch.world_pos.1 - app_state.origin_pos.1
                                            ))
                                            .monospace()
                                            .small(),
                                        );
                                        if ch.blocked_by_obstacle && ch.visible {
                                            ui.label(
                                                egui::RichText::new("⛔ OSTACOLO")
                                                    .small()
                                                    .strong()
                                                    .color(egui::Color32::from_rgb(255, 110, 95)),
                                            );
                                        }
                                    });
                                }

                                ui.separator();
                                ui.label(
                                    egui::RichText::new("Controllo Movimento & Bussola:")
                                        .strong(),
                                );
                                ui.radio_value(
                                    &mut app_state.active_target,
                                    ControlTarget::All,
                                    ControlTarget::All.label(),
                                );
                                for idx in 0..app_state.characters.len() {
                                    let label = format!(
                                        "Solo {}",
                                        app_state.characters[idx].name
                                    );
                                    ui.radio_value(
                                        &mut app_state.active_target,
                                        ControlTarget::Character(idx),
                                        label,
                                    );
                                }
                                if matches!(app_state.active_target, ControlTarget::Character(_)) {
                                    ui.checkbox(
                                        &mut app_state.move_all_together,
                                        "Gli altri personaggi continuano ad avanzare",
                                    );
                                }

                                ui.separator();
                                ui.label(
                                    egui::RichText::new("Animazione & Espressione:")
                                        .strong(),
                                );
                                let current_mode = match app_state.active_target {
                                    ControlTarget::All => app_state.characters[0].anim_mode,
                                    ControlTarget::Character(i) => {
                                        app_state.characters.get(i).map(|c| c.anim_mode).unwrap_or(AnimMode::Walk)
                                    }
                                };
                                for mode in AnimMode::ALL {
                                    if ui
                                        .selectable_label(current_mode == mode, mode.name())
                                        .clicked()
                                    {
                                        app_state.set_target_anim_mode(mode);
                                    }
                                }

                                ui.add_space(4.0);
                                let current_expr = match app_state.active_target {
                                    ControlTarget::All => app_state.characters[0].expression,
                                    ControlTarget::Character(i) => {
                                        app_state.characters.get(i).map(|c| c.expression).unwrap_or(Expression::Calm)
                                    }
                                };
                                egui::ComboBox::from_label("Espr. [E]")
                                    .selected_text(current_expr.name())
                                    .show_ui(ui, |ui| {
                                        for expr in Expression::ALL {
                                            if ui
                                                .selectable_label(
                                                    current_expr == expr,
                                                    expr.name(),
                                                )
                                                .clicked()
                                            {
                                                app_state.set_target_expression(expr);
                                            }
                                        }
                                    });

                                ui.separator();
                                ui.label(egui::RichText::new("Velocità Spostamento:").strong());
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Slider::new(
                                            &mut app_state.speed_multiplier,
                                            0.25..=3.0,
                                        )
                                        .step_by(0.05)
                                        .suffix("x"),
                                    );
                                    if ui.button("1.0x").clicked() {
                                        app_state.speed_multiplier = 1.0;
                                    }
                                });

                                ui.separator();
                                ui.label(egui::RichText::new("Scala Personaggi:").strong());
                                for ch in &mut app_state.characters {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("{}:", ch.name));
                                        ui.add(
                                            egui::Slider::new(&mut ch.scale, 0.25..=3.5)
                                                .step_by(0.05)
                                                .suffix("x"),
                                        );
                                    });
                                }

                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("📍 Fissa Origine Qui [N]").clicked() {
                                        app_state.origin_pos = app_state.reference_world_pos();
                                        app_state.origin_is_set = true;
                                    }
                                    if ui.button("🔄 Riallinea Gruppo").clicked() {
                                        let center = app_state.reference_world_pos();
                                        let yaw = app_state.reference_heading_yaw();
                                        let (s, c_cos) = (yaw as f64).sin_cos();
                                        for ch in &mut app_state.characters {
                                            ch.heading_yaw = yaw;
                                            let ox = ch.default_offset.0;
                                            let oz = ch.default_offset.1;
                                            ch.world_pos = (
                                                center.0 + ox * c_cos + oz * s,
                                                center.1 - ox * s + oz * c_cos,
                                            );
                                            ch.ariadne_trail = vec![ch.world_pos];
                                        }
                                    }
                                    if ui.button("🎥 Reset Camera [R]").clicked() {
                                        app_state.cam_centered_on_maze = false;
                                        app_state.cam_yaw = 0.28;
                                        app_state.cam_pitch = 0.34;
                                        app_state.cam_dist = 14.0;
                                        app_state.cam_pan_offset = [0.0, 0.52, 0.0];
                                    }
                                    if ui.button("🚶 Vista Personaggio").clicked() {
                                        app_state.cam_centered_on_maze = false;
                                        let heading = match app_state.active_target {
                                            ControlTarget::All => app_state
                                                .characters
                                                .first()
                                                .map(|c| c.heading_yaw)
                                                .unwrap_or(0.0),
                                            ControlTarget::Character(idx) => app_state
                                                .characters
                                                .get(idx)
                                                .map(|c| c.heading_yaw)
                                                .unwrap_or(0.0),
                                        };
                                        app_state.cam_yaw = heading + std::f32::consts::PI;
                                        app_state.cam_pitch = 0.28;
                                        app_state.cam_dist = 6.5;
                                        app_state.cam_pan_offset = [0.0, 0.85, 0.0];
                                    }
                                    ui.label(format!("🔍 Zoom: {:.1} m", app_state.cam_dist));
                                });

                                ui.separator();
                                ui.label(
                                    egui::RichText::new("🧶 Filo di Arianna & 🪨 Sassolini:")
                                        .strong(),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(
                                        &mut app_state.show_direction_arrow,
                                        "🏹 Mostra Freccia Direzione",
                                    );
                                    ui.checkbox(
                                        &mut app_state.show_player_beacon,
                                        "📍 Segnalino Evidente Giocatore",
                                    );
                                    ui.checkbox(
                                        &mut app_state.show_bounding_boxes,
                                        "📦 Mostra Ingombri (Box)",
                                    );
                                    ui.checkbox(
                                        &mut app_state.show_collision_circles,
                                        "⭕ Mostra Cerchio Collisioni",
                                    );
                                    ui.checkbox(
                                        &mut app_state.show_ariadne_threads,
                                        "Mostra Fili d'Arianna",
                                    );
                                    ui.checkbox(
                                        &mut app_state.show_pebbles,
                                        format!("Mostra Sassolini ({})", app_state.pebbles.len()),
                                    );
                                });

                                for ch in &mut app_state.characters {
                                    let c32 = {
                                        let col = ch.ariadne_color();
                                        egui::Color32::from_rgb(
                                            (col[0] * 255.0) as u8,
                                            (col[1] * 255.0) as u8,
                                            (col[2] * 255.0) as u8,
                                        )
                                    };
                                    let len_m = ch.ariadne_length_m();
                                    ui.group(|ui| {

                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("● {}", ch.name))
                                                    .strong()
                                                    .color(c32),
                                            );
                                            ui.checkbox(&mut ch.ariadne_enabled, "Filo attivo");
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{:.1}m ({} nodi)",
                                                    len_m,
                                                    ch.ariadne_trail.len()
                                                ))
                                                .monospace()
                                                .small(),
                                            );
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            if ui
                                                .checkbox(
                                                    &mut ch.drop_pebbles,
                                                    "🪨 Lascia sassolini",
                                                )
                                                .changed()
                                                && ch.drop_pebbles
                                            {
                                                ch.collect_pebbles = false;
                                            }
                                            if ui
                                                .checkbox(
                                                    &mut ch.collect_pebbles,
                                                    "🧹 Raccogli sassolini",
                                                )
                                                .changed()
                                                && ch.collect_pebbles
                                            {
                                                ch.drop_pebbles = false;
                                            }
                                        });
                                    });
                                }

                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("🧶 Riavvolgi Tutti i Fili").clicked() {
                                        for ch in &mut app_state.characters {
                                            ch.ariadne_trail = vec![ch.world_pos];
                                        }
                                    }
                                    if ui.button("🧹 Rimuovi Tutti i Sassolini").clicked() {
                                        app_state.pebbles.clear();
                                    }
                                });
                            }) {
                                app_state.chars_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.chars_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }

                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 3: Labirinto di Siepi (Tappa 2)
                            // ------------------------------------------------------------
                            let maze_win = egui::Window::new("🌿 Labirinto di Siepi (3D)")
                                .default_open(false)
                                .id(egui::Id::new("win_hedge_maze"))
                                .default_pos(app_state.maze_win.pos)
                                .default_size(app_state.maze_win.size)
                                .resizable(true);

                            if let Some(resp) = maze_win.show(ctx, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label("Colore Barra:");
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut app_state.maze.bar_color_hex,
                                        )
                                        .desired_width(82.0),
                                    );
                                    ui.label("Tappeto:");
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut app_state.maze.carpet_color_hex,
                                        )
                                        .desired_width(82.0),
                                    );
                                    ui.label("Sferette:");
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut app_state.maze.sphere_color_hex,
                                        )
                                        .desired_width(82.0),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    if ui.button("🔨 Demolisci Muro [X]").clicked()
                                        && !app_state.is_dog_active()
                                    {
                                        let (pos, yaw) = app_state.active_turn_pos_yaw();
                                        if let Err(wall_id) = app_state.maze.demolish_nearest_wall(pos, yaw) {
                                            special_painting_toast = Some((
                                                format!(
                                                    "🖼️ Muro #{} protetto!\nContiene un quadro e non può essere demolito.",
                                                    wall_id
                                                ),
                                                std::time::Instant::now(),
                                            ));
                                        }
                                    }
                                    if ui.button("🧱 Costruisci Muro [B]").clicked()
                                        && !app_state.is_dog_active()
                                    {
                                        let pos = app_state.reference_world_pos();
                                        let yaw = match app_state.active_target {
                                            ControlTarget::All => app_state
                                                .characters
                                                .first()
                                                .map(|c| c.heading_yaw)
                                                .unwrap_or(0.0),
                                            ControlTarget::Character(idx) => app_state
                                                .characters
                                                .get(idx)
                                                .map(|c| c.heading_yaw)
                                                .unwrap_or(0.0),
                                        };
                                        app_state.maze.build_standard_wall_ahead(pos, yaw);
                                    }
                                    if ui
                                        .add_enabled(
                                            !app_state.maze.wall_undo_stack.is_empty(),
                                            egui::Button::new(format!(
                                                "↩ Undo ({})",
                                                app_state.maze.wall_undo_stack.len()
                                            )),
                                        )
                                        .clicked()
                                    {
                                        app_state.maze.undo_wall_op();
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label("File:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut app_state.save_name)
                                            .desired_width(110.0),
                                    );
                                    if ui.button("💾 Salva").clicked() {
                                        app_state.save_to_named_file();
                                    }
                                    if ui.button("📂 Carica").clicked() {
                                        app_state.load_from_named_file();
                                    }
                                });
                                if let Some(msg) = &app_state.save_status_msg {
                                    ui.small(msg);
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Vai a Muro #:");
                                    let resp_id = ui.add(
                                        egui::TextEdit::singleline(&mut app_state.goto_wall_id)
                                            .desired_width(55.0),
                                    );
                                    if resp_id.changed() {
                                        app_state.maze.highlighted_wall_id = None;
                                    }
                                    ui.checkbox(&mut app_state.goto_wall_outer, "Esterno");
                                    let enter_pressed = resp_id.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if ui.button("🎯 Vai").clicked() || enter_pressed {
                                        let raw = app_state.goto_wall_id.trim();
                                        let (num_str, prefer_outer) = if let Some(s) = raw.strip_suffix(['e', 'E']) {
                                            (s.trim(), true)
                                        } else if let Some(s) = raw.strip_suffix(['i', 'I']) {
                                            (s.trim(), false)
                                        } else {
                                            (raw, app_state.goto_wall_outer)
                                        };
                                        if let Ok(id) = num_str.parse::<usize>() {
                                            if app_state.maze.visited_walls.contains(&id) {
                                                let msg = format!(
                                                    "⚠️ Muro #{} già visitato! Scegli un altro muro.",
                                                    id
                                                );
                                                special_painting_toast = Some((msg.clone(), std::time::Instant::now()));
                                                app_state.last_turn_event = Some(msg);
                                                app_state.focus_goto_wall = true;
                                            } else if let Some(target_pt) = app_state
                                                .maze
                                                .wall_target_point(id, prefer_outer)
                                            {
                                                app_state.click_move_marker = Some(target_pt);
                                                let len = app_state.characters.len();
                                                if len > 0 {
                                                    let mut turn_idx = app_state.current_turn_player_idx % len;
                                                    if !app_state.characters[turn_idx].visible
                                                        || app_state.characters[turn_idx].kind == CharacterKind::Dog
                                                    {
                                                        if let Some(v_idx) = app_state.characters.iter().position(|c| {
                                                            c.visible && c.kind != CharacterKind::Dog
                                                        }) {
                                                            turn_idx = v_idx;
                                                            app_state.current_turn_player_idx = v_idx;
                                                        }
                                                    }
                                                    if app_state.characters[turn_idx].visible
                                                        && app_state.characters[turn_idx].kind != CharacterKind::Dog
                                                    {
                                                        app_state.characters[turn_idx].target_wall_id = Some(id);
                                                        let ch_pos = app_state.characters[turn_idx].world_pos;
                                                        let (path, _) = app_state
                                                            .maze
                                                            .compute_path_to_point(ch_pos, target_pt);
                                                        app_state.characters[turn_idx].auto_path =
                                                            path.into();
                                                    }
                                                    // Il cane si muove avvicinandosi al giocatore corrente
                                                    for dog_idx in 0..len {
                                                        if app_state.characters[dog_idx].visible
                                                            && app_state.characters[dog_idx].kind == CharacterKind::Dog
                                                        {
                                                            let dog_pos = app_state.characters[dog_idx].world_pos;
                                                            let (d_path, _) = app_state
                                                                .maze
                                                                .compute_path_to_point(dog_pos, target_pt);
                                                            app_state.characters[dog_idx].auto_path =
                                                                d_path.into();
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if ui.button("🟡 Evidenzia").clicked() {
                                        app_state.maze.highlight_unvisited_walls =
                                            !app_state.maze.highlight_unvisited_walls;
                                        let raw = app_state.goto_wall_id.trim();
                                        let num_str = raw
                                            .strip_suffix(['e', 'E', 'i', 'I'])
                                            .map(|s| s.trim())
                                            .unwrap_or(raw);
                                        if let Ok(id) = num_str.parse::<usize>()
                                        {
                                            if app_state.maze.highlighted_wall_id == Some(id) {
                                                app_state.maze.highlighted_wall_id = None;
                                            } else {
                                                app_state.maze.highlighted_wall_id = Some(id);
                                            }
                                        } else {
                                            app_state.maze.highlighted_wall_id = None;
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.checkbox(
                                        &mut app_state.maze.enabled,
                                        "Mostra Labirinto e Blocca Ostacoli",
                                    );
                                    ui.checkbox(
                                        &mut app_state.maze.show_special_spheres,
                                        "Speciali",
                                    );
                                });
                                ui.checkbox(
                                    &mut app_state.maze.show_wall_outlines,
                                    "Mostra Contorni dei Muri di Siepe",
                                );
                                ui.separator();

                                ui.label(
                                    egui::RichText::new("Dimensioni dei 2 Lati in Metri:").strong(),
                                );
                                egui::Grid::new("maze_dimensions_grid")
                                    .num_columns(2)
                                    .spacing([10.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label("Lato Est-Ovest (m):");
                                        ui.add(
                                            egui::DragValue::new(
                                                &mut app_state.maze.requested_width_ew_m,
                                            )
                                            .range(6.5..=180.0)
                                            .speed(0.5)
                                            .suffix(" m"),
                                        );
                                        ui.end_row();

                                        ui.label("Lato Nord-Sud (m):");
                                        ui.add(
                                            egui::DragValue::new(
                                                &mut app_state.maze.requested_length_ns_m,
                                            )
                                            .range(6.5..=180.0)
                                            .speed(0.5)
                                            .suffix(" m"),
                                        );
                                        ui.end_row();
                                    });

                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "• Larghezza minima percorsi: {:.1} m (+ stanze grandi)\n• Spessore muri siepe: {:.1} m | Altezza: {:.1} m\n• Linea ROSSA sul lato Nord",
                                        CORRIDOR_WIDTH_M, WALL_THICKNESS_M, WALL_HEIGHT_M
                                    ))
                                    .small(),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Celle: {}x{} ({:.1}x{:.1}m) | Stanze: {} (max {}) | Uscite: {} | Vie: ~{}",
                                        app_state.maze.cols,
                                        app_state.maze.rows,
                                        app_state.maze.actual_width_ew_m,
                                        app_state.maze.actual_length_ns_m,
                                        app_state.maze.open_zones_count,
                                        if app_state.maze.largest_room_desc.is_empty() {
                                            "-"
                                        } else {
                                            &app_state.maze.largest_room_desc
                                        },
                                        app_state.maze.effective_exits().len(),
                                        app_state.maze.distinct_routes_count
                                    ))
                                    .small()
                                    .monospace(),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Stanze chiuse (tappeto rosso): {} | Chiavi dorate: {}",
                                            app_state.maze.closed_rooms.len(),
                                            app_state.maze.keys_collected
                                        ))
                                        .small()
                                        .color(egui::Color32::from_rgb(255, 210, 110)),
                                    );
                                    if ui
                                        .small_button("Apri/Abbatti (Spazio)")
                                        .clicked()
                                    {
                                        let ref_pos = app_state.reference_world_pos();
                                        if let Some(msg) = app_state.maze.try_interact_near(ref_pos) {
                                            special_painting_toast = Some((
                                                msg.to_string(),
                                                std::time::Instant::now(),
                                            ));
                                        }
                                    }
                                });

                                ui.separator();
                                // Pulsante Punto 1: Zoom dall'alto 90° su tutto il labirinto sfruttando il 95% della finestra GPU
                                if ui
                                    .button(
                                        egui::RichText::new(
                                            "🗺 Vista Tutto il Labirinto dall'Alto (95% Finestra GPU)",
                                        )
                                        .strong()
                                        .color(egui::Color32::from_rgb(130, 220, 255)),
                                    )
                                    .clicked()
                                {
                                    app_state.set_top_down_fit_maze_95(
                                        gpu_viewport.width,
                                        gpu_viewport.height,
                                    );
                                }
                                // Pulsante Toggle ON/OFF per suggerire la traccia di uscita
                                let hint_btn_text = if app_state.maze.show_exit_hint {
                                    "💡 Suggerisci Traccia Uscita: ON (Attiva)"
                                } else {
                                    "💡 Suggerisci Traccia Uscita: OFF"
                                };
                                let hint_btn = egui::Button::new(
                                    egui::RichText::new(hint_btn_text)
                                        .strong()
                                        .color(if app_state.maze.show_exit_hint {
                                            egui::Color32::from_rgb(255, 235, 60)
                                        } else {
                                            egui::Color32::from_rgb(220, 225, 235)
                                        }),
                                );
                                if ui.add(hint_btn).clicked() {
                                    app_state.maze.show_exit_hint = !app_state.maze.show_exit_hint;
                                }
                                ui.horizontal(|ui| {
                                    ui.label("🧭 Traccia [M] Muro:");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut app_state.hint_wall_id)
                                            .desired_width(60.0)
                                            .hint_text("mouse"),
                                    );
                                });

                                ui.checkbox(
                                    &mut app_state.maze.show_direction_exit_aid,
                                    "🧭 Aiuto Direzione Uscita (Azzurro/Rosso + Distanza)",
                                );
                                if app_state.maze.show_direction_exit_aid {
                                    ui.horizontal(|ui| {
                                        let rect_col = if can_reach_exit {
                                            egui::Color32::from_rgb(45, 200, 250) // Azzurro
                                        } else {
                                            egui::Color32::from_rgb(245, 55, 55) // Rosso
                                        };
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(18.0, 18.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(rect, 3.0, rect_col);
                                        ui.painter().rect_stroke(
                                            rect,
                                            3.0,
                                            egui::Stroke::new(1.2_f32, egui::Color32::WHITE),
                                            egui::StrokeKind::Outside,
                                        );
                                        let status_txt = if can_reach_exit {
                                            "Direzione valida verso l'uscita"
                                        } else {
                                            "Vicolo cieco / ostacolo"
                                        };
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} — Distanza: {:.1} m",
                                                status_txt, dist_to_exit_m
                                            ))
                                            .strong()
                                            .color(rect_col),
                                        );
                                    });
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .button("🎲 Genera Nuovo Labirinto Qui")
                                        .on_hover_text(
                                            "Genera un nuovo labirinto facendo partire i personaggi nella cella d'ingresso",
                                        )
                                        .clicked()
                                    {
                                        if !app_state.maze.walls.is_empty() {
                                            confirm_new_maze_modal = true;
                                        } else {
                                            let start_pos = app_state.reference_world_pos();
                                            let new_seed = app_state.maze.seed.wrapping_add(1);
                                            // Associa casualmente Uomo/Donna a Giocatore 1 e Giocatore 2
                                            if app_state.characters.len() >= 2 {
                                                let nanos = std::time::SystemTime::now()
                                                    .duration_since(std::time::UNIX_EPOCH)
                                                    .map(|d| d.subsec_nanos())
                                                    .unwrap_or(0);
                                                if (nanos & 1) == 1 {
                                                    app_state.characters.swap(0, 1);
                                                    skeletons.swap(0, 1);
                                                }
                                            }
                                            // Allinea i personaggi nel corridoio di partenza rivolti a Nord (+Z, heading = 0)
                                            for ch in &mut app_state.characters {
                                                ch.heading_yaw = 0.0;
                                                ch.world_pos = (
                                                    start_pos.0 + ch.default_offset.0,
                                                    start_pos.1 + ch.default_offset.1,
                                                );
                                                ch.blocked_by_obstacle = false;
                                                ch.ariadne_trail = vec![ch.world_pos];
                                            }
                                            app_state.pebbles.clear();
                                            app_state.origin_pos = start_pos;
                                            app_state.origin_is_set = true;
                                            app_state.maze.generate(start_pos, new_seed);
                                            app_state.set_top_down_maze_view(
                                                gpu_viewport.width,
                                                gpu_viewport.height,
                                            );
                                        }
                                    }

                                    if ui
                                        .button("📐 Applica Misure (Stesso Seme)")
                                        .clicked()
                                    {
                                        let start_pos = app_state.maze.start_anchor_pos;
                                        let seed = app_state.maze.seed;
                                        app_state.maze.generate(start_pos, seed);
                                        app_state.set_top_down_maze_view(
                                            gpu_viewport.width,
                                            gpu_viewport.height,
                                        );
                                    }
                                });

                                ui.horizontal(|ui| {
                                    ui.label("Budget passi min:");
                                    ui.add(
                                        egui::DragValue::new(&mut app_state.min_steps_budget)
                                            .range(10..=2000)
                                            .speed(5),
                                    );
                                });
                                if ui
                                    .button("🏃 Riporta Personaggi all'Ingresso")
                                    .clicked()
                                {
                                    let start_pos = app_state.maze.start_anchor_pos;
                                    for ch in &mut app_state.characters {
                                        ch.heading_yaw = 0.0;
                                        ch.world_pos = (
                                            start_pos.0 + ch.default_offset.0,
                                            start_pos.1 + ch.default_offset.1,
                                        );
                                        ch.blocked_by_obstacle = false;
                                        ch.ariadne_trail = vec![ch.world_pos];
                                    }
                                    app_state.origin_pos = start_pos;
                                    app_state.origin_is_set = true;
                                }
                            }) {
                                app_state.maze_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.maze_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }

                            // ------------------------------------------------------------
                            // FINESTRA FLOTTANTE 4: Finestra GPU 3D (con Bussola + Distanze in GPU)
                            // ------------------------------------------------------------
                            // Finestra dedicata 'Vai al Muro' (solo numero muro + i/e + Invio)
                            if app_state.maze.enabled {
                                if let Some(win_resp) = egui::Window::new("🎯 Vai al Muro")
                                    .default_pos(app_state.goto_wall_win.pos)
                                    .default_size(app_state.goto_wall_win.size)
                                    .show(ctx, |ui| {
                                        let turn_idx = app_state
                                            .current_turn_player_idx
                                            .min(app_state.characters.len().saturating_sub(1));
                                        if let Some(ch) = app_state.characters.get(turn_idx) {
                                            let nick = if ch.nickname.trim().is_empty() {
                                                ch.name.clone()
                                            } else {
                                                ch.nickname.trim().to_string()
                                            };
                                            ui.colored_label(
                                                egui::Color32::from_rgb(255, 215, 90),
                                                format!("Giocatore {} ({})", turn_idx + 1, nick),
                                            );
                                        }

                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("Muro #:")
                                                    .size(18.0),
                                            );
                                            let resp_id = ui.add(
                                                egui::TextEdit::singleline(&mut app_state.goto_wall_id)
                                                    .font(egui::FontId::proportional(20.0))
                                                    .desired_width(105.0),
                                            );
                                            goto_wall_has_focus = resp_id.has_focus();
                                            app_state.goto_wall_id.retain(|c| {
                                                c.is_ascii_digit()
                                                    || matches!(c, 'i' | 'I' | 'e' | 'E' | '+' | '-')
                                            });
                                            if app_state.focus_goto_wall {
                                                app_state.goto_wall_id.clear();
                                                resp_id.request_focus();
                                                app_state.focus_goto_wall = false;
                                            }
                                            if resp_id.changed() {
                                                app_state.maze.highlighted_wall_id = None;
                                            }
                                            let enter_pressed = resp_id.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            if enter_pressed {
                                                let raw = app_state.goto_wall_id.trim();
                                                let (bet, raw_no_bet) = if let Some(s) = raw.strip_prefix(['+', '-']) {
                                                    (raw.chars().next(), s.trim())
                                                } else if let Some(s) = raw.strip_suffix(['+', '-']) {
                                                    (raw.chars().last(), s.trim())
                                                } else {
                                                    (None, raw)
                                                };
                                                let (num_str, explicit_outer) = if let Some(s) = raw_no_bet.strip_suffix(['e', 'E']) {
                                                    (s.trim(), Some(true))
                                                } else if let Some(s) = raw_no_bet.strip_suffix(['i', 'I']) {
                                                    (s.trim(), Some(false))
                                                } else {
                                                    (raw_no_bet, None)
                                                };
                                                if let Ok(id) = num_str.parse::<usize>() {
                                                    let resolved_target = if let Some(outer) = explicit_outer {
                                                        app_state.maze.wall_target_point(id, outer)
                                                    } else {
                                                        let p_in = app_state.maze.wall_target_point(id, false);
                                                        let p_out = app_state.maze.wall_target_point(id, true);
                                                        match (p_in, p_out) {
                                                            (Some(pi), Some(po)) => {
                                                                let ch_pos = app_state
                                                                    .characters
                                                                    .get(app_state.current_turn_player_idx)
                                                                    .map(|c| c.world_pos)
                                                                    .unwrap_or((0.0, 0.0));
                                                                let path_len = |pts: &[(f64, f64)]| -> f64 {
                                                                    let mut tot = 0.0;
                                                                    let mut prev = ch_pos;
                                                                    for &p in pts {
                                                                        tot += ((p.0 - prev.0).powi(2) + (p.1 - prev.1).powi(2)).sqrt();
                                                                        prev = p;
                                                                    }
                                                                    tot
                                                                };
                                                                let (path_i, _) = app_state.maze.compute_path_to_point(ch_pos, pi);
                                                                let (path_o, _) = app_state.maze.compute_path_to_point(ch_pos, po);
                                                                match (path_i.is_empty(), path_o.is_empty()) {
                                                                    (false, false) => {
                                                                        if path_len(&path_i) <= path_len(&path_o) {
                                                                            Some(pi)
                                                                        } else {
                                                                            Some(po)
                                                                        }
                                                                    }
                                                                    (false, true) => Some(pi),
                                                                    (true, false) => Some(po),
                                                                    (true, true) => Some(pi),
                                                                }
                                                            }
                                                            (Some(pi), None) => Some(pi),
                                                            (None, Some(po)) => Some(po),
                                                            (None, None) => None,
                                                        }
                                                    };
                                                    if app_state.maze.visited_walls.contains(&id) {
                                                        let msg = format!(
                                                            "⚠️ Muro #{} già visitato! Scegli un altro muro.",
                                                            id
                                                        );
                                                        special_painting_toast = Some((msg.clone(), std::time::Instant::now()));
                                                        app_state.last_turn_event = Some(msg);
                                                        app_state.focus_goto_wall = true;
                                                    } else if let Some(target_pt) = resolved_target {
                                                        app_state.click_move_marker = Some(target_pt);
                                                        app_state.cam_centered_on_maze = false;
                                                        app_state.cam_pan_offset = [0.0, 0.0, 0.0];
                                                        let len = app_state.characters.len();
                                                        if len > 0 {
                                                            let mut turn_idx = app_state.current_turn_player_idx % len;
                                                            if !app_state.characters[turn_idx].visible
                                                                || app_state.characters[turn_idx].kind == CharacterKind::Dog
                                                            {
                                                                if let Some(v_idx) = app_state.characters.iter().position(|c| {
                                                                    c.visible && c.kind != CharacterKind::Dog
                                                                }) {
                                                                    turn_idx = v_idx;
                                                                    app_state.current_turn_player_idx = v_idx;
                                                                }
                                                            }
                                                            if app_state.characters[turn_idx].visible
                                                                && app_state.characters[turn_idx].kind != CharacterKind::Dog
                                                            {
                                                                app_state.characters[turn_idx].target_wall_id = Some(id);
                                                                app_state.characters[turn_idx].target_wall_bet = bet;
                                                                let ch_pos = app_state.characters[turn_idx].world_pos;
                                                                let (path, _) = app_state
                                                                    .maze
                                                                    .compute_path_to_point(ch_pos, target_pt);
                                                                app_state.characters[turn_idx].auto_path =
                                                                    path.into();
                                                            }
                                                            for dog_idx in 0..len {
                                                                if app_state.characters[dog_idx].visible
                                                                    && app_state.characters[dog_idx].kind == CharacterKind::Dog
                                                                {
                                                                    let dog_pos = app_state.characters[dog_idx].world_pos;
                                                                    let (d_path, _) = app_state
                                                                        .maze
                                                                        .compute_path_to_point(dog_pos, target_pt);
                                                                    app_state.characters[dog_idx].auto_path =
                                                                        d_path.into();
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    }) {
                                    let r = win_resp.response.rect;
                                    app_state.goto_wall_win.pos = [r.min.x, r.min.y];
                                    app_state.goto_wall_win.size = [r.width(), r.height()];
                                }
                            }

                            // Finestra stato gioco quadri & turni
                            if app_state.maze.enabled {
                                let total_paintings = app_state.maze.paintings.len();
                                let available_paintings = app_state
                                    .maze
                                    .paintings
                                    .iter()
                                    .filter(|p| !p.revealed)
                                    .count();
                                let initial_walls_count = app_state
                                    .maze
                                    .walls
                                    .iter()
                                    .filter(|w| {
                                        w.wall_id > 0
                                            && w.grid_edge.is_some()
                                            && !matches!(w.kind, crate::maze::WallKind::SlidingDoor { .. })
                                    })
                                    .count();
                                if let Some(win_resp) = egui::Window::new("🎨 Gioco Quadri")
                                    .default_pos(app_state.game_win.pos)
                                    .default_size(app_state.game_win.size)
                                    .show(ctx, |ui| {
                                        ui.label(format!("Muri iniziali: {}", initial_walls_count));
                                        ui.label(format!(
                                            "Quadri disponibili: {} / {}",
                                            available_paintings, total_paintings
                                        ));
                                        let turn_idx = app_state
                                            .current_turn_player_idx
                                            .min(app_state.characters.len().saturating_sub(1));
                                        if let Some(ch) = app_state.characters.get(turn_idx) {
                                            let nick = if ch.nickname.trim().is_empty() {
                                                ch.name.clone()
                                            } else {
                                                ch.nickname.trim().to_string()
                                            };
                                            ui.colored_label(
                                                egui::Color32::from_rgb(255, 215, 90),
                                                format!("Turno attuale: Giocatore {} ({})", turn_idx + 1, nick),
                                            );
                                        }
                                        if let Some(ref msg) = app_state.last_turn_event {
                                            ui.label(msg);
                                        }
                                        if total_paintings > 0 && available_paintings == 0 {
                                            ui.separator();
                                            let mut best_score = 0u32;
                                            let mut winners: Vec<usize> = Vec::new();
                                            for (idx, ch) in app_state.characters.iter().enumerate() {
                                                if !ch.visible || ch.kind == CharacterKind::Dog {
                                                    continue;
                                                }
                                                let score: u32 = app_state
                                                    .maze
                                                    .paintings
                                                    .iter()
                                                    .filter(|p| p.revealed && p.owner_player_idx == Some(idx))
                                                    .map(|p| p.value)
                                                    .sum();
                                                if score > best_score {
                                                    best_score = score;
                                                    winners.clear();
                                                    winners.push(idx + 1);
                                                } else if score == best_score {
                                                    winners.push(idx + 1);
                                                }
                                            }
                                            if winners.len() == 1 {
                                                ui.colored_label(
                                                    egui::Color32::from_rgb(100, 235, 130),
                                                    format!("🏆 Vince Giocatore {} con {} monete!", winners[0], best_score),
                                                );
                                            } else if !winners.is_empty() {
                                                let w_str: Vec<String> = winners.iter().map(|w| w.to_string()).collect();
                                                ui.colored_label(
                                                    egui::Color32::from_rgb(100, 235, 130),
                                                    format!("🏆 Pareggio tra Giocatori {} ({} monete)!", w_str.join(", "), best_score),
                                                );
                                            }
                                        }
                                    }) {
                                    let r = win_resp.response.rect;
                                    app_state.game_win.pos = [r.min.x, r.min.y];
                                    app_state.game_win.size = [r.width(), r.height()];
                                }

                                // Finestre separate per ciascun giocatore (numero, nickname, quadri, totale, elenco)
                                if app_state.player_wins.len() < app_state.characters.len() {
                                    for idx in app_state.player_wins.len()..app_state.characters.len() {
                                        app_state.player_wins.push(FloatingWinRect {
                                            pos: [22.75, 748.0 + (idx as f32) * 100.0],
                                            size: [210.0, 92.0],
                                            open: true,
                                        });
                                    }
                                }
                                for idx in 0..app_state.characters.len() {
                                    if !app_state.characters[idx].visible
                                        || app_state.characters[idx].kind == CharacterKind::Dog
                                    {
                                        continue;
                                    }
                                    let owned: Vec<(usize, usize, u32)> = app_state
                                        .maze
                                        .paintings
                                        .iter()
                                        .filter(|p| p.revealed && p.owner_player_idx == Some(idx))
                                        .map(|p| (p.id, p.wall_id, p.value))
                                        .collect();
                                    let total_val: u32 = owned.iter().map(|(_, _, v)| *v).sum();
                                    let win_title = format!(
                                        "👤 Giocatore {} ({})",
                                        idx + 1,
                                        app_state.characters[idx].name
                                    );
                                    if let Some(win_resp) = egui::Window::new(win_title)
                                        .default_pos(app_state.player_wins[idx].pos)
                                        .default_size(app_state.player_wins[idx].size)
                                        .show(ctx, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(format!("Giocatore #{}", idx + 1));
                                                ui.label("Nick:");
                                                ui.add(
                                                    egui::TextEdit::singleline(&mut app_state.characters[idx].nickname)
                                                        .hint_text("opzionale")
                                                        .desired_width(95.0),
                                                );
                                            });
                                            ui.label(format!("Quadri acquisiti: {}", owned.len()));
                                            ui.label(format!("Totale valore: {} monete", total_val));
                                            ui.label(format!(
                                                "Passi fatti: {} | Disponibili: {}",
                                                app_state.characters[idx].steps_taken,
                                                app_state.characters[idx].steps_available
                                            ));
                                        }) {
                                        let r = win_resp.response.rect;
                                        app_state.player_wins[idx].pos = [r.min.x, r.min.y];
                                        app_state.player_wins[idx].size = [r.width(), r.height()];
                                    }
                                }
                            }

                            if show_exit_confirm {
                                egui::Window::new("🚪 Conferma uscita")
                                    .collapsible(false)
                                    .resizable(false)
                                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                                    .show(ctx, |ui| {
                                        ui.label("Vuoi salvare lo stato del gioco prima di uscire?");
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if ui.button("Sì (Salva ed esci)").clicked() {
                                                exit_action = Some(true);
                                                show_exit_confirm = false;
                                            }
                                            if ui.button("No (Esci senza salvare)").clicked() {
                                                exit_action = Some(false);
                                                show_exit_confirm = false;
                                            }
                                            if ui.button("Annulla").clicked() {
                                                show_exit_confirm = false;
                                            }
                                        });
                                    });
                            }

                            let gpu_win = egui::Window::new(format!(
                                "🎮 Finestra GPU 3D — Controllo: {} (SX: Orbita | DX: Direzione | Centro: Pan)",
                                app_state.active_target.label()
                            ))
                            .id(egui::Id::new("win_gpu_3d_viewport"))
                            .default_pos(app_state.gpu_win.pos)
                            .default_size(app_state.gpu_win.size)
                            .min_size([360.0, 280.0])
                            .order(egui::Order::Background)
                            .resizable(true);

                            if let Some(resp) = gpu_win.show(ctx, |ui| {
                                let avail = ui.available_size().max(egui::vec2(120.0, 120.0));
                                let px_w = (avail.x * scale_factor).round() as u32;
                                let px_h = (avail.y * scale_factor).round() as u32;
                                desired_vp_size = (px_w.max(64), px_h.max(64));

                                let (rect, vp_resp) = ui.allocate_exact_size(
                                    avail,
                                    egui::Sense::click_and_drag(),
                                );

                                // Disegna la texture 3D GPU dentro la finestra flottante egui
                                ui.painter().image(
                                    gpu_viewport.egui_tex_id,
                                    rect,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    egui::Color32::WHITE,
                                );

                                // Gestione Click Sinistro sul labirinto (click-to-move):
                                // spara un raggio sul piano Y=0 e fa muovere i personaggi controllati fino a quel punto
                                // (o al punto raggiungibile più vicino se isolato/irraggiungibile)
                                if vp_resp.clicked_by(egui::PointerButton::Primary) {
                                    if let Some(click_pos) = vp_resp.interact_pointer_pos() {
                                        let vp_w = gpu_viewport.width.max(1) as f32;
                                        let vp_h = gpu_viewport.height.max(1) as f32;
                                        let aspect = vp_w / vp_h;
                                        let (_, max_zoom_far) = app_state
                                            .zoom_limits(gpu_viewport.width, gpu_viewport.height);
                                        let far_plane = (max_zoom_far * 3.0).max(600.0);
                                        let proj =
                                            Mat4::perspective_rh(FOV_Y_RAD, aspect, 0.25, far_plane);
                                        let cam_target = Vec3::from_array(app_state.cam_pan_offset);
                                        let cam_pos = cam_target
                                            + Vec3::new(
                                                app_state.cam_dist
                                                    * app_state.cam_pitch.cos()
                                                    * app_state.cam_yaw.sin(),
                                                app_state.cam_dist * app_state.cam_pitch.sin(),
                                                app_state.cam_dist
                                                    * app_state.cam_pitch.cos()
                                                    * app_state.cam_yaw.cos(),
                                            );
                                        let cam_up = Vec3::new(
                                            -app_state.cam_pitch.sin() * app_state.cam_yaw.sin(),
                                            app_state.cam_pitch.cos(),
                                            -app_state.cam_pitch.sin() * app_state.cam_yaw.cos(),
                                        )
                                        .normalize_or_zero();
                                        let roll_rad = app_state.demo_roll_deg.clamp(-30.0, 30.0).to_radians();
                        let cam_fwd = (cam_target - cam_pos).normalize_or_zero();
                        let cam_up_rolled = glam::Quat::from_axis_angle(cam_fwd, roll_rad) * cam_up;
                        let view = Mat4::look_at_rh(cam_pos, cam_target, cam_up_rolled);
                                        let inv_vp = (proj * view).inverse();

                                        let ndc_x = ((click_pos.x - rect.min.x)
                                            / rect.width().max(1.0))
                                            * 2.0
                                            - 1.0;
                                        let ndc_y = 1.0
                                            - ((click_pos.y - rect.min.y)
                                                / rect.height().max(1.0))
                                                * 2.0;

                                        let p_near = inv_vp.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
                                        let p_far = inv_vp.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
                                        let ray_dir = (p_far - p_near).normalize_or_zero();

                                        if ray_dir.y.abs() > 1e-5 {
                                            let t = -p_near.y / ray_dir.y;
                                            if t > 0.0 {
                                                let hit_rel = p_near + ray_dir * t;
                                                let world_target = (
                                                    ref_world_pos.0 + hit_rel.x as f64,
                                                    ref_world_pos.1 + hit_rel.z as f64,
                                                );

                                                let inside_maze = if app_state.maze.walls.is_empty() {
                                                    true
                                                } else {
                                                    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
                                                    let (mut min_z, mut max_z) = (f64::INFINITY, f64::NEG_INFINITY);
                                                    for w in &app_state.maze.walls {
                                                        min_x = min_x.min(w.min_x);
                                                        max_x = max_x.max(w.max_x);
                                                        min_z = min_z.min(w.min_z);
                                                        max_z = max_z.max(w.max_z);
                                                    }
                                                    world_target.0 >= min_x
                                                        && world_target.0 <= max_x
                                                        && world_target.1 >= min_z
                                                        && world_target.1 <= max_z
                                                };

                                                if inside_maze {
                                                    let mut marker_pos = None;
                                                for idx in 0..app_state.characters.len() {
                                                    let is_turn_player = idx == app_state.current_turn_player_idx;
                                                    let is_dog = app_state.characters[idx].kind == CharacterKind::Dog;
                                                    if !(is_turn_player || is_dog)
                                                        || !app_state.characters[idx].visible
                                                    {
                                                        continue;
                                                    }
                                                    if is_turn_player {
                                                        app_state.characters[idx].target_wall_id = None;
                                                    }
                                                    let cur_pos =
                                                        app_state.characters[idx].world_pos;
                                                    let (waypoints, _exact) = app_state
                                                        .maze
                                                        .compute_path_to_point(
                                                            cur_pos,
                                                            world_target,
                                                        );
                                                    if let Some(&last_wp) = waypoints.last() {
                                                        if marker_pos.is_none() {
                                                            marker_pos = Some(last_wp);
                                                        }
                                                    }
                                                    app_state.characters[idx].auto_path =
                                                        waypoints.into();
                                                }
                                                    app_state.click_move_marker = marker_pos;
                                                }
                                            }
                                        }
                                    }
                                }

                                if let Some(h_pos) = vp_resp.hover_pos() {
                                    let r = vp_resp.rect;
                                    let nx = ((h_pos.x - r.min.x) / r.width().max(1.0)) * 2.0 - 1.0;
                                    let ny = 1.0 - ((h_pos.y - r.min.y) / r.height().max(1.0)) * 2.0;
                                    let aspect = (r.width() / r.height().max(1.0)).max(0.1);
                                    let proj = glam::Mat4::perspective_rh(45.0_f32.to_radians(), aspect, 0.1, 600.0);
                                    let cam_target = glam::Vec3::from_array(app_state.cam_pan_offset);
                                    let cam_pos = cam_target
                                        + glam::Vec3::new(
                                            app_state.cam_dist * app_state.cam_pitch.cos() * app_state.cam_yaw.sin(),
                                            app_state.cam_dist * app_state.cam_pitch.sin(),
                                            app_state.cam_dist * app_state.cam_pitch.cos() * app_state.cam_yaw.cos(),
                                        );
                                    let cam_up = glam::Vec3::new(
                                        -app_state.cam_pitch.sin() * app_state.cam_yaw.sin(),
                                        app_state.cam_pitch.cos(),
                                        -app_state.cam_pitch.sin() * app_state.cam_yaw.cos(),
                                    )
                                    .normalize_or_zero();
                                    let view = glam::Mat4::look_at_rh(cam_pos, cam_target, cam_up);
                                    let inv_vp = (proj * view).inverse();
                                    let p_near = inv_vp.project_point3(glam::Vec3::new(nx, ny, 0.0));
                                    let p_far = inv_vp.project_point3(glam::Vec3::new(nx, ny, 1.0));
                                    let dir = (p_far - p_near).normalize_or_zero();
                                    if dir.y.abs() > 1e-4 {
                                        let t = -p_near.y / dir.y;
                                        if t > 0.0 {
                                            let hit = p_near + dir * t;
                                            let ref_pos = app_state.reference_world_pos();
                                            app_state.hover_world_pos = Some((hit.x as f64 + ref_pos.0, hit.z as f64 + ref_pos.1));
                                        }
                                    }
                                }

                                // Gestione Mouse Drag direttamente dentro la finestra GPU 3D:
                                // - Tasto Sinistro: Orbita telecamera 3D
                                // - Tasto Destro: Ruota direzione di marcia del personaggio attivo (o gruppo)
                                // - Tasto Centrale: Pan telecamera
                                let delta = vp_resp.drag_delta();
                                if delta.x != 0.0 || delta.y != 0.0 {
                                    if vp_resp.dragged_by(egui::PointerButton::Primary) {
                                        app_state.cam_yaw -= delta.x * 0.008;
                                        app_state.cam_pitch = (app_state.cam_pitch
                                            + delta.y * 0.008)
                                            .clamp(MIN_CAM_PITCH_RAD, MAX_CAM_PITCH_RAD);
                                    }
                                    if vp_resp.dragged_by(egui::PointerButton::Middle) {
                                        app_state.rotate_target_heading(delta.x * 0.008);
                                    }
                                    if vp_resp.dragged_by(egui::PointerButton::Secondary) {
                                        let forward = -Vec3::new(
                                            app_state.cam_pitch.cos() * app_state.cam_yaw.sin(),
                                            app_state.cam_pitch.sin(),
                                            app_state.cam_pitch.cos() * app_state.cam_yaw.cos(),
                                        )
                                        .normalize_or_zero();
                                        // Vettore up locale della telecamera che rimane continuo anche a pitch = 90° e oltre!
                                        let cam_up = Vec3::new(
                                            -app_state.cam_pitch.sin() * app_state.cam_yaw.sin(),
                                            app_state.cam_pitch.cos(),
                                            -app_state.cam_pitch.sin() * app_state.cam_yaw.cos(),
                                        )
                                        .normalize_or_zero();
                                        let right = forward.cross(cam_up).normalize_or_zero();
                                        let up = right.cross(forward).normalize_or_zero();

                                        let pan_speed = (app_state.cam_dist * 0.0014).max(0.015);
                                        let pan_delta =
                                            (-right * delta.x + up * delta.y) * pan_speed;
                                        app_state.cam_centered_on_maze = false;
                                        app_state.cam_pan_offset[0] += pan_delta.x;
                                        app_state.cam_pan_offset[1] += pan_delta.y;
                                        app_state.cam_pan_offset[2] += pan_delta.z;
                                    }
                                }

                                // Aeroplanino stilizzato sopra la bussola (Yaw / Pitch / Roll)
                                {
                                    let r = vp_resp.rect;
                                    let box_w = 172.0;
                                    let box_h = 116.0;
                                    let box_rect = egui::Rect::from_min_size(
                                        egui::pos2(r.max.x - box_w - 14.0, r.max.y - 315.0),
                                        egui::vec2(box_w, box_h),
                                    );
                                    let painter = ui.painter_at(box_rect);
                                    painter.rect_filled(
                                        box_rect,
                                        6.0,
                                        egui::Color32::from_rgba_unmultiplied(18, 22, 30, 195),
                                    );
                                    painter.rect_stroke(
                                        box_rect,
                                        6.0,
                                        egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(80, 100, 130)),
                                        egui::StrokeKind::Outside,
                                    );
                                    let center = egui::pos2(box_rect.center().x, box_rect.min.y + 36.0);
                                    let roll_rad = app_state.demo_roll_deg.to_radians();
                                    let rot = glam::Mat3::from_euler(
                                        glam::EulerRot::YXZ,
                                        app_state.cam_yaw,
                                        -app_state.cam_pitch,
                                        roll_rad,
                                    );
                                    let proj2d = |v: glam::Vec3| -> egui::Pos2 {
                                        let p = rot * v;
                                        egui::pos2(center.x + p.x * 24.0, center.y - p.y * 24.0)
                                    };
                                    let nose = proj2d(glam::Vec3::new(0.0, 0.0, 1.1));
                                    let tail = proj2d(glam::Vec3::new(0.0, 0.0, -0.9));
                                    let wing_l = proj2d(glam::Vec3::new(-1.0, 0.0, -0.1));
                                    let wing_r = proj2d(glam::Vec3::new(1.0, 0.0, -0.1));
                                    let wing_c = proj2d(glam::Vec3::new(0.0, 0.0, 0.25));
                                    let fin_top = proj2d(glam::Vec3::new(0.0, 0.48, -0.85));
                                    let stroke_body = egui::Stroke::new(2.2_f32, egui::Color32::from_rgb(120, 225, 255));
                                    let stroke_wing = egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(255, 210, 90));
                                    painter.line_segment([tail, nose], stroke_body);
                                    painter.line_segment([wing_l, wing_c], stroke_wing);
                                    painter.line_segment([wing_c, wing_r], stroke_wing);
                                    painter.line_segment([tail, fin_top], stroke_body);
                                    painter.circle_filled(nose, 2.5, egui::Color32::from_rgb(255, 100, 100));

                                    let yaw_deg = app_state.cam_yaw.to_degrees().rem_euclid(360.0);
                                    let pitch_deg = app_state.cam_pitch.to_degrees();
                                    painter.text(
                                        egui::pos2(box_rect.center().x, box_rect.min.y + 76.0),
                                        egui::Align2::CENTER_CENTER,
                                        format!("Y:{:.0}° P:{:.0}° R:{:.0}°", yaw_deg, pitch_deg, app_state.demo_roll_deg),
                                        egui::FontId::monospace(12.5),
                                        egui::Color32::from_rgb(225, 235, 248),
                                    );
                                    let slider_rect = egui::Rect::from_min_size(
                                        egui::pos2(box_rect.min.x + 8.0, box_rect.max.y - 24.0),
                                        egui::vec2(box_w - 16.0, 18.0),
                                    );
                                    ui.put(
                                        slider_rect,
                                        egui::Slider::new(&mut app_state.demo_roll_deg, -30.0..=30.0)
                                            .show_value(false),
                                    );
                                }

                                // Zoom con la rotellina quando il cursore è sopra la vista 3D GPU
                                if vp_resp.hovered() {
                                    if false && app_state.show_hover_wall_id
                                        && last_hover_wall_check.elapsed().as_secs_f32() >= 0.5
                                    {
                                        last_hover_wall_check = std::time::Instant::now();
                                        if let Some(m_pos) = ctx.input(|i| i.pointer.hover_pos()) {
                                            let r = vp_resp.rect;
                                            let nx = ((m_pos.x - r.min.x) / r.width().max(1.0)) * 2.0 - 1.0;
                                            let ny = 1.0 - ((m_pos.y - r.min.y) / r.height().max(1.0)) * 2.0;
                                            let aspect = (r.width() / r.height().max(1.0)).max(0.1);
                                            let proj = glam::Mat4::perspective_rh(
                                                45.0_f32.to_radians(),
                                                aspect,
                                                0.1,
                                                600.0,
                                            );
                                            let cam_target = glam::Vec3::from_array(app_state.cam_pan_offset);
                                            let cam_pos = cam_target
                                                + glam::Vec3::new(
                                                    app_state.cam_dist
                                                        * app_state.cam_pitch.cos()
                                                        * app_state.cam_yaw.sin(),
                                                    app_state.cam_dist * app_state.cam_pitch.sin(),
                                                    app_state.cam_dist
                                                        * app_state.cam_pitch.cos()
                                                        * app_state.cam_yaw.cos(),
                                                );
                                            let cam_up = glam::Vec3::new(
                                                -app_state.cam_pitch.sin() * app_state.cam_yaw.sin(),
                                                app_state.cam_pitch.cos(),
                                                -app_state.cam_pitch.sin() * app_state.cam_yaw.cos(),
                                            )
                                            .normalize_or_zero();
                                            let view = glam::Mat4::look_at_rh(
                                                cam_pos,
                                                cam_target,
                                                cam_up,
                                            );
                                            let inv_vp = (proj * view).inverse();
                                            let p_near = inv_vp.project_point3(glam::Vec3::new(nx, ny, 0.0));
                                            let p_far = inv_vp.project_point3(glam::Vec3::new(nx, ny, 1.0));
                                            let dir = (p_far - p_near).normalize_or_zero();
                                            if dir.y.abs() > 1e-4 {
                                                let t = (0.0 - p_near.y) / dir.y;
                                                if t > 0.0 {
                                                    let hit = p_near + dir * t;
                                                    let ref_pos = app_state.reference_world_pos();
                                                    let wx = hit.x as f64 + ref_pos.0;
                                                    let wz = hit.z as f64 + ref_pos.1;
                                                    app_state.hover_world_pos = Some((wx, wz));
                                                    hover_wall_id = app_state
                                                        .maze
                                                        .walls
                                                        .iter()
                                                        .min_by(|a, b| {
                                                            let ax = (a.min_x + a.max_x) * 0.5 - wx;
                                                            let az = (a.min_z + a.max_z) * 0.5 - wz;
                                                            let bx = (b.min_x + b.max_x) * 0.5 - wx;
                                                            let bz = (b.min_z + b.max_z) * 0.5 - wz;
                                                            (ax * ax + az * az)
                                                                .partial_cmp(&(bx * bx + bz * bz))
                                                                .unwrap_or(std::cmp::Ordering::Equal)
                                                        })
                                                        .map(|w| w.wall_id);
                                                }
                                            }
                                        }
                                    }
                                    let scroll_y =
                                        ctx.input(|i| i.smooth_scroll_delta.y);
                                    if scroll_y.abs() > 0.01 {
                                        let (min_d, max_d) = app_state
                                            .zoom_limits(gpu_viewport.width, gpu_viewport.height);
                                        let zoom_factor = (app_state.cam_dist * 0.10).max(0.35);
                                        app_state.cam_dist = (app_state.cam_dist
                                            - scroll_y * 0.015 * zoom_factor)
                                            .clamp(min_d, max_d);
                                    }
                                }
                            }) {
                                app_state.gpu_win.pos = [
                                    resp.response.rect.min.x,
                                    resp.response.rect.min.y,
                                ];
                                app_state.gpu_win.size = [
                                    resp.response.rect.width(),
                                    resp.response.rect.height(),
                                ];
                            }

                            if let Some(door_msg) = app_state
                                .maze
                                .nearby_door_prompt(app_state.reference_world_pos())
                            {
                                egui::Area::new(egui::Id::new("door_proximity_prompt"))
                                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 18.0))
                                    .interactable(false)
                                    .show(&egui_ctx, |ui| {
                                        egui::Frame::popup(ui.style())
                                            .fill(egui::Color32::from_rgba_unmultiplied(20, 24, 34, 225))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    egui::RichText::new(door_msg)
                                                        .color(egui::Color32::from_rgb(255, 220, 120))
                                                        .strong()
                                                        .size(15.0),
                                                );
                                            });
                                    });
                            }

                            if let Some((ref msg, started_at)) = special_painting_toast {
                                if started_at.elapsed().as_secs_f32() < 3.0 {
                                    egui::Window::new("✨ Quadro Speciale")
                                        .collapsible(false)
                                        .resizable(false)
                                        .anchor(egui::Align2::CENTER_CENTER, [0.0, -70.0])
                                        .show(ctx, |ui| {
                                            ui.label(
                                                egui::RichText::new(msg)
                                                    .size(18.0)
                                                    .strong(),
                                            );
                                        });
                                } else {
                                    special_painting_toast = None;
                                }
                            }

                            if let Some((next_idx, started_at)) = pending_turn_switch {
                                let rem = (3.0 - started_at.elapsed().as_secs_f32()).max(0.0);
                                egui::Window::new("⏸️ Passi Esauriti")
                                    .collapsible(false)
                                    .resizable(false)
                                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                                    .show(ctx, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "Passi sotto 10! Ricarica completata — turno a Giocatore {} tra {:.1}s...",
                                                next_idx + 1,
                                                rem
                                            ))
                                            .size(18.0)
                                            .strong(),
                                        );
                                    });
                            }

                            if confirm_new_maze_modal {
                                egui::Window::new("⚠️ Labirinto già esistente")
                                    .collapsible(false)
                                    .resizable(false)
                                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                                    .show(ctx, |ui| {
                                        ui.label("Esiste già un labirinto attivo.");
                                        ui.label("Vuoi salvare prima un backup o riscriverlo da nuovo?");
                                        ui.add_space(4.0);
                                        ui.label(
                                            egui::RichText::new(
                                                "Nota: non viene eseguito alcun backup automatico; per ora è compito dell'utente salvare.",
                                            )
                                            .small()
                                            .weak(),
                                        );
                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            let mut do_generate = false;
                                            if ui.button("💾 Salva Backup Prima").clicked() {
                                                app_state.save_to_named_file();
                                                do_generate = true;
                                            }
                                            if ui.button("🎲 Riscrivi da Nuovo").clicked() {
                                                do_generate = true;
                                            }
                                            if ui.button("Annulla").clicked() {
                                                confirm_new_maze_modal = false;
                                            }
                                            if do_generate {
                                                let new_seed = (std::time::SystemTime::now()
                                                    .duration_since(std::time::UNIX_EPOCH)
                                                    .map(|d| d.as_nanos() as u64)
                                                    .unwrap_or(98765))
                                                    ^ (app_state.maze.seed.wrapping_mul(6364136223846793005));
                                                if app_state.characters.len() >= 2 && (new_seed & 1) == 1 {
                                                    app_state.characters.swap(0, 1);
                                                    skeletons.swap(0, 1);
                                                }
                                                let start_pos = app_state.reference_world_pos();
                                                app_state.origin_pos = start_pos;
                                                app_state.origin_is_set = true;
                                                app_state.maze.generate(start_pos, new_seed);
                                                for ch in &mut app_state.characters {
                                                    ch.heading_yaw = 0.0;
                                                    ch.world_pos = (
                                                        start_pos.0 + ch.default_offset.0,
                                                        start_pos.1 + ch.default_offset.1,
                                                    );
                                                    ch.blocked_by_obstacle = false;
                                                    ch.ariadne_trail = vec![ch.world_pos];
                                                    ch.auto_path.clear();
                                                }
                                                app_state.pebbles.clear();
                                                app_state.set_top_down_maze_view(
                                                    gpu_viewport.width,
                                                    gpu_viewport.height,
                                                );
                                                confirm_new_maze_modal = false;
                                            }
                                        });
                                    });
                            }

                            if let Some((ref msg, started_at)) = special_painting_toast {
                                if started_at.elapsed().as_secs_f32() < 3.0 {
                                    egui::Window::new("✨ Quadro Speciale")
                                        .collapsible(false)
                                        .resizable(false)
                                        .anchor(egui::Align2::CENTER_CENTER, [0.0, -70.0])
                                        .show(ctx, |ui| {
                                            ui.label(
                                                egui::RichText::new(msg)
                                                    .size(18.0)
                                                    .strong(),
                                            );
                                        });
                                } else {
                                    special_painting_toast = None;
                                }
                            }

                            if let Some((next_idx, started_at)) = pending_turn_switch {
                                if started_at.elapsed().as_secs_f32() >= 3.0 {
                                    let min_budget = app_state.min_steps_budget.max(1);
                                    if next_idx < app_state.characters.len() {
                                        app_state.characters[next_idx].steps_available =
                                            app_state.characters[next_idx].steps_available.max(min_budget);
                                        app_state.current_turn_player_idx = next_idx;
                                    }
                                    app_state.last_turn_event = None;
                                    pending_turn_switch = None;
                                }
                            }

                            let cur_active_player_idx = match app_state.active_target {
                                ControlTarget::Character(idx) => idx,
                                ControlTarget::All => app_state.current_turn_player_idx,
                            };
                            if cur_active_player_idx != prev_active_player_idx {
                                app_state.switch_player_view(
                                    prev_active_player_idx,
                                    cur_active_player_idx,
                                );
                                prev_active_player_idx = cur_active_player_idx;
                            }

                            if show_help_window {
                                egui::Window::new("❓ Help — Comandi Rapidi")
                                    .collapsible(false)
                                    .resizable(false)
                                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                                    .show(&egui_ctx, |ui| {
                                        ui.label("• Frecce SU / GIÙ: avanza / inverti marcia");
                                        ui.label("• Frecce SINISTRA / DESTRA: ruota a scatti di 45°");
                                        ui.label("• 1..4: modalità animazione (Idle, Walk, Run, Jump)");
                                        ui.label("• Spazio / F: apri porta o abbatti muro");
                                        ui.label("• X: demolisci muro vicino (non porte)");
                                        ui.label("• B: costruisci muro standard davanti");
                                        ui.label("• C: vista personaggio | Shift+C: vista labirinto dall'alto");
                                        ui.label("• W / S / A / D / Q / Z: zoom, pitch, yaw camera");
                                        ui.label("• R: reset camera | P: pausa");
                                        ui.label("• H: apri/chiudi questo Help | Esc: chiudi Help (o esci)");
                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.strong("🎨 Gioco dei Quadri (a turni, senza timer):");
                                        ui.label("• Nel labirinto sono nascosti quadri di valore da 10 a 1000 monete.");
                                        ui.label("• Puoi esplorare liberamente cliccando sul terreno (non attiva il turno).");
                                        ui.label("• Per fare la tua mossa, digita il numero di muro (+ i/e) in 'Vai al Muro' e premi Invio.");
                                        ui.label("• Se il muro nasconde un quadro, questo appare per sempre con valore e numero giocatore.");
                                        ui.label("• I muri già visitati mostrano una barra ciano in alto e non possono essere riscelti.");
                                        ui.label("• Vince chi accumula più monete quando non restano più quadri disponibili.");
                                        ui.add_space(6.0);
                                        if ui.button("Chiudi [Esc]").clicked() {
                                            show_help_window = false;
                                        }
                                    });
                            }
                        });

                        egui_state.handle_platform_output(&window, full_output.platform_output);

                        // Ridimensiona la texture offscreen del viewport GPU se la finestra egui è stata ridimensionata
                        gpu_viewport.ensure_size(
                            &device,
                            &mut egui_renderer,
                            desired_vp_size.0,
                            desired_vp_size.1,
                        );

                        // 4. Aggiorna matrice telecamera 3D in base alle dimensioni del viewport GPU interno a egui
                        let vp_w = gpu_viewport.width as f32;
                        let vp_h = gpu_viewport.height.max(1) as f32;
                        let aspect = vp_w / vp_h;
                        let (_, max_zoom_far) =
                            app_state.zoom_limits(gpu_viewport.width, gpu_viewport.height);
                        let far_plane = (max_zoom_far * 3.0).max(600.0);
                        let proj = Mat4::perspective_rh(FOV_Y_RAD, aspect, 0.25, far_plane);
                        let cam_target = Vec3::from_array(app_state.cam_pan_offset);
                        let cam_pos = cam_target
                            + Vec3::new(
                                app_state.cam_dist
                                    * app_state.cam_pitch.cos()
                                    * app_state.cam_yaw.sin(),
                                app_state.cam_dist * app_state.cam_pitch.sin(),
                                app_state.cam_dist
                                    * app_state.cam_pitch.cos()
                                    * app_state.cam_yaw.cos(),
                            );
                        // Vettore UP sferico della telecamera: evita il gimbal-lock a 90° esatti (π/2)
                        // permettendo una visione perfettamente perpendicolare dall'alto su tutto il labirinto (e anche un po' oltre i 90°!)
                        let cam_up = Vec3::new(
                            -app_state.cam_pitch.sin() * app_state.cam_yaw.sin(),
                            app_state.cam_pitch.cos(),
                            -app_state.cam_pitch.sin() * app_state.cam_yaw.cos(),
                        )
                        .normalize_or_zero();
                        let roll_rad = app_state.demo_roll_deg.clamp(-30.0, 30.0).to_radians();
                        let cam_fwd = (cam_target - cam_pos).normalize_or_zero();
                        let cam_up_rolled = glam::Quat::from_axis_angle(cam_fwd, roll_rad) * cam_up;
                        let view = Mat4::look_at_rh(cam_pos, cam_target, cam_up_rolled);
                        let view_proj = proj * view;

                        let cam_u = CameraUniform {
                            view_proj: view_proj.to_cols_array_2d(),
                            camera_pos: [cam_pos.x, cam_pos.y, cam_pos.z, 1.0],
                            ref_xz: [ref_world_pos.0 as f32, ref_world_pos.1 as f32, 0.0, 0.0],
                        };
                        queue.write_buffer(&camera_buffer, 0, bytemuck::cast_slice(&[cam_u]));

                        // 5. Costruisce l'HUD GPU:
                        //    - Bussola + 4 Distanze in basso a destra del viewport GPU
                        //    - (Opzionale) Rettangolino Azzurro/Rosso + Distanza all'uscita in alto a sinistra
                        let dx = ref_world_pos.0 - app_state.origin_pos.0;
                        let dz = ref_world_pos.1 - app_state.origin_pos.1;
                        let north_m = dz.max(0.0);
                        let south_m = (-dz).max(0.0);
                        let east_m = dx.max(0.0);
                        let west_m = (-dx).max(0.0);

                        hud_vertices.clear();
                        append_hud_compass_with_distances(
                            &courier_atlas,
                            vp_w,
                            vp_h,
                            scale_factor,
                            ref_heading_yaw,
                            app_state.cam_yaw,
                            north_m,
                            south_m,
                            east_m,
                            west_m,
                            &mut hud_vertices,
                        );
                        if app_state.maze.show_direction_exit_aid {
                            append_hud_direction_exit_aid(
                                &courier_atlas,
                                vp_w,
                                vp_h,
                                scale_factor,
                                can_reach_exit,
                                dist_to_exit_m,
                                &mut hud_vertices,
                            );
                        }

                        if hud_vertices.len() > max_hud_vertices {
                            hud_vertices.truncate(max_hud_vertices);
                        }
                        queue.write_buffer(
                            &hud_vertex_buffer,
                            0,
                            bytemuck::cast_slice(&hud_vertices),
                        );

                        // 6. Render pass 1: Renderizza la scena 3D + Bussola dentro la texture offscreen `gpu_viewport`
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
                        let window_surface_view = output
                            .texture
                            .create_view(&wgpu::TextureViewDescriptor::default());

                        let mut encoder =
                            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("Metal Render Encoder"),
                            });

                        {
                            let (color_view, resolve_target, active_depth_view) =
                                if app_state.use_msaa {
                                    (
                                        &gpu_viewport.msaa_color_view_4x,
                                        Some(&gpu_viewport.color_view_1x),
                                        &gpu_viewport.depth_view_4x,
                                    )
                                } else {
                                    (
                                        &gpu_viewport.color_view_1x,
                                        None,
                                        &gpu_viewport.depth_view_1x,
                                    )
                                };

                            let (ground_pipe, solid_pipe, instanced_pipe, hud_pipe, line_pipe) =
                                if app_state.use_msaa {
                                    (
                                        &ground_pipeline_4x,
                                        &solid_pipeline_4x,
                                        &render_pipeline_4x,
                                        &hud_pipeline_4x,
                                        &line_pipeline_4x,
                                    )
                                } else {
                                    (
                                        &ground_pipeline_1x,
                                        &solid_pipeline_1x,
                                        &render_pipeline_1x,
                                        &hud_pipeline_1x,
                                        &line_pipeline_1x,
                                    )
                                };

                            let mut rpass =
                                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                    label: Some("Offscreen 3D Viewport Render Pass"),
                                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                        view: color_view,
                                        resolve_target,
                                        ops: wgpu::Operations {
                                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                                r: 0.035,
                                                g: 0.042,
                                                b: 0.055,
                                                a: 1.0,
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

                            if app_state.show_grass_tiles {
                                rpass.set_pipeline(ground_pipe);
                                rpass.set_bind_group(0, &camera_bind_group, &[]);
                                rpass.set_bind_group(1, &grass_bind_group, &[]);
                                rpass.set_vertex_buffer(0, ground_vertex_buffer.slice(..));
                                rpass.draw(0..6, 0..1);
                            }

                            if !line_vertices.is_empty() {
                            if line_vertices.len() > max_line_vertices {
                                line_vertices.truncate(max_line_vertices);
                            }
                            queue.write_buffer(
                                &line_vertex_buffer,
                                0,
                                bytemuck::cast_slice(&line_vertices),
                            );
                        }
                        if !solid_vertices.is_empty() {
                                rpass.set_pipeline(solid_pipe);
                                rpass.set_bind_group(0, &camera_bind_group, &[]);
                                rpass.set_bind_group(1, &brick_bind_group, &[]);
                                rpass.set_vertex_buffer(0, solid_vertex_buffer.slice(..));
                                rpass.draw(0..solid_vertices.len() as u32, 0..1);
                            }

                        if !line_vertices.is_empty() {
                                rpass.set_pipeline(line_pipe);
                                rpass.set_bind_group(0, &camera_bind_group, &[]);
                                rpass.set_vertex_buffer(0, line_vertex_buffer.slice(..));
                                rpass.draw(0..line_vertices.len() as u32, 0..1);
                            }

                            rpass.set_pipeline(instanced_pipe);
                            rpass.set_bind_group(0, &camera_bind_group, &[]);
                            rpass.set_vertex_buffer(0, vertex_buffer.slice(..));
                            rpass.set_vertex_buffer(1, instance_buffer.slice(..));
                            rpass.set_index_buffer(
                                index_buffer.slice(..),
                                wgpu::IndexFormat::Uint16,
                            );
                            rpass.draw_indexed(0..num_indices, 0, 0..instances.len() as u32);

                            if !hud_vertices.is_empty() {
                                rpass.set_pipeline(hud_pipe);
                                rpass.set_bind_group(0, &hud_bind_group, &[]);
                                rpass.set_vertex_buffer(0, hud_vertex_buffer.slice(..));
                                rpass.draw(0..hud_vertices.len() as u32, 0..1);
                            }
                        }

                        // 7. Render pass 2: Disegna il desktop egui con tutte le finestre flottanti sulla surface principale
                        let tris = egui_ctx
                            .tessellate(full_output.shapes, full_output.pixels_per_point);
                        let screen_descriptor = egui_wgpu::ScreenDescriptor {
                            size_in_pixels: [config.width, config.height],
                            pixels_per_point: full_output.pixels_per_point,
                        };

                        for (id, image_delta) in &full_output.textures_delta.set {
                            egui_renderer.update_texture(&device, &queue, *id, image_delta);
                        }
                        egui_renderer.update_buffers(
                            &device,
                            &queue,
                            &mut encoder,
                            &tris,
                            &screen_descriptor,
                        );

                        {
                            let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("egui Main Window Render Pass"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &window_surface_view,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(wgpu::Color {
                                            r: 0.07,
                                            g: 0.08,
                                            b: 0.10,
                                            a: 1.0,
                                        }),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                            });
                            let mut rpass_static = rpass.forget_lifetime();
                            egui_renderer.render(&mut rpass_static, &tris, &screen_descriptor);
                        }

                        for id in &full_output.textures_delta.free {
                            egui_renderer.free_texture(id);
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
                }
            }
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
        }
        })
        .expect("Errore durante l'esecuzione dell'event loop");
}
