use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn default_true() -> bool { true }

#[derive(Clone, Serialize, Deserialize)]
pub struct TelegramConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub bot_token: String,
    #[serde(default)]
    pub chat_id: String,
    #[serde(default)]
    pub discord_enabled: bool,
    #[serde(default)]
    pub discord_webhook_url: String,
    #[serde(default)]
    pub discord_mention_id: String,
    #[serde(default = "default_true")]
    pub alert_drops: bool,
    #[serde(default = "default_true")]
    pub alert_gems: bool,
    #[serde(default = "default_true")]
    pub alert_dg: bool,
    #[serde(default = "default_true")]
    pub alert_offline: bool,
    #[serde(default = "default_true")]
    pub alert_maint: bool,
}

impl TelegramConfig {
    pub fn tg_ready(&self) -> bool {
        self.enabled && !self.bot_token.trim().is_empty() && !self.chat_id.trim().is_empty()
    }
    pub fn discord_ready(&self) -> bool {
        self.discord_enabled && !self.discord_webhook_url.trim().is_empty()
    }
    pub fn any_channel_enabled(&self) -> bool {
        self.tg_ready() || self.discord_ready()
    }
}

impl Default for TelegramConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bot_token: String::new(),
            chat_id: String::new(),
            discord_enabled: false,
            discord_webhook_url: String::new(),
            discord_mention_id: String::new(),
            alert_drops: true,
            alert_gems: true,
            alert_dg: true,
            alert_offline: true,
            alert_maint: true,
        }
    }
}

pub fn load_config(app_dir: &PathBuf) -> TelegramConfig {
    let f = app_dir.join("rust_telegram.json");
    fs::read_to_string(&f)
        .ok()
        .and_then(|s| serde_json::from_str::<TelegramConfig>(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(app_dir: &PathBuf, cfg: &TelegramConfig) {
    let _ = fs::create_dir_all(app_dir);
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(app_dir.join("rust_telegram.json"), s);
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn winhttp_request_host(
    host_str: &str,
    method: &str,
    path: &str,
    body_json: Option<&str>,
    recv_timeout_ms: i32,
) -> Result<(u32, String), String> {
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    unsafe {
        let ua = to_wide("BlockIdleDeck/2.8");
        let h_sess = WinHttpOpen(ua.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, ptr::null(), ptr::null(), 0);
        if h_sess.is_null() {
            return Err("WinHttpOpen falhou".into());
        }
        let _ = WinHttpSetTimeouts(h_sess, 8000, 8000, 10000, recv_timeout_ms);

        let host = to_wide(host_str);
        let h_conn = WinHttpConnect(h_sess, host.as_ptr(), 443, 0);
        if h_conn.is_null() {
            WinHttpCloseHandle(h_sess);
            return Err("WinHttpConnect falhou".into());
        }

        let verb = to_wide(method);
        let obj = to_wide(path);
        let h_req = WinHttpOpenRequest(
            h_conn,
            verb.as_ptr(),
            obj.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            WinHttpCloseHandle(h_conn);
            WinHttpCloseHandle(h_sess);
            return Err("WinHttpOpenRequest falhou".into());
        }

        let hdrs = to_wide("Content-Type: application/json; charset=utf-8\r\n");
        let (h_ptr, h_len, b_ptr, b_len) = if let Some(b) = body_json {
            (hdrs.as_ptr(), (hdrs.len() - 1) as u32, b.as_ptr() as *const core::ffi::c_void, b.len() as u32)
        } else {
            (ptr::null(), 0, ptr::null(), 0)
        };

        let sent = WinHttpSendRequest(h_req, h_ptr, h_len, b_ptr, b_len, b_len, 0);
        if sent == 0 || WinHttpReceiveResponse(h_req, ptr::null_mut()) == 0 {
            WinHttpCloseHandle(h_req);
            WinHttpCloseHandle(h_conn);
            WinHttpCloseHandle(h_sess);
            return Err(format!("Falha na requisição HTTPS para {}", host_str));
        }

        let mut status: u32 = 0;
        let mut status_sz: u32 = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32) as *mut core::ffi::c_void,
            &mut status_sz,
            ptr::null_mut(),
        );

        let mut out = Vec::new();
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(h_req, &mut avail) == 0 || avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read = 0u32;
            if WinHttpReadData(h_req, chunk.as_mut_ptr() as *mut core::ffi::c_void, avail, &mut read) == 0 || read == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..read as usize]);
        }

        WinHttpCloseHandle(h_req);
        WinHttpCloseHandle(h_conn);
        WinHttpCloseHandle(h_sess);

        Ok((status, String::from_utf8_lossy(&out).to_string()))
    }
}

