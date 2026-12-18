use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Response, Server};

const DASHBOARD_HTML: &str = include_str!("../assets/dashboard.html");
const ITEM_NAMES_SEED: &str = include_str!("../assets/item_names_seed.json");
const RECIPES_CATALOG_JSON: &str = include_str!("../assets/recipes_catalog.json");

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Default)]
struct RunMeta {
    andar: Option<i64>,
    is_kuudra: i64,
    weapons_by_nick: HashMap<String, String>,
}

struct ProcessorState {
    active_runs: HashMap<String, RunMeta>,
    acct_to_pid: HashMap<String, String>,
    weapon_by_pid: HashMap<String, String>,
    last_pid: Option<String>,
    prev_stock_by_pid: HashMap<String, HashMap<String, f64>>,
    last_maint_by_pid: HashMap<String, i64>,
    alerted_run_ids: HashSet<String>,
    last_run_err_by_key: HashMap<String, i64>,
    recent_dg_drops: HashMap<String, i64>,
    last_snap_by_pid: HashMap<String, (i64, i64)>,
    last_prune_at: i64,
    db_path: PathBuf,
    names_cache: HashMap<String, String>,
    tg_cfg: Arc<Mutex<crate::telegram::TelegramConfig>>,
}

fn is_high_gem(id: &str) -> bool {
    let l = id.to_lowercase();
    l.contains("flawless") || l.contains("perfect") || l.contains("impecavel") || l.contains("perfeita")
}

fn is_essence(id: &str) -> bool {
    let l = id.to_lowercase();
    l.contains("essencia") || l.contains("essence")
}

fn is_equipment_or_rare(id: &str) -> bool {
    let l = id.to_lowercase();
    if l.starts_with("ench_") || l == "string" || l == "coal" || l == "bone" || l == "rotten_flesh" {
        return false;
    }
    const EXACT_TOKENS: &[&str] = &[
        "espada", "sword", "arco", "bow", "cajado", "staff", "wand", "armadura",
        "elmo", "helmet", "capacete", "peitoral", "chestplate", "calca", "calcas", "leggings",
        "bota", "botas", "boots", "talisma", "anel", "ring", "colar", "necklace", "luva", "luvas",
        "glove", "gloves", "cinto", "belt", "capa", "cloak", "broca", "drill", "picareta",
        "pickaxe", "machado", "enxada", "pet", "crimson", "terror", "aurora", "fervor",
        "hollow", "necron", "storm", "goldor", "maxor", "hyperion", "terminator",
        "scroll", "nucleo", "handle", "livro", "runa"
    ];
    l.split('_').any(|tok| EXACT_TOKENS.contains(&tok))
}

fn is_kuudra_relevant_drop(id: &str) -> bool {
    if is_essence(id) {
        return false;
    }
    let l = id.to_lowercase();
    if l.contains("chave") || l.contains("key") {
        return false;
    }
    is_equipment_or_rare(id)
}

fn is_catacumba_relevant_drop(id: &str) -> bool {
    let l = id.to_lowercase();
    // Ignora o que sempre vem ou volta comum nas Catacumbas: Essência de Morto-Vivo, Chaves e Ouro
    if l == "essence_undead"
        || l == "essencia_morto_vivo"
        || (l.contains("essenc") && (l.contains("undead") || l.contains("morto")))
        || l.contains("chave")
        || l.contains("key")
        || l == "ouro"
        || l == "gold"
        || l == "coins"
    {
        return false;
    }
    // Qualquer outro drop das Catacumbas (outras essências raras, armas, armaduras, livros, núcleos, etc.) gera alerta!
    true
}

fn is_nota_below_s_plus(nota: Option<&str>) -> bool {
    match nota {
        Some(n) => {
            let trimmed = n.trim();
            !trimmed.is_empty() && trimmed.to_uppercase() != "S+"
        }
        None => false,
    }
}

fn format_dg_title(is_k: i64, raw_a: i64) -> String {
    if is_k != 0 {
        let ka = if raw_a > 10 { raw_a - 10 } else { raw_a };
        let tier = match ka {
            1 => " (Básico)",
            2 => " (Quente)",
            3 => " (Ardente)",
            4 => " (Feroz)",
            5 => " (Infernal)",
            _ => "",
        };
        format!("Kuudra Andar {}{}", ka, tier)
    } else {
        format!("Catacumbas Andar {}", raw_a)
    }
}

fn is_chat_packet(url: &str, sse_type: &str, data: &Value) -> bool {
    let ul = url.to_lowercase();
    if ul.contains("/chat") || ul.contains("/mensagem") || ul.contains("/sussurro") {
        return true;
    }
    let tl = sse_type.to_lowercase();
    if tl.contains("chat") || tl.contains("sussurro") || tl.contains("whisper") || tl == "pm" || tl.contains("fala") {
        return true;
    }
    let has_explicit_err = data.get("erro").is_some()
        || data.get("error").is_some()
        || data.get("ok").and_then(|v| v.as_bool()) == Some(false);
    if !has_explicit_err {
        for sender_key in ["autor", "de", "remetente", "nick", "jogador", "sender", "from"] {
            if data.get(sender_key).is_some() {
                return true;
            }
        }
    }
    false
}

fn extract_error_message(data: &Value, allow_generic_msg: bool) -> Option<String> {
    for key in ["erro", "error", "motivo", "reason", "detail"] {
        if let Some(s) = data.get(key).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    if allow_generic_msg {
        for key in ["mensagem", "msg", "aviso", "message"] {
            if let Some(s) = data.get(key).and_then(|v| v.as_str()) {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
        }
    }
    None
}

fn is_run_blocking_text(msg: &str) -> bool {
    let l = msg.to_lowercase();
    const KEYWORDS: &[&str] = &[
        "sem chave", "falta chave", "chave insuficiente", "precisa de chave", "não tem chave", "nao tem chave",
        "sem dinheiro", "sem ouro", "ouro insuficiente", "dinheiro insuficiente", "saldo insuficiente",
        "moedas insuficientes", "não tem ouro", "nao tem ouro", "falta ouro", "falta dinheiro",
        "não pode iniciar", "nao pode iniciar", "não foi possível iniciar", "nao foi possivel iniciar",
        "não pode continuar", "nao pode continuar", "falha ao iniciar", "corrida cancelada",
        "run cancelada", "grupo cancelado", "party cancelada", "saiu do grupo", "expulso do grupo",
        "sem membros", "membro offline", "membro desconect", "nível insuficiente", "nivel insuficiente",
        "requisito", "chave do kuudra", "chave da catacumba"
    ];
    KEYWORDS.iter().any(|k| l.contains(k))
}

fn maybe_alert_run_block(st: &mut ProcessorState, acct_label: &str, reason: &str, captured_at: i64) {
    let want_dg = st
        .tg_cfg
        .lock()
        .map(|g| g.any_channel_enabled() && g.alert_dg)
        .unwrap_or(false);
    if !want_dg {
        return;
    }
    let norm_reason: String = reason.trim().to_lowercase().chars().take(80).collect();
    let key = format!("{}|{}", acct_label, norm_reason);
    let last = st.last_run_err_by_key.get(&key).copied().unwrap_or(0);
    // Cooldown de 10 minutos apenas para o MESMO motivo repetido (outros avisos passam na hora)
    if captured_at - last < 600_000 {
        return;
    }
    if st.last_run_err_by_key.len() > 200 {
        st.last_run_err_by_key.clear();
    }
    st.last_run_err_by_key.insert(key, captured_at);
    crate::telegram::send_alert_rich_async(
        &st.tg_cfg,
        "🚨 Problema na Run — Não foi possível continuar".into(),
        format!("Conta: {}\nMotivo: {}", acct_label, reason.trim()),
        0xEF4444,
    );
}

pub fn start_embedded_server(
    data_dir: PathBuf,
    port: u16,
    tg_cfg: Arc<Mutex<crate::telegram::TelegramConfig>>,
) {
    // Se já houver um servidor respondendo na porta 8765, reaproveita sem conflito
    if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
        return;
    }

    thread::spawn(move || {
        let _ = std::fs::create_dir_all(&data_dir);
        let db_path = data_dir.join("blockidle.sqlite");
        let conn = match Connection::open(&db_path) {
            Ok(c) => c,
            Err(_) => return,
        };
        init_db(&conn);
        prune_database(&conn, &db_path, true);

        let names_cache = load_names_map(&conn);
        let mut proc_state = ProcessorState {
            active_runs: HashMap::new(),
            acct_to_pid: HashMap::new(),
            weapon_by_pid: HashMap::new(),
            last_pid: None,
            prev_stock_by_pid: HashMap::new(),
            last_maint_by_pid: HashMap::new(),
            alerted_run_ids: HashSet::new(),
            last_run_err_by_key: HashMap::new(),
            recent_dg_drops: HashMap::new(),
            last_snap_by_pid: HashMap::new(),
            last_prune_at: now_ms(),
            db_path: db_path.clone(),
            names_cache,
            tg_cfg,
        };

        if let Ok(mut st) = conn.prepare("SELECT player_id, name FROM players") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for r in rows.flatten() {
                    proc_state.acct_to_pid.insert(r.1, r.0);
                }
            }
        }

        let shared = Arc::new(Mutex::new((conn, proc_state)));
        let addr = format!("127.0.0.1:{}", port);
        let server = match Server::http(&addr) {
            Ok(s) => s,
            Err(_) => return,
        };

        for mut req in server.incoming_requests() {
            let method = req.method().clone();
            let raw_url = req.url().to_string();
            let parsed = url::Url::parse(&format!("http://127.0.0.1{}", raw_url))
                .unwrap_or_else(|_| url::Url::parse("http://127.0.0.1/").unwrap());
            let path = parsed.path().to_string();
            let query: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

            if method == Method::Options {
                let _ = req.respond(cors_empty(204));
                continue;
            }

            if method == Method::Get && (path == "/" || path == "/index.html") {
                let hdr = Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap();
                let _ = req.respond(Response::from_string(DASHBOARD_HTML).with_header(hdr));
                continue;
            }

            if method == Method::Get && path == "/api/recipes" {
                let resp = Response::from_string(RECIPES_CATALOG_JSON)
                    .with_status_code(200)
                    .with_header(Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap())
                    .with_header(Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap());
                let _ = req.respond(resp);
                continue;
            }

            if method == Method::Get && path == "/api/health" {
                let body = json!({ "ok": true, "engine": "rust-native", "now": now_ms() });
                let _ = req.respond(json_resp(200, &body));
                continue;
            }

            if method == Method::Post && path == "/ingest" {
                let mut buf = String::new();
                let _ = req.as_reader().read_to_string(&mut buf);
                if let Ok(mut body) = serde_json::from_str::<Value>(&buf) {
                    let top_acct = body
                        .get("accountName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if let Ok(mut guard) = shared.lock() {
                        let (ref conn, ref mut st) = *guard;
                        if let Some(arr) = body.get_mut("packets").and_then(|v| v.as_array_mut()) {
                            for item in arr.iter_mut() {
                                if !top_acct.is_empty() {
                                    if let Some(obj) = item.as_object_mut() {
                                        obj.entry("accountName").or_insert_with(|| Value::String(top_acct.clone()));
                                    }
                                }
                                ingest_packet(conn, st, item);
                            }
                        } else {
                            ingest_packet(conn, st, &body);
                        }
                    }
                    let _ = req.respond(json_resp(200, &json!({ "ok": true })));
                } else {
                    let _ = req.respond(json_resp(400, &json!({ "ok": false })));
                }
                continue;
            }

            let resp_val = if let Ok(guard) = shared.lock() {
                let (ref conn, _) = *guard;
                match (method, path.as_str()) {
                    (Method::Get, "/api/players") => Some(handle_players(conn)),
                    (Method::Get, "/api/summary") => Some(handle_summary(conn)),
                    (Method::Get, "/api/metrics/current") => Some(handle_current(conn, &query)),
                    (Method::Get, "/api/metrics/inventory") => Some(handle_inventory(conn, &query)),
                    (Method::Get, "/api/craft/context") => Some(handle_craft_context(conn, &query)),
                    (Method::Get, "/api/metrics/farm") => Some(handle_farm(conn, &query)),
                    (Method::Get, "/api/metrics/dungeons") => Some(handle_dungeons(conn, &query)),
                    (Method::Get, "/api/metrics/combat") => Some(handle_combat(conn, &query)),
                    _ => None,
                }
            } else {
                None
            };

            if let Some(val) = resp_val {
                let _ = req.respond(json_resp(200, &val));
            } else {
                let _ = req.respond(json_resp(404, &json!({ "error": "Not found" })));
            }
        }
    });
}

