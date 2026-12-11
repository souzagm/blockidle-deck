#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod server;
mod telegram;
mod ui;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Icon as TaoIcon, WindowBuilder},
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon as TrayIconImg, TrayIconBuilder, TrayIconEvent,
};
use wry::{
    dpi::{Position, Size},
    MemoryUsageLevel, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

const HOOK_JS: &str = include_str!("../assets/hook.js");
const APP_VERSION: &str = "v2.9.1";
const TOPBAR_H: u32 = 44;
const LEFT_W: u32 = 208;
const RIGHT_W: u32 = 284;
const CELL_HDR_H: u32 = 28;
const ANALYST_URL: &str = "http://127.0.0.1:8765";

// Ambiente WebView2 UNIFICADO:
// - Funde NetworkService, AudioService e StorageService in-process (elimina processos avulsos)
// - Heap V8 enxuto (128 MB + optimize-for-size + expose-gc)
// - Desativa background throttling e oclusão de janela para manter 100% das abas acordadas
const UNIFIED_BROWSER_ARGS: &str = concat!(
    "--disable-background-timer-throttling ",
    "--disable-renderer-backgrounding ",
    "--disable-backgrounding-occluded-windows ",
    "--disable-features=CalculateNativeWinOcclusion,SpareRendererForSitePerProcess,BackForwardCache,AudioServiceOutOfProcess,StorageServiceOutOfProcess,msWebOOUI,msPdfOOUI,msSmartScreenProtection ",
    "--enable-features=NetworkServiceInProcess2 ",
    "--js-flags=\"--max-old-space-size=512 --optimize-for-size --expose-gc\" ",
    "--disk-cache-size=10485760 ",
    "--media-cache-size=1048576 ",
    "--disable-background-networking ",
    "--disable-component-update ",
    "--disable-sync ",
    "--no-first-run"
);

fn default_true() -> bool { true }
fn default_fps_focus() -> u32 { 30 }
fn default_fps_bg() -> u32 { 10 }
fn default_res_3d() -> u32 { 144 }
fn default_zoom() -> u32 { 90 }
fn default_auto_trim() -> u32 { 10 }

#[derive(Clone, Serialize, Deserialize)]
struct GlobalConfig {
    #[serde(default = "default_layout")]
    layout_mode: String, // "grid" | "focus" | "split"
    #[serde(default = "default_true")]
    left_open: bool,
    #[serde(default = "default_true")]
    right_open: bool,
    #[serde(default = "default_fps_focus")]
    fps_focus: u32,
    #[serde(default = "default_fps_bg")]
    fps_bg: u32,
    #[serde(default = "default_res_3d")]
    res_3d: u32, // 144, 240, 360, 480, 720, 0 (Nativo)
    #[serde(default)]
    static_mode: bool,
    #[serde(default)]
    normal_play: bool,
    #[serde(default = "default_zoom")]
    zoom_pct: u32,
    #[serde(default = "default_true")]
    muted: bool,
    #[serde(default = "default_auto_trim")]
    auto_trim_min: u32, // 0, 5, 10, 20, 30
}

fn default_layout() -> String { "grid".to_string() }

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            layout_mode: "grid".into(),
            left_open: true,
            right_open: true,
            fps_focus: 30,
            fps_bg: 10,
            res_3d: 144,
            static_mode: false,
            normal_play: false,
            zoom_pct: 90,
            muted: true,
            auto_trim_min: 10,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Account {
    id: String,
    name: String,
    url: String,
    #[serde(default)]
    username: String,
    #[serde(default, rename = "passB64")]
    pass_b64: String,
    #[serde(default = "default_true", rename = "captureAnalyst")]
    capture_analyst: bool,
    #[serde(default)]
    use_individual: bool,
    #[serde(default = "default_fps_focus")]
    ind_fps_focus: u32,
    #[serde(default = "default_fps_bg")]
    ind_fps_bg: u32,
    #[serde(default = "default_res_3d")]
    ind_res_3d: u32,
    #[serde(default)]
    ind_static: bool,
    #[serde(default = "default_zoom")]
    ind_zoom_pct: u32,
    #[serde(default = "default_true")]
    ind_muted: bool,
    #[serde(default)]
    zero_d_pure: bool,
    #[serde(default)]
    normal_play: bool,
}

#[derive(Clone, Copy)]
struct EffectivePerf {
    fps: u32,
    res_3d: u32,
    static_mode: bool,
    zoom_pct: u32,
    muted: bool,
    zero_d_pure: bool,
    normal_play: bool,
}

fn effective_perf(g: &GlobalConfig, acc: &Account, _is_focused: bool, _app_hidden: bool) -> EffectivePerf {
    let is_normal = if acc.use_individual { acc.normal_play } else { g.normal_play };
    let is_zd = if acc.use_individual { acc.zero_d_pure } else { false };
    let mu = if acc.use_individual { acc.ind_muted } else { g.muted };
    if is_normal {
        return EffectivePerf {
            fps: 60,
            res_3d: 0,
            static_mode: false,
            zoom_pct: 100,
            muted: mu,
            zero_d_pure: false,
            normal_play: true,
        };
    }
    let (fps, res, st, zm) = if acc.use_individual {
        (acc.ind_fps_focus, acc.ind_res_3d, acc.ind_static, acc.ind_zoom_pct)
    } else {
        (g.fps_focus, g.res_3d, g.static_mode, g.zoom_pct)
    };
    EffectivePerf {
        fps: fps.max(1),
        res_3d: res,
        static_mode: st && !is_zd,
        zoom_pct: zm.clamp(50, 150),
        muted: mu,
        zero_d_pure: is_zd,
        normal_play: false,
    }
}

#[derive(Debug)]
enum UserEvent {
    IpcFromShell(String),
    IpcFromGame { tab_id: String, msg: String },
    ProcessFailed { tab_id: String, kind: i32 },
    TrayMenu(String),
    TgFeedback { ok: bool, msg: String, chat_id: Option<String> },
    Tick,
}

fn make_enderman_rgba(size: u32) -> Vec<u8> {
    let b0 = [12u8, 10, 18, 255];
    let b1 = [20u8, 17, 30, 255];
    let b2 = [28u8, 24, 42, 255];
    let e1 = [245u8, 208, 254, 255];
    let e2 = [168u8, 85, 247, 255];
    let grid: [[[u8; 4]; 8]; 8] = [
        [b1, b0, b1, b2, b0, b1, b0, b2],
        [b0, b2, b0, b1, b1, b0, b2, b0],
        [b1, b0, b1, b0, b2, b1, b0, b1],
        [b0, b0, b0, b1, b1, b0, b0, b0],
        [e1, e2, e1, b0, b0, e1, e2, e1],
        [b0, b1, b0, b2, b1, b0, b1, b0],
        [b2, b0, b1, b0, b0, b1, b0, b2],
        [b0, b1, b0, b1, b2, b0, b1, b0],
    ];
    let mut buf = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        let gy = ((y * 8) / size).min(7) as usize;
        for x in 0..size {
            let gx = ((x * 8) / size).min(7) as usize;
            buf.extend_from_slice(&grid[gy][gx]);
        }
    }
    buf
}

fn get_app_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("blockidle-deck")
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }
}

fn sanitize_profile_name(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.is_empty() { "acct_default".into() } else { format!("p_{}", s) }
}

fn load_config(cfg_dir: &PathBuf) -> GlobalConfig {
    let f = cfg_dir.join("rust_deck_config.json");
    fs::read_to_string(&f)
        .ok()
        .and_then(|s| serde_json::from_str::<GlobalConfig>(&s).ok())
        .unwrap_or_default()
}

fn save_config(cfg_dir: &PathBuf, cfg: &GlobalConfig) {
    let _ = fs::create_dir_all(cfg_dir);
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(cfg_dir.join("rust_deck_config.json"), s);
    }
}

fn load_accounts(cfg_dir: &PathBuf) -> Vec<Account> {
    let f = cfg_dir.join("rust_accounts.json");
    if let Ok(s) = fs::read_to_string(&f) {
        if let Ok(v) = serde_json::from_str::<Vec<Account>>(&s) {
            if !v.is_empty() {
                return v;
            }
        }
    }
    let legacy = cfg_dir.join("accounts.json");
    if let Ok(s) = fs::read_to_string(&legacy) {
        if let Ok(arr) = serde_json::from_str::<Vec<Value>>(&s) {
            let mut imported = Vec::new();
            for v in arr {
                let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("acct-main").to_string();
                let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("Conta Principal").to_string();
                let url = v.get("url").and_then(|x| x.as_str()).unwrap_or("https://blockidle.io/play").to_string();
                let username = v.get("username").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let cap = v.get("captureAnalyst").and_then(|x| x.as_bool()).unwrap_or(true);
                imported.push(Account {
                    id, name, url, username, pass_b64: String::new(), capture_analyst: cap,
                    use_individual: false, ind_fps_focus: 30, ind_fps_bg: 10, ind_res_3d: 144,
                    ind_static: false, ind_zoom_pct: 90, ind_muted: true,
                    zero_d_pure: false, normal_play: false,
                });
            }
            if !imported.is_empty() {
                save_accounts(cfg_dir, &imported);
                return imported;
            }
        }
    }
    let def = vec![Account {
        id: "acct-main".into(),
        name: "Conta Principal".into(),
        url: "https://blockidle.io/play".into(),
        username: String::new(),
        pass_b64: String::new(),
        capture_analyst: true,
        use_individual: false,
        ind_fps_focus: 30,
        ind_fps_bg: 10,
        ind_res_3d: 144,
        ind_static: false,
        ind_zoom_pct: 90,
        ind_muted: true,
        zero_d_pure: false,
        normal_play: false,
    }];
    save_accounts(cfg_dir, &def);
    def
}

fn save_accounts(cfg_dir: &PathBuf, list: &[Account]) {
    let _ = fs::create_dir_all(cfg_dir);
    if let Ok(s) = serde_json::to_string_pretty(list) {
        let _ = fs::write(cfg_dir.join("rust_accounts.json"), s);
    }
}

fn post_ingest_batch_async(packets: Vec<Value>, account_name: String) {
    use std::sync::{mpsc, OnceLock};
    static TX: OnceLock<mpsc::Sender<(Vec<Value>, String)>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<(Vec<Value>, String)>();
        std::thread::spawn(move || {
            for (pkts, acct) in receiver {
                if pkts.is_empty() {
                    continue;
                }
                let body_val = json!({
                    "packets": pkts,
                    "accountName": acct
                });
                let body = body_val.to_string();
                if let Ok(mut stream) = TcpStream::connect("127.0.0.1:8765") {
                    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(2)));
                    let req = format!(
                        "POST /ingest HTTP/1.1\r\nHost: 127.0.0.1:8765\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(req.as_bytes());
                }
            }
        });
        sender
    });
    let _ = tx.send((packets, account_name));
}

// ---------- TELEMETRIA WIN32 NATIVA (RAM Private/WorkingSet + % CPU por PID) ----------
struct CpuSample {
    proc_100ns: u64,
    wall: Instant,
}