fn winhttp_request(method: &str, path: &str, body_json: Option<&str>, recv_timeout_ms: i32) -> Result<String, String> {
    let (_status, body) = winhttp_request_host("api.telegram.org", method, path, body_json, recv_timeout_ms)?;
    Ok(body)
}

pub fn send_text_sync(bot_token: &str, chat_id: &str, text: &str) -> Result<(), String> {
    if bot_token.trim().is_empty() || chat_id.trim().is_empty() {
        return Err("Token ou Chat ID vazio".into());
    }
    let path = format!("/bot{}/sendMessage", bot_token.trim());
    let payload = json!({
        "chat_id": chat_id.trim(),
        "text": text,
        "disable_web_page_preview": true
    })
    .to_string();
    let resp = winhttp_request("POST", &path, Some(&payload), 12000)?;
    if resp.contains("\"ok\":true") {
        Ok(())
    } else {
        Err(format!("Telegram retornou erro: {}", &resp[..resp.len().min(180)]))
    }
}

fn format_discord_mention(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if t.starts_with("<@") || t == "@everyone" || t == "@here" {
        return Some(t.to_string());
    }
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 15 {
        Some(format!("<@{}>", digits))
    } else {
        Some(t.to_string())
    }
}

fn is_important_alert_title(title: &str) -> bool {
    title.starts_with('❌')
        || title.starts_with('🚨')
        || title.starts_with('💥')
        || title.starts_with('⚠')
        || title.starts_with('🎁')
        || title.starts_with('🗡')
        || title.starts_with('💎')
}

pub fn send_discord_webhook_sync(
    webhook_url: &str,
    title: &str,
    description: &str,
    color: u32,
    mention_id: Option<&str>,
) -> Result<(), String> {
    let raw = webhook_url.trim();
    if raw.is_empty() {
        return Err("Cole a URL do Webhook do Discord primeiro".into());
    }
    let parsed = url::Url::parse(raw).map_err(|_| "URL do Webhook inválida".to_string())?;
    if parsed.scheme() != "https" {
        return Err("O Webhook do Discord precisa usar https://".into());
    }
    let host = parsed.host_str().unwrap_or("");
    let valid_host = host == "discord.com"
        || host == "discordapp.com"
        || host.ends_with(".discord.com")
        || host.ends_with(".discordapp.com");
    if !valid_host || !parsed.path().starts_with("/api/webhooks/") {
        return Err("URL não parece ser um Webhook oficial do Discord (/api/webhooks/...)".into());
    }
    let mut path_q = parsed.path().to_string();
    if let Some(q) = parsed.query() {
        path_q.push('?');
        path_q.push_str(q);
    }
    let mention_str = mention_id.and_then(format_discord_mention);
    let mut obj = json!({
        "username": "BlockIdle Deck",
        "embeds": [{
            "title": title,
            "description": description,
            "color": color,
            "footer": { "text": "BlockIdle Deck (Rust)" }
        }]
    });
    if let Some(m) = mention_str {
        if let Some(map) = obj.as_object_mut() {
            map.insert("content".into(), json!(m));
            map.insert("allowed_mentions".into(), json!({ "parse": ["users", "roles", "everyone"] }));
        }
    }
    let payload = obj.to_string();
    let (status, resp) = winhttp_request_host(host, "POST", &path_q, Some(&payload), 12000)?;
    if (200..=299).contains(&status) {
        Ok(())
    } else {
        Err(format!("Discord retornou HTTP {}: {}", status, &resp[..resp.len().min(180)]))
    }
}

fn infer_embed_color(text: &str) -> u32 {
    if text.starts_with('❌') || text.starts_with('💥') || text.starts_with('🚨') {
        0xEF4444 // Vermelho (Falha / Erro / Crash)
    } else if text.starts_with('⚠') || text.starts_with('⛽') {
        0xF59E0B // Laranja (Aviso / Nota < S+ / Offline / Manutenção)
    } else if text.starts_with('💎') {
        0xA855F7 // Roxo (Gema Rara)
    } else if text.starts_with('🗡') || text.starts_with('🎁') {
        0xEAB308 // Dourado (Equipamento / Drop Raro)
    } else {
        0x3B82F6 // Azul padrão
    }
}