fn cors_empty(code: u16) -> Response<std::io::Empty> {
    Response::empty(code)
        .with_header(Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap())
        .with_header(Header::from_bytes(&b"Access-Control-Allow-Methods"[..], &b"GET, POST, OPTIONS"[..]).unwrap())
        .with_header(Header::from_bytes(&b"Access-Control-Allow-Headers"[..], &b"Content-Type"[..]).unwrap())
}

fn json_resp(code: u16, val: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
    let s = serde_json::to_vec(val).unwrap_or_default();
    Response::from_data(s)
        .with_status_code(code)
        .with_header(Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap())
        .with_header(Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap())
}

fn init_db(conn: &Connection) {
    let _ = conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 10000;
         CREATE TABLE IF NOT EXISTS raw_packets (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           captured_at INTEGER NOT NULL,
           transport TEXT NOT NULL,
           method TEXT, url TEXT, status INTEGER, format TEXT, event_name TEXT, top_keys TEXT,
           payload_size INTEGER NOT NULL, payload_json TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS state_snapshots (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           player_id TEXT,
           captured_at INTEGER NOT NULL,
           source_url TEXT, area TEXT, camada TEXT, bosque TEXT,
           ouro REAL, banco_saldo REAL, magic_find REAL, velocidade REAL,
           estado_json TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_state_snapshots_captured_at ON state_snapshots(captured_at DESC);
         CREATE INDEX IF NOT EXISTS idx_state_snapshots_player_at ON state_snapshots(player_id, captured_at DESC);
         CREATE TABLE IF NOT EXISTS farm_events (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           player_id TEXT,
           recorded_at INTEGER NOT NULL,
           area TEXT, event_type TEXT NOT NULL, item_id TEXT NOT NULL, qty REAL NOT NULL, xp REAL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_farm_events_recorded_at ON farm_events(recorded_at);
         CREATE TABLE IF NOT EXISTS bazar_prices (
           item_id TEXT PRIMARY KEY,
           compra REAL, venda REAL, volume REAL, updated_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS item_names (
           item_id TEXT PRIMARY KEY,
           name_pt TEXT NOT NULL, updated_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS combat_hits (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           player_id TEXT,
           recorded_at INTEGER NOT NULL,
           area TEXT, weapon_id TEXT, dano REAL NOT NULL,
           critico INTEGER NOT NULL DEFAULT 0, is_magic INTEGER NOT NULL DEFAULT 0, is_bow INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_combat_hits_recorded_at ON combat_hits(recorded_at);
         CREATE TABLE IF NOT EXISTS dungeon_runs (
           corrida_id TEXT PRIMARY KEY,
           player_id TEXT,
           finished_at INTEGER NOT NULL,
           andar INTEGER, is_kuudra INTEGER NOT NULL DEFAULT 0, ok INTEGER NOT NULL DEFAULT 1,
           nota TEXT, tempo_ms INTEGER, mortes INTEGER DEFAULT 0, xp REAL DEFAULT 0, ouro REAL DEFAULT 0,
           itens_json TEXT, jogadores_json TEXT
         );
         CREATE TABLE IF NOT EXISTS players (
           player_id TEXT PRIMARY KEY,
           name TEXT NOT NULL,
           updated_at INTEGER NOT NULL
         );",
    );

    for tbl in ["state_snapshots", "farm_events", "combat_hits", "dungeon_runs"] {
        let _ = conn.execute(&format!("ALTER TABLE {} ADD COLUMN player_id TEXT", tbl), []);
    }

    let cnt: i64 = conn
        .query_row("SELECT COUNT(*) FROM item_names", [], |r| r.get(0))
        .unwrap_or(0);
    if cnt == 0 {
        if let Ok(seed) = serde_json::from_str::<Vec<Value>>(ITEM_NAMES_SEED) {
            let ts = now_ms();
            let _ = conn.execute("BEGIN", []);
            for it in seed {
                if let (Some(id), Some(nm)) = (it.get("item_id").and_then(|v| v.as_str()), it.get("name_pt").and_then(|v| v.as_str())) {
                    let _ = conn.execute(
                        "INSERT OR IGNORE INTO item_names (item_id, name_pt, updated_at) VALUES (?1, ?2, ?3)",
                        params![id, nm, ts],
                    );
                }
            }
            let _ = conn.execute("COMMIT", []);
        }
    }
}

fn prune_database(conn: &Connection, db_path: &PathBuf, allow_vacuum: bool) {
    let now = now_ms();
    let cutoff_48h = now - 48 * 3_600_000;
    let cutoff_7d = now - 7 * 24 * 3_600_000;

    let _ = conn.execute("DELETE FROM raw_packets", []);
    let _ = conn.execute(
        "DELETE FROM state_snapshots
         WHERE captured_at < ?1
           AND id NOT IN (SELECT MAX(id) FROM state_snapshots GROUP BY player_id)",
        params![cutoff_48h],
    );
    let _ = conn.execute("DELETE FROM farm_events WHERE recorded_at < ?1", params![cutoff_7d]);
    let _ = conn.execute("DELETE FROM combat_hits WHERE recorded_at < ?1", params![cutoff_7d]);
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");

    if allow_vacuum {
        let size_bytes = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
        if size_bytes > 80 * 1024 * 1024 {
            let _ = conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }
}

fn load_names_map(conn: &Connection) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(mut st) = conn.prepare("SELECT item_id, name_pt FROM item_names") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (k, v) in rows.flatten() {
                map.insert(k, v);
            }
        }
    }
    map
}

fn fmt_item_name(id: &str, map: &HashMap<String, String>) -> String {
    if id.is_empty() {
        return "—".to_string();
    }
    if let Some(n) = map.get(id) {
        return n.clone();
    }
    id.replace('_', " ")
}

fn ingest_packet(conn: &Connection, st: &mut ProcessorState, pkt: &Value) {
    let captured_at = pkt.get("capturedAt").and_then(|v| v.as_i64()).unwrap_or_else(now_ms);
    let url = pkt.get("url").and_then(|v| v.as_str()).unwrap_or("");
    let transport = pkt.get("transport").and_then(|v| v.as_str()).unwrap_or("unknown");
    let acct_name = pkt.get("accountName").and_then(|v| v.as_str()).unwrap_or("").trim();
    let data = match pkt.get("data") {
        Some(d) if d.is_object() => d,
        _ => return,
    };

    let mut pid = if !acct_name.is_empty() {
        st.acct_to_pid.get(acct_name).cloned()
    } else {
        None
    };

    if let Some(estado) = data.get("estado").filter(|e| e.is_object()) {
        let eid = estado.get("id").and_then(|v| v.as_str()).map(|s| s.to_string());
        if let Some(ref p) = eid {
            st.last_pid = Some(p.clone());
            pid = Some(p.clone());
            if let Some(esp) = estado.get("espada").and_then(|v| v.as_str()) {
                st.weapon_by_pid.insert(p.clone(), esp.to_string());
            }
            let disp = if !acct_name.is_empty() {
                st.acct_to_pid.insert(acct_name.to_string(), p.clone());
                acct_name.to_string()
            } else {
                format!("Conta {}", &p[..p.len().min(6)])
            };
            let _ = conn.execute(
                "INSERT INTO players (player_id, name, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(player_id) DO UPDATE SET
                   name = CASE WHEN excluded.name NOT LIKE 'Conta %' THEN excluded.name ELSE players.name END,
                   updated_at = excluded.updated_at",
                params![p, disp, captured_at],
            );
        }

        let area = estado.get("area").and_then(|v| v.as_str());
        let camada = estado.get("camada").and_then(|v| v.as_str());
        let bosque = estado.get("bosque").and_then(|v| v.as_str());
        let ouro = estado.get("ouro").and_then(|v| v.as_f64());
        let banco = estado.get("banco").and_then(|b| b.get("saldo")).and_then(|v| v.as_f64());
        let mf = estado.get("magicFind").and_then(|v| v.as_f64());
        let vel = estado.get("velocidade").and_then(|v| v.as_f64());
        let est_str = serde_json::to_string(estado).unwrap_or_default();

        // Throttle inteligente (60s): atualiza a linha mais recente no lugar para manter 100% tempo real
        // no Dashboard/Telegram, inserindo novo registro histórico apenas a cada 60s por conta.
        let mut updated_in_place = false;
        if let Some(ref p) = eid {
            if let Some(&(row_id, inserted_at)) = st.last_snap_by_pid.get(p) {
                if captured_at - inserted_at < 60_000 {
                    if conn
                        .execute(
                            "UPDATE state_snapshots
                             SET captured_at=?1, source_url=?2, area=?3, camada=?4, bosque=?5,
                                 ouro=?6, banco_saldo=?7, magic_find=?8, velocidade=?9, estado_json=?10
                             WHERE id=?11",
                            params![captured_at, url, area, camada, bosque, ouro, banco, mf, vel, est_str, row_id],
                        )
                        .unwrap_or(0)
                        > 0
                    {
                        updated_in_place = true;
                    }
                }
            }
        }
        if !updated_in_place {
            if conn
                .execute(
                    "INSERT INTO state_snapshots (player_id, captured_at, source_url, area, camada, bosque, ouro, banco_saldo, magic_find, velocidade, estado_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![eid, captured_at, url, area, camada, bosque, ouro, banco, mf, vel, est_str],
                )
                .is_ok()
            {
                if let Some(ref p) = eid {
                    st.last_snap_by_pid.insert(p.clone(), (conn.last_insert_rowid(), captured_at));
                }
            }
        }

        // Limpeza automática periódica a cada 6 horas em runtime
        if captured_at - st.last_prune_at > 6 * 3_600_000 {
            st.last_prune_at = captured_at;
            let dbp = st.db_path.clone();
            prune_database(conn, &dbp, false);
        }

        // Alertas Telegram passivos (Equipamentos, Gemas Impecáveis/Perfeitas e Manutenção)
        if let Some(ref p) = eid {
            let disp_name = if !acct_name.is_empty() { acct_name.to_string() } else { p.clone() };
            let mut cur_stock: HashMap<String, f64> = HashMap::new();
            if let Some(inv) = estado.get("inventario").and_then(|v| v.as_object()) {
                for (k, v) in inv {
                    if let Some(n) = v.as_f64().filter(|&x| x > 0.0) {
                        *cur_stock.entry(k.clone()).or_insert(0.0) += n;
                    }
                }
            }
            if let Some(gd) = estado.get("guardado").and_then(|v| v.as_object()) {
                for bag in gd.values() {
                    if let Some(obj) = bag.as_object() {
                        for (k, v) in obj {
                            if let Some(n) = v.as_f64().filter(|&x| x > 0.0) {
                                *cur_stock.entry(k.clone()).or_insert(0.0) += n;
                            }
                        }
                    }
                }
            }
            // Inclui slots equipados e guarda-roupa para que trocar de set nunca dispare falso drop!
            for equip_key in ["espada", "arco", "picareta", "machado", "enxada", "vara", "broca", "cajado"] {
                if let Some(id) = estado.get(equip_key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                    *cur_stock.entry(id.to_string()).or_insert(0.0) += 1.0;
                }
            }
            for map_key in ["armadura", "guardaEspada", "guardaRoupa", "equipamento"] {
                if let Some(obj) = estado.get(map_key).and_then(|v| v.as_object()) {
                    for val in obj.values() {
                        if let Some(id) = val.as_str().filter(|s| !s.is_empty()) {
                            *cur_stock.entry(id.to_string()).or_insert(0.0) += 1.0;
                        } else if let Some(sub) = val.as_object() {
                            for sv in sub.values() {
                                if let Some(id) = sv.as_str().filter(|s| !s.is_empty()) {
                                    *cur_stock.entry(id.to_string()).or_insert(0.0) += 1.0;
                                }
                            }
                        }
                    }
                }
            }

            if let Some(prev) = st.prev_stock_by_pid.get(p) {
                let (want_drops, want_gems, want_maint) = st
                    .tg_cfg
                    .lock()
                    .map(|g| {
                        let on = g.any_channel_enabled();
                        (on && g.alert_drops, on && g.alert_gems, on && g.alert_maint)
                    })
                    .unwrap_or((false, false, false));

                if want_drops || want_gems {
                    for (item_id, &qty) in &cur_stock {
                        let old_qty = prev.get(item_id).copied().unwrap_or(0.0);
                        let diff = qty - old_qty;
                        if diff >= 1.0 {
                            // Evita alerta duplicado quando o mesmo item acabou de ser avisado por 🎁 Drop na DG (cataPremio)
                            let dg_k1 = format!("{}|{}", p, item_id);
                            let dg_k2 = format!("{}|{}", disp_name, item_id);
                            let recently_from_dg = st
                                .recent_dg_drops
                                .get(&dg_k1)
                                .or_else(|| st.recent_dg_drops.get(&dg_k2))
                                .map(|&t0| captured_at - t0 < 120_000)
                                .unwrap_or(false);
                            if recently_from_dg {
                                continue;
                            }
                            let pt = fmt_item_name(item_id, &st.names_cache);
                            if want_gems && is_high_gem(item_id) {
                                crate::telegram::send_alert_async(
                                    &st.tg_cfg,
                                    format!("💎 GEMA RARA!\nConta: {}\nItem: +{} {} (Total: {})", disp_name, diff as i64, pt, qty as i64),
                                );
                            } else if want_drops && is_equipment_or_rare(item_id) {
                                crate::telegram::send_alert_async(
                                    &st.tg_cfg,
                                    format!("🗡️ EQUIPAMENTO / DROP RARO!\nConta: {}\nItem: +{} {} (Área: {})", disp_name, diff as i64, pt, area.unwrap_or("?")),
                                );
                            }
                        }
                    }
                }

                if want_maint {
                    let last_m = st.last_maint_by_pid.get(p).copied().unwrap_or(0);
                    if captured_at - last_m > 30 * 60_000 {
                        let broca_obj = estado.get("broca").filter(|b| b.is_object());
                        let fuel = broca_obj
                            .and_then(|b| b.get("comb"))
                            .and_then(|v| v.as_f64())
                            .or_else(|| estado.get("combustivelBroca").and_then(|v| v.as_f64()))
                            .or_else(|| estado.get("brocaFuel").and_then(|v| v.as_f64()));
                        let inv_refills: f64 = estado
                            .get("inventario")
                            .and_then(|i| i.as_object())
                            .map(|inv| {
                                inv.get("oil_barrel").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                    + inv.get("biofuel").and_then(|v| v.as_f64()).unwrap_or(0.0)
                                    + inv.get("volta").and_then(|v| v.as_f64()).unwrap_or(0.0)
                            })
                            .unwrap_or(0.0);

                        let pic_atual = estado.get("picareta").and_then(|v| v.as_str()).unwrap_or("");
                        let using_drill = broca_obj.is_some() || pic_atual.to_lowercase().contains("drill");
                        let owns_drill = cur_stock.keys().any(|k| k.to_lowercase().contains("drill"));
                        let in_mina = area == Some("mina");

                        if in_mina && !using_drill && owns_drill {
                            // O jogo desequipou a broca por falta de combustível e caiu para picareta comum!
                            st.last_maint_by_pid.insert(p.clone(), captured_at);
                            let pic_pt = fmt_item_name(pic_atual, &st.names_cache);
                            crate::telegram::send_alert_rich_async(
                                &st.tg_cfg,
                                "🚨 Broca sem combustível — Usando picareta comum!".into(),
                                format!(
                                    "Conta: {}\nFerramenta atual: {}\nA broca ficou sem combustível e foi substituída pela picareta!",
                                    disp_name, pic_pt
                                ),
                                0xEF4444,
                            );
                        } else if let Some(f) = fuel {
                            if f <= 1500.0 && inv_refills <= 0.0 {
                                st.last_maint_by_pid.insert(p.clone(), captured_at);
                                crate::telegram::send_alert_rich_async(
                                    &st.tg_cfg,
                                    "⚠️⛽ Combustível da Broca acabando!".into(),
                                    format!(
                                        "Conta: {}\nRestante: {:.0} (sem Barril de Óleo ou Biocombustível no inventário para repor)",
                                        disp_name, f
                                    ),
                                    0xF59E0B,
                                );
                            }
                        }
                    }
                }
            }
            st.prev_stock_by_pid.insert(p.clone(), cur_stock);
        }
    }

    if url.contains("/api/bazar") {
        if let Some(resumo) = data.get("resumo").and_then(|v| v.as_object()) {
            for (item_id, info) in resumo {
                let compra = info.get("compra").and_then(|v| v.as_f64());
                let venda = info.get("venda").and_then(|v| v.as_f64());
                let volume = info.get("volume").and_then(|v| v.as_f64());
                let _ = conn.execute(
                    "INSERT INTO bazar_prices (item_id, compra, venda, volume, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(item_id) DO UPDATE SET compra=excluded.compra, venda=excluded.venda, volume=excluded.volume, updated_at=excluded.updated_at",
                    params![item_id, compra, venda, volume, captured_at],
                );
            }
        }
    }

    // Detectar erros HTTP em rotas de DG / Kuudra / Party (sem chave, sem dinheiro, bloqueios)
    if (transport == "fetch" || transport == "xhr") && !is_chat_packet(url, "", data) {
        let status = pkt.get("status").and_then(|v| v.as_i64()).unwrap_or(200);
        let url_l = url.to_lowercase();
        let is_dg_url = url_l.contains("/catacumba")
            || url_l.contains("/kuudra")
            || url_l.contains("/party")
            || url_l.contains("/grupo")
            || url_l.contains("/masmorra")
            || url_l.contains("/corrida")
            || url_l.contains("/dungeon");
        let ok_false = data.get("ok").and_then(|v| v.as_bool()) == Some(false);
        let has_err_field = data.get("erro").is_some() || data.get("error").is_some();
        let is_err_resp = status >= 400 || ok_false || has_err_field;
        if is_err_resp {
            if let Some(err_msg) = extract_error_message(data, true) {
                if is_dg_url || is_run_blocking_text(&err_msg) {
                    let disp = if !acct_name.is_empty() { acct_name } else { "Conta" };
                    maybe_alert_run_block(st, disp, &err_msg, captured_at);
                }
            }
        }
    }

    if transport == "sse" || url.contains("/api/eventos") {
        let eff_pid = pid.or_else(|| st.last_pid.clone());
        let disp = if !acct_name.is_empty() { acct_name } else { "Conta" };
        process_sse(conn, st, data, captured_at, eff_pid.as_deref(), disp);
    }
}

fn process_sse(conn: &Connection, st: &mut ProcessorState, data: &Value, captured_at: i64, pid: Option<&str>, acct_label: &str) {
    let t = data.get("t").and_then(|v| v.as_str()).unwrap_or("unknown");
    let ts = data.get("em").and_then(|v| v.as_i64()).unwrap_or(captured_at);
    let area = data.get("area").and_then(|v| v.as_str());
    let xp = data.get("xp").and_then(|v| v.as_f64()).unwrap_or(0.0);

    if t == "golpe" {
        if let Some(dano) = data.get("dano").and_then(|v| v.as_f64()).filter(|&d| d > 0.0) {
            let wep = pid
                .and_then(|p| st.weapon_by_pid.get(p).cloned())
                .unwrap_or_else(|| "desconhecida".to_string());
            let crit = if data.get("critico").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
            let mag = if data.get("magia").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
            let bow = if data.get("arco").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
            let _ = conn.execute(
                "INSERT INTO combat_hits (player_id, recorded_at, area, weapon_id, dano, critico, is_magic, is_bow)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![pid, ts, area.unwrap_or("desconhecido"), wep, dano, crit, mag, bow],
            );
        }
        return;
    }

    if t == "cataFoto" {
        // Nova run ativa: reseta cooldown de bloqueios anteriores desta conta
        let prefix = format!("{}|", acct_label);
        st.last_run_err_by_key.retain(|k, _| !k.starts_with(&prefix));
        if let (Some(cid), Some(foto)) = (data.get("corrida").and_then(|v| v.as_str()), data.get("foto")) {
            let andar = foto.get("andar").and_then(|v| v.as_i64());
            let mut map = HashMap::new();
            if let Some(arr) = foto.get("jog").and_then(|v| v.as_array()) {
                for j in arr {
                    if let Some(nick) = j.get("nick").and_then(|v| v.as_str()) {
                        if let Some(w) = j.get("espada").or_else(|| j.get("mao")).and_then(|v| v.as_str()) {
                            map.insert(nick.to_string(), w.to_string());
                        }
                    }
                }
            }
            st.active_runs.insert(
                cid.to_string(),
                RunMeta {
                    andar,
                    is_kuudra: if andar.unwrap_or(0) >= 11 { 1 } else { 0 },
                    weapons_by_nick: map,
                },
            );
        }
        return;
    }

    if t == "cataFim" {
        if let (Some(cid), Some(fim)) = (data.get("corrida").and_then(|v| v.as_str()), data.get("fim")) {
            let meta = st.active_runs.get(cid);
            let andar = meta.and_then(|m| m.andar);
            let is_k = meta.map(|m| m.is_kuudra).unwrap_or(0);
            let ok = if fim.get("ok").and_then(|v| v.as_bool()) == Some(false) { 0 } else { 1 };
            let nota = fim.get("nota").and_then(|v| v.as_str());
            let tempo = fim.get("tempo").and_then(|v| v.as_i64());
            let mortes = fim.get("mortes").and_then(|v| v.as_i64()).unwrap_or(0);
            let jogs_str = fim.get("jogadores").map(|j| j.to_string());
            let _ = conn.execute(
                "INSERT INTO dungeon_runs (corrida_id, player_id, finished_at, andar, is_kuudra, ok, nota, tempo_ms, mortes, xp, ouro, itens_json, jogadores_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 0, NULL, ?10)
                 ON CONFLICT(corrida_id) DO UPDATE SET
                   player_id=COALESCE(excluded.player_id, dungeon_runs.player_id),
                   andar=COALESCE(excluded.andar, dungeon_runs.andar),
                   is_kuudra=CASE WHEN excluded.is_kuudra=1 THEN 1 ELSE dungeon_runs.is_kuudra END,
                   ok=COALESCE(excluded.ok, dungeon_runs.ok),
                   nota=COALESCE(excluded.nota, dungeon_runs.nota),
                   tempo_ms=COALESCE(excluded.tempo_ms, dungeon_runs.tempo_ms),
                   mortes=COALESCE(excluded.mortes, dungeon_runs.mortes),
                   jogadores_json=COALESCE(excluded.jogadores_json, dungeon_runs.jogadores_json)",
                params![cid, pid, ts, andar, is_k, ok, nota, tempo, mortes, jogs_str],
            );

            // Alerta imediato se a run falhou ou saiu de S+
            let is_fail = ok == 0;
            let is_bad_grade = is_nota_below_s_plus(nota);
            let want_dg = st.tg_cfg.lock().map(|g| g.any_channel_enabled() && g.alert_dg).unwrap_or(false);
            if want_dg && (is_fail || is_bad_grade) && !st.alerted_run_ids.contains(cid) {
                if st.alerted_run_ids.len() > 500 {
                    st.alerted_run_ids.clear();
                }
                st.alerted_run_ids.insert(cid.to_string());
                let dg_title = format_dg_title(is_k, andar.unwrap_or(0));
                let tempo_txt = tempo
                    .map(|ms| format!("{}m {:02}s", (ms / 1000) / 60, (ms / 1000) % 60))
                    .unwrap_or_else(|| "—".into());
                let (alert_title, color) = if is_fail {
                    (format!("❌ Falha na DG — {}", dg_title), 0xEF4444)
                } else {
                    (format!("⚠️ Nota fora de S+ — {}", dg_title), 0xF59E0B)
                };
                crate::telegram::send_alert_rich_async(
                    &st.tg_cfg,
                    alert_title,
                    format!(
                        "Conta: {}\nNota: {} | Mortes: {} | Tempo: {}",
                        acct_label,
                        nota.unwrap_or("?"),
                        mortes,
                        tempo_txt
                    ),
                    color,
                );
            }
        }
        return;
    }

    if t == "cataPremio" {
        if let Some(cid) = data.get("corrida").and_then(|v| v.as_str()) {
            let meta = st.active_runs.get(cid);
            let andar = data.get("andar").and_then(|v| v.as_i64()).or_else(|| meta.and_then(|m| m.andar));
            let is_k = if data.get("kuudra").and_then(|v| v.as_bool()).unwrap_or(false) || andar.unwrap_or(0) >= 11 { 1 } else { 0 };
            let ok = if data.get("ok").and_then(|v| v.as_bool()) == Some(false) { 0 } else { 1 };
            let nota = data.get("nota").and_then(|v| v.as_str());
            let rxp = data.get("xp").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let rouro = data.get("ouro").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let mut merged = Map::new();
            if let Some(it) = data.get("itens").and_then(|v| v.as_object()) {
                for (k, v) in it {
                    merged.insert(k.clone(), v.clone());
                }
            }
            if let Some(cor) = data.get("correio").and_then(|v| v.as_object()) {
                for (k, v) in cor {
                    if let Some(n) = v.as_f64().filter(|&x| x > 0.0) {
                        let prev = merged.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        merged.insert(k.clone(), json!(prev + n));
                    }
                }
            }
            let itens_str = Value::Object(merged.clone()).to_string();
            let _ = conn.execute(
                "INSERT INTO dungeon_runs (corrida_id, player_id, finished_at, andar, is_kuudra, ok, nota, tempo_ms, mortes, xp, ouro, itens_json, jogadores_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, NULL, ?8, ?9, ?10, NULL)
                 ON CONFLICT(corrida_id) DO UPDATE SET
                   player_id=COALESCE(excluded.player_id, dungeon_runs.player_id),
                   andar=COALESCE(excluded.andar, dungeon_runs.andar),
                   is_kuudra=CASE WHEN excluded.is_kuudra=1 THEN 1 ELSE dungeon_runs.is_kuudra END,
                   nota=COALESCE(excluded.nota, dungeon_runs.nota),
                   xp=CASE WHEN excluded.xp>0 THEN excluded.xp ELSE dungeon_runs.xp END,
                   ouro=CASE WHEN excluded.ouro>0 THEN excluded.ouro ELSE dungeon_runs.ouro END,
                   itens_json=COALESCE(excluded.itens_json, dungeon_runs.itens_json)",
                params![cid, pid, ts, andar, is_k, ok, nota, rxp, rouro, itens_str],
            );

            // Alerta DG inteligente (v2.8.0):
            // - Kuudra: apenas equipamentos/armaduras raras
            // - Catacumbas: armas, armaduras, itens raros e essências
            // - Em ambos: falha (ok == 0) ou nota fora de S+
            // - Runs normais S+ sem drop relevante ficam silenciosas!
            let want_dg = st.tg_cfg.lock().map(|g| g.any_channel_enabled() && g.alert_dg).unwrap_or(false);
            if want_dg {
                let mut relevant_ids: Vec<String> = Vec::new();
                let relevant_drops: Vec<String> = merged
                    .iter()
                    .filter_map(|(k, v)| {
                        let q = v.as_f64().unwrap_or(0.0);
                        if q <= 0.0 {
                            return None;
                        }
                        let keep = if is_k != 0 {
                            is_kuudra_relevant_drop(k)
                        } else {
                            is_catacumba_relevant_drop(k)
                        };
                        if keep {
                            relevant_ids.push(k.clone());
                            Some(format!("{}x {}", q as i64, fmt_item_name(k, &st.names_cache)))
                        } else {
                            None
                        }
                    })
                    .take(10)
                    .collect();

                if !relevant_ids.is_empty() {
                    if st.recent_dg_drops.len() > 200 {
                        st.recent_dg_drops.retain(|_, &mut t0| captured_at - t0 < 120_000);
                    }
                    for item_id in &relevant_ids {
                        if let Some(p_str) = pid {
                            st.recent_dg_drops.insert(format!("{}|{}", p_str, item_id), captured_at);
                        }
                        st.recent_dg_drops.insert(format!("{}|{}", acct_label, item_id), captured_at);
                    }
                }

                let is_fail = ok == 0;
                let is_bad_grade = is_nota_below_s_plus(nota);
                let has_drop = !relevant_drops.is_empty();

                if has_drop || ((is_fail || is_bad_grade) && !st.alerted_run_ids.contains(cid)) {
                    if st.alerted_run_ids.len() > 500 {
                        st.alerted_run_ids.clear();
                    }
                    st.alerted_run_ids.insert(cid.to_string());

                    let dg_title = format_dg_title(is_k, andar.unwrap_or(0));
                    let ouro_fmt = if rouro >= 1_000_000.0 {
                        format!("{:.2}M", rouro / 1_000_000.0)
                    } else if rouro >= 1_000.0 {
                        format!("{:.1}K", rouro / 1_000.0)
                    } else {
                        format!("{:.0}", rouro)
                    };

                    let (alert_title, color) = if has_drop {
                        (format!("🎁 Drop na DG — {}", dg_title), 0xEAB308)
                    } else if is_fail {
                        (format!("❌ Falha na DG — {}", dg_title), 0xEF4444)
                    } else {
                        (format!("⚠️ Nota fora de S+ — {}", dg_title), 0xF59E0B)
                    };

                    let mut body = format!(
                        "Conta: {}\nNota: {} | Ouro: {}",
                        acct_label,
                        nota.unwrap_or("?"),
                        ouro_fmt
                    );
                    if has_drop {
                        body.push_str(&format!("\nDrops: {}", relevant_drops.join(", ")));
                    }
                    crate::telegram::send_alert_rich_async(&st.tg_cfg, alert_title, body, color);
                }
            }
        }
        return;
    }

    // Detectar avisos/erros SSE de bloqueio de run (ignorando 100% mensagens de chat!)
    if !is_chat_packet("", t, data) {
        let tl = t.to_lowercase();
        let ok_false = data.get("ok").and_then(|v| v.as_bool()) == Some(false);
        let is_explicit_err_type = tl.contains("erro") || tl.contains("falha");
        let allow_generic = ok_false || is_explicit_err_type;
        if let Some(err_msg) = extract_error_message(data, allow_generic) {
            if is_explicit_err_type || ok_false || is_run_blocking_text(&err_msg) {
                maybe_alert_run_block(st, acct_label, &err_msg, captured_at);
            }
        }
    }

    if let Some(item) = data.get("drop").or_else(|| data.get("item")).or_else(|| data.get("peixe")).and_then(|v| v.as_str()) {
        let qty = data.get("qtd").or_else(|| data.get("n")).and_then(|v| v.as_f64()).unwrap_or(1.0);
        if qty > 0.0 {
            let _ = conn.execute(
                "INSERT INTO farm_events (player_id, recorded_at, area, event_type, item_id, qty, xp) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![pid, ts, area, t, item, qty, xp],
            );
        }
    }
}

fn handle_players(conn: &Connection) -> Value {
    let mut list = Vec::new();
    if let Ok(mut st) = conn.prepare(
        "SELECT p.player_id, p.name, p.updated_at,
                (SELECT COUNT(*) FROM state_snapshots s WHERE s.player_id = p.player_id) AS sc,
                (SELECT area FROM state_snapshots s WHERE s.player_id = p.player_id ORDER BY id DESC LIMIT 1)
         FROM players p ORDER BY sc DESC, p.updated_at DESC",
    ) {
        if let Ok(rows) = st.query_map([], |r| {
            Ok(json!({
                "player_id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "updated_at": r.get::<_, i64>(2)?,
                "snap_count": r.get::<_, i64>(3)?,
                "last_area": r.get::<_, Option<String>>(4)?
            }))
        }) {
            for r in rows.flatten() {
                list.push(r);
            }
        }
    }
    json!({ "players": list })
}

fn handle_summary(conn: &Connection) -> Value {
    let farm_c: i64 = conn.query_row("SELECT COUNT(*) FROM farm_events", [], |r| r.get(0)).unwrap_or(0);
    json!({
        "totalPackets": 0,
        "farmEventsCount": farm_c,
        "wikiPagesCount": 0,
        "sources": []
    })
}

fn get_latest_estado(conn: &Connection, player_id: &str) -> Option<(i64, String, Value)> {
    let res = if !player_id.is_empty() {
        conn.query_row(
            "SELECT captured_at, COALESCE(player_id, ''), estado_json FROM state_snapshots WHERE player_id = ?1 ORDER BY id DESC LIMIT 1",
            params![player_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        )
    } else {
        conn.query_row(
            "SELECT captured_at, COALESCE(player_id, ''), estado_json FROM state_snapshots ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        )
    };
    let (cap, pid, s) = res.ok()?;
    let v: Value = serde_json::from_str(&s).ok()?;
    let eff_pid = if pid.is_empty() {
        v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string()
    } else {
        pid
    };
    Some((cap, eff_pid, v))
}

fn consolidate_inv(estado: &Value) -> Vec<(String, f64, Map<String, Value>)> {
    let mut map: HashMap<String, (f64, Map<String, Value>)> = HashMap::new();
    let mut add = |id: &str, q: f64, loc: &str| {
        if q <= 0.0 {
            return;
        }
        let e = map.entry(id.to_string()).or_insert_with(|| (0.0, Map::new()));
        e.0 += q;
        let prev = e.1.get(loc).and_then(|v| v.as_f64()).unwrap_or(0.0);
        e.1.insert(loc.to_string(), json!(prev + q));
    };

    if let Some(inv) = estado.get("inventario").and_then(|v| v.as_object()) {
        for (k, v) in inv {
            if let Some(q) = v.as_f64() {
                add(k, q, "mochila");
            }
        }
    }
    if let Some(gd) = estado.get("guardado").and_then(|v| v.as_object()) {
        for (loc, bag) in gd {
            let norm_loc = if loc.starts_with("bau:") {
                "Ilha"
            } else if loc.starts_with("bolsa") {
                "Mochila"
            } else if loc.starts_with("guarda") {
                "Guarda-Roupa"
            } else if loc.starts_with("fazenda:") {
                "Fazenda"
            } else {
                loc.as_str()
            };
            if let Some(obj) = bag.as_object() {
                for (k, v) in obj {
                    if let Some(q) = v.as_f64() {
                        add(k, q, norm_loc);
                    }
                }
            }
        }
    }
    let mut out: Vec<_> = map.into_iter().map(|(id, (tot, locs))| (id, tot, locs)).collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn handle_current(conn: &Connection, query: &HashMap<String, String>) -> Value {
    let req_pid = query.get("playerId").map(|s| s.as_str()).unwrap_or("");
    let (cap, pid, e) = match get_latest_estado(conn, req_pid) {
        Some(x) => x,
        None => return json!({ "available": false }),
    };
    let names = load_names_map(conn);
    let inv_list = consolidate_inv(&e);
    let inv_map: HashMap<String, f64> = inv_list.iter().map(|(id, tot, _)| (id.clone(), *tot)).collect();

    // Kuudra Keys
    let ess = *inv_map.get("essencia_carmesim").unwrap_or(&0.0);
    let dente = *inv_map.get("dente_kuudra").unwrap_or(&0.0);
    let cata_k = *inv_map.get("chave_catacumbas").unwrap_or(&0.0);
    let magma_e = *inv_map.get("ench_magma_cream").unwrap_or(&0.0) + (*inv_map.get("magma_cream").unwrap_or(&0.0) / 160.0).floor();
    let blaze_e = *inv_map.get("ench_blaze_rod").unwrap_or(&0.0) + (*inv_map.get("blaze_rod").unwrap_or(&0.0) / 160.0).floor();

    let recipes: [(i64, &str, &str, Vec<(&str, &str, f64)>); 5] = [
        (1, "Básico", "chave_kuudra_1", vec![("ench_magma_cream", "Creme de Magma Enc.", 8.0), ("ench_blaze_rod", "Vara de Blaze Enc.", 4.0)]),
        (2, "Quente", "chave_kuudra_2", vec![("essencia_carmesim", "Essência Carmesim", 60.0), ("dente_kuudra", "Dente do Kuudra", 4.0), ("ench_magma_cream", "Creme de Magma Enc.", 16.0)]),
        (3, "Ardente", "chave_kuudra_3", vec![("essencia_carmesim", "Essência Carmesim", 150.0), ("dente_kuudra", "Dente do Kuudra", 10.0), ("ench_magma_cream", "Creme de Magma Enc.", 32.0)]),
        (4, "Feroz", "chave_kuudra_4", vec![("essencia_carmesim", "Essência Carmesim", 320.0), ("dente_kuudra", "Dente do Kuudra", 20.0), ("ench_magma_cream", "Creme de Magma Enc.", 64.0)]),
        (5, "Infernal", "chave_kuudra_5", vec![("essencia_carmesim", "Essência Carmesim", 640.0), ("dente_kuudra", "Dente do Kuudra", 40.0), ("ench_magma_cream", "Creme de Magma Enc.", 128.0)]),
    ];

    let stock_lookup = |k: &str| match k {
        "essencia_carmesim" => ess,
        "dente_kuudra" => dente,
        "ench_magma_cream" => magma_e,
        "ench_blaze_rod" => blaze_e,
        _ => 0.0,
    };

    let mut tiers = Vec::new();
    for (tier, tname, kid, costs) in recipes {
        let owned = *inv_map.get(kid).unwrap_or(&0.0) as i64;
        let mut craftable = i64::MAX;
        let mut min_ratio = f64::MAX;
        let mut lim: Option<(&str, f64, f64)> = None;
        for (mkey, mlbl, req) in costs {
            let have = stock_lookup(mkey);
            let poss = (have / req).floor() as i64;
            if poss < craftable {
                craftable = poss;
            }
            let r = have / req;
            if r < min_ratio {
                min_ratio = r;
                lim = Some((mlbl, req, have));
            }
        }
        if craftable == i64::MAX {
            craftable = 0;
        }
        let (pct, miss_val) = if let Some((lbl, req, have)) = lim {
            let target = ((craftable + 1) as f64) * req;
            let rem = (target - have).max(0.0).round() as i64;
            let frac = ((have - (craftable as f64) * req) / req).clamp(0.0, 1.0);
            (((frac * 100.0).round() as i64), json!({ "label": lbl, "missing": rem }))
        } else {
            (100, Value::Null)
        };
        tiers.push(json!({
            "tier": tier, "name": tname, "owned": owned, "craftable": craftable,
            "nextProgressPct": pct, "missingForNext": miss_val
        }));
    }

    // Fuel (com taxa real de consumo/min e tempo restante do tanque + mochila)
    let fuel = if let Some(broca) = e.get("broca").filter(|b| b.is_object()) {
        let tc = broca.get("comb").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let tcap = broca.get("cap").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let m_oil = e.get("inventario").and_then(|i| i.get("oil_barrel")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let m_bio = e.get("inventario").and_then(|i| i.get("biofuel")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let m_fuel = m_oil * 10000.0 + m_bio * 3000.0;
        let tot_fuel = tc + m_fuel;

        let since_24h = now_ms() - 24 * 3_600_000;
        let mut tot_df = 0.0_f64;
        let mut tot_dt_s = 0.0_f64;
        let mut prev_f: Option<(i64, f64)> = None;
        if let Ok(mut st) = conn.prepare(
            "SELECT captured_at, CAST(json_extract(estado_json, '$.broca.comb') AS REAL)
             FROM state_snapshots
             WHERE player_id = ?1 AND area = 'mina' AND captured_at >= ?2
               AND json_extract(estado_json, '$.broca.comb') IS NOT NULL
             ORDER BY id ASC",
        ) {
            if let Ok(rows) = st.query_map(params![pid, since_24h], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?))
            }) {
                for (ts, fval) in rows.flatten() {
                    if let Some((pts, pf)) = prev_f {
                        let dt = ts - pts;
                        if dt > 0 && dt <= 600_000 && fval < pf {
                            tot_df += pf - fval;
                            tot_dt_s += (dt as f64) / 1000.0;
                        }
                    }
                    prev_f = Some((ts, fval));
                }
            }
        }

        let (burn_per_min, tank_hours_left, total_hours_left) = if tot_dt_s >= 30.0 && tot_df > 0.0 {
            let bpm = tot_df / (tot_dt_s / 60.0);
            let bph = bpm * 60.0;
            (
                json!((bpm * 10.0).round() / 10.0),
                json!(((tc / bph) * 100.0).round() / 100.0),
                json!(((tot_fuel / bph) * 100.0).round() / 100.0),
            )
        } else {
            (Value::Null, Value::Null, Value::Null)
        };

        json!({
            "tankCurrent": tc,
            "tankCap": tcap,
            "mochilaOil": m_oil,
            "mochilaBio": m_bio,
            "totalFuel": tot_fuel,
            "burnPerMin": burn_per_min,
            "tankHoursLeft": tank_hours_left,
            "totalHoursLeft": total_hours_left
        })
    } else {
        Value::Null
    };

    let esp = e.get("espada").and_then(|v| v.as_str()).unwrap_or("");
    let pic = e.get("picareta").and_then(|v| v.as_str()).unwrap_or("");
    let mac = e.get("machado").and_then(|v| v.as_str()).unwrap_or("");
    let enx = e.get("enxada").and_then(|v| v.as_str()).unwrap_or("");
    let pet = e.get("pet").and_then(|v| v.as_str()).unwrap_or("");

    let forja_arr = e
        .get("forja")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|f| {
                    let fid = f.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    let mut o = f.as_object().cloned().unwrap_or_default();
                    o.insert("name_pt".to_string(), json!(fmt_item_name(fid, &names)));
                    Value::Object(o)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut rng_meters: Vec<Value> = Vec::new();
    if let Some(rng_obj) = e.get("rng").and_then(|v| v.as_object()) {
        for (k, entry) in rng_obj {
            let alvo_id = entry.get("alvo").and_then(|v| v.as_str()).unwrap_or("");
            let alvo_pt = if alvo_id.is_empty() { String::new() } else { fmt_item_name(alvo_id, &names) };
            let pct = entry.get("pct").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let itens_cnt = entry.get("itens").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            let (cat, label, sort_k) = if let Some(rest) = k.strip_prefix("cata:") {
                let n: i64 = rest.parse().unwrap_or(0);
                if n >= 11 {
                    let ka = n - 10;
                    let tn = match ka {
                        1 => "Básico",
                        2 => "Quente",
                        3 => "Ardente",
                        4 => "Feroz",
                        5 => "Infernal",
                        _ => "",
                    };
                    ("kuudra", format!("Kuudra A{} · {}", ka, tn), (0, ka))
                } else {
                    ("catacumbas", format!("Catacumbas A{}", n), (1, n))
                }
            } else if let Some(rest) = k.strip_prefix("slayer:") {
                let mut sp = rest.split(':');
                let boss = sp.next().unwrap_or("Slayer");
                let tier: i64 = sp.next().and_then(|x| x.parse().ok()).unwrap_or(0) + 1;
                let boss_lbl = match boss {
                    "inferno" => "Inferno",
                    "revenant" => "Revenant",
                    "tarantula" => "Tarântula",
                    "voidgloom" => "Voidgloom",
                    other => other,
                };
                ("slayer", format!("{} T{}", boss_lbl, tier), (2, tier))
            } else {
                ("outro", k.clone(), (3, 0))
            };
            rng_meters.push(json!({
                "key": k,
                "category": cat,
                "label": label,
                "alvoId": alvo_id,
                "alvoName": alvo_pt,
                "pct": (pct * 100.0).round() / 100.0,
                "itensCount": itens_cnt,
                "_sortA": sort_k.0,
                "_sortB": sort_k.1
            }));
        }
        rng_meters.sort_by(|a, b| {
            let pa = a.get("_sortA").and_then(|v| v.as_i64()).unwrap_or(9);
            let pb = b.get("_sortA").and_then(|v| v.as_i64()).unwrap_or(9);
            let qa = a.get("_sortB").and_then(|v| v.as_i64()).unwrap_or(0);
            let qb = b.get("_sortB").and_then(|v| v.as_i64()).unwrap_or(0);
            (pa, qa).cmp(&(pb, qb))
        });
    }

    json!({
        "available": true,
        "playerId": pid,
        "capturedAt": cap,
        "area": e.get("area"),
        "camada": e.get("camada"),
        "bosque": e.get("bosque"),
        "nivel": e.get("nivel"),
        "ouro": e.get("ouro"),
        "banco": e.get("banco"),
        "magicFind": e.get("magicFind"),
        "velocidade": e.get("velocidade"),
        "poderMagico": e.get("poderMagico"),
        "equipamento": {
            "espada": esp, "espadaNome": fmt_item_name(esp, &names),
            "picareta": pic, "picaretaNome": fmt_item_name(pic, &names),
            "machado": mac, "machadoNome": fmt_item_name(mac, &names),
            "enxada": enx, "enxadaNome": fmt_item_name(enx, &names),
            "pet": pet, "petNome": fmt_item_name(pet, &names),
        },
        "habilidades": e.get("habilidades"),
        "forja": forja_arr,
        "rngMeters": rng_meters,
        "fuel": fuel,
        "kuudraKeys": {
            "stock": {
                "essencia_carmesim": ess, "dente_kuudra": dente, "chave_catacumbas": cata_k,
                "ench_magma_cream": magma_e, "ench_blaze_rod": blaze_e
            },
            "tiers": tiers
        },
        "minionsCount": e.get("minions").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
        "slotsMinion": e.get("slotsMinion").and_then(|v| v.as_i64()).unwrap_or(0)
    })
}

fn handle_craft_context(conn: &Connection, query: &HashMap<String, String>) -> Value {
    let req_pid = query.get("playerId").map(|s| s.as_str()).unwrap_or("");
    let (cap, pid, e) = match get_latest_estado(conn, req_pid) {
        Some(x) => x,
        None => return json!({ "available": false, "stockBySource": {}, "bazar": {}, "farmRates": {} }),
    };

    let mut by_src: HashMap<&str, HashMap<String, f64>> = HashMap::new();
    let mut add_src = |src: &'static str, id: &str, q: f64| {
        if q > 0.0 {
            *by_src.entry(src).or_default().entry(id.to_string()).or_insert(0.0) += q;
        }
    };

    if let Some(inv) = e.get("inventario").and_then(|v| v.as_object()) {
        for (k, v) in inv {
            if let Some(q) = v.as_f64() {
                add_src("mochila", k, q);
            }
        }
    }
    if let Some(gd) = e.get("guardado").and_then(|v| v.as_object()) {
        for (loc, bag) in gd {
            let bucket: &'static str = if loc.starts_with("bau:") {
                "ilha"
            } else if loc.starts_with("bolsa") || loc == "saco" {
                "saco"
            } else if loc.starts_with("fazenda:") {
                "fazenda"
            } else if loc == "ender" {
                "ender"
            } else if loc.starts_with("guarda") {
                "guarda_roupa"
            } else {
                "saco"
            };
            if let Some(obj) = bag.as_object() {
                for (k, v) in obj {
                    if let Some(q) = v.as_f64() {
                        add_src(bucket, k, q);
                    }
                }
            }
        }
    }
    if let Some(minions) = e.get("minions").and_then(|v| v.as_array()) {
        for m in minions {
            if let Some(est_m) = m.get("inv").or_else(|| m.get("estoque")).and_then(|v| v.as_object()) {
                for (k, v) in est_m {
                    if let Some(q) = v.as_f64() {
                        add_src("minions", k, q);
                    }
                }
            }
        }
    }

    let mut bazar = Map::new();
    if let Ok(mut st) = conn.prepare("SELECT item_id, COALESCE(compra, venda) FROM bazar_prices") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<f64>>(1)?))) {
            for (k, v) in rows.flatten() {
                if let Some(p) = v.filter(|&x| x > 0.0) {
                    bazar.insert(k, json!(p));
                }
            }
        }
    }

    // Taxas reais de farm por hora (última 1h para o player selecionado)
    let mut farm_rates = Map::new();
    let since = now_ms() - 60 * 60_000;
    let mut snaps: Vec<(i64, Value)> = Vec::new();
    if let Ok(mut st) = conn.prepare(
        "SELECT captured_at, estado_json FROM state_snapshots WHERE player_id = ?1 AND captured_at >= ?2 ORDER BY captured_at ASC",
    ) {
        if let Ok(rows) = st.query_map(params![pid, since], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for (ts, ej) in rows.flatten() {
                if let Ok(v) = serde_json::from_str::<Value>(&ej) {
                    snaps.push((ts, v));
                }
            }
        }
    }
    if snaps.len() >= 2 {
        let dt_h = ((snaps.last().unwrap().0 - snaps.first().unwrap().0) as f64) / 3_600_000.0;
        if dt_h > 0.002 {
            if let (Some(fc), Some(lc)) = (
                snaps.first().unwrap().1.get("colecoes").and_then(|v| v.as_object()),
                snaps.last().unwrap().1.get("colecoes").and_then(|v| v.as_object()),
            ) {
                for (id, lv) in lc {
                    let lval = lv.as_f64().unwrap_or(0.0);
                    let fval = fc.get(id).and_then(|v| v.as_f64()).unwrap_or(lval);
                    let diff = lval - fval;
                    if diff > 0.0 {
                        farm_rates.insert(id.clone(), json!((diff / dt_h * 10.0).round() / 10.0));
                    }
                }
            }
        }
    }

    let mut stock_json = Map::new();
    for (src, items) in by_src {
        let mut inner = Map::new();
        for (id, q) in items {
            inner.insert(id, json!(q));
        }
        stock_json.insert(src.to_string(), Value::Object(inner));
    }

    json!({
        "available": true,
        "capturedAt": cap,
        "playerId": pid,
        "stockBySource": stock_json,
        "bazar": bazar,
        "farmRates": farm_rates
    })
}