struct PerfMonitor {
    num_cpus: f64,
    prev_cpu: HashMap<u32, CpuSample>,
    total_ram_hist: VecDeque<f64>,
    total_cpu_hist: VecDeque<f64>,
    tab_ram_hist: HashMap<String, VecDeque<f64>>,
    tab_cpu_hist: HashMap<String, VecDeque<f64>>,
}

#[derive(Clone, Default)]
struct TelemetrySnapshot {
    rust_mb: f64,
    rust_cpu: f64,
    wv2_core_mb: f64,
    wv2_core_cpu: f64,
    tabs_total_mb: f64,
    tabs_total_cpu: f64,
    total_mb: f64,
    total_cpu: f64,
    proc_count: usize,
    tab_metrics: HashMap<String, (f64, f64)>, // id -> (ram_mb, cpu_pct)
}

impl PerfMonitor {
    fn new() -> Self {
        let num_cpus = unsafe {
            let mut si: windows_sys::Win32::System::SystemInformation::SYSTEM_INFO = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetSystemInfo(&mut si);
            (si.dwNumberOfProcessors.max(1)) as f64
        };
        Self {
            num_cpus,
            prev_cpu: HashMap::new(),
            total_ram_hist: VecDeque::with_capacity(28),
            total_cpu_hist: VecDeque::with_capacity(28),
            tab_ram_hist: HashMap::new(),
            tab_cpu_hist: HashMap::new(),
        }
    }

    fn query_pid(&mut self, pid: u32, do_trim: bool) -> (f64, f64) {
        use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
        use windows_sys::Win32::System::ProcessStatus::{
            EmptyWorkingSet, GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
        };

        let mut ram_mb = 0.0;
        let mut cpu_pct = 0.0;
        unsafe {
            let access = PROCESS_QUERY_LIMITED_INFORMATION | if do_trim { PROCESS_SET_QUOTA } else { 0 };
            let h = OpenProcess(access, 0, pid);
            if h.is_null() {
                return (0.0, 0.0);
            }
            if do_trim {
                let _ = EmptyWorkingSet(h);
            }
            let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
                ram_mb = (pmc.WorkingSetSize as f64) / (1024.0 * 1024.0);
            }
            let mut ct: FILETIME = std::mem::zeroed();
            let mut et: FILETIME = std::mem::zeroed();
            let mut kt: FILETIME = std::mem::zeroed();
            let mut ut: FILETIME = std::mem::zeroed();
            if GetProcessTimes(h, &mut ct, &mut et, &mut kt, &mut ut) != 0 {
                let k64 = ((kt.dwHighDateTime as u64) << 32) | (kt.dwLowDateTime as u64);
                let u64v = ((ut.dwHighDateTime as u64) << 32) | (ut.dwLowDateTime as u64);
                let total_100ns = k64.saturating_add(u64v);
                let now = Instant::now();
                if let Some(prev) = self.prev_cpu.get(&pid) {
                    let dt_sec = now.duration_since(prev.wall).as_secs_f64();
                    if dt_sec > 0.05 {
                        let d_proc_sec = (total_100ns.saturating_sub(prev.proc_100ns) as f64) / 10_000_000.0;
                        cpu_pct = ((d_proc_sec / (dt_sec * self.num_cpus)) * 100.0).clamp(0.0, 100.0);
                    }
                }
                self.prev_cpu.insert(pid, CpuSample { proc_100ns: total_100ns, wall: now });
            }
            CloseHandle(h);
        }
        (ram_mb, cpu_pct)
    }

    fn collect(
        &mut self,
        proc_infos: &[(u32, i32)],
        shell_pid: Option<u32>,
        dash_pid: Option<u32>,
        game_tabs: &mut [GameTab],
        do_trim: bool,
    ) -> TelemetrySnapshot {
        let my_pid = std::process::id();
        let (rust_mb, rust_cpu) = self.query_pid(my_pid, do_trim);

        // Descobre todos os renderer PIDs vivos (kind == 1)
        let alive_renderers: Vec<u32> = proc_infos.iter().filter(|(_, k)| *k == 1).map(|(p, _)| *p).collect();
        let alive_set: HashSet<u32> = proc_infos.iter().map(|(p, _)| *p).collect();

        // Limpa PIDs mortos dos tabs
        for t in game_tabs.iter_mut() {
            if let Some(p) = t.renderer_pid {
                if !alive_set.contains(&p) {
                    t.renderer_pid = None;
                }
            }
        }

        // Atribui qualquer renderer PID ainda não reivindicado às abas sem PID
        let mut claimed: HashSet<u32> = HashSet::new();
        if let Some(p) = shell_pid { claimed.insert(p); }
        if let Some(p) = dash_pid { claimed.insert(p); }
        for t in game_tabs.iter() {
            if let Some(p) = t.renderer_pid { claimed.insert(p); }
        }
        for t in game_tabs.iter_mut() {
            if t.renderer_pid.is_none() {
                if let Some(&free_pid) = alive_renderers.iter().find(|p| !claimed.contains(p)) {
                    t.renderer_pid = Some(free_pid);
                    claimed.insert(free_pid);
                }
            }
        }

        let mut tab_pid_map: HashMap<u32, String> = HashMap::new();
        for t in game_tabs.iter() {
            if let Some(p) = t.renderer_pid {
                tab_pid_map.insert(p, t.id.clone());
            }
        }

        let mut wv2_core_mb = 0.0;
        let mut wv2_core_cpu = 0.0;
        let mut tabs_total_mb = 0.0;
        let mut tabs_total_cpu = 0.0;
        let mut tab_metrics: HashMap<String, (f64, f64)> = HashMap::new();
        let mut seen_pids: HashSet<u32> = HashSet::new();
        seen_pids.insert(my_pid);

        for &(pid, _kind) in proc_infos {
            if !seen_pids.insert(pid) {
                continue;
            }
            let (mb, cpu) = self.query_pid(pid, do_trim);
            if let Some(tid) = tab_pid_map.get(&pid) {
                tabs_total_mb += mb;
                tabs_total_cpu += cpu;
                tab_metrics.insert(tid.clone(), (mb, cpu));
            } else {
                wv2_core_mb += mb;
                wv2_core_cpu += cpu;
            }
        }

        let total_mb = rust_mb + wv2_core_mb + tabs_total_mb;
        let total_cpu = (rust_cpu + wv2_core_cpu + tabs_total_cpu).min(100.0);

        push_hist(&mut self.total_ram_hist, (total_mb * 10.0).round() / 10.0);
        push_hist(&mut self.total_cpu_hist, (total_cpu * 10.0).round() / 10.0);

        for t in game_tabs.iter() {
            let (mb, cpu) = tab_metrics.get(&t.id).copied().unwrap_or((0.0, 0.0));
            push_hist(self.tab_ram_hist.entry(t.id.clone()).or_default(), (mb * 10.0).round() / 10.0);
            push_hist(self.tab_cpu_hist.entry(t.id.clone()).or_default(), (cpu * 10.0).round() / 10.0);
        }

        // Remove PIDs mortos do cache prev_cpu
        self.prev_cpu.retain(|p, _| seen_pids.contains(p));

        TelemetrySnapshot {
            rust_mb: (rust_mb * 10.0).round() / 10.0,
            rust_cpu: (rust_cpu * 10.0).round() / 10.0,
            wv2_core_mb: (wv2_core_mb * 10.0).round() / 10.0,
            wv2_core_cpu: (wv2_core_cpu * 10.0).round() / 10.0,
            tabs_total_mb: (tabs_total_mb * 10.0).round() / 10.0,
            tabs_total_cpu: (tabs_total_cpu * 10.0).round() / 10.0,
            total_mb: (total_mb * 10.0).round() / 10.0,
            total_cpu: (total_cpu * 10.0).round() / 10.0,
            proc_count: seen_pids.len(),
            tab_metrics,
        }
    }
}

fn push_hist(q: &mut VecDeque<f64>, v: f64) {
    if q.len() >= 24 {
        q.pop_front();
    }
    q.push_back(v);
}

fn enable_keep_awake() {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    };
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
    }
}

fn set_process_eco_qos(pid: u32, enable_eco: bool) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
        BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        PROCESS_SET_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if h.is_null() {
            return;
        }
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enable_eco { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        };
        let _ = SetProcessInformation(
            h,
            ProcessPowerThrottling,
            &state as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        let _ = SetPriorityClass(
            h,
            if enable_eco { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS },
        );
        CloseHandle(h);
    }
}