pub fn send_alert_rich_async(shared_cfg: &Arc<Mutex<TelegramConfig>>, title: String, body: String, color: u32) {
    let cfg = match shared_cfg.lock() {
        Ok(g) => g.clone(),
        Err(_) => return,
    };
    if !cfg.any_channel_enabled() {
        return;
    }
    std::thread::spawn(move || {
        if cfg.tg_ready() {
            let full = if body.is_empty() {
                title.clone()
            } else {
                format!("{}\n{}", title, body)
            };
            let _ = send_text_sync(&cfg.bot_token, &cfg.chat_id, &full);
        }
        if cfg.discord_ready() {
            let mention = if is_important_alert_title(&title) && !cfg.discord_mention_id.trim().is_empty() {
                Some(cfg.discord_mention_id.as_str())
            } else {
                None
            };
            let _ = send_discord_webhook_sync(&cfg.discord_webhook_url, &title, &body, color, mention);
        }
    });
}

pub fn send_alert_async(shared_cfg: &Arc<Mutex<TelegramConfig>>, text: String) {
    let color = infer_embed_color(&text);
    let (title, body) = match text.split_once('\n') {
        Some((t, b)) => (t.to_string(), b.to_string()),
        None => (text, String::new()),
    };
    send_alert_rich_async(shared_cfg, title, body, color);
}

pub fn detect_chat_id(bot_token: &str) -> Result<(String, String), String> {
    let tok = bot_token.trim();
    if tok.is_empty() {
        return Err("Cole o Bot Token primeiro".into());
    }
    let path = format!("/bot{}/getUpdates?limit=10", tok);
    let resp = winhttp_request("GET", &path, None, 10000)?;
    let v: Value = serde_json::from_str(&resp).map_err(|_| "Resposta inválida do Telegram".to_string())?;
    let arr = v.get("result").and_then(|r| r.as_array()).ok_or("Token inválido ou sem retorno")?;
    for item in arr.iter().rev() {
        if let Some(chat) = item.get("message").and_then(|m| m.get("chat")) {
            if let Some(id) = chat.get("id").and_then(|x| x.as_i64()) {
                let first = chat.get("first_name").and_then(|x| x.as_str()).unwrap_or("Usuário");
                return Ok((id.to_string(), first.to_string()));
            }
        }
    }
    Err("Nenhuma mensagem encontrada. Abra seu bot no Telegram, mande /start e clique aqui novamente.".into())
}

// ---------- LONG-POLLING DE COMANDOS INTERATIVOS ----------
pub fn start_bot_poller(shared_cfg: Arc<Mutex<TelegramConfig>>, db_path: PathBuf) {
    std::thread::spawn(move || {
        let mut offset: i64 = 0;
        let mut initialized = false;

        loop {
            let cfg = match shared_cfg.lock() {
                Ok(g) => g.clone(),
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }
            };

            if !cfg.enabled || cfg.bot_token.trim().is_empty() || cfg.chat_id.trim().is_empty() {
                initialized = false;
                std::thread::sleep(Duration::from_secs(4));
                continue;
            }

            // Na 1ª iteração, pula mensagens antigas acumuladas antes do app abrir
            let path = if !initialized {
                format!("/bot{}/getUpdates?timeout=1&offset=-1", cfg.bot_token.trim())
            } else {
                format!("/bot{}/getUpdates?timeout=25&offset={}", cfg.bot_token.trim(), offset)
            };

            match winhttp_request("GET", &path, None, 32000) {
                Ok(body) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&body) {
                        if let Some(arr) = v.get("result").and_then(|r| r.as_array()) {
                            for upd in arr {
                                if let Some(uid) = upd.get("update_id").and_then(|x| x.as_i64()) {
                                    offset = offset.max(uid + 1);
                                }
                                if !initialized {
                                    continue;
                                }
                                let msg = match upd.get("message") {
                                    Some(m) => m,
                                    None => continue,
                                };
                                let cid = msg
                                    .get("chat")
                                    .and_then(|c| c.get("id"))
                                    .and_then(|x| x.as_i64())
                                    .map(|x| x.to_string())
                                    .unwrap_or_default();
                                // Segurança estrita: responde SOMENTE ao Chat ID configurado!
                                if cid != cfg.chat_id.trim() {
                                    continue;
                                }
                                let text = msg.get("text").and_then(|t| t.as_str()).unwrap_or("").trim();
                                if text.is_empty() {
                                    continue;
                                }
                                let reply = handle_command(text, &db_path);
                                let _ = send_text_sync(&cfg.bot_token, &cfg.chat_id, &reply);
                            }
                        }
                    }
                    initialized = true;
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
        }
    });
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn fmt_num(n: f64) -> String {
    if n >= 1_000_000_000.0 {
        format!("{:.2}B", n / 1_000_000_000.0)
    } else if n >= 1_000_000.0 {
        format!("{:.2}M", n / 1_000_000.0)
    } else if n >= 1_000.0 {
        format!("{:.1}K", n / 1_000.0)
    } else {
        format!("{:.0}", n)
    }
}