fn handle_inventory(conn: &Connection, query: &HashMap<String, String>) -> Value {
    let req_pid = query.get("playerId").map(|s| s.as_str()).unwrap_or("");
    let q = query.get("q").map(|s| s.to_lowercase()).unwrap_or_default();
    let limit = query.get("limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(150).min(500);

    let (cap, _, e) = match get_latest_estado(conn, req_pid) {
        Some(x) => x,
        None => return json!({ "items": [], "capturedAt": Value::Null }),
    };
    let names = load_names_map(conn);
    let mut items = Vec::new();
    for (id, tot, locs) in consolidate_inv(&e) {
        let nm = fmt_item_name(&id, &names);
        if !q.is_empty() && !nm.to_lowercase().contains(&q) && !id.to_lowercase().contains(&q) {
            continue;
        }
        items.push(json!({ "item_id": id, "name_pt": nm, "total": tot, "locations": locs }));
        if items.len() >= limit {
            break;
        }
    }
    json!({ "capturedAt": cap, "totalDistinctItems": items.len(), "items": items })
}

fn npc_price(id: &str) -> Option<f64> {
    match id {
        "gold_ingot" => Some(4.0),
        "raw_gold" => Some(3.0),
        "ench_gold_ingot" => Some(640.0),
        "diamond" => Some(8.0),
        "ench_diamond" => Some(1280.0),
        "emerald" => Some(6.0),
        "iron_ingot" => Some(3.0),
        "coal" => Some(2.0),
        "ench_coal" => Some(320.0),
        "lapis_lazuli" | "redstone" | "melon_seeds" => Some(1.0),
        "mithril" | "pumpkin" | "magma_cream" => Some(8.0),
        "titanium" => Some(20.0),
        "ench_magma_cream" => Some(1280.0),
        "blaze_rod" => Some(9.0),
        "ench_blaze_rod" => Some(1440.0),
        "bone" | "rotten_flesh" | "melon_slice" | "oak_log" | "potato" | "carrot" | "sugar_cane" => Some(2.0),
        "wheat" => Some(6.0),
        "nether_wart" => Some(4.0),
        "cocoa_beans" | "cactus" => Some(3.0),
        "sludge_juice" => Some(1000.0),
        _ => None,
    }
}

fn resolve_owner(col_id: &str, cur_area: &str, cur_camada: &str) -> (String, String, String, bool) {
    let celeiro = ["egg", "chicken", "feather", "beef", "leather", "mutton", "white_wool", "porkchop", "rabbit", "rabbit_hide", "rabbit_foot"];
    if celeiro.contains(&col_id) {
        return ("celeiro".into(), "".into(), "celeiro".into(), cur_area != "celeiro");
    }
    let fazenda = ["wheat", "wheat_seeds", "carrot", "potato", "melon_slice", "melon_seeds", "pumpkin", "pumpkin_seeds", "sugar_cane", "cocoa_beans", "cactus", "red_mushroom", "brown_mushroom", "nether_wart"];
    if fazenda.contains(&col_id) {
        return ("fazenda".into(), "".into(), "fazenda".into(), cur_area != "fazenda");
    }
    let logs = ["oak_log", "spruce_log", "birch_log", "jungle_log", "acacia_log", "dark_oak_log"];
    if logs.contains(&col_id) && cur_area != "floresta" && cur_area != "bosque" && cur_area != "ilha" {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    let fishing = ["raw_fish", "cod", "salmon", "pufferfish", "tropical_fish", "clownfish", "prismarine_shard", "prismarine_crystals", "ink_sac", "lily_pad", "sponge", "clay_ball"];
    if fishing.contains(&col_id) && cur_area != "lago" && cur_area != "pesca" && cur_area != "ilha" {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    let mine_only = ["cobblestone", "raw_iron", "raw_gold", "diamond", "emerald", "lapis_lazuli", "redstone", "mithril", "titanium", "hard_stone", "ice", "glowstone_dust", "obsidian", "quartz", "gravel", "sand", "end_stone"];
    if mine_only.contains(&col_id) && cur_area != "mina" && cur_area != "nether" && cur_area != "ilha" {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    let mob_drops = ["magma_cream", "blaze_rod", "string", "spider_eye", "rotten_flesh", "bone", "gunpowder", "ender_pearl", "slime_ball", "ghast_tear"];
    // Nas Minas (qualquer camada): drops de mob vêm de Minions da Ilha
    if cur_area == "mina" && mob_drops.contains(&col_id) {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    // Em Crystal Hollows (Campos de Magma, Selva, Precursor, etc.): cobblestone vem de Minion (lá se quebra hard_stone)
    if cur_area == "mina" && cur_camada.starts_with("cristais_") && col_id == "cobblestone" {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    // Em Catacumbas / Kuudra: coleções comuns vêm de Minions ou transição de mapa (lucro de DG fica na aba Catacumbas & Kuudra)
    if cur_area == "catacumba" && (mob_drops.contains(&col_id) || col_id == "coal") {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    // Em Masmorra: itens do Nether/Minions (magma, blaze, carvão, ghast) não pertencem à Masmorra
    let non_masmorra = ["magma_cream", "blaze_rod", "coal", "ghast_tear"];
    if cur_area == "masmorra" && non_masmorra.contains(&col_id) {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    // Em Ruínas (Lobos): drops de outros mobs e carvão vêm de Minions da Ilha
    let non_ruinas = ["magma_cream", "blaze_rod", "coal", "string", "spider_eye", "rotten_flesh", "gunpowder", "ender_pearl", "slime_ball", "ghast_tear"];
    if cur_area == "ruinas" && non_ruinas.contains(&col_id) {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    // Em Floresta/Bosque: drops de mob e carvão vêm de Minions
    if (cur_area == "floresta" || cur_area == "bosque") && (mob_drops.contains(&col_id) || col_id == "coal") {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    let non_tumba = ["string", "spider_eye", "rotten_flesh", "gunpowder", "ender_pearl", "slime_ball"];
    if cur_area == "tumba" && non_tumba.contains(&col_id) {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    let non_end = ["string", "spider_eye", "rotten_flesh", "gunpowder", "bone", "coal", "blaze_rod", "magma_cream", "slime_ball"];
    if cur_area == "end" && non_end.contains(&col_id) {
        return ("ilha".into(), "".into(), "ilha".into(), true);
    }
    let seg_cam = if cur_area == "mina" { cur_camada.to_string() } else { String::new() };
    let seg_key = if !seg_cam.is_empty() { format!("{}::{}", cur_area, seg_cam) } else { cur_area.to_string() };
    (cur_area.to_string(), seg_cam, seg_key, false)
}

fn count_stock_id(est: &Value, target: &str) -> f64 {
    let mut sum = est.get("inventario").and_then(|i| i.get(target)).and_then(|v| v.as_f64()).unwrap_or(0.0);
    if let Some(gd) = est.get("guardado").and_then(|v| v.as_object()) {
        for bag in gd.values() {
            sum += bag.get(target).and_then(|v| v.as_f64()).unwrap_or(0.0);
        }
    }
    sum
}

fn handle_farm(conn: &Connection, query: &HashMap<String, String>) -> Value {
    let win_str = query.get("windowMin").map(|s| s.as_str()).unwrap_or("60");
    let win_min: i64 = if win_str == "all" { 0 } else { win_str.parse().unwrap_or(60) };
    let area_filter = query.get("area").cloned().unwrap_or_default();
    let pid_filter = query.get("playerId").cloned().unwrap_or_default();
    let since = if win_min > 0 { now_ms() - win_min * 60_000 } else { 0 };
    let names = load_names_map(conn);

    let mut bazar: HashMap<String, f64> = HashMap::new();
    if let Ok(mut st) = conn.prepare("SELECT item_id, COALESCE(compra, venda) FROM bazar_prices") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<f64>>(1)?))) {
            for (k, v) in rows.flatten() {
                if let Some(p) = v {
                    bazar.insert(k, p);
                }
            }
        }
    }

    let mut snaps: Vec<(String, i64, String, String, Value)> = Vec::new();
    let sql = if !pid_filter.is_empty() {
        "SELECT COALESCE(player_id,''), captured_at, COALESCE(area,''), COALESCE(camada,''), estado_json FROM state_snapshots WHERE captured_at >= ?1 AND player_id = ?2 ORDER BY captured_at ASC"
    } else {
        "SELECT COALESCE(player_id,''), captured_at, COALESCE(area,''), COALESCE(camada,''), estado_json FROM state_snapshots WHERE captured_at >= ?1 ORDER BY captured_at ASC"
    };

    if let Ok(mut st) = conn.prepare(sql) {
        let mut parse_row = |pid: String, cap: i64, ar: String, cm: String, js: String| {
            if let Ok(v) = serde_json::from_str::<Value>(&js) {
                let p = if pid.is_empty() { v.get("id").and_then(|x| x.as_str()).unwrap_or("def").to_string() } else { pid };
                snaps.push((p, cap, ar, cm, v));
            }
        };
        if !pid_filter.is_empty() {
            if let Ok(rows) = st.query_map(params![since, pid_filter], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))) {
                for (p, c, a, m, j) in rows.flatten() { parse_row(p, c, a, m, j); }
            }
        } else if let Ok(rows) = st.query_map(params![since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))) {
            for (p, c, a, m, j) in rows.flatten() { parse_row(p, c, a, m, j); }
        }
    }

    if snaps.len() < 2 {
        return json!({ "mode": "exact", "snapshotCount": snaps.len(), "elapsedSeconds": 0, "xpPerHour": 0, "segments": [], "areas": [], "items": [] });
    }

    struct ItemAcc {
        seg_key: String, area: String, camada: String, item_id: String, label_override: Option<String>,
        total_qty: f64, direct_qty: f64, is_direct_ench: bool, ench_npc: f64,
    }

    let mut seg_time: HashMap<String, i64> = HashMap::new();
    let mut seg_meta: HashMap<String, (String, String)> = HashMap::new();
    let mut seg_xp: HashMap<String, f64> = HashMap::new();
    let mut items_map: HashMap<String, ItemAcc> = HashMap::new();
    let mut prev_by_p: HashMap<String, (i64, String, String, Value)> = HashMap::new();
    let mut total_valid_ms: i64 = 0;

    for (pid, cap, ar, cm, est) in snaps {
        if let Some((pcap, par, pcm, pest)) = prev_by_p.get(&pid) {
            let dt = cap - *pcap;
            if dt > 0 && dt <= 7_200_000 {
                total_valid_ms += dt;
                let seg_area = if !ar.is_empty() { ar.clone() } else if !par.is_empty() { par.clone() } else { "desconhecido".into() };
                let seg_cam = if seg_area == "mina" { if !cm.is_empty() { cm.clone() } else { pcm.clone() } } else { String::new() };
                let seg_key = if !seg_cam.is_empty() { format!("{}::{}", seg_area, seg_cam) } else { seg_area.clone() };

                if area_filter.is_empty() || seg_area == area_filter || seg_key == area_filter {
                    *seg_time.entry(seg_key.clone()).or_insert(0) += dt;
                    seg_meta.entry(seg_key.clone()).or_insert((seg_area.clone(), seg_cam.clone()));
                }

                if let (Some(c1), Some(c2)) = (pest.get("colecoes").and_then(|v| v.as_object()), est.get("colecoes").and_then(|v| v.as_object())) {
                    for (col_id, v2) in c2 {
                        if col_id.ends_with("_rough") { continue; }
                        let d = v2.as_f64().unwrap_or(0.0) - c1.get(col_id).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        if d > 0.0 {
                            let (oa, oc, osk, is_pass) = resolve_owner(col_id, &seg_area, &seg_cam);
                            if !area_filter.is_empty() && oa != area_filter && osk != area_filter { continue; }
                            if is_pass {
                                seg_meta.entry(osk.clone()).or_insert((oa.clone(), String::new()));
                            }
                            let k = format!("{}||{}", osk, col_id);
                            let ent = items_map.entry(k).or_insert(ItemAcc {
                                seg_key: osk, area: oa, camada: oc, item_id: col_id.clone(),
                                label_override: None, total_qty: 0.0, direct_qty: 0.0, is_direct_ench: false, ench_npc: 0.0,
                            });
                            ent.total_qty += d;
                        }
                    }

                    // Direct Ench drops in Tumba
                    if seg_area == "tumba" && (area_filter.is_empty() || area_filter == "tumba") {
                        let specs = [
                            ("magma_cream", "ench_magma_cream", "Creme de Magma Encantado (Drop + Comp.)", 1280.0),
                            ("blaze_rod", "ench_blaze_rod", "Vara de Blaze Encantada (Drop + Comp.)", 1440.0),
                            ("coal", "ench_coal", "Carvão Encantado (Drop + Comp.)", 320.0),
                        ];
                        for (base_id, ench_id, lbl, npc_p) in specs {
                            let col_d = (c2.get(base_id).and_then(|v| v.as_f64()).unwrap_or(0.0)
                                - c1.get(base_id).and_then(|v| v.as_f64()).unwrap_or(0.0)).max(0.0);
                            let sb_d = count_stock_id(&est, base_id) - count_stock_id(pest, base_id);
                            let se_d = count_stock_id(&est, ench_id) - count_stock_id(pest, ench_id);
                            let mut direct = 0.0;
                            if se_d >= 0.0 {
                                let est_dir = ((sb_d + se_d * 160.0 - col_d) / 160.0).round();
                                if est_dir > 0.0 && est_dir <= 25.0 { direct = est_dir; }
                            }
                            let tot_gain = col_d / 160.0 + direct;
                            if tot_gain > 0.0 {
                                let k = format!("tumba||{}", ench_id);
                                let ent = items_map.entry(k).or_insert(ItemAcc {
                                    seg_key: "tumba".into(), area: "tumba".into(), camada: String::new(),
                                    item_id: ench_id.into(), label_override: Some(lbl.into()),
                                    total_qty: 0.0, direct_qty: 0.0, is_direct_ench: true, ench_npc: npc_p,
                                });
                                ent.total_qty += tot_gain;
                                ent.direct_qty += direct;
                            }
                        }
                    }
                }

                if let (Some(h1), Some(h2)) = (pest.get("habilidades").and_then(|v| v.as_object()), est.get("habilidades").and_then(|v| v.as_object())) {
                    let mut xpd = 0.0;
                    for (sk, v2) in h2 {
                        let d = v2.as_f64().unwrap_or(0.0) - h1.get(sk).and_then(|x| x.as_f64()).unwrap_or(0.0);
                        if d > 0.0 { xpd += d; }
                    }
                    if xpd > 0.0 {
                        *seg_xp.entry(seg_key).or_insert(0.0) += xpd;
                    }
                }
            }
        }
        prev_by_p.insert(pid, (cap, ar, cm, est));
    }

    for sk in seg_meta.keys() {
        if !seg_time.contains_key(sk) && total_valid_ms > 0 {
            seg_time.insert(sk.clone(), total_valid_ms);
        }
    }

    let mut seg_gold: HashMap<String, i64> = HashMap::new();
    let mut out_items: Vec<(i64, Value)> = Vec::new();

    for acc in items_map.into_values() {
        let ms = (*seg_time.get(&acc.seg_key).unwrap_or(&1000)).max(1000) as f64;
        let hours = ms / 3_600_000.0;
        let per_h = acc.total_qty / hours;
        let per_8h = per_h * 8.0;

        if acc.is_direct_ench {
            let up = bazar.get(&acc.item_id).copied().unwrap_or(acc.ench_npc);
            let src = if bazar.contains_key(&acc.item_id) { "Bazar" } else { "NPC" };
            let gph = (per_h * up).round() as i64;
            let dir_gph = ((acc.direct_qty / hours) * up).round() as i64;
            *seg_gold.entry(acc.seg_key.clone()).or_insert(0) += dir_gph;
            out_items.push((gph, json!({
                "area": acc.area, "camada": if acc.camada.is_empty() { Value::Null } else { json!(acc.camada) },
                "segKey": acc.seg_key, "item_id": acc.item_id, "name_pt": acc.label_override,
                "totalQty": (acc.total_qty * 10.0).round() / 10.0,
                "sampleSeconds": (ms / 1000.0).round() as i64,
                "perHour": (per_h * 10.0).round() / 10.0,
                "per8Hours": per_8h.round() as i64,
                "enchPerHour": (per_h * 10.0).round() / 10.0,
                "enchPer8Hours": per_8h.round() as i64,
                "unitPrice": up, "priceSource": src, "estimatedGoldPerHour": gph
            })));
            continue;
        }

        let ench_h = if acc.item_id.starts_with("ench_") { per_h } else { per_h / 160.0 };
        let price_key = if acc.item_id == "raw_gold" && acc.camada == "anas_reais" { "gold_ingot" } else { &acc.item_id };
        let (up, src) = if let Some(&bp) = bazar.get(price_key) {
            (Some(bp), Some("Bazar"))
        } else if let Some(np) = npc_price(price_key) {
            (Some(np), Some("NPC"))
        } else {
            (None, None)
        };
        let gph = up.map(|p| (per_h * p).round() as i64);
        if let Some(g) = gph {
            *seg_gold.entry(acc.seg_key.clone()).or_insert(0) += g;
        }
        let nm = if acc.item_id == "raw_gold" && acc.camada == "anas_reais" {
            "Lingote de Ouro".to_string()
        } else {
            fmt_item_name(&acc.item_id, &names)
        };
        out_items.push((gph.unwrap_or(0), json!({
            "area": acc.area, "camada": if acc.camada.is_empty() { Value::Null } else { json!(acc.camada) },
            "segKey": acc.seg_key, "item_id": acc.item_id, "name_pt": nm,
            "totalQty": acc.total_qty.round() as i64,
            "sampleSeconds": (ms / 1000.0).round() as i64,
            "perHour": (per_h * 10.0).round() / 10.0,
            "per8Hours": per_8h.round() as i64,
            "enchPerHour": (ench_h * 100.0).round() / 100.0,
            "enchPer8Hours": (ench_h * 8.0 * 10.0).round() / 10.0,
            "unitPrice": up, "priceSource": src, "estimatedGoldPerHour": gph
        })));
    }

    out_items.sort_by(|a, b| b.0.cmp(&a.0));
    let items_json: Vec<Value> = out_items.into_iter().map(|(_, v)| v).collect();

    let mut segs: Vec<(i64, Value)> = seg_time
        .iter()
        .filter_map(|(sk, &ms)| {
            let (ar, cm) = seg_meta.get(sk)?;
            let hrs = (ms as f64 / 3_600_000.0).max(1.0 / 3600.0);
            let xph = (*seg_xp.get(sk).unwrap_or(&0.0) / hrs).round() as i64;
            let gph = *seg_gold.get(sk).unwrap_or(&0);
            Some((gph, json!({
                "segKey": sk, "area": ar, "camada": if cm.is_empty() { Value::Null } else { json!(cm) },
                "sampleSeconds": ms / 1000, "xpPerHour": xph, "estimatedGoldPerHour": gph
            })))
        })
        .collect();
    segs.sort_by(|a, b| b.0.cmp(&a.0));
    let segments: Vec<Value> = segs.into_iter().map(|(_, v)| v).collect();
    let areas: Vec<Value> = segments
        .iter()
        .map(|s| json!({ "area": s["segKey"], "labelArea": s["area"], "camada": s["camada"], "events": s["sampleSeconds"] }))
        .collect();

    let tot_ms: i64 = seg_time.values().sum();
    let tot_xp: f64 = seg_xp.values().sum();
    let tot_xph = if tot_ms > 0 { (tot_xp / (tot_ms as f64 / 3_600_000.0)).round() as i64 } else { 0 };

    json!({
        "mode": "exact", "snapshotCount": prev_by_p.len(), "elapsedSeconds": tot_ms / 1000,
        "xpPerHour": tot_xph, "segments": segments, "areas": areas, "items": items_json
    })
}

fn floor_label(andar: i64) -> String {
    match andar {
        1..=7 => format!("Catacumbas {}", ["I","II","III","IV","V","VI","VII"][(andar-1) as usize]),
        11 => "Kuudra Básico".into(),
        12 => "Kuudra Quente".into(),
        13 => "Kuudra Ardente".into(),
        14 => "Kuudra Feroz".into(),
        15 => "Kuudra Infernal".into(),
        _ => format!("Andar {}", andar),
    }
}

fn entry_gold(andar: i64) -> f64 {
    match andar {
        2 => 50_000.0, 3 => 150_000.0, 4 => 300_000.0, 5 => 500_000.0,
        11 => 100_000.0, 12 => 250_000.0, 13 => 500_000.0, 14 => 1_000_000.0, 15 => 2_000_000.0,
        _ => 0.0,
    }
}

fn handle_dungeons(conn: &Connection, query: &HashMap<String, String>) -> Value {
    let dtype = query.get("type").map(|s| s.as_str()).unwrap_or("all");
    let limit = query.get("limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(50).min(200);
    let since = query.get("since").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let pid = query.get("playerId").map(|s| s.as_str()).unwrap_or("");
    let names = load_names_map(conn);

    let mut conds = Vec::new();
    if dtype == "catacumbas" { conds.push("is_kuudra = 0".to_string()); }
    if dtype == "kuudra" { conds.push("is_kuudra = 1".to_string()); }
    if !pid.is_empty() {
        let escaped = pid.replace('\'', "");
        if escaped == "22ae66a71441" {
            conds.push(format!("(player_id = '{}' OR player_id IS NULL)", escaped));
        } else {
            conds.push(format!("player_id = '{}'", escaped));
        }
    }
    let all_where = if conds.is_empty() { String::new() } else { format!("WHERE {}", conds.join(" AND ")) };
    let all_time: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM dungeon_runs {}", all_where), [], |r| r.get(0)).unwrap_or(0);

    if since > 0 { conds.push(format!("finished_at >= {}", since)); }
    let sql_where = if conds.is_empty() { String::new() } else { format!("WHERE {}", conds.join(" AND ")) };

    let mut runs = Vec::new();
    let mut grade_counts: HashMap<String, i64> = HashMap::new();
    let mut drop_totals: HashMap<String, f64> = HashMap::new();
    let mut total_wins = 0i64;
    let mut total_gold = 0.0;
    let mut total_entry = 0.0;
    let mut total_xp = 0.0;
    let mut total_ms = 0i64;
    let mut timed = 0i64;

    struct FlAcc { andar: i64, is_k: bool, runs: i64, splus: i64, keys_ret: i64, ms: i64, timed: i64, gold: f64, xp: f64, drops: HashMap<String, (f64, i64)> }
    let mut floors: HashMap<i64, FlAcc> = HashMap::new();

    if let Ok(mut st) = conn.prepare(&format!("SELECT corrida_id, finished_at, COALESCE(andar,0), is_kuudra, ok, COALESCE(nota,'—'), COALESCE(tempo_ms,0), COALESCE(mortes,0), COALESCE(xp,0), COALESCE(ouro,0), COALESCE(itens_json,'{{}}'), COALESCE(jogadores_json,'[]') FROM dungeon_runs {} ORDER BY finished_at DESC", sql_where)) {
        if let Ok(rows) = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?, r.get::<_, i64>(7)?,
                r.get::<_, f64>(8)?, r.get::<_, f64>(9)?, r.get::<_, String>(10)?, r.get::<_, String>(11)?,
            ))
        }) {
            for (cid, fin, andar, isk, ok, nota, tms, mortes, xp, ouro, ijs, jjs) in rows.flatten() {
                if ok != 0 { total_wins += 1; }
                total_gold += ouro;
                total_entry += entry_gold(andar);
                total_xp += xp;
                if tms > 0 { total_ms += tms; timed += 1; }
                if nota != "—" { *grade_counts.entry(nota.clone()).or_insert(0) += 1; }

                let itens_obj: Map<String, Value> = serde_json::from_str(&ijs).unwrap_or_default();
                let mut ret_key = false;
                let fl = floors.entry(andar).or_insert(FlAcc { andar, is_k: isk != 0, runs: 0, splus: 0, keys_ret: 0, ms: 0, timed: 0, gold: 0.0, xp: 0.0, drops: HashMap::new() });
                fl.runs += 1;
                if nota == "S+" { fl.splus += 1; }
                if tms > 0 { fl.ms += tms; fl.timed += 1; }
                fl.gold += ouro;
                fl.xp += xp;

                let mut dlist = Vec::new();
                for (id, qv) in itens_obj {
                    let q = qv.as_f64().unwrap_or(0.0);
                    *drop_totals.entry(id.clone()).or_insert(0.0) += q;
                    if q > 0.0 {
                        let fd = fl.drops.entry(id.clone()).or_insert((0.0, 0));
                        fd.0 += q; fd.1 += 1;
                    }
                    if id.starts_with("chave_") && q > 0.0 { ret_key = true; }
                    dlist.push(json!({ "item_id": id, "name_pt": fmt_item_name(&id, &names), "qty": q }));
                }
                if ret_key { fl.keys_ret += 1; }

                let jogs_raw: Vec<Value> = serde_json::from_str(&jjs).unwrap_or_default();
                let tot_dmg: f64 = jogs_raw.iter().filter_map(|j| j.get("dano").and_then(|v| v.as_f64())).sum();
                let mut jogs_out: Vec<Value> = jogs_raw.iter().map(|j| {
                    let d = j.get("dano").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let pct = if tot_dmg > 0.0 { ((d / tot_dmg) * 1000.0).round() / 10.0 } else { 0.0 };
                    let esp = j.get("espada").and_then(|v| v.as_str()).map(|s| fmt_item_name(s, &names));
                    json!({
                        "nick": j.get("nick"), "papel": j.get("papel"), "dano": d, "danoPct": pct,
                        "cura": j.get("cura").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        "tankado": j.get("tankado").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        "mortes": j.get("mortes").and_then(|v| v.as_i64()).unwrap_or(0),
                        "espada": esp
                    })
                }).collect();
                jogs_out.sort_by(|a, b| b["dano"].as_f64().partial_cmp(&a["dano"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));

                runs.push(json!({
                    "corrida_id": cid, "finished_at": fin, "andar": andar, "floorLabel": floor_label(andar),
                    "isKuudra": isk != 0, "ok": ok != 0, "nota": nota, "tempo_ms": tms, "mortes": mortes,
                    "xp": xp, "ouro": ouro, "returnedKey": ret_key, "drops": dlist, "jogadores": jogs_out
                }));
            }
        }
    }

    let total_runs = runs.len() as i64;
    let mut by_floor: Vec<(i64, Value)> = floors.into_values().map(|f| {
        let mut fdrops: Vec<(f64, Value)> = f.drops.into_iter().map(|(id, (tot, rwd))| {
            (tot, json!({
                "item_id": id, "name_pt": fmt_item_name(&id, &names), "total": tot, "runsWithDrop": rwd,
                "dropRatePct": if f.runs > 0 { ((rwd as f64 / f.runs as f64)*1000.0).round()/10.0 } else { 0.0 },
                "avgPerRun": if f.runs > 0 { ((tot / f.runs as f64)*100.0).round()/100.0 } else { 0.0 },
                "isRare": id.starts_with("sb_") || id.starts_with("pet_")
            }))
        }).collect();
        fdrops.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        (f.andar, json!({
            "andar": f.andar, "label": floor_label(f.andar), "isKuudra": f.is_k, "runs": f.runs,
            "sPlusRate": if f.runs > 0 { ((f.splus as f64 / f.runs as f64)*1000.0).round()/10.0 } else { 0.0 },
            "keysReturned": f.keys_ret, "netKeysSpent": (f.runs - f.keys_ret).max(0),
            "keyReturnRate": if f.runs > 0 { ((f.keys_ret as f64 / f.runs as f64)*1000.0).round()/10.0 } else { 0.0 },
            "avgTimeSec": if f.timed > 0 { json!(f.ms / f.timed / 1000) } else { Value::Null },
            "avgGold": if f.runs > 0 { (f.gold / f.runs as f64).round() as i64 } else { 0 },
            "avgXp": if f.runs > 0 { (f.xp / f.runs as f64).round() as i64 } else { 0 },
            "drops": fdrops.into_iter().map(|(_,v)| v).collect::<Vec<_>>()
        }))
    }).collect();
    by_floor.sort_by_key(|(a, _)| *a);

    let mut dsum: Vec<(f64, Value)> = drop_totals.into_iter().map(|(id, tot)| {
        (tot, json!({
            "item_id": id, "name_pt": fmt_item_name(&id, &names), "total": tot,
            "avgPerRun": if total_runs > 0 { ((tot / total_runs as f64)*100.0).round()/100.0 } else { 0.0 }
        }))
    }).collect();
    dsum.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    runs.truncate(limit);
    json!({
        "allTimeTotalRuns": all_time,
        "totalRuns": total_runs,
        "totalWins": total_wins,
        "winRate": if total_runs > 0 { ((total_wins as f64 / total_runs as f64)*1000.0).round()/10.0 } else { 0.0 },
        "avgTimeSec": if timed > 0 { json!(total_ms / timed / 1000) } else { Value::Null },
        "totalGold": total_gold, "totalEntryGold": total_entry, "netGold": total_gold - total_entry,
        "totalXp": total_xp, "gradeCounts": grade_counts,
        "rareTracker": { "totalRareDrops": 0, "runsSinceLastRare": total_runs, "lastRareDrop": Value::Null },
        "byFloor": by_floor.into_iter().map(|(_,v)| v).collect::<Vec<_>>(),
        "dropsSummary": dsum.into_iter().map(|(_,v)| v).collect::<Vec<_>>(),
        "runs": runs
    })
}

fn handle_combat(conn: &Connection, query: &HashMap<String, String>) -> Value {
    let win_str = query.get("windowMin").map(|s| s.as_str()).unwrap_or("all");
    let win_min: i64 = if win_str == "all" { 0 } else { win_str.parse().unwrap_or(0) };
    let area = query.get("area").cloned().unwrap_or_default();
    let pid = query.get("playerId").map(|s| s.as_str()).unwrap_or("");
    let since = if win_min > 0 { now_ms() - win_min * 60_000 } else { 0 };
    let names = load_names_map(conn);

    let mut conds = vec![format!("recorded_at >= {}", since)];
    if !pid.is_empty() {
        let esc = pid.replace('\'', "");
        if esc == "22ae66a71441" { conds.push(format!("(player_id = '{}' OR player_id IS NULL)", esc)); }
        else { conds.push(format!("player_id = '{}'", esc)); }
    }
    let area_where = conds.join(" AND ");
    if !area.is_empty() {
        conds.push(format!("area = '{}'", area.replace('\'', "")));
    }
    let full_where = conds.join(" AND ");

    let mut areas = Vec::new();
    if let Ok(mut st) = conn.prepare(&format!("SELECT COALESCE(area,''), COUNT(*) as h FROM combat_hits WHERE {} GROUP BY area ORDER BY h DESC", area_where)) {
        if let Ok(rows) = st.query_map([], |r| Ok(json!({ "area": r.get::<_, String>(0)?, "hits": r.get::<_, i64>(1)? }))) {
            for r in rows.flatten() { areas.push(r); }
        }
    }

    let mut raw_rows = Vec::new();
    let mut best_by_area: HashMap<String, f64> = HashMap::new();
    if let Ok(mut st) = conn.prepare(&format!(
        "SELECT COALESCE(area,''), COALESCE(weapon_id,''), COUNT(*), AVG(dano), MAX(dano), SUM(critico),
                AVG(CASE WHEN critico=0 THEN dano END), AVG(CASE WHEN critico=1 THEN dano END)
         FROM combat_hits WHERE {} GROUP BY area, weapon_id ORDER BY area ASC, AVG(dano) DESC", full_where
    )) {
        if let Ok(rows) = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?,
                r.get::<_, f64>(3).unwrap_or(0.0), r.get::<_, f64>(4).unwrap_or(0.0),
                r.get::<_, i64>(5).unwrap_or(0), r.get::<_, Option<f64>>(6)?, r.get::<_, Option<f64>>(7)?,
            ))
        }) {
            for row in rows.flatten() {
                let b = best_by_area.entry(row.0.clone()).or_insert(0.0);
                if row.3 > *b { *b = row.3; }
                raw_rows.push(row);
            }
        }
    }

    let weapons: Vec<Value> = raw_rows.into_iter().map(|(ar, wid, hits, avg, mx, crits, avgn, avgc)| {
        let best = (*best_by_area.get(&ar).unwrap_or(&avg)).max(1.0);
        let rel = ((avg / best) * 1000.0).round() / 10.0;
        let cr = if hits > 0 { ((crits as f64 / hits as f64) * 1000.0).round() / 10.0 } else { 0.0 };
        json!({
            "area": ar, "weapon_id": wid, "weapon_name": fmt_item_name(&wid, &names),
            "totalHits": hits, "avgDamage": avg.round() as i64,
            "avgNormal": avgn.map(|x| x.round() as i64),
            "avgCrit": avgc.map(|x| x.round() as i64),
            "maxCrit": mx.round() as i64, "critRate": cr,
            "relativePct": rel, "isBestInArea": avg >= best * 0.999
        })
    }).collect();

    json!({ "areas": areas, "weapons": weapons })
}