// ---------- SCRIPT INJETADO NO JOGO (ULTRA-ENXUTO + FPS/RES INDEPENDENTES + ANTI-HIBERNAÇÃO) ----------
fn build_game_init_script(perf: EffectivePerf, capture_analyst: bool, account_name: &str) -> String {
    let mut s = String::with_capacity(HOOK_JS.len() + 6200);
    s.push_str(&format!(
        r#"(() => {{
  if (window.__deckRustV2Init) return;
  window.__deckRustV2Init = true;

  const nativeDpr = window.devicePixelRatio || 1;
  let cfg = {{
    fps: {fps},
    res3d: {res},
    staticMode: {st},
    zeroDPure: {zd},
    normalPlay: {np},
    muted: {mu}
  }};

  // 1. Anti-Hibernação Passiva (mantém cliente acordado em Foco, Grade e Bandeja)
  try {{
    const docProto = Document.prototype;
    Object.defineProperty(docProto, 'visibilityState', {{ get: () => 'visible', configurable: true }});
    Object.defineProperty(docProto, 'hidden', {{ get: () => false, configurable: true }});
    docProto.hasFocus = function() {{ return true; }};
    for (const evt of ['visibilitychange', 'webkitvisibilitychange', 'pagehide', 'freeze']) {{
      document.addEventListener(evt, (e) => {{ e.stopImmediatePropagation(); }}, true);
      window.addEventListener(evt, (e) => {{ e.stopImmediatePropagation(); }}, true);
    }}
    // Bloqueia blur apenas em window/document para não atrapalhar caixas de texto/chat
    const blockWinBlur = (e) => {{
      if (e.target === window || e.target === document) e.stopImmediatePropagation();
    }};
    window.addEventListener('blur', blockWinBlur, true);
    document.addEventListener('blur', blockWinBlur, true);
    if (navigator.locks && navigator.locks.request) {{
      navigator.locks.request('blockidle_deck_keep_awake', () => new Promise(() => {{}})).catch(() => {{}});
    }}
  }} catch {{}}

  // 2. Resolução 3D Dinâmica Independente (144p..Nativo sem borrar menus HTML!)
  function calcDpr() {{
    if (cfg.normalPlay) return nativeDpr;
    if (cfg.zeroDPure) return 0.005;
    if (!cfg.res3d || cfg.res3d <= 0) return nativeDpr;
    const h = Math.max(window.innerHeight || 720, 200);
    return Math.max(0.12, Math.min(nativeDpr, cfg.res3d / h));
  }}

  try {{
    Object.defineProperty(window, 'devicePixelRatio', {{
      get: () => calcDpr(),
      configurable: true
    }});
  }} catch {{}}

  // 2b. Hook direto em window.__renderizador (Three.js do blockidle.io):
  //     - Impede GRAF_LEVE do jogo de sobrescrever setPixelRatio(1) na Grade
  //     - No Modo Estático, pula r.render() economizando ~100% da GPU enquanto o rAF limpa partículas sem vazar RAM!
  let allowStaticDraw = true;
  let forceNextStaticFrame = true;
  let lastStaticDrawTs = -1e9;
  let activeRenderer = null;

  function applyQualityToRenderer(r) {{
    if (!r || typeof r.setPixelRatio !== 'function') return;
    try {{
      const target = calcDpr();
      r.setPixelRatio(target);
      if (typeof r.setSize === 'function' && window.innerWidth > 0 && window.innerHeight > 0) {{
        r.setSize(window.innerWidth, window.innerHeight, false);
      }}
    }} catch {{}}
  }}

  function patchThreeRenderer(r) {{
    if (!r || typeof r !== 'object' || r.__deckPatched) return;
    r.__deckPatched = true;
    activeRenderer = r;
    if (typeof r.setPixelRatio === 'function') {{
      const origSetPR = r.setPixelRatio.bind(r);
      r.setPixelRatio = function(val) {{
        const eff = (!cfg.normalPlay && cfg.res3d > 0) ? Math.min(Number(val) || 1, calcDpr()) : val;
        return origSetPR(eff);
      }};
    }}
    if (typeof r.render === 'function') {{
      const origRender = r.render.bind(r);
      r.render = function() {{
        if (!cfg.normalPlay && (cfg.staticMode || cfg.zeroDPure) && !allowStaticDraw) {{
          return;
        }}
        return origRender.apply(this, arguments);
      }};
    }}
    applyQualityToRenderer(r);
  }}

  try {{
    let backingR = window.__renderizador;
    if (backingR) patchThreeRenderer(backingR);
    Object.defineProperty(window, '__renderizador', {{
      get: () => backingR,
      set: (val) => {{ backingR = val; patchThreeRenderer(val); }},
      configurable: true
    }});
  }} catch {{}}

  // Ao clicar ou digitar no Modo Estático, atualiza 1 quadro instantaneamente
  for (const evt of ['pointerdown', 'keydown']) {{
    window.addEventListener(evt, () => {{
      if (!cfg.normalPlay && cfg.staticMode) forceNextStaticFrame = true;
    }}, {{ capture: true, passive: true }});
  }}

  // 2c. Suspensão de AudioContext quando mudo (zera CPU de síntese WebAudio)
  const trackedAudioCtxs = [];
  for (const key of ['AudioContext', 'webkitAudioContext']) {{
    try {{
      const OrigAC = window[key];
      if (typeof OrigAC === 'function') {{
        window[key] = function(...args) {{
          const ac = new OrigAC(...args);
          trackedAudioCtxs.push(ac);
          if (cfg.muted && typeof ac.suspend === 'function') ac.suspend().catch(() => {{}});
          return ac;
        }};
        window[key].prototype = OrigAC.prototype;
      }}
    }} catch {{}}
  }}

  function syncAudioSuspend() {{
    for (const ac of trackedAudioCtxs) {{
      try {{
        if (cfg.muted && ac.state === 'running' && typeof ac.suspend === 'function') ac.suspend().catch(() => {{}});
        else if (!cfg.muted && ac.state === 'suspended' && typeof ac.resume === 'function') ac.resume().catch(() => {{}});
      }} catch {{}}
    }}
  }}

  // 3. Interceptador WebGL:
  //    - Se normalPlay: WebGL 100% nativo e limpo!
  //    - Se zeroDPure: Proxy WebGL No-Op (0 bytes alocados na GPU!)
  //    - Caso contrário: Desliga MSAA 4x + Mipmaps (-33% VRAM de texturas!)
  function createNoopWebGL(canvas) {{
    const dummyObj = {{}};
    const noopFn = () => 0;
    const base = {{
      canvas,
      drawingBufferWidth: 1,
      drawingBufferHeight: 1,
      VERTEX_SHADER: 35633, FRAGMENT_SHADER: 35632,
      COMPILE_STATUS: 35713, LINK_STATUS: 35714,
      FRAMEBUFFER_COMPLETE: 36053,
      MAX_TEXTURE_SIZE: 3379, MAX_VERTEX_ATTRIBS: 34921,
      MAX_COMBINED_TEXTURE_IMAGE_UNITS: 35661, MAX_TEXTURE_IMAGE_UNITS: 34930,
      MAX_VERTEX_TEXTURE_IMAGE_UNITS: 35660, MAX_VARYING_VECTORS: 36348,
      MAX_VERTEX_UNIFORM_VECTORS: 36347, MAX_FRAGMENT_UNIFORM_VECTORS: 36349,
      MAX_RENDERBUFFER_SIZE: 34024, MAX_CUBE_MAP_TEXTURE_SIZE: 34076,
      MAX_SAMPLES: 36183, VERSION: 7938, SHADING_LANGUAGE_VERSION: 35724,
      VENDOR: 7936, RENDERER: 7937,
      getParameter: (p) => {{
        if (p === 7938) return 'WebGL 2.0 (BlockIdle 0D)';
        if (p === 35724) return 'WebGL GLSL ES 3.00';
        if (p === 7936 || p === 7937) return 'BlockIdle 0D No-Op';
        if (p === 3379 || p === 34024 || p === 34076) return 4096;
        return 16;
      }},
      getShaderParameter: () => true,
      getProgramParameter: () => true,
      getShaderInfoLog: () => '',
      getProgramInfoLog: () => '',
      getShaderPrecisionFormat: () => ({{ rangeMin: 127, rangeMax: 127, precision: 23 }}),
      getSupportedExtensions: () => [],
      getExtension: () => null,
      getContextAttributes: () => ({{ alpha: true, antialias: false, depth: true, stencil: false }}),
      checkFramebufferStatus: () => 36053,
      getError: () => 0,
      isContextLost: () => false,
      createBuffer: () => ({{}}), createFramebuffer: () => ({{}}),
      createProgram: () => ({{}}), createRenderbuffer: () => ({{}}),
      createShader: () => ({{}}), createTexture: () => ({{}}),
      createVertexArray: () => ({{}}), createQuery: () => ({{}}),
      getUniformLocation: () => ({{}}), getAttribLocation: () => 0,
      getActiveUniform: () => ({{ name: 'u', size: 1, type: 5126 }}),
      getActiveAttrib: () => ({{ name: 'a', size: 1, type: 5126 }})
    }};
    return new Proxy(base, {{
      get(target, prop) {{
        if (prop in target) return target[prop];
        return noopFn;
      }}
    }});
  }}

  const origGetCtx = HTMLCanvasElement.prototype.getContext;
  const webglContexts = new Set();
  HTMLCanvasElement.prototype.getContext = function(type, attrs) {{
    if (type === 'webgl' || type === 'webgl2' || type === 'experimental-webgl') {{
      if (cfg.zeroDPure && !cfg.normalPlay) {{
        this.width = 1; this.height = 1;
        this.style.visibility = 'hidden';
        const stub = createNoopWebGL(this);
        webglContexts.add({{ canvas: this, ctx: stub }});
        return stub;
      }}
      if (cfg.normalPlay) {{
        const ctx = origGetCtx.call(this, type, attrs);
        if (ctx) webglContexts.add({{ canvas: this, ctx }});
        return ctx;
      }}
      const a = Object.assign({{}}, attrs || {{}}, {{
        antialias: false,
        preserveDrawingBuffer: cfg.staticMode ? true : false,
        powerPreference: cfg.normalPlay ? 'high-performance' : 'low-power',
        stencil: false
      }});
      const ctx = origGetCtx.call(this, type, a);
      if (ctx) {{
        // Corta Mipmaps WebGL (-33% memória de texturas) + MSAA oculto em RenderBuffers WebGL2
        try {{
          ctx.generateMipmap = function() {{}};
          const origTexParam = ctx.texParameteri.bind(ctx);
          ctx.texParameteri = function(target, pname, param) {{
            if (pname === 10241 && param >= 9984 && param <= 9987) {{
              return origTexParam(target, pname, 9728);
            }}
            return origTexParam(target, pname, param);
          }};
          if (typeof ctx.renderbufferStorageMultisample === 'function') {{
            const origMs = ctx.renderbufferStorageMultisample.bind(ctx);
            ctx.renderbufferStorageMultisample = function(...msArgs) {{
              if (!cfg.normalPlay && msArgs.length >= 2 && Number(msArgs[1]) > 0) {{
                msArgs[1] = 0;
              }}
              return origMs(...msArgs);
            }};
          }}
        }} catch {{}}
        webglContexts.add({{ canvas: this, ctx }});
        if (cfg.zeroDPure) {{
          this.style.visibility = 'hidden';
        }} else if (cfg.res3d > 0 && cfg.res3d <= 360) {{
          this.style.imageRendering = 'pixelated';
        }}
      }}
      return ctx;
    }}
    return origGetCtx.call(this, type, attrs);
  }};

  function syncUiLiteAndBanner() {{
    try {{
      const styleId = '__deck_ui_lite_css';
      let stEl = document.getElementById(styleId);
      const wantLite = !cfg.normalPlay && (cfg.staticMode || cfg.zeroDPure);
      if (wantLite) {{
        if (!stEl && document.head) {{
          stEl = document.createElement('style');
          stEl.id = styleId;
          stEl.textContent = '* {{ backdrop-filter: none !important; -webkit-backdrop-filter: none !important; transition: none !important; animation: none !important; }}';
          document.head.appendChild(stEl);
        }}
      }} else if (stEl) {{
        stEl.remove();
      }}

      const id = '__deck_static_badge';
      let el = document.getElementById(id);
      if (!cfg.normalPlay && (cfg.staticMode || cfg.zeroDPure)) {{
        if (!el && document.body) {{
          el = document.createElement('div');
          el.id = id;
          el.style.cssText = 'position:fixed;left:50%;top:50%;transform:translate(-50%,-50%);z-index:99999;pointer-events:none;background:rgba(11,14,20,0.88);border:1px solid #7c5cff;color:#ddd6fe;padding:8px 14px;border-radius:8px;font:600 12px Segoe UI,sans-serif;';
          document.body.appendChild(el);
        }}
        if (el) {{
          el.textContent = cfg.zeroDPure
            ? '⚡ Modo 0D Puro (Sem GPU) — Farmando em 2º plano'
            : '🧊 Modo Estático (0D · 0 FPS) — Farmando em 2º plano';
        }}
      }} else if (el) {{
        el.remove();
      }}
    }} catch {{}}
  }}
  if (document.readyState === 'loading') {{
    document.addEventListener('DOMContentLoaded', syncUiLiteAndBanner);
  }} else {{
    syncUiLiteAndBanner();
  }}

  // 4. Limitador de FPS Independente + Modo Estático Anti-Vazamento (1 tick de limpeza / 1.5s em 4x2px!)
  //    Motivo: travar rAF em 0 FPS absoluto impede o próprio Three.js/HUD do jogo de limpar
  //    partículas e textos de dano a cada hit, fazendo a RAM/GPU crescer sem parar!
  //    Rodando 1 tick leve a cada 1500ms com o canvas oculto em DPR 0.005 (~4x2px), o jogo
  //    limpa 100% do lixo interno continuamente gastando quase 0% de CPU/GPU e SEM vazar RAM.
  const origRAF = window.requestAnimationFrame.bind(window);
  const origCAF = window.cancelAnimationFrame.bind(window);
  let lastRenderAt = 0;
  const pendingTimers = new Map();
  let fakeId = 1;

  window.requestAnimationFrame = function(cb) {{
    if (cfg.normalPlay || (!cfg.staticMode && !cfg.zeroDPure && cfg.fps >= 60)) {{
      return origRAF(cb);
    }}
    const isStatic = !cfg.normalPlay && (cfg.staticMode || cfg.zeroDPure);
    const minInterval = isStatic ? 1500 : (1000 / Math.max(1, cfg.fps));
    const now = performance.now();
    const wait = Math.max(0, minInterval - (now - lastRenderAt));
    if (wait <= 1 && !isStatic) {{
      return origRAF((ts) => {{
        lastRenderAt = ts;
        cb(ts);
      }});
    }}
    const id = fakeId++;
    const t = setTimeout(() => {{
      pendingTimers.delete(id);
      const fire = (ts) => {{
        lastRenderAt = ts;
        if (isStatic) {{
          if (forceNextStaticFrame || ts - lastStaticDrawTs >= 2500) {{
            allowStaticDraw = true;
            lastStaticDrawTs = ts;
            forceNextStaticFrame = false;
          }} else {{
            allowStaticDraw = false;
          }}
        }} else {{
          allowStaticDraw = true;
        }}
        try {{ cb(ts); }} catch {{}}
        if (isStatic) allowStaticDraw = false;
      }};
      // Watchdog de Bandeja: se o Windows pausar VSync, dispara via timer após 280ms
      let ran = false;
      const wd = setTimeout(() => {{ if (!ran) {{ ran = true; fire(performance.now()); }} }}, 280);
      origRAF((ts) => {{
        if (!ran) {{ ran = true; clearTimeout(wd); fire(ts); }}
      }});
    }}, Math.max(16, wait));
    pendingTimers.set(id, t);
    return id;
  }};

  window.cancelAnimationFrame = function(id) {{
    if (pendingTimers.has(id)) {{
      clearTimeout(pendingTimers.get(id));
      pendingTimers.delete(id);
    }} else {{
      origCAF(id);
    }}
  }};

  // 5. Atualização ao vivo sem reload
  window.__applyDeckPerf = function(next) {{
    const prevRes = cfg.res3d;
    const prevStatic = cfg.staticMode || cfg.zeroDPure;
    const prevNorm = cfg.normalPlay;
    if (typeof next.fps === 'number') cfg.fps = Math.max(1, next.fps);
    if (typeof next.res3d === 'number') cfg.res3d = next.res3d;
    if (typeof next.staticMode === 'boolean') cfg.staticMode = next.staticMode;
    if (typeof next.normalPlay === 'boolean') cfg.normalPlay = next.normalPlay;
    if (typeof next.muted === 'boolean') {{ cfg.muted = next.muted; syncAudioSuspend(); }}

    const isHiddenCanvas = !cfg.normalPlay && cfg.zeroDPure;
    if (!cfg.normalPlay && cfg.staticMode) forceNextStaticFrame = true;
    for (const entry of webglContexts) {{
      try {{
        entry.canvas.style.visibility = isHiddenCanvas ? 'hidden' : '';
        entry.canvas.style.imageRendering = (!isHiddenCanvas && !cfg.normalPlay && cfg.res3d > 0 && cfg.res3d <= 360) ? 'pixelated' : '';
      }} catch {{}}
    }}
    syncUiLiteAndBanner();

    if (prevRes !== cfg.res3d || prevStatic !== (cfg.staticMode || cfg.zeroDPure) || prevNorm !== cfg.normalPlay) {{
      if (activeRenderer) applyQualityToRenderer(activeRenderer);
      try {{ window.dispatchEvent(new Event('resize')); }} catch {{}}
    }}
  }};

  window.__deckLightGC = function() {{
    try {{ if (typeof window.gc === 'function') window.gc(); }} catch {{}}
  }};
}})();
"#,
        fps = perf.fps,
        res = perf.res_3d,
        st = perf.static_mode,
        zd = perf.zero_d_pure,
        np = perf.normal_play,
        mu = perf.muted
    ));

    if capture_analyst {
        s.push_str(&format!(
            r#"
(() => {{
  const ACCOUNT_NAME = {acct:?};
  let batch = [];
  let flushTimer = null;
  function flush() {{
    flushTimer = null;
    if (!batch.length) return;
    const out = batch;
    batch = [];
    try {{
      window.ipc.postMessage(JSON.stringify({{
        cmd: 'ingest_batch',
        accountName: ACCOUNT_NAME,
        packets: out
      }}));
    }} catch {{}}
  }}
  window.addEventListener('message', (ev) => {{
    if (ev.source !== window || !ev.data || ev.data.source !== 'blockidle-analyst-hook') return;
    const pkt = ev.data.packet || ev.data.payload;
    if (!pkt) return;
    batch.push(pkt);
    if (batch.length >= 25) {{
      if (flushTimer) {{ clearTimeout(flushTimer); flushTimer = null; }}
      flush();
    }} else if (!flushTimer) {{
      flushTimer = setTimeout(flush, 500);
    }}
  }});
}})();
"#,
            acct = account_name
        ));
        s.push_str(HOOK_JS);
    }
    s
}