fn load_names(conn: &Connection) -> HashMap<String, String> {
    let mut m = HashMap::new();
    if let Ok(mut st) = conn.prepare("SELECT item_id, name_pt FROM item_names") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (k, v) in rows.flatten() {
                m.insert(k, v);
            }
        }
    }
    m
}

fn load_bazar(conn: &Connection) -> HashMap<String, f64> {
    let mut m = HashMap::new();
    if let Ok(mut st) = conn.prepare("SELECT item_id, COALESCE(compra, venda) FROM bazar_prices") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<f64>>(1)?))) {
            for (k, v) in rows.flatten() {
                if let Some(p) = v {
                    m.insert(k, p);
                }
            }
        }
    }
    m
}

fn latest_players_states(conn: &Connection) -> Vec<(String, String, i64, String, Value)> {
    let mut out = Vec::new();
    let sql = "SELECT p.player_id, p.name, s.captured_at, COALESCE(s.area,'?'), s.estado_json
               FROM players p
               JOIN state_snapshots s ON s.id = (
                 SELECT id FROM state_snapshots WHERE player_id = p.player_id ORDER BY captured_at DESC LIMIT 1
               )
               ORDER BY p.updated_at DESC";
    if let Ok(mut st) = conn.prepare(sql) {
        if let Ok(rows) = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        }) {
            for (pid, name, ts, area, ej) in rows.flatten() {
                if let Ok(v) = serde_json::from_str::<Value>(&ej) {
                    out.push((pid, name, ts, area, v));
                }
            }
        }
    }
    out
}

fn handle_command(raw: &str, db_path: &PathBuf) -> String {
    let mut parts = raw.trim().splitn(2, char::is_whitespace);
    let cmd = parts.next().unwrap_or("").to_lowercase();
    let arg = parts.next().unwrap_or("").trim();

    let conn = match Connection::open(db_path) {
        Ok(c) => c,
        Err(_) => return "⚠️ Banco de dados local ainda não disponível.".into(),
    };

    match cmd.as_str() {
        "/start" | "/ajuda" | "/help" => {
            "🤖 BlockIdle Deck — Comandos:\n\n\
             /status — Resumo de todas as contas (área, ouro, broca, online)\n\
             /item <nome> — Consulta estoque + valor no Bazar (ex: /item rubi)\n\
             /skill [conta] — Nível das skills e Poder Mágico\n\
             /kuudra — Chaves do Kuudra (1–5) + últimas runs\n\
             /rng [conta] — Progresso do RNG Meter (Kuudra, Cata, Slayers)\n\
             /farm [conta] — Taxa de farm ao vivo (última 1h)\n\
             /ajuda — Mostra esta lista".into()
        }
        "/status" | "/contas" => cmd_status(&conn),
        "/item" | "/estoque" => cmd_item(&conn, arg),
        "/skill" | "/skills" | "/nivel" => cmd_skills(&conn, arg),
        "/kuudra" | "/chaves" | "/dg" => cmd_kuudra(&conn),
        "/rng" => cmd_rng(&conn, arg),
        "/farm" => cmd_farm(&conn, arg),
        _ => "❓ Comando não reconhecido. Envie /ajuda para ver os comandos.".into(),
    }
}

fn cmd_status(conn: &Connection) -> String {
    let list = latest_players_states(conn);
    if list.is_empty() {
        return "📭 Nenhuma conta registrada no banco ainda.".into();
    }
    let now = now_ms();
    let mut lines = vec!["📊 Status das Contas:".to_string()];
    for (_pid, name, ts, area, est) in list {
        let ago_s = ((now - ts).max(0)) / 1000;
        let online = if ago_s < 120 { "🟢" } else { "🔴" };
        let ouro = est.get("ouro").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let banco = est.get("banco").and_then(|b| b.get("saldo")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mf = est.get("magicFind").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let fuel = est.get("combustivelBroca").and_then(|v| v.as_f64())
            .or_else(|| est.get("brocaFuel").and_then(|v| v.as_f64()))
            .unwrap_or(-1.0);
        let fuel_txt = if fuel >= 0.0 { format!(" · ⛽ {}", fmt_num(fuel)) } else { String::new() };
        lines.push(format!(
            "\n{} {} ({})\n   💰 Bolsa: {} | Banco: {}\n   🍀 MF: {:.0}{} · há {}s",
            online, name, area, fmt_num(ouro), fmt_num(banco), mf, fuel_txt, ago_s
        ));
    }
    lines.join("\n")
}

fn cmd_item(conn: &Connection, query: &str) -> String {
    if query.is_empty() {
        return "🔎 Use: /item <nome do item>\nEx: /item magma ou /item rubi".into();
    }
    let q = query.to_lowercase();
    let names = load_names(conn);
    let bazar = load_bazar(conn);
    let list = latest_players_states(conn);

    let mut matches: Vec<(String, String, f64, f64)> = Vec::new(); // (conta, nome_pt, qty, unit_price)
    for (_pid, cname, _ts, _area, est) in list {
        let mut stock: HashMap<String, f64> = HashMap::new();
        if let Some(inv) = est.get("inventario").and_then(|v| v.as_object()) {
            for (k, v) in inv {
                if let Some(n) = v.as_f64() {
                    if n > 0.0 { *stock.entry(k.clone()).or_insert(0.0) += n; }
                }
            }
        }
        if let Some(gd) = est.get("guardado").and_then(|v| v.as_object()) {
            for bag in gd.values() {
                if let Some(obj) = bag.as_object() {
                    for (k, v) in obj {
                        if let Some(n) = v.as_f64() {
                            if n > 0.0 { *stock.entry(k.clone()).or_insert(0.0) += n; }
                        }
                    }
                }
            }
        }
        for (id, qty) in stock {
            let pt = names.get(&id).cloned().unwrap_or_else(|| id.replace('_', " "));
            if id.to_lowercase().contains(&q) || pt.to_lowercase().contains(&q) {
                let price = bazar.get(&id).copied().unwrap_or(0.0);
                matches.push((cname.clone(), pt, qty, price));
            }
        }
    }

    if matches.is_empty() {
        return format!("🔍 Nenhum item encontrado para \"{}\".", query);
    }
    matches.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![format!("🎒 Estoque para \"{}\":", query)];
    for (cname, pt, qty, price) in matches.into_iter().take(15) {
        if price > 0.0 {
            out.push(format!("• [{}] {}: {} (~{} ouro)", cname, pt, fmt_num(qty), fmt_num(qty * price)));
        } else {
            out.push(format!("• [{}] {}: {}", cname, pt, fmt_num(qty)));
        }
    }
    out.join("\n")
}

fn cmd_skills(conn: &Connection, filter: &str) -> String {
    let list = latest_players_states(conn);
    let flt = filter.to_lowercase();
    let target = list.into_iter().find(|(_, n, _, _, _)| flt.is_empty() || n.to_lowercase().contains(&flt));
    let Some((_, name, _, area, est)) = target else {
        return format!("❓ Conta \"{}\" não encontrada.", filter);
    };

    let mut lines = vec![format!("⭐ Skills de {} ({}):", name, area)];
    if let Some(pm) = est.get("poderMagico").and_then(|v| v.as_f64()) {
        lines.push(format!("🔮 Poder Mágico: {:.0}", pm));
    }
    let sk_obj = est.get("skills").and_then(|v| v.as_object())
        .or_else(|| est.get("habilidades").and_then(|v| v.as_object()));
    if let Some(obj) = sk_obj {
        let mut entries: Vec<(String, String)> = Vec::new();
        for (k, v) in obj {
            let txt = if let Some(n) = v.as_f64() {
                format!("Nv. {:.0}", n)
            } else if let Some(o) = v.as_object() {
                let lv = o.get("nivel").or_else(|| o.get("level")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                format!("Nv. {:.0}", lv)
            } else {
                continue;
            };
            entries.push((k.clone(), txt));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (k, v) in entries {
            lines.push(format!("• {}: {}", k, v));
        }
    } else {
        lines.push("(Nenhum mapa de skills encontrado no último snapshot)".into());
    }
    lines.join("\n")
}

fn cmd_kuudra(conn: &Connection) -> String {
    let list = latest_players_states(conn);
    let Some((_, name, _, _, est)) = list.into_iter().next() else {
        return "📭 Nenhum dado registrado ainda.".into();
    };
    let count = |id: &str| -> f64 {
        let mut sum = est.get("inventario").and_then(|i| i.get(id)).and_then(|v| v.as_f64()).unwrap_or(0.0);
        if let Some(gd) = est.get("guardado").and_then(|v| v.as_object()) {
            for bag in gd.values() {
                sum += bag.get(id).and_then(|v| v.as_f64()).unwrap_or(0.0);
            }
        }
        sum
    };
    let mut lines = vec![
        format!("🔑 Kuudra ({}):", name),
        format!(
            "• Chaves: A1={} | A2={} | A3={} | A4={} | A5={}",
            count("chave_kuudra_1") as i64,
            count("chave_kuudra_2") as i64,
            count("chave_kuudra_3") as i64,
            count("chave_kuudra_4") as i64,
            count("chave_kuudra_5") as i64,
        ),
        format!(
            "• Materiais: Essência={} | Dentes={} | Magma Enc={} | Blaze Enc={}",
            count("essencia_carmesim") as i64,
            count("dente_kuudra") as i64,
            count("ench_magma_cream") as i64,
            count("ench_blaze_rod") as i64,
        ),
    ];

    if let Ok(mut st) = conn.prepare(
        "SELECT andar, is_kuudra, ok, COALESCE(nota,'?'), COALESCE(tempo_ms,0), COALESCE(mortes,0)
         FROM dungeon_runs ORDER BY finished_at DESC LIMIT 5",
    ) {
        if let Ok(rows) = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0).unwrap_or(0),
                r.get::<_, i64>(1).unwrap_or(0),
                r.get::<_, i64>(2).unwrap_or(0),
                r.get::<_, String>(3).unwrap_or_default(),
                r.get::<_, i64>(4).unwrap_or(0),
                r.get::<_, i64>(5).unwrap_or(0),
            ))
        }) {
            let mut has_runs = false;
            for (andar, is_k, ok, nota, tms, mortes) in rows.flatten() {
                if !has_runs {
                    lines.push("\n🏰 Últimas Runs:".into());
                    has_runs = true;
                }
                let kind = if is_k != 0 { "Kuudra" } else { "Catacumbas" };
                let disp_a = if is_k != 0 && andar > 10 { andar - 10 } else { andar };
                let ic = if ok != 0 { "✅" } else { "❌" };
                lines.push(format!("{} {} A{} · Nota {} · {:.1}s · {} mortes", ic, kind, disp_a, nota, (tms as f64) / 1000.0, mortes));
            }
        }
    }
    lines.join("\n")
}