struct GameTab {
    id: String,
    title: String,
    url: String,
    capture_analyst: bool,
    renderer_pid: Option<u32>,
    view: WebView,
}

fn rect_px(x: i32, y: i32, w: u32, h: u32) -> Rect {
    Rect {
        position: Position::Physical(PhysicalPosition::new(x, y)),
        size: Size::Physical(PhysicalSize::new(w.max(1), h.max(1))),
    }
}

fn main() {
    enable_keep_awake();

    let app_dir = get_app_dir();
    let data_dir = app_dir.join("data");
    let unified_udf = app_dir.join("wv2_unified");
    let _ = fs::create_dir_all(&data_dir);
    let _ = fs::create_dir_all(&unified_udf);

    // Configuração do Bot do Telegram (carregada de %APPDATA%\blockidle-deck\rust_telegram.json)
    let tg_cfg = Arc::new(Mutex::new(telegram::load_config(&app_dir)));

    // Servidor Analyst nativo em Rust + SQLite embutido (porta 8765)
    server::start_embedded_server(data_dir.clone(), 8765, tg_cfg.clone());
    // Bot do Telegram (long-polling de comandos /status, /item, /skill, /kuudra, /farm)
    telegram::start_bot_poller(tg_cfg.clone(), data_dir.join("blockidle.sqlite"));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // Relógio de 2.5s para telemetria leve (RAM + CPU + Auto-Limpeza)
    let tick_proxy = proxy.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(2500));
        let _ = tick_proxy.send_event(UserEvent::Tick);
    });

    let icon_rgba = make_enderman_rgba(32);
    let win_icon = TaoIcon::from_rgba(icon_rgba.clone(), 32, 32).ok();

    let window = WindowBuilder::new()
        .with_title(format!("BlockIdle Deck — Rust {}", APP_VERSION))
        .with_inner_size(LogicalSize::new(1520.0, 920.0))
        .with_min_inner_size(LogicalSize::new(1020.0, 620.0))
        .with_window_icon(win_icon)
        .build(&event_loop)
        .expect("Falha ao criar janela Win32");

    // Bandeja do Windows enxuta (duplo clique no Enderman reabre; botão direito: Otimizar / Sair)
    let tray_menu = Menu::new();
    let item_trim = MenuItem::with_id("trim", "Otimizar RAM Agora", true, None);
    let item_quit = MenuItem::with_id("quit", "Sair do BlockIdle Deck", true, None);
    let _ = tray_menu.append_items(&[&item_trim, &item_quit]);

    let tray_img = TrayIconImg::from_rgba(icon_rgba, 32, 32).expect("Falha ícone tray");
    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_menu_on_left_click(false)
        .with_tooltip(format!("BlockIdle Deck — Rust {} (2x clique para abrir)", APP_VERSION))
        .with_icon(tray_img)
        .build()
        .ok();

    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
        let _ = menu_proxy.send_event(UserEvent::TrayMenu(ev.id.0));
    }));

    let click_proxy = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if let TrayIconEvent::DoubleClick { .. } = ev {
            let _ = click_proxy.send_event(UserEvent::TrayMenu("show".into()));
        }
    }));

    // ÚNICO WebContext compartilhado por TODO o aplicativo (1 único Gerenciador WebView2!)
    let mut shared_ctx = WebContext::new(Some(unified_udf));

    let win_sz = window.inner_size();
    let p_shell = proxy.clone();
    let shell_view = WebViewBuilder::with_web_context(&mut shared_ctx)
        .with_additional_browser_args(UNIFIED_BROWSER_ARGS)
        .with_profile_name("deck_shell_ui")
        .with_html(ui::cockpit_html())
        .with_bounds(rect_px(0, 0, win_sz.width, win_sz.height))
        .with_ipc_handler(move |req| {
            let _ = p_shell.send_event(UserEvent::IpcFromShell(req.body().to_string()));
        })
        .build_as_child(&window)
        .expect("Falha ao criar UI do Cockpit");
    let _ = shell_view.set_memory_usage_level(MemoryUsageLevel::Low);

    // Captura PID inicial do renderer do Shell UI
    let initial_renderers: HashSet<u32> = shell_view
        .get_process_infos()
        .into_iter()
        .filter(|(_, k)| *k == 1)
        .map(|(p, _)| p)
        .collect();
    let shell_renderer_pid = initial_renderers.iter().next().copied();

    let mut cfg = load_config(&app_dir);
    let mut accounts = load_accounts(&app_dir);
    let mut game_tabs: Vec<GameTab> = Vec::new();
    let mut dash_view: Option<(WebView, Option<u32>)> = None;

    let mut active_tab_id = accounts[0].id.clone();
    let mut selected_acct_id = accounts[0].id.clone();
    let mut modal_open = false;
    let mut app_hidden = false;
    let mut pkt_count = 0u64;
    let started_at = Instant::now();
    let mut last_auto_trim = Instant::now();
    let mut is_quitting = false;
    let mut monitor = PerfMonitor::new();
    let mut last_telem = TelemetrySnapshot::default();
    let mut logs_by_acct: HashMap<String, VecDeque<String>> = HashMap::new();
    let mut last_pkt_by_tab: HashMap<String, Instant> = HashMap::new();
    let mut offline_alerted: HashSet<String> = HashSet::new();

    let push_log = |logs: &mut HashMap<String, VecDeque<String>>, id: &str, msg: String| {
        let q = logs.entry(id.to_string()).or_default();
        if q.len() >= 18 {
            q.pop_front();
        }
        q.push_back(msg);
    };

    let spawn_game_tab = |acc: &Account,
                          perf: EffectivePerf,
                          shared_ctx: &mut WebContext,
                          window: &tao::window::Window,
                          proxy: &EventLoopProxy<UserEvent>,
                          known_pids: &HashSet<u32>,
                          shell_view: &WebView|
     -> GameTab {
        let init_js = build_game_init_script(perf, acc.capture_analyst, &acc.name);
        let tid = acc.id.clone();
        let p_game = proxy.clone();
        let pname = sanitize_profile_name(&acc.id);
        let view = WebViewBuilder::with_web_context(shared_ctx)
            .with_additional_browser_args(UNIFIED_BROWSER_ARGS)
            .with_profile_name(&pname)
            .with_url(&acc.url)
            .with_initialization_script(&init_js)
            .with_bounds(rect_px(-32000, -32000, 800, 500))
            .with_ipc_handler(move |req| {
                let _ = p_game.send_event(UserEvent::IpcFromGame {
                    tab_id: tid.clone(),
                    msg: req.body().to_string(),
                });
            })
            .build_as_child(window)
            .expect("Falha ao criar WebView da conta");

        let _ = view.set_memory_usage_level(if perf.normal_play { MemoryUsageLevel::Normal } else { MemoryUsageLevel::Low });
        let _ = view.set_is_muted(perf.muted);
        let _ = view.zoom((perf.zoom_pct as f64) / 100.0);
        let pf_proxy = proxy.clone();
        let pf_tid = acc.id.clone();
        let _ = view.set_process_failed_handler(move |kind| {
            let _ = pf_proxy.send_event(UserEvent::ProcessFailed {
                tab_id: pf_tid.clone(),
                kind,
            });
        });

        let new_pid = shell_view
            .get_process_infos()
            .into_iter()
            .filter(|(_, k)| *k == 1)
            .map(|(p, _)| p)
            .find(|p| !known_pids.contains(p));

        GameTab {
            id: acc.id.clone(),
            title: acc.name.clone(),
            url: acc.url.clone(),
            capture_analyst: acc.capture_analyst,
            renderer_pid: new_pid,
            view,
        }
    };

    fn collect_known_pids(
        shell_pid: Option<u32>,
        dash: &Option<(WebView, Option<u32>)>,
        tabs: &[GameTab],
    ) -> HashSet<u32> {
        let mut s = HashSet::new();
        if let Some(p) = shell_pid { s.insert(p); }
        if let Some((_, Some(p))) = dash { s.insert(*p); }
        for t in tabs {
            if let Some(p) = t.renderer_pid { s.insert(p); }
        }
        s
    }

    let apply_all_perf = |cfg: &GlobalConfig,
                          accounts: &[Account],
                          game_tabs: &[GameTab],
                          active_tab_id: &str,
                          app_hidden: bool| {
        for t in game_tabs {
            if let Some(acc) = accounts.iter().find(|a| a.id == t.id) {
                let is_foc = t.id == active_tab_id;
                let ep = effective_perf(cfg, acc, is_foc, app_hidden);
                let _ = t.view.set_is_muted(ep.muted);
                let _ = t.view.zoom((ep.zoom_pct as f64) / 100.0);
                let js = format!(
                    "window.__applyDeckPerf && window.__applyDeckPerf({{fps:{},res3d:{},staticMode:{},normalPlay:{},muted:{}}});",
                    ep.fps, ep.res_3d, ep.static_mode, ep.normal_play, ep.muted
                );
                let _ = t.view.evaluate_script(&js);
                // EcoQoS (Modo de Eficiência do Windows 11) automático em abas econômicas/bandeja
                let _ = t.view.set_memory_usage_level(if ep.normal_play { MemoryUsageLevel::Normal } else { MemoryUsageLevel::Low });
                if let Some(pid) = t.renderer_pid {
                    let eco = !ep.normal_play && (ep.static_mode || ep.zero_d_pure || app_hidden);
                    set_process_eco_qos(pid, eco);
                }
            }
        }
    };

    // Liga a 1ª conta automaticamente na inicialização
    if let Some(first) = accounts.first().cloned() {
        let ep = effective_perf(&cfg, &first, true, false);
        let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
        let tab = spawn_game_tab(&first, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
        push_log(&mut logs_by_acct, &first.id, format!("Sessão WebView2 isolada ({}) iniciada", sanitize_profile_name(&first.id)));
        game_tabs.push(tab);
    }

    let do_layout = |window: &tao::window::Window,
                     shell_view: &WebView,
                     shared_ctx: &mut WebContext,
                     game_tabs: &[GameTab],
                     dash_view: &mut Option<(WebView, Option<u32>)>,
                     cfg: &GlobalConfig,
                     active_tab_id: &str,
                     modal_open: bool,
                     shell_pid: Option<u32>| {
        let sc = window.scale_factor();
        let sz = window.inner_size();
        let w = sz.width.max(300);
        let h = sz.height.max(300);

        // 1. UI Cockpit ocupa 100% do fundo (Topbar + Laterais + Cabeçalhos da Grade)
        let _ = shell_view.set_bounds(rect_px(0, 0, w, h));

        let top_h = ((TOPBAR_H as f64) * sc).round() as u32;
        let left_w = if cfg.left_open { ((LEFT_W as f64) * sc).round() as u32 } else { 0 };
        let right_w = if cfg.right_open { ((RIGHT_W as f64) * sc).round() as u32 } else { 0 };
        let hdr_h = ((CELL_HDR_H as f64) * sc).round() as u32;
        let gap = ((6.0 * sc).round() as u32).max(2);

        let area_x = left_w;
        let area_y = top_h;
        let area_w = w.saturating_sub(left_w + right_w).max(160);
        let area_h = h.saturating_sub(top_h).max(160);

        // Hibernação Zero-RAM do Dashboard: só existe quando ativo em Foco ou Colunas
        let needs_dash = !modal_open && (cfg.layout_mode == "split" || active_tab_id == "dashboard");
        if needs_dash && dash_view.is_none() {
            let known = collect_known_pids(shell_pid, dash_view, game_tabs);
            if let Ok(dv) = WebViewBuilder::with_web_context(shared_ctx)
                .with_additional_browser_args(UNIFIED_BROWSER_ARGS)
                .with_profile_name("deck_dashboard")
                .with_url(ANALYST_URL)
                .with_bounds(rect_px(area_x as i32, area_y as i32, area_w, area_h))
                .build_as_child(window)
            {
                let _ = dv.set_memory_usage_level(MemoryUsageLevel::Low);
                let dpid = shell_view
                    .get_process_infos()
                    .into_iter()
                    .filter(|(_, k)| *k == 1)
                    .map(|(p, _)| p)
                    .find(|p| !known.contains(p));
                *dash_view = Some((dv, dpid));
            }
        } else if !needs_dash && dash_view.is_some() {
            *dash_view = None; // Destrói processo do Dashboard -> 0 MB!
        }

        // Quando modal está aberto, desliza todas as views para fora do viewport (sem set_visible(false)!)
        if modal_open {
            for t in game_tabs {
                let _ = t.view.set_bounds(rect_px(-32000, -32000, 640, 360));
            }
            if let Some((ref dv, _)) = dash_view {
                let _ = dv.set_bounds(rect_px(-32000, -32000, 640, 360));
            }
            return;
        }

        if cfg.layout_mode == "split" {
            let gid = if game_tabs.iter().any(|t| t.id == active_tab_id) {
                active_tab_id
            } else {
                game_tabs.first().map(|t| t.id.as_str()).unwrap_or("")
            };
            let lw = ((area_w as f64) * 0.56).round() as u32;
            let rw = area_w.saturating_sub(lw + gap);
            for t in game_tabs {
                if t.id == gid {
                    let _ = t.view.set_bounds(rect_px(
                        (area_x + gap) as i32,
                        (area_y + gap + hdr_h) as i32,
                        lw.saturating_sub(gap * 2),
                        area_h.saturating_sub(gap * 2 + hdr_h),
                    ));
                } else {
                    // Mantém 100% acordada fora da tela!
                    let _ = t.view.set_bounds(rect_px(-32000, -32000, 640, 360));
                }
            }
            if let Some((ref dv, _)) = dash_view {
                let _ = dv.set_bounds(rect_px(
                    (area_x + lw + gap) as i32,
                    (area_y + gap) as i32,
                    rw.saturating_sub(gap),
                    area_h.saturating_sub(gap * 2),
                ));
            }
        } else if cfg.layout_mode == "grid" && active_tab_id != "dashboard" {
            let cnt = game_tabs.len().min(6);
            let cols = if cnt <= 1 { 1 } else if cnt <= 4 { 2 } else { 3 };
            let rows = ((cnt + cols - 1) / cols).max(1);
            let cw = area_w / (cols as u32);
            let ch = area_h / (rows as u32);
            for (idx, t) in game_tabs.iter().enumerate() {
                if idx < 6 {
                    let c = (idx % cols) as u32;
                    let r = (idx / cols) as u32;
                    let cx = area_x + c * cw + gap;
                    let cy = area_y + r * ch + gap + hdr_h;
                    let bw = cw.saturating_sub(gap * 2);
                    let bh = ch.saturating_sub(gap * 2 + hdr_h);
                    let _ = t.view.set_bounds(rect_px(cx as i32, cy as i32, bw, bh));
                } else {
                    let _ = t.view.set_bounds(rect_px(-32000, -32000, 640, 360));
                }
            }
        } else {
            // Modo Foco (ou Dashboard tela cheia)
            for t in game_tabs {
                if t.id == active_tab_id {
                    let _ = t.view.set_bounds(rect_px(
                        (area_x + gap) as i32,
                        (area_y + gap + hdr_h) as i32,
                        area_w.saturating_sub(gap * 2),
                        area_h.saturating_sub(gap * 2 + hdr_h),
                    ));
                } else {
                    // Fora da tela sem set_visible(false) -> 100% acordada!
                    let _ = t.view.set_bounds(rect_px(-32000, -32000, 640, 360));
                }
            }
            if let Some((ref dv, _)) = dash_view {
                if active_tab_id == "dashboard" {
                    let _ = dv.set_bounds(rect_px(
                        (area_x + gap) as i32,
                        (area_y + gap) as i32,
                        area_w.saturating_sub(gap * 2),
                        area_h.saturating_sub(gap * 2),
                    ));
                }
            }
        }
    };

    let broadcast = |shell_view: &WebView,
                     cfg: &GlobalConfig,
                     accounts: &[Account],
                     game_tabs: &[GameTab],
                     active_tab_id: &str,
                     selected_acct_id: &str,
                     modal_open: bool,
                     pkt_count: u64,
                     uptime_sec: u64,
                     telem: &TelemetrySnapshot,
                     monitor: &PerfMonitor,
                     logs: &HashMap<String, VecDeque<String>>,
                     app_hidden: bool,
                     tg_cfg: &Arc<Mutex<telegram::TelegramConfig>>| {
        let open_ids: HashSet<&str> = game_tabs.iter().map(|t| t.id.as_str()).collect();
        let accs_json: Vec<Value> = accounts
            .iter()
            .map(|a| {
                let is_open = open_ids.contains(a.id.as_str());
                let (rmb, cpct) = telem.tab_metrics.get(&a.id).copied().unwrap_or((0.0, 0.0));
                let ep = effective_perf(cfg, a, a.id == active_tab_id, app_hidden);
                let ram_hist: Vec<f64> = monitor.tab_ram_hist.get(&a.id).map(|q| q.iter().copied().collect()).unwrap_or_default();
                let cpu_hist: Vec<f64> = monitor.tab_cpu_hist.get(&a.id).map(|q| q.iter().copied().collect()).unwrap_or_default();
                let acct_logs: Vec<String> = logs.get(&a.id).map(|q| q.iter().cloned().collect()).unwrap_or_default();
                json!({
                    "id": a.id,
                    "name": a.name,
                    "url": a.url,
                    "username": a.username,
                    "hasPass": !a.pass_b64.is_empty(),
                    "captureAnalyst": a.capture_analyst,
                    "isOpen": is_open,
                    "useIndividual": a.use_individual,
                    "indFpsFocus": a.ind_fps_focus,
                    "indFpsBg": a.ind_fps_bg,
                    "indRes3d": a.ind_res_3d,
                    "indStatic": a.ind_static,
                    "indZoomPct": a.ind_zoom_pct,
                    "indMuted": a.ind_muted,
                    "effFps": ep.fps,
                    "effRes3d": ep.res_3d,
                    "effStatic": ep.static_mode,
                    "effZoomPct": ep.zoom_pct,
                    "effMuted": ep.muted,
                    "zeroDPure": a.zero_d_pure,
                    "normalPlay": a.normal_play,
                    "ramMb": (rmb * 10.0).round() / 10.0,
                    "cpuPct": (cpct * 10.0).round() / 10.0,
                    "ramHist": ram_hist,
                    "cpuHist": cpu_hist,
                    "logs": acct_logs
                })
            })
            .collect();

        let open_order: Vec<&str> = game_tabs.iter().map(|t| t.id.as_str()).collect();
        let total_ram_hist: Vec<f64> = monitor.total_ram_hist.iter().copied().collect();
        let total_cpu_hist: Vec<f64> = monitor.total_cpu_hist.iter().copied().collect();

        let tg_snap = tg_cfg.lock().map(|g| g.clone()).unwrap_or_default();
        let state = json!({
            "version": APP_VERSION,
            "cfg": cfg,
            "tg": tg_snap,
            "accounts": accs_json,
            "openOrder": open_order,
            "activeTabId": active_tab_id,
            "selectedAcctId": selected_acct_id,
            "modalOpen": modal_open,
            "packetCount": pkt_count,
            "uptimeSec": uptime_sec,
            "telem": {
                "rustMb": telem.rust_mb,
                "rustCpu": telem.rust_cpu,
                "wv2CoreMb": telem.wv2_core_mb,
                "wv2CoreCpu": telem.wv2_core_cpu,
                "tabsTotalMb": telem.tabs_total_mb,
                "tabsTotalCpu": telem.tabs_total_cpu,
                "totalMb": telem.total_mb,
                "totalCpu": telem.total_cpu,
                "procCount": telem.proc_count,
                "totalRamHist": total_ram_hist,
                "totalCpuHist": total_cpu_hist
            }
        });

        let js = format!("window.__onDeckState && window.__onDeckState({});", state);
        let _ = shell_view.evaluate_script(&js);
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) => {
                do_layout(
                    &window, &shell_view, &mut shared_ctx, &game_tabs, &mut dash_view,
                    &cfg, &active_tab_id, modal_open, shell_renderer_pid,
                );
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                do_layout(
                    &window, &shell_view, &mut shared_ctx, &game_tabs, &mut dash_view,
                    &cfg, &active_tab_id, modal_open, shell_renderer_pid,
                );
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if !is_quitting {
                    app_hidden = true;
                    window.set_visible(false);
                    dash_view = None;
                    apply_all_perf(&cfg, &accounts, &game_tabs, &active_tab_id, app_hidden);
                } else {
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(UserEvent::TrayMenu(id)) => match id.as_str() {
                "show" => {
                    app_hidden = false;
                    window.set_visible(true);
                    window.set_focus();
                    apply_all_perf(&cfg, &accounts, &game_tabs, &active_tab_id, app_hidden);
                    do_layout(
                        &window, &shell_view, &mut shared_ctx, &game_tabs, &mut dash_view,
                        &cfg, &active_tab_id, modal_open, shell_renderer_pid,
                    );
                }
                "grid" => {
                    app_hidden = false;
                    cfg.layout_mode = "grid".into();
                    save_config(&app_dir, &cfg);
                    window.set_visible(true);
                    window.set_focus();
                    do_layout(
                        &window, &shell_view, &mut shared_ctx, &game_tabs, &mut dash_view,
                        &cfg, &active_tab_id, modal_open, shell_renderer_pid,
                    );
                }
                "split" => {
                    app_hidden = false;
                    cfg.layout_mode = "split".into();
                    save_config(&app_dir, &cfg);
                    window.set_visible(true);
                    window.set_focus();
                    do_layout(
                        &window, &shell_view, &mut shared_ctx, &game_tabs, &mut dash_view,
                        &cfg, &active_tab_id, modal_open, shell_renderer_pid,
                    );
                }
                "trim" => {
                    for t in &game_tabs {
                        let _ = t.view.collect_garbage_cdp();
                        let _ = t.view.evaluate_script("window.__deckLightGC && window.__deckLightGC();");
                        let _ = t.view.set_memory_usage_level(MemoryUsageLevel::Low);
                    }
                    let infos = shell_view.get_process_infos();
                    let dpid = dash_view.as_ref().and_then(|(_, p)| *p);
                    last_telem = monitor.collect(&infos, shell_renderer_pid, dpid, &mut game_tabs, true);
                }
                "quit" => {
                    is_quitting = true;
                    *control_flow = ControlFlow::Exit;
                }
                _ => {}
            },
            Event::UserEvent(UserEvent::Tick) => {
                let mut do_trim = false;
                if cfg.auto_trim_min > 0 && last_auto_trim.elapsed().as_secs() >= (cfg.auto_trim_min as u64) * 60 {
                    last_auto_trim = Instant::now();
                    do_trim = true;
                    for t in &game_tabs {
                        let is_norm = accounts
                            .iter()
                            .find(|a| a.id == t.id)
                            .map(|a| effective_perf(&cfg, a, t.id == active_tab_id, app_hidden).normal_play)
                            .unwrap_or(false);
                        // Protege abas em Modo Normal contra engasgos de GC/Trim automático!
                        if !is_norm {
                            let _ = t.view.collect_garbage_cdp();
                            let _ = t.view.evaluate_script("window.__deckLightGC && window.__deckLightGC();");
                            let _ = t.view.set_memory_usage_level(MemoryUsageLevel::Low);
                        }
                    }
                }
                let infos = shell_view.get_process_infos();
                let dpid = dash_view.as_ref().and_then(|(_, p)| *p);
                let any_normal_active = game_tabs.iter().any(|t| {
                    accounts
                        .iter()
                        .find(|a| a.id == t.id)
                        .map(|a| effective_perf(&cfg, a, t.id == active_tab_id, app_hidden).normal_play)
                        .unwrap_or(false)
                });
                last_telem = monitor.collect(&infos, shell_renderer_pid, dpid, &mut game_tabs, do_trim && !any_normal_active);

                // Watchdog de conta parada / desconectada (> 3 min sem pacotes)
                let want_off = tg_cfg.lock().map(|g| g.any_channel_enabled() && g.alert_offline).unwrap_or(false);
                if want_off {
                    for t in &game_tabs {
                        if let Some(last_ts) = last_pkt_by_tab.get(&t.id) {
                            if last_ts.elapsed().as_secs() >= 180 && !offline_alerted.contains(&t.id) {
                                offline_alerted.insert(t.id.clone());
                                telegram::send_alert_async(
                                    &tg_cfg,
                                    format!(
                                        "⚠️ Conta possivelmente desconectada!\nConta: {}\nSem pacotes há mais de 3 min (pode ter voltado para a tela 'Jogar' ou perdido conexão).",
                                        t.title
                                    ),
                                );
                            }
                        }
                    }
                }

                if !app_hidden {
                    broadcast(
                        &shell_view, &cfg, &accounts, &game_tabs, &active_tab_id, &selected_acct_id,
                        modal_open, pkt_count, started_at.elapsed().as_secs(), &last_telem,
                        &monitor, &logs_by_acct, app_hidden, &tg_cfg,
                    );
                }
            }
            Event::UserEvent(UserEvent::TgFeedback { ok, msg, chat_id }) => {
                let payload = json!({ "ok": ok, "msg": msg, "chatId": chat_id });
                let js = format!("window.__onTgStatus && window.__onTgStatus({});", payload);
                let _ = shell_view.evaluate_script(&js);
            }
            Event::UserEvent(UserEvent::ProcessFailed { tab_id, kind }) => {
                if let Some(acc) = accounts.iter().find(|a| a.id == tab_id).cloned() {
                    push_log(
                        &mut logs_by_acct,
                        &tab_id,
                        format!("💥 Crash/OOM detectado (cód. {}) — recuperando aba...", kind),
                    );
                    telegram::send_alert_async(
                        &tg_cfg,
                        format!(
                            "💥 Crash / Out of Memory detectado!\nConta: {}\nA aba foi recriada automaticamente (confira se precisa clicar em 'Jogar').",
                            acc.name
                        ),
                    );
                    if let Some(pos) = game_tabs.iter().position(|t| t.id == tab_id) {
                        game_tabs.remove(pos);
                        let ep = effective_perf(&cfg, &acc, tab_id == active_tab_id, app_hidden);
                        let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                        let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                        game_tabs.insert(pos, tab);
                        do_layout(
                            &window, &shell_view, &mut shared_ctx, &game_tabs, &mut dash_view,
                            &cfg, &active_tab_id, modal_open, shell_renderer_pid,
                        );
                    }
                }
            }
            Event::UserEvent(UserEvent::IpcFromGame { tab_id, msg }) => {
                if let Ok(v) = serde_json::from_str::<Value>(&msg) {
                    let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("");
                    if cmd == "ingest_batch" {
                        let acct = v.get("accountName").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        if let Some(arr) = v.get("packets").and_then(|x| x.as_array()) {
                            let pkts: Vec<Value> = arr.clone();
                            if !pkts.is_empty() {
                                pkt_count += pkts.len() as u64;
                                last_pkt_by_tab.insert(tab_id.clone(), Instant::now());
                                offline_alerted.remove(&tab_id);
                                post_ingest_batch_async(pkts, acct);
                            }
                        }
                    } else if cmd == "ingest" {
                        let acct = v.get("accountName").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        if let Some(pkt) = v.get("packet").cloned() {
                            pkt_count += 1;
                            last_pkt_by_tab.insert(tab_id.clone(), Instant::now());
                            offline_alerted.remove(&tab_id);
                            post_ingest_batch_async(vec![pkt], acct);
                        }
                    }
                }
            }
            Event::UserEvent(UserEvent::IpcFromShell(raw)) => {
                let v: Value = match serde_json::from_str(&raw) {
                    Ok(x) => x,
                    Err(_) => return,
                };
                let cmd = v.get("cmd").and_then(|x| x.as_str()).unwrap_or("");
                let mut need_layout = false;
                let mut need_perf = false;
                let mut need_save_cfg = false;
                let mut need_save_accts = false;

                match cmd {
                    "get_state" => {}
                    "set_layout" => {
                        if let Some(m) = v.get("mode").and_then(|x| x.as_str()) {
                            cfg.layout_mode = m.to_string();
                            if m == "grid" && active_tab_id == "dashboard" {
                                active_tab_id = selected_acct_id.clone();
                            }
                            need_layout = true;
                            need_save_cfg = true;
                        }
                    }
                    "open_dashboard" => {
                        if active_tab_id == "dashboard" && cfg.layout_mode == "focus" {
                            active_tab_id = selected_acct_id.clone();
                        } else {
                            cfg.layout_mode = "focus".into();
                            active_tab_id = "dashboard".into();
                        }
                        need_layout = true;
                    }
                    "toggle_left" => {
                        cfg.left_open = !cfg.left_open;
                        need_layout = true;
                        need_save_cfg = true;
                    }
                    "toggle_right" => {
                        cfg.right_open = !cfg.right_open;
                        need_layout = true;
                        need_save_cfg = true;
                    }
                    "set_modal" => {
                        modal_open = v.get("open").and_then(|x| x.as_bool()).unwrap_or(false);
                        need_layout = true;
                    }
                    "select_account" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            selected_acct_id = id.to_string();
                            if game_tabs.iter().any(|t| t.id == id) {
                                active_tab_id = id.to_string();
                                need_perf = true;
                                need_layout = true;
                            }
                        }
                    }
                    "focus_account" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            selected_acct_id = id.to_string();
                            if !game_tabs.iter().any(|t| t.id == id) {
                                if let Some(acc) = accounts.iter().find(|a| a.id == id).cloned() {
                                    let ep = effective_perf(&cfg, &acc, true, app_hidden);
                                    let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                                    let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                                    push_log(&mut logs_by_acct, &acc.id, "Aba ligada sob demanda".into());
                                    game_tabs.push(tab);
                                }
                            }
                            active_tab_id = id.to_string();
                            cfg.layout_mode = "focus".into();
                            need_perf = true;
                            need_layout = true;
                            need_save_cfg = true;
                        }
                    }
                    "toggle_account_power" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            if game_tabs.iter().any(|t| t.id == id) {
                                game_tabs.retain(|t| t.id != id);
                                push_log(&mut logs_by_acct, id, "Aba desligada (0 MB RAM)".into());
                                if active_tab_id == id {
                                    active_tab_id = game_tabs.first().map(|t| t.id.clone()).unwrap_or_default();
                                }
                            } else if let Some(acc) = accounts.iter().find(|a| a.id == id).cloned() {
                                let ep = effective_perf(&cfg, &acc, true, app_hidden);
                                let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                                let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                                push_log(&mut logs_by_acct, id, "Aba ligada".into());
                                game_tabs.push(tab);
                                active_tab_id = id.to_string();
                                selected_acct_id = id.to_string();
                            }
                            need_perf = true;
                            need_layout = true;
                        }
                    }
                    "set_global_mode" => {
                        if let Some(m) = v.get("mode").and_then(|x| x.as_str()) {
                            match m {
                                "normal" => { cfg.normal_play = true; cfg.static_mode = false; }
                                "static" => { cfg.normal_play = false; cfg.static_mode = true; }
                                _ => { cfg.normal_play = false; cfg.static_mode = false; }
                            }
                            need_perf = true;
                            need_save_cfg = true;
                        }
                    }
                    "set_account_mode" => {
                        if let (Some(id), Some(m)) = (
                            v.get("id").and_then(|x| x.as_str()),
                            v.get("mode").and_then(|x| x.as_str()),
                        ) {
                            let mut need_recreate = false;
                            if let Some(acc) = accounts.iter_mut().find(|a| a.id == id) {
                                let was_zd = acc.zero_d_pure;
                                acc.use_individual = true;
                                match m {
                                    "normal" => {
                                        acc.normal_play = true;
                                        acc.ind_static = false;
                                        acc.zero_d_pure = false;
                                    }
                                    "static" => {
                                        acc.normal_play = false;
                                        acc.ind_static = true;
                                        acc.zero_d_pure = false;
                                    }
                                    "zero_d" => {
                                        acc.normal_play = false;
                                        acc.ind_static = false;
                                        acc.zero_d_pure = true;
                                    }
                                    _ => {
                                        acc.normal_play = false;
                                        acc.ind_static = false;
                                        acc.zero_d_pure = false;
                                    }
                                }
                                if was_zd != acc.zero_d_pure {
                                    need_recreate = true;
                                }
                            }
                            if need_recreate {
                                if let Some(acc) = accounts.iter().find(|a| a.id == id).cloned() {
                                    if let Some(pos) = game_tabs.iter().position(|t| t.id == id) {
                                        game_tabs.remove(pos);
                                        let ep = effective_perf(&cfg, &acc, id == active_tab_id, app_hidden);
                                        let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                                        let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                                        game_tabs.insert(pos, tab);
                                        need_layout = true;
                                    }
                                }
                            }
                            let label = match m {
                                "normal" => "🎮 Modo Normal (Nativo · 60 FPS)",
                                "static" => "🧊 Modo Estático (0 FPS + EcoQoS)",
                                "zero_d" => "⚡ Modo 0D Puro (Sem GPU + EcoQoS)",
                                _ => "🌾 Modo Farm 3D",
                            };
                            push_log(&mut logs_by_acct, id, label.into());
                            need_perf = true;
                            need_save_accts = true;
                        }
                    }
                    "set_global" => {
                        if let Some(x) = v.get("fpsFocus").and_then(|n| n.as_u64()) { cfg.fps_focus = x as u32; }
                        if let Some(x) = v.get("fpsBg").and_then(|n| n.as_u64()) { cfg.fps_bg = x as u32; }
                        if let Some(x) = v.get("res3d").and_then(|n| n.as_u64()) { cfg.res_3d = x as u32; }
                        if let Some(x) = v.get("staticMode").and_then(|b| b.as_bool()) { cfg.static_mode = x; }
                        if let Some(x) = v.get("zoomPct").and_then(|n| n.as_u64()) { cfg.zoom_pct = x as u32; }
                        if let Some(x) = v.get("muted").and_then(|b| b.as_bool()) { cfg.muted = x; }
                        if let Some(x) = v.get("autoTrimMin").and_then(|n| n.as_u64()) {
                            cfg.auto_trim_min = x as u32;
                            last_auto_trim = Instant::now();
                        }
                        need_perf = true;
                        need_save_cfg = true;
                    }
                    "set_individual" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            if let Some(acc) = accounts.iter_mut().find(|a| a.id == id) {
                                if let Some(b) = v.get("useIndividual").and_then(|x| x.as_bool()) {
                                    acc.use_individual = b;
                                    if b && v.get("copyGlobal").and_then(|x| x.as_bool()).unwrap_or(false) {
                                        acc.ind_fps_focus = cfg.fps_focus;
                                        acc.ind_fps_bg = cfg.fps_bg;
                                        acc.ind_res_3d = cfg.res_3d;
                                        acc.ind_static = cfg.static_mode;
                                        acc.ind_zoom_pct = cfg.zoom_pct;
                                        acc.ind_muted = cfg.muted;
                                    }
                                }
                                if let Some(x) = v.get("fpsFocus").and_then(|n| n.as_u64()) { acc.ind_fps_focus = x as u32; acc.use_individual = true; }
                                if let Some(x) = v.get("fpsBg").and_then(|n| n.as_u64()) { acc.ind_fps_bg = x as u32; acc.use_individual = true; }
                                if let Some(x) = v.get("res3d").and_then(|n| n.as_u64()) { acc.ind_res_3d = x as u32; acc.use_individual = true; }
                                if let Some(x) = v.get("staticMode").and_then(|b| b.as_bool()) { acc.ind_static = x; acc.use_individual = true; }
                                if let Some(x) = v.get("zoomPct").and_then(|n| n.as_u64()) { acc.ind_zoom_pct = x as u32; acc.use_individual = true; }
                                if let Some(x) = v.get("muted").and_then(|b| b.as_bool()) { acc.ind_muted = x; acc.use_individual = true; }
                                need_perf = true;
                                need_save_accts = true;
                            }
                        }
                    }
                    "gc_one" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            if let Some(t) = game_tabs.iter().find(|t| t.id == id) {
                                let _ = t.view.collect_garbage_cdp();
                                let _ = t.view.evaluate_script("window.__deckLightGC && window.__deckLightGC();");
                                let _ = t.view.set_memory_usage_level(MemoryUsageLevel::Low);
                                if let Some(pid) = t.renderer_pid {
                                    let _ = monitor.query_pid(pid, true);
                                }
                                push_log(&mut logs_by_acct, id, "GC profundo (CDP + Trim) sem reload".into());
                            }
                            let infos = shell_view.get_process_infos();
                            let dpid = dash_view.as_ref().and_then(|(_, p)| *p);
                            last_telem = monitor.collect(&infos, shell_renderer_pid, dpid, &mut game_tabs, false);
                        }
                    }
                    "gc_all" | "trim_ram" => {
                        for t in &game_tabs {
                            let _ = t.view.collect_garbage_cdp();
                            let _ = t.view.evaluate_script("window.__deckLightGC && window.__deckLightGC();");
                            let _ = t.view.set_memory_usage_level(MemoryUsageLevel::Low);
                            push_log(&mut logs_by_acct, &t.id, "GC profundo global (CDP + Trim) sem reload".into());
                        }
                        let infos = shell_view.get_process_infos();
                        let dpid = dash_view.as_ref().and_then(|(_, p)| *p);
                        last_telem = monitor.collect(&infos, shell_renderer_pid, dpid, &mut game_tabs, true);
                    }
                    "toggle_normal_play" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            let mut need_recreate = false;
                            let mut new_val = false;
                            if let Some(acc) = accounts.iter_mut().find(|a| a.id == id) {
                                acc.normal_play = !acc.normal_play;
                                new_val = acc.normal_play;
                                // Se a conta usa 0D Puro (Sem GPU), recria a aba para ligar/desligar o WebGL nativo
                                if acc.zero_d_pure {
                                    need_recreate = true;
                                }
                            }
                            if need_recreate {
                                if let Some(acc) = accounts.iter().find(|a| a.id == id).cloned() {
                                    if let Some(pos) = game_tabs.iter().position(|t| t.id == id) {
                                        game_tabs.remove(pos);
                                        let ep = effective_perf(&cfg, &acc, id == active_tab_id, app_hidden);
                                        let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                                        let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                                        game_tabs.insert(pos, tab);
                                        need_layout = true;
                                    }
                                }
                            }
                            push_log(
                                &mut logs_by_acct,
                                id,
                                if new_val {
                                    "🎮 Modo Jogar Normal ativado (Nativo · 60 FPS)".into()
                                } else {
                                    "🧊 Voltou ao perfil econômico de farm".into()
                                },
                            );
                            need_perf = true;
                            need_save_accts = true;
                        }
                    }
                    "toggle_zero_d_pure" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            let mut new_val = false;
                            if let Some(acc) = accounts.iter_mut().find(|a| a.id == id) {
                                acc.zero_d_pure = !acc.zero_d_pure;
                                if acc.zero_d_pure {
                                    acc.normal_play = false;
                                }
                                new_val = acc.zero_d_pure;
                            }
                            if let Some(acc) = accounts.iter().find(|a| a.id == id).cloned() {
                                if let Some(pos) = game_tabs.iter().position(|t| t.id == id) {
                                    game_tabs.remove(pos);
                                    let ep = effective_perf(&cfg, &acc, id == active_tab_id, app_hidden);
                                    let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                                    let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                                    game_tabs.insert(pos, tab);
                                    need_layout = true;
                                }
                            }
                            push_log(
                                &mut logs_by_acct,
                                id,
                                if new_val {
                                    "⚡ Modo 0D Puro (Sem GPU) ativado".into()
                                } else {
                                    "🎮 Modo 0D Puro desativado (WebGL restaurado)".into()
                                },
                            );
                            need_perf = true;
                            need_save_accts = true;
                        }
                    }
                    "recreate_tab" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            if let Some(acc) = accounts.iter().find(|a| a.id == id).cloned() {
                                if let Some(pos) = game_tabs.iter().position(|t| t.id == id) {
                                    game_tabs.remove(pos);
                                    let ep = effective_perf(&cfg, &acc, id == active_tab_id, app_hidden);
                                    let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                                    let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                                    game_tabs.insert(pos, tab);
                                    push_log(&mut logs_by_acct, id, "Processo da aba recriado do zero".into());
                                    need_layout = true;
                                }
                            }
                        }
                    }
                    "reload_tab" => {
                        if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                            if let Some(t) = game_tabs.iter().find(|t| t.id == id) {
                                let _ = t.view.evaluate_script("location.reload()");
                            }
                        }
                    }
                    "save_account" => {
                        let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("Conta").trim().to_string();
                        let mut url = v.get("url").and_then(|x| x.as_str()).unwrap_or("https://blockidle.io/play").trim().to_string();
                        if !url.starts_with("http") { url = format!("https://{}", url); }
                        let user = v.get("username").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                        let pass = v.get("password").and_then(|x| x.as_str()).unwrap_or("");
                        let cap = v.get("captureAnalyst").and_then(|x| x.as_bool()).unwrap_or(true);
                        let edit_id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");

                        let target_id = if !edit_id.is_empty() {
                            if let Some(acc) = accounts.iter_mut().find(|a| a.id == edit_id) {
                                acc.name = name.clone();
                                acc.url = url.clone();
                                acc.username = user;
                                if !pass.is_empty() {
                                    acc.pass_b64 = base64::engine::general_purpose::STANDARD.encode(pass.as_bytes());
                                }
                                acc.capture_analyst = cap;
                            }
                            if let Some(t) = game_tabs.iter_mut().find(|t| t.id == edit_id) {
                                t.title = name;
                            }
                            edit_id.to_string()
                        } else {
                            let slug: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
                            let nid = format!("acct-{}-{}", if slug.is_empty() { "c" } else { &slug }, accounts.len() + 1);
                            let pb64 = if !pass.is_empty() {
                                base64::engine::general_purpose::STANDARD.encode(pass.as_bytes())
                            } else {
                                String::new()
                            };
                            let acc = Account {
                                id: nid.clone(), name, url, username: user, pass_b64: pb64, capture_analyst: cap,
                                use_individual: false, ind_fps_focus: cfg.fps_focus, ind_fps_bg: cfg.fps_bg,
                                ind_res_3d: cfg.res_3d, ind_static: cfg.static_mode, ind_zoom_pct: cfg.zoom_pct,
                                ind_muted: cfg.muted, zero_d_pure: false, normal_play: false,
                            };
                            let ep = effective_perf(&cfg, &acc, true, app_hidden);
                            let known = collect_known_pids(shell_renderer_pid, &dash_view, &game_tabs);
                            let tab = spawn_game_tab(&acc, ep, &mut shared_ctx, &window, &proxy, &known, &shell_view);
                            push_log(&mut logs_by_acct, &nid, "Nova conta criada e ligada".into());
                            game_tabs.push(tab);
                            accounts.push(acc);
                            nid
                        };
                        modal_open = false;
                        active_tab_id = target_id.clone();
                        selected_acct_id = target_id;
                        need_save_accts = true;
                        need_layout = true;
                    }
                    "delete_account" => {
                        if accounts.len() > 1 {
                            if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                                game_tabs.retain(|t| t.id != id);
                                accounts.retain(|a| a.id != id);
                                if selected_acct_id == id {
                                    selected_acct_id = accounts[0].id.clone();
                                }
                                if active_tab_id == id {
                                    active_tab_id = game_tabs.first().map(|t| t.id.clone()).unwrap_or_else(|| accounts[0].id.clone());
                                }
                                need_save_accts = true;
                                need_layout = true;
                            }
                        }
                    }
                    "fill_login" => {
                        let id = v.get("id").and_then(|x| x.as_str()).unwrap_or(&selected_acct_id);
                        if let (Some(acc), Some(gt)) = (
                            accounts.iter().find(|a| a.id == id),
                            game_tabs.iter().find(|t| t.id == id),
                        ) {
                            let pass = base64::engine::general_purpose::STANDARD
                                .decode(&acc.pass_b64)
                                .ok()
                                .and_then(|b| String::from_utf8(b).ok())
                                .unwrap_or_default();
                            let fill_js = format!(
                                r#"(() => {{
                                  const u = {u:?}, p = {p:?};
                                  const setV = (el, val) => {{
                                    const s = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')?.set;
                                    if (s) s.call(el, val); else el.value = val;
                                    el.dispatchEvent(new Event('input', {{ bubbles: true }}));
                                    el.dispatchEvent(new Event('change', {{ bubbles: true }}));
                                  }};
                                  const ins = [...document.querySelectorAll('input')].filter(i => i.offsetParent !== null);
                                  const pi = ins.find(i => i.type === 'password');
                                  const ui = ins.find(i => ['text','email'].includes(i.type || 'text') && i !== pi);
                                  if (u && ui) setV(ui, u);
                                  if (p && pi) setV(pi, p);
                                }})();"#,
                                u = acc.username,
                                p = pass
                            );
                            let _ = gt.view.evaluate_script(&fill_js);
                            push_log(&mut logs_by_acct, id, "Credenciais preenchidas no formulário".into());
                        }
                    }
                    "save_telegram" => {
                        let next = telegram::TelegramConfig {
                            enabled: v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(false),
                            bot_token: v.get("botToken").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(),
                            chat_id: v.get("chatId").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(),
                            discord_enabled: v.get("discordEnabled").and_then(|x| x.as_bool()).unwrap_or(false),
                            discord_webhook_url: v.get("discordWebhookUrl").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(),
                            discord_mention_id: v.get("discordMentionId").and_then(|x| x.as_str()).unwrap_or("").trim().to_string(),
                            alert_drops: v.get("alertDrops").and_then(|x| x.as_bool()).unwrap_or(true),
                            alert_gems: v.get("alertGems").and_then(|x| x.as_bool()).unwrap_or(true),
                            alert_dg: v.get("alertDg").and_then(|x| x.as_bool()).unwrap_or(true),
                            alert_offline: v.get("alertOffline").and_then(|x| x.as_bool()).unwrap_or(true),
                            alert_maint: v.get("alertMaint").and_then(|x| x.as_bool()).unwrap_or(true),
                        };
                        telegram::save_config(&app_dir, &next);
                        if let Ok(mut g) = tg_cfg.lock() {
                            *g = next;
                        }
                        modal_open = false;
                        need_layout = true;
                    }
                    "test_discord" => {
                        let url = v.get("webhookUrl").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let mention = v.get("mentionId").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                        let p = proxy.clone();
                        std::thread::spawn(move || {
                            let title = format!("🎮 BlockIdle Deck (Rust {}) — Discord conectado!", APP_VERSION);
                            let body = "Alertas configurados: Falhas de Run, Nota fora de S+, Bloqueios (sem chave/ouro), Armaduras no Kuudra e Drops/Essências nas Catacumbas.";
                            let m_opt = if mention.is_empty() { None } else { Some(mention.as_str()) };
                            match telegram::send_discord_webhook_sync(&url, &title, body, 0x22C55E, m_opt) {
                                Ok(()) => {
                                    let _ = p.send_event(UserEvent::TgFeedback {
                                        ok: true,
                                        msg: "✅ Card de teste enviado! Confira seu canal no Discord.".into(),
                                        chat_id: None,
                                    });
                                }
                                Err(e) => {
                                    let _ = p.send_event(UserEvent::TgFeedback { ok: false, msg: e, chat_id: None });
                                }
                            }
                        });
                    }
                    "detect_tg_chat" => {
                        let tok = v.get("botToken").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let p = proxy.clone();
                        std::thread::spawn(move || match telegram::detect_chat_id(&tok) {
                            Ok((cid, uname)) => {
                                let _ = p.send_event(UserEvent::TgFeedback {
                                    ok: true,
                                    msg: format!("✅ Chat ID detectado ({}): {}", uname, cid),
                                    chat_id: Some(cid),
                                });
                            }
                            Err(e) => {
                                let _ = p.send_event(UserEvent::TgFeedback { ok: false, msg: e, chat_id: None });
                            }
                        });
                    }
                    "test_tg" => {
                        let tok = v.get("botToken").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let cid = v.get("chatId").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let p = proxy.clone();
                        std::thread::spawn(move || {
                            let txt = format!(
                                "🤖 BlockIdle Deck (Rust {}) conectado com sucesso!\nEnvie /ajuda para consultar suas contas.",
                                APP_VERSION
                            );
                            match telegram::send_text_sync(&tok, &cid, &txt) {
                                Ok(()) => {
                                    let _ = p.send_event(UserEvent::TgFeedback {
                                        ok: true,
                                        msg: "✅ Mensagem de teste enviada! Confira seu Telegram.".into(),
                                        chat_id: None,
                                    });
                                }
                                Err(e) => {
                                    let _ = p.send_event(UserEvent::TgFeedback { ok: false, msg: e, chat_id: None });
                                }
                            }
                        });
                    }
                    "hide_tray" => {
                        app_hidden = true;
                        window.set_visible(false);
                        dash_view = None;
                        need_perf = true;
                    }
                    _ => {}
                }

                if need_save_cfg { save_config(&app_dir, &cfg); }
                if need_save_accts { save_accounts(&app_dir, &accounts); }
                if need_perf { apply_all_perf(&cfg, &accounts, &game_tabs, &active_tab_id, app_hidden); }
                if need_layout {
                    do_layout(
                        &window, &shell_view, &mut shared_ctx, &game_tabs, &mut dash_view,
                        &cfg, &active_tab_id, modal_open, shell_renderer_pid,
                    );
                }
                broadcast(
                    &shell_view, &cfg, &accounts, &game_tabs, &active_tab_id, &selected_acct_id,
                    modal_open, pkt_count, started_at.elapsed().as_secs(), &last_telem,
                    &monitor, &logs_by_acct, app_hidden, &tg_cfg,
                );
            }
            _ => {}
        }
    });
}