fn cmd_rng(conn: &Connection, filter: &str) -> String {
    let list = latest_players_states(conn);
    let flt = filter.to_lowercase();
    let target = list.into_iter().find(|(_, n, _, _, _)| flt.is_empty() || n.to_lowercase().contains(&flt));
    let Some((_, name, _, _, est)) = target else {
        return "📭 Nenhuma conta encontrada.".into();
    };
    let names = load_names(conn);
    let Some(rng_obj) = est.get("rng").and_then(|v| v.as_object()) else {
        return format!("🎲 {}: sem dados de RNG Meter ainda.", name);
    };
    let mut rows: Vec<(String, String, f64)> = Vec::new();
    for (k, entry) in rng_obj {
        let alvo = entry.get("alvo").and_then(|v| v.as_str()).unwrap_or("");
        let pct = entry.get("pct").and_then(|v| v.as_f64()).unwrap_or(0.0);
        if alvo.is_empty() && pct <= 0.0 {
            continue;
        }
        let lbl = if let Some(r) = k.strip_prefix("cata:") {
            let n: i64 = r.parse().unwrap_or(0);
            if n >= 11 { format!("Kuudra A{}", n - 10) } else { format!("Cata A{}", n) }
        } else if let Some(r) = k.strip_prefix("slayer:") {
            let mut sp = r.split(':');
            let b = sp.next().unwrap_or("Slayer");
            let t: i64 = sp.next().and_then(|x| x.parse().ok()).unwrap_or(0) + 1;
            format!("{} T{}", b, t)
        } else {
            k.clone()
        };
        let alvo_pt = if alvo.is_empty() {
            "Sem alvo".into()
        } else {
            names.get(alvo).cloned().unwrap_or_else(|| alvo.replace('_', " "))
        };
        rows.push((lbl, alvo_pt, pct));
    }
    if rows.is_empty() {
        return format!("🎲 {}: nenhum RNG Meter com alvo ou progresso ativo.", name);
    }
    rows.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![format!("🎲 RNG Meter — {}:", name)];
    for (lbl, alvo_pt, pct) in rows.into_iter().take(12) {
        out.push(format!("• {}: {} — {:.2}%", lbl, alvo_pt, pct));
    }
    out.join("\n")
}

fn cmd_farm(conn: &Connection, filter: &str) -> String {
    let list = latest_players_states(conn);
    let flt = filter.to_lowercase();
    let target = list.into_iter().find(|(_, n, _, _, _)| flt.is_empty() || n.to_lowercase().contains(&flt));
    let Some((pid, name, _, area, _)) = target else {
        return "📭 Nenhuma conta encontrada.".into();
    };
    let since = now_ms() - 60 * 60_000;
    let names = load_names(conn);
    let bazar = load_bazar(conn);

    let mut snaps: Vec<(i64, Value)> = Vec::new();
    if let Ok(mut st) = conn.prepare(
        "SELECT captured_at, estado_json FROM state_snapshots WHERE player_id = ?1 AND captured_at >= ?2 ORDER BY captured_at ASC",
    ) {
        if let Ok(rows) = st.query_map([&pid, &since.to_string()], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for (ts, ej) in rows.flatten() {
                if let Ok(v) = serde_json::from_str::<Value>(&ej) {
                    snaps.push((ts, v));
                }
            }
        }
    }
    if snaps.len() < 2 {
        return format!("⏳ {} ({}) ainda tem poucos snapshots na última 1h.", name, area);
    }
    let dt_h = ((snaps.last().unwrap().0 - snaps.first().unwrap().0) as f64) / 3_600_000.0;
    if dt_h <= 0.002 {
        return format!("⏳ Aguardando mais amostras de {}...", name);
    }

    let first_col = snaps.first().unwrap().1.get("colecoes").and_then(|v| v.as_object());
    let last_col = snaps.last().unwrap().1.get("colecoes").and_then(|v| v.as_object());
    let mut gained: Vec<(String, f64, f64)> = Vec::new();
    if let (Some(fc), Some(lc)) = (first_col, last_col) {
        for (id, lv) in lc {
            let lval = lv.as_f64().unwrap_or(0.0);
            let fval = fc.get(id).and_then(|v| v.as_f64()).unwrap_or(lval);
            let diff = lval - fval;
            if diff > 0.0 {
                let per_h = diff / dt_h;
                let g_h = per_h * bazar.get(id).copied().unwrap_or(0.0);
                let pt = names.get(id).cloned().unwrap_or_else(|| id.replace('_', " "));
                gained.push((pt, per_h, g_h));
            }
        }
    }
    if gained.is_empty() {
        return format!("🌾 {} ({}): sem ganhos de coleção nos últimos {:.0} min.", name, area, dt_h * 60.0);
    }
    gained.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let tot_gold_h: f64 = gained.iter().map(|x| x.2).sum();
    let mut lines = vec![format!(
        "🌾 Farm ao Vivo — {} ({} · {:.0} min)\n💰 Est. Total: {}/h",
        name, area, dt_h * 60.0, fmt_num(tot_gold_h)
    )];
    for (pt, ph, gh) in gained.into_iter().take(8) {
        if gh > 0.0 {
            lines.push(format!("• {}: {}/h (~{}/h)", pt, fmt_num(ph), fmt_num(gh)));
        } else {
            lines.push(format!("• {}: {}/h", pt, fmt_num(ph)));
        }
    }
    lines.join("\n")
}
