pub fn cockpit_html() -> String {
    COCKPIT_HTML.to_string()
}

const COCKPIT_HTML: &str = r##"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="UTF-8" />
<style>
  :root {
    --bg: #0b0e14;
    --bg-panel: #101520;
    --bg-card: #151c2c;
    --bg-card2: #1a2336;
    --border: #232f46;
    --text: #e6edf7;
    --muted: #8b9bb4;
    --accent: #7c5cff;
    --accent2: #a855f7;
    --blue: #38bdf8;
    --green: #22c55e;
    --amber: #f59e0b;
    --red: #ef4444;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; user-select: none; }
  html, body {
    width: 100%; height: 100%; overflow: hidden;
    background: var(--bg); color: var(--text);
    font-family: 'Segoe UI', system-ui, -apple-system, sans-serif;
    font-size: 12px;
  }
  #app { display: flex; flex-direction: column; width: 100vw; height: 100vh; }

  /* TOPBAR (exatamente 44px para alinhar com TOPBAR_H em main.rs) */
  #topbar {
    height: 44px; flex-shrink: 0;
    background: #0d111a; border-bottom: 1px solid var(--border);
    display: flex; align-items: center; gap: 6px; padding: 0 8px;
    overflow: hidden;
  }
  .brand {
    display: flex; align-items: center; gap: 6px; font-weight: 700; font-size: 12.5px;
    padding-right: 4px; white-space: nowrap;
  }
  .brand-badge {
    font-size: 9.5px; font-weight: 800; padding: 2px 5px; border-radius: 4px;
    background: linear-gradient(135deg, #7c5cff, #a855f7); color: #fff;
  }
  .sep { width: 1px; height: 22px; background: var(--border); flex-shrink: 0; }
  .btn, .sel {
    height: 27px; border-radius: 6px; border: 1px solid var(--border);
    background: var(--bg-card); color: var(--text); font-size: 11px;
    padding: 0 8px; cursor: pointer; display: inline-flex; align-items: center; gap: 4px;
    white-space: nowrap; transition: background .12s, border-color .12s;
  }
  .btn:hover, .sel:hover { background: var(--bg-card2); border-color: #36486b; }
  .btn.active { background: #26204a; border-color: var(--accent); color: #ddd6fe; font-weight: 600; }
  .btn.primary { background: linear-gradient(135deg, #6d4aff, #9333ea); border-color: transparent; color: #fff; font-weight: 600; }
  .btn.primary:hover { filter: brightness(1.08); }
  .btn.good { background: #102a1d; border-color: #1f5c3a; color: #86efac; }
  .btn.warn { background: #2e1d0f; border-color: #7c4a12; color: #fcd34d; }
  .btn.danger { background: #2d1216; border-color: #7f1d1d; color: #fca5a5; }
  .sel { padding: 0 5px; outline: none; }
  .sel option { background: #101520; color: #e6edf7; }
  .lbl-inline { font-size: 10.5px; color: var(--muted); white-space: nowrap; }
  .spacer { flex: 1; }

  /* WORKSPACE */
  #workspace { flex: 1; display: flex; min-height: 0; position: relative; }

  /* LEFT SIDEBAR (exatamente 208px para alinhar com LEFT_W) */
  #left-rail {
    width: 208px; flex-shrink: 0; background: var(--bg-panel);
    border-right: 1px solid var(--border);
    display: flex; flex-direction: column; min-height: 0;
  }
  #left-rail.hidden { display: none; }
  .rail-hdr {
    padding: 9px 10px; border-bottom: 1px solid var(--border);
    display: flex; align-items: center; justify-content: space-between;
  }
  .rail-title { font-weight: 700; font-size: 12px; }
  .rail-sub { font-size: 10.5px; color: var(--muted); margin-top: 2px; }
  #acct-list { flex: 1; overflow-y: auto; padding: 8px; display: flex; flex-direction: column; gap: 6px; }
  .acct-card {
    background: var(--bg-card); border: 1px solid var(--border); border-radius: 8px;
    padding: 8px; cursor: pointer; display: flex; align-items: center; gap: 8px;
    transition: border-color .12s, background .12s;
  }
  .acct-card:hover { background: var(--bg-card2); }
  .acct-card.selected { border-color: var(--accent); background: #191933; }
  .avatar {
    width: 28px; height: 28px; border-radius: 7px; flex-shrink: 0;
    background: #1e293b; display: flex; align-items: center; justify-content: center;
    font-weight: 800; font-size: 11px; color: #c4b5fd; position: relative;
  }
  .dot {
    width: 8px; height: 8px; border-radius: 50%; position: absolute; right: -2px; bottom: -2px;
    border: 1.5px solid var(--bg-card); background: #64748b;
  }
  .dot.on { background: var(--green); }
  .acct-info { flex: 1; min-width: 0; }
  .acct-name { font-weight: 700; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .acct-meta { font-size: 10px; color: var(--muted); margin-top: 2px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .pwr-btn {
    width: 24px; height: 24px; border-radius: 6px; border: 1px solid var(--border);
    background: #0f1522; color: var(--muted); cursor: pointer; font-size: 11px;
    display: flex; align-items: center; justify-content: center; flex-shrink: 0;
  }
  .pwr-btn.on { color: var(--green); border-color: #1f5c3a; background: #0e2418; }
  .pwr-btn:hover { filter: brightness(1.2); }
  .rail-foot { padding: 8px; border-top: 1px solid var(--border); }

  /* CENTER STAGE */
  #center-stage {
    flex: 1; position: relative; background: #080a0f; overflow: hidden;
  }
  .cell-frame {
    position: absolute; border: 1px solid var(--border); border-radius: 6px;
    background: #0c1018; overflow: hidden; pointer-events: none;
  }
  .cell-frame.active-cell { border-color: var(--accent); }
  .cell-hdr {
    height: 28px; background: #121826; border-bottom: 1px solid var(--border);
    display: flex; align-items: center; justify-content: space-between;
    padding: 0 7px; gap: 6px; pointer-events: auto;
  }
  .cell-title {
    display: flex; align-items: center; gap: 5px; font-size: 11px; font-weight: 600;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0;
  }
  .cell-title span.sub { color: var(--muted); font-weight: 400; font-size: 10.5px; }
  .cell-acts { display: flex; align-items: center; gap: 3px; flex-shrink: 0; }
  .mini-btn {
    height: 20px; padding: 0 5px; border-radius: 4px; border: 1px solid var(--border);
    background: #1a2336; color: var(--text); font-size: 10px; cursor: pointer;
    display: inline-flex; align-items: center; gap: 2px;
  }
  .mini-btn:hover { background: #26334d; }
  .mini-btn.ind { background: #3b1d6b; border-color: #7c5cff; color: #e9d5ff; font-weight: 700; }
  .empty-stage {
    position: absolute; inset: 0; display: flex; flex-direction: column;
    align-items: center; justify-content: center; gap: 10px; color: var(--muted);
  }

  /* RIGHT SIDEBAR (exatamente 284px para alinhar com RIGHT_W) */
  #right-rail {
    width: 284px; flex-shrink: 0; background: var(--bg-panel);
    border-left: 1px solid var(--border);
    display: flex; flex-direction: column; min-height: 0;
  }
  #right-rail.hidden { display: none; }
  #right-body { flex: 1; overflow-y: auto; padding: 9px; display: flex; flex-direction: column; gap: 9px; }
  .card {
    background: var(--bg-card); border: 1px solid var(--border); border-radius: 8px; padding: 9px;
  }
  .card-hdr {
    display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px;
    font-weight: 700; font-size: 11.5px;
  }
  .kv-row { display: flex; justify-content: space-between; align-items: center; margin: 5px 0; gap: 6px; }
  .kv-lbl { font-size: 11px; color: var(--muted); }
  .spark-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-top: 6px; }
  .spark-box {
    background: #0d121c; border: 1px solid #1d273b; border-radius: 6px; padding: 6px;
  }
  .spark-top { display: flex; justify-content: space-between; font-size: 10px; margin-bottom: 4px; }
  .spark-val { font-weight: 700; }
  .spark-svg { width: 100%; height: 28px; display: block; }
  .breakdown { font-size: 10.5px; color: var(--muted); line-height: 1.45; }
  .breakdown b { color: var(--text); }
  .btn-row { display: grid; grid-template-columns: 1fr 1fr; gap: 5px; margin-top: 6px; }
  .btn-full { width: 100%; justify-content: center; }
  .log-box {
    background: #0b0f17; border: 1px solid #1b2436; border-radius: 6px;
    padding: 6px; font-size: 10px; color: var(--muted); max-height: 84px; overflow-y: auto;
    line-height: 1.45; font-family: Consolas, monospace;
  }

  /* MODAL DE CONTA / COFRE */
  #modal-bg {
    position: fixed; inset: 0; background: rgba(5, 7, 12, 0.78);
    display: none; align-items: center; justify-content: center; z-index: 999;
  }
  #modal-bg.open { display: flex; }
  .modal-card {
    width: 400px; background: var(--bg-panel); border: 1px solid var(--accent);
    border-radius: 10px; padding: 14px; box-shadow: 0 20px 50px rgba(0,0,0,.6);
  }
  .modal-card h3 { font-size: 14px; margin-bottom: 10px; }
  .field { margin-bottom: 9px; }
  .field label { display: block; font-size: 11px; color: var(--muted); margin-bottom: 3px; }
  .field input[type="text"], .field input[type="password"] {
    width: 100%; height: 30px; border-radius: 6px; border: 1px solid var(--border);
    background: #0b0f17; color: var(--text); padding: 0 8px; font-size: 12px; outline: none;
  }
  .field input:focus { border-color: var(--accent); }
  .chk-row { display: flex; align-items: center; gap: 6px; font-size: 11.5px; margin: 8px 0 12px; }
  ::-webkit-scrollbar { width: 6px; height: 6px; }
  ::-webkit-scrollbar-thumb { background: #26334d; border-radius: 4px; }
</style>
</head>
<body>
<div id="app">
  <!-- TOPBAR GLOBAL -->
  <div id="topbar">
    <div class="brand">
      <svg width="18" height="18" viewBox="0 0 8 8" style="image-rendering:pixelated;border-radius:3px;">
        <rect width="8" height="8" fill="#14111e"/>
        <rect x="0" y="4" width="1" height="1" fill="#f5d0fe"/><rect x="1" y="4" width="1" height="1" fill="#a855f7"/><rect x="2" y="4" width="1" height="1" fill="#f5d0fe"/>
        <rect x="5" y="4" width="1" height="1" fill="#f5d0fe"/><rect x="6" y="4" width="1" height="1" fill="#a855f7"/><rect x="7" y="4" width="1" height="1" fill="#f5d0fe"/>
      </svg>
      <span>BlockIdle Deck</span>
      <span id="app-ver-badge" class="brand-badge">RUST v2.8.4</span>
    </div>

    <button class="btn primary" onclick="openModal(null)">+ Conta</button>
    <div class="sep"></div>

    <button id="b-grid" class="btn" onclick="send({cmd:'set_layout',mode:'grid'})">Grade</button>
    <button id="b-focus" class="btn" onclick="send({cmd:'set_layout',mode:'focus'})">Foco</button>
    <button id="b-split" class="btn" onclick="send({cmd:'set_layout',mode:'split'})">Colunas</button>
    <button id="b-dash" class="btn" onclick="send({cmd:'open_dashboard'})">📊 Dashboard</button>

    <div class="sep"></div>

    <span class="lbl-inline">Modo:</span>
    <select id="g-mode" class="sel" title="Modo Global das contas" onchange="send({cmd:'set_global_mode',mode:this.value})">
      <option value="farm">🌾 Farm 3D</option>
      <option value="static">🧊 Estático (0 FPS)</option>
      <option value="normal">🎮 Normal (60 FPS)</option>
    </select>

    <span class="lbl-inline">3D:</span>
    <select id="g-res" class="sel" onchange="send({cmd:'set_global',res3d:+this.value})">
      <option value="144">144p</option>
      <option value="240">240p</option>
      <option value="360">360p</option>
      <option value="480">480p</option>
      <option value="720">720p</option>
      <option value="0">Nativo</option>
    </select>

    <span class="lbl-inline">FPS:</span>
    <select id="g-fpsf" class="sel" title="FPS Global (vale para todas as contas em modo Global)" onchange="send({cmd:'set_global',fpsFocus:+this.value})">
      <option value="60">60</option><option value="30">30</option><option value="20">20</option>
      <option value="15">15</option><option value="10">10</option><option value="5">5</option><option value="1">1</option>
    </select>

    <button id="g-mute" class="btn" onclick="toggleGlobalMute()">🔇 Mudo</button>

    <span class="lbl-inline">Zoom:</span>
    <select id="g-zoom" class="sel" onchange="send({cmd:'set_global',zoomPct:+this.value})">
      <option value="100">100%</option><option value="90">90%</option><option value="80">80%</option>
      <option value="70">70%</option><option value="60">60%</option>
    </select>

    <div class="sep"></div>
    <button class="btn good" onclick="send({cmd:'gc_all'})" title="Limpa V8 + Trim Working Set sem recarregar">🧹 Otimizar</button>
    <button id="b-tg" class="btn" onclick="openTgModal()" title="Configurar Alertas no Discord e Bot do Telegram">🔔 Alertas</button>

    <div class="spacer"></div>
    <button id="b-left" class="btn" onclick="send({cmd:'toggle_left'})" title="Mostrar/Ocultar Contas">◀</button>
    <button id="b-right" class="btn" onclick="send({cmd:'toggle_right'})" title="Mostrar/Ocultar Painel RAM/CPU">▶</button>
    <button class="btn" onclick="send({cmd:'hide_tray'})" title="Minimizar para Bandeja (continua acordado)">Bandeja</button>
  </div>

  <!-- WORKSPACE 3 COLUNAS -->
  <div id="workspace">
    <!-- LATERAL ESQUERDA: CONTAS -->
    <aside id="left-rail">
      <div class="rail-hdr">
        <div>
          <div class="rail-title">Contas Isoladas</div>
          <div id="left-sub" class="rail-sub">0 de 0 ligadas · 0 MB</div>
        </div>
      </div>
      <div id="acct-list"></div>
      <div class="rail-foot">
        <button class="btn primary btn-full" onclick="openModal(null)">+ Nova conta</button>
      </div>
    </aside>

    <!-- CENTRO: CÉLULAS DA GRADE / FOCO / COLUNAS -->
    <main id="center-stage"></main>

    <!-- LATERAL DIREITA: TELEMETRIA + CONTROLE INDIVIDUAL -->
    <aside id="right-rail">
      <div class="rail-hdr">
        <div>
          <div id="r-name" class="rail-title">Conta</div>
          <div id="r-uptime" class="rail-sub">Ligado há 0 min</div>
        </div>
        <span id="r-badge" class="brand-badge">G</span>
      </div>
      <div id="right-body">
        <!-- CONSUMO TOTAL -->
        <div class="card">
          <div class="card-hdr">
            <span>Consumo Total (Deck)</span>
            <span id="t-tot" style="color:var(--blue)">0 MB · 0.0%</span>
          </div>
          <div id="t-break" class="breakdown">
            Rust: <b>0 MB</b> · WebView2 (GPU+Rede): <b>0 MB</b><br/>
            Abas (0): <b>0 MB</b> · 0 processos
          </div>
          <div class="spark-grid">
            <div class="spark-box">
              <div class="spark-top"><span style="color:var(--muted)">Total RAM</span><span id="sp-ram-v" class="spark-val" style="color:var(--blue)">0 MB</span></div>
              <svg id="sp-ram" class="spark-svg" viewBox="0 0 100 28" preserveAspectRatio="none"></svg>
            </div>
            <div class="spark-box">
              <div class="spark-top"><span style="color:var(--muted)">Total CPU</span><span id="sp-cpu-v" class="spark-val" style="color:var(--amber)">0.0%</span></div>
              <svg id="sp-cpu" class="spark-svg" viewBox="0 0 100 28" preserveAspectRatio="none"></svg>
            </div>
          </div>
        </div>

        <!-- MÉTRICA INDIVIDUAL DA CONTA SELECIONADA -->
        <div class="card">
          <div class="card-hdr">
            <span>Esta Conta</span>
            <span id="a-status" style="font-size:10.5px;color:var(--green)">Ligada</span>
          </div>
          <div class="spark-grid">
            <div class="spark-box">
              <div class="spark-top"><span style="color:var(--muted)">RAM Aba</span><span id="sa-ram-v" class="spark-val" style="color:var(--blue)">0 MB</span></div>
              <svg id="sa-ram" class="spark-svg" viewBox="0 0 100 28" preserveAspectRatio="none"></svg>
            </div>
            <div class="spark-box">
              <div class="spark-top"><span style="color:var(--muted)">CPU Aba</span><span id="sa-cpu-v" class="spark-val" style="color:var(--green)">0.0%</span></div>
              <svg id="sa-cpu" class="spark-svg" viewBox="0 0 100 28" preserveAspectRatio="none"></svg>
            </div>
          </div>
          <div class="btn-row">
            <button id="a-fill" class="btn" onclick="fillSelectedLogin()">🔑 Login Cofre</button>
            <button class="btn" onclick="focusSelected()">🔍 Focar Aba</button>
            <button class="btn" onclick="reloadSelected()">↻ Recarregar</button>
            <button id="a-pwr" class="btn" onclick="toggleSelectedPower()">⏻ Desligar</button>
          </div>
        </div>

        <!-- CONFIGURAÇÃO INDIVIDUAL -->
        <div class="card">
          <div class="card-hdr"><span>Modo & Configuração</span></div>
          <button id="ind-toggle" class="btn btn-full" style="margin-bottom:8px" onclick="toggleIndividualMode()">
            Individual: OFF (seguindo Global)
          </button>

          <div class="btn-row" style="margin-bottom:8px">
            <button id="m-normal" class="btn" onclick="setAcctMode('normal')" title="100% Nativo · 60 FPS · EcoQoS OFF">🎮 Normal</button>
            <button id="m-farm" class="btn" onclick="setAcctMode('farm')" title="3D leve com seu FPS e Resolução">🌾 Farm 3D</button>
            <button id="m-static" class="btn" onclick="setAcctMode('static')" title="0 FPS + EcoQoS sem recarregar">🧊 Estático</button>
            <button id="m-zerod" class="btn" onclick="setAcctMode('zero_d')" title="Sem GPU (0 bytes) + EcoQoS (recria aba)">⚡ 0D Puro</button>
          </div>

          <div class="kv-row">
            <span class="kv-lbl">FPS</span>
            <select id="i-fpsf" class="sel" onchange="setInd({fpsFocus:+this.value})">
              <option value="60">60 FPS</option><option value="30">30 FPS</option><option value="20">20 FPS</option>
              <option value="15">15 FPS</option><option value="10">10 FPS</option><option value="5">5 FPS</option><option value="1">1 FPS</option>
            </select>
          </div>

          <div class="kv-row">
            <span class="kv-lbl">Resolução 3D</span>
            <select id="i-res" class="sel" onchange="setInd({res3d:+this.value})">
              <option value="144">144p</option><option value="240">240p</option><option value="360">360p</option>
              <option value="480">480p</option><option value="720">720p</option><option value="0">Nativo</option>
            </select>
          </div>

          <div class="kv-row">
            <span class="kv-lbl">Zoom da UI</span>
            <select id="i-zoom" class="sel" onchange="setInd({zoomPct:+this.value})">
              <option value="100">100%</option><option value="90">90%</option><option value="80">80%</option>
              <option value="70">70%</option><option value="60">60%</option>
            </select>
          </div>

          <button id="i-mute" class="btn btn-full" style="margin-top:6px" onclick="toggleIndMute()">🔇 Mudo</button>
        </div>

        <!-- OTIMIZAÇÃO DE MEMÓRIA -->
        <div class="card">
          <div class="card-hdr"><span>Memória RAM</span></div>
          <button class="btn primary btn-full" onclick="gcSelected()">🧹 Otimizar RAM (Sem Reload)</button>
          <div class="kv-row" style="margin-top:8px">
            <span class="kv-lbl">Auto-Limpeza</span>
            <select id="g-autotrim" class="sel" onchange="send({cmd:'set_global',autoTrimMin:+this.value})">
              <option value="0">Desligada</option>
              <option value="1">A cada 1 min</option>
              <option value="2">A cada 2 min</option>
              <option value="5">A cada 5 min</option>
              <option value="10">A cada 10 min</option>
              <option value="20">A cada 20 min</option>
              <option value="30">A cada 30 min</option>
            </select>
          </div>
        </div>

        <!-- HISTÓRICO + EDITAR/EXCLUIR -->
        <div class="card">
          <div class="card-hdr"><span>Histórico desta conta</span></div>
          <div id="a-logs" class="log-box">Aguardando eventos...</div>
          <div class="btn-row">
            <button class="btn" onclick="editSelected()">✏️ Editar</button>
            <button class="btn danger" onclick="deleteSelected()">🗑️ Excluir</button>
          </div>
        </div>
        <div id="ver-footer" style="text-align:center;font-size:10px;color:var(--muted);padding:2px 0 6px;opacity:.85;">
          BlockIdle Deck · Rust v2.8.4
        </div>
      </div>
    </aside>
  </div>
</div>

<!-- MODAL ALERTAS (DISCORD + TELEGRAM) -->
<div id="tg-modal-bg" style="position:fixed;inset:0;background:rgba(5,7,12,0.82);display:none;align-items:center;justify-content:center;z-index:1000;">
  <div class="modal-card" style="width:480px;max-height:92vh;overflow-y:auto;">
    <h3>🔔 Alertas & Bot — Discord + Telegram</h3>

    <div style="background:#0b0f17;border:1px solid #1e293b;border-radius:8px;padding:8px 10px;margin:6px 0;">
      <label class="chk-row" style="margin:0 0 6px;"><input id="dc-en" type="checkbox" /> <b>🎮 Ativar Alertas no Discord (Webhook)</b></label>
      <div class="field" style="margin:0 0 6px;">
        <label>Webhook URL (Canal → Configurações → Integrações → Webhooks)</label>
        <div style="display:flex;gap:6px;">
          <input id="dc-url" type="password" placeholder="https://discord.com/api/webhooks/..." style="flex:1;" oninput="if(this.value.includes('/api/webhooks/')) document.getElementById('dc-en').checked=true;" />
          <button class="btn" onclick="testDiscord()" title="Enviar card colorido de teste no Discord">📤 Testar</button>
        </div>
      </div>
      <div class="field" style="margin:0;">
        <label>Marcar Usuário (Ping em Drops, Falhas e Bloqueios — opcional)</label>
        <input id="dc-uid" type="text" placeholder="Seu ID do Discord (ex: 123456789012345678) ou @everyone" />
      </div>
    </div>

    <div style="background:#0b0f17;border:1px solid #1e293b;border-radius:8px;padding:8px 10px;margin:6px 0;">
      <label class="chk-row" style="margin:0 0 6px;"><input id="tg-en" type="checkbox" /> <b>✈️ Ativar Bot do Telegram (Alertas + Comandos)</b></label>
      <div class="field" style="margin-bottom:6px;">
        <label>Bot Token (criado em 30s no @BotFather)</label>
        <input id="tg-tok" type="password" placeholder="123456789:AAF..." />
      </div>
      <div class="field" style="margin:0;">
        <label>Seu Chat ID (somente você poderá consultar suas contas)</label>
        <div style="display:flex;gap:6px;">
          <input id="tg-cid" type="text" placeholder="Ex: 123456789" style="flex:1;" />
          <button class="btn" onclick="detectTgChat()" title="Mande /start no seu bot e clique aqui">🔍 Detectar</button>
          <button class="btn" onclick="testTg()" title="Enviar teste no Telegram">📤 Testar</button>
        </div>
      </div>
      <div style="font-size:10px;color:var(--muted);margin-top:6px;">
        Comandos Telegram: <b>/status</b> · <b>/item</b> &lt;nome&gt; · <b>/skill</b> · <b>/kuudra</b> · <b>/rng</b> · <b>/farm</b> · <b>/ajuda</b>
      </div>
    </div>

    <div style="font-size:11px;color:var(--muted);margin:8px 0 4px;font-weight:700;">Alertas Automáticos (enviados para Discord e/ou Telegram ativos):</div>
    <label class="chk-row" style="margin:4px 0;"><input id="tg-drops" type="checkbox" checked /> 🗡️ Drops de Equipamentos & Itens Raros</label>
    <label class="chk-row" style="margin:4px 0;"><input id="tg-gems" type="checkbox" checked /> 💎 Gemas Impecáveis e Perfeitas</label>
    <label class="chk-row" style="margin:4px 0;"><input id="tg-dg" type="checkbox" checked /> 🔑 Alerta DG Inteligente (Falha, Nota &lt; S+, Bloqueio/Chave/Ouro, Armaduras Kuudra e Drops/Essências Catacumba)</label>
    <label class="chk-row" style="margin:4px 0;"><input id="tg-off" type="checkbox" checked /> ⚠️ Conta Parada / Desconectada (&gt; 3 min)</label>
    <label class="chk-row" style="margin:4px 0 8px;"><input id="tg-maint" type="checkbox" checked /> ⛽ Manutenção (Broca baixa &lt; 1.5K)</label>

    <div id="tg-status" style="font-size:11px;min-height:16px;margin-bottom:8px;color:var(--blue);"></div>
    <div style="display:flex;gap:6px;">
      <div style="flex:1"></div>
      <button class="btn" onclick="closeTgModal()">Cancelar</button>
      <button class="btn primary" onclick="saveTgModal()">Salvar Alertas</button>
    </div>
  </div>
</div>

<!-- MODAL CRIAR/EDITAR CONTA -->
<div id="modal-bg">
  <div class="modal-card">
    <h3 id="m-title">Nova Conta</h3>
    <input type="hidden" id="m-id" />
    <div class="field"><label>Nome da Conta (ex: Scarpas, Jureg)</label><input id="m-name" type="text" placeholder="Minha Conta" /></div>
    <div class="field"><label>URL do Jogo</label><input id="m-url" type="text" value="https://blockidle.io/play" /></div>
    <div class="field"><label>E-mail / Usuário (Cofre opcional)</label><input id="m-user" type="text" placeholder="Opcional" /></div>
    <div class="field"><label>Senha (Cofre opcional — deixe vazio para manter)</label><input id="m-pass" type="password" placeholder="Opcional" /></div>
    <label class="chk-row"><input id="m-cap" type="checkbox" checked /> Capturar métricas no BlockIdle Analyst</label>
    <div class="btn-row">
      <button class="btn" onclick="closeModal()">Cancelar</button>
      <button class="btn primary" onclick="saveModal()">Salvar Conta</button>
    </div>
  </div>
</div>

<script>
let S = null;
function send(obj) {
  try { window.ipc.postMessage(JSON.stringify(obj)); } catch (e) {}
}
function fmtRes(r) { return (!r || r <= 0) ? 'Nativo' : (r + 'p'); }
function initials(n) {
  const p = (n || 'C').trim().split(/\s+/);
  return (p.length >= 2 ? (p[0][0] + p[1][0]) : (n || 'C').slice(0, 2)).toUpperCase();
}
function drawSpark(svgId, arr, color, maxFloor) {
  const el = document.getElementById(svgId);
  if (!el) return;
  if (!arr || arr.length < 2) { el.innerHTML = ''; return; }
  const max = Math.max(maxFloor || 10, ...arr) * 1.1;
  const pts = arr.map((v, i) => {
    const x = (i / (arr.length - 1)) * 100;
    const y = 26 - Math.min(24, (v / max) * 24);
    return x.toFixed(1) + ',' + y.toFixed(1);
  });
  const area = '0,28 ' + pts.join(' ') + ' 100,28';
  el.innerHTML =
    `<polygon points="${area}" fill="${color}" fill-opacity="0.16"/>` +
    `<polyline points="${pts.join(' ')}" fill="none" stroke="${color}" stroke-width="1.6"/>`;
}

function getSelectedAcct() {
  if (!S || !S.accounts || !S.accounts.length) return null;
  return S.accounts.find(a => a.id === S.selectedAcctId) || S.accounts[0];
}

function renderCenterCells() {
  const stage = document.getElementById('center-stage');
  if (!S || S.modalOpen) { stage.innerHTML = ''; return; }
  const mode = S.cfg.layout_mode;
  const openAccts = (S.openOrder || [])
    .map(id => S.accounts.find(a => a.id === id))
    .filter(Boolean);

  if (mode === 'focus' && S.activeTabId === 'dashboard') {
    stage.innerHTML = '';
    return;
  }

  if (!openAccts.length) {
    stage.innerHTML = `<div class="empty-stage"><div>Nenhuma conta ligada no momento (0 MB em abas)</div><button class="btn primary" onclick="send({cmd:'toggle_account_power',id:'${S.accounts[0]?.id || ''}'})">Ligar ${S.accounts[0]?.name || 'Conta'}</button></div>`;
    return;
  }

  const gap = 6;
  const rect = stage.getBoundingClientRect();
  const W = rect.width;
  const H = rect.height;

  const makeCellHtml = (a, x, y, w, h) => {
    const isAct = a.id === S.activeTabId;
    const resTxt = a.normalPlay ? 'NORMAL' : (a.zeroDPure ? '0D Puro' : (a.effStatic ? '0D Estát' : fmtRes(a.effRes3d)));
    const muteTxt = a.effMuted ? 'Mudo' : 'Som';
    const gCls = a.useIndividual ? 'mini-btn ind' : 'mini-btn';
    const gLbl = a.useIndividual ? 'Ind' : 'G';
    const nCls = a.normalPlay ? 'mini-btn ind' : 'mini-btn';
    return `
      <div class="cell-frame ${isAct ? 'active-cell' : ''}" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px;">
        <div class="cell-hdr" onclick="send({cmd:'select_account',id:'${a.id}'})">
          <div class="cell-title">
            <span style="color:var(--green)">●</span>
            <span>${a.name}</span>
            <span class="sub">· ${Math.round(a.ramMb)} MB · ${a.cpuPct.toFixed(1)}% · ${a.effFps} FPS · ${resTxt} · ${a.effZoomPct}% · ${muteTxt}</span>
          </div>
          <div class="cell-acts" onclick="event.stopPropagation()">
            <button class="${nCls}" onclick="send({cmd:'toggle_normal_play',id:'${a.id}'})" title="${a.normalPlay ? 'Voltar pro modo econômico de farm' : 'Jogar Normal (Nativo · 60 FPS)'}">${a.normalPlay ? '🧊 Farm' : '🎮 Normal'}</button>
            <button class="${gCls}" onclick="send({cmd:'set_individual',id:'${a.id}',useIndividual:${!a.useIndividual},copyGlobal:true})" title="Alternar Global vs Individual">${gLbl}</button>
            <button class="mini-btn" onclick="send({cmd:'set_individual',id:'${a.id}',muted:${!a.effMuted}})" title="Mutar/Desmutar esta conta">${a.effMuted ? '🔇' : '🔊'}</button>
            ${(a.username || a.hasPass) ? `<button class="mini-btn" onclick="send({cmd:'fill_login',id:'${a.id}'})" title="Preencher login salvo">🔑</button>` : ''}
            <button class="mini-btn" onclick="send({cmd:'gc_one',id:'${a.id}'})" title="Otimizar RAM desta conta sem reload">GC</button>
            <button class="mini-btn" onclick="send({cmd:'focus_account',id:'${a.id}'})" title="Expandir em Foco">Foco</button>
          </div>
        </div>
      </div>`;
  };

  let html = '';
  if (mode === 'split') {
    const cur = openAccts.find(a => a.id === S.activeTabId) || openAccts[0];
    const lw = Math.round(W * 0.56);
    html += makeCellHtml(cur, gap, gap, lw - gap * 2, H - gap * 2);
  } else if (mode === 'grid') {
    const list = openAccts.slice(0, 6);
    const cnt = list.length;
    const cols = cnt <= 1 ? 1 : (cnt <= 4 ? 2 : 3);
    const rows = Math.max(1, Math.ceil(cnt / cols));
    const cw = Math.floor(W / cols);
    const ch = Math.floor(H / rows);
    list.forEach((a, idx) => {
      const c = idx % cols;
      const r = Math.floor(idx / cols);
      html += makeCellHtml(a, c * cw + gap, r * ch + gap, cw - gap * 2, ch - gap * 2);
    });
  } else {
    const cur = openAccts.find(a => a.id === S.activeTabId) || openAccts[0];
    html += makeCellHtml(cur, gap, gap, W - gap * 2, H - gap * 2);
  }
  stage.innerHTML = html;
}

window.__onDeckState = function(st) {
  S = st;
  const c = st.cfg;
  const t = st.telem;

  // Topbar states
  document.getElementById('b-grid').classList.toggle('active', c.layout_mode === 'grid' && st.activeTabId !== 'dashboard');
  document.getElementById('b-focus').classList.toggle('active', c.layout_mode === 'focus' && st.activeTabId !== 'dashboard');
  document.getElementById('b-split').classList.toggle('active', c.layout_mode === 'split');
  document.getElementById('b-dash').classList.toggle('active', st.activeTabId === 'dashboard' || c.layout_mode === 'split');

  document.getElementById('g-res').value = String(c.res_3d);
  document.getElementById('g-fpsf').value = String(c.fps_focus);
  document.getElementById('g-zoom').value = String(c.zoom_pct);
  document.getElementById('g-autotrim').value = String(c.auto_trim_min);
  const gMode = document.getElementById('g-mode');
  if (gMode) gMode.value = c.normal_play ? 'normal' : (c.static_mode ? 'static' : 'farm');
  const bTg = document.getElementById('b-tg');
  if (bTg && st.tg) {
    const anyOn = !!(st.tg.enabled || st.tg.discord_enabled);
    bTg.classList.toggle('good', anyOn);
    if (st.tg.discord_enabled && st.tg.enabled) bTg.textContent = '🔔 DC+TG ON';
    else if (st.tg.discord_enabled) bTg.textContent = '🎮 Discord ON';
    else if (st.tg.enabled) bTg.textContent = '✈️ Telegram ON';
    else bTg.textContent = '🔔 Alertas';
  }

  const gMute = document.getElementById('g-mute');
  gMute.textContent = c.muted ? '🔇 Mudo' : '🔊 Som';
  gMute.classList.toggle('active', !c.muted);

  document.getElementById('left-rail').classList.toggle('hidden', !c.left_open);
  document.getElementById('right-rail').classList.toggle('hidden', !c.right_open);
  document.getElementById('b-left').classList.toggle('active', c.left_open);
  document.getElementById('b-right').classList.toggle('active', c.right_open);

  // Left sidebar accounts
  const openCnt = st.accounts.filter(a => a.isOpen).length;
  document.getElementById('left-sub').textContent = `${openCnt} de ${st.accounts.length} ligadas · ${Math.round(t.tabsTotalMb)} MB`;
  const listEl = document.getElementById('acct-list');
  listEl.innerHTML = st.accounts.map(a => {
    const sel = a.id === st.selectedAcctId;
    const meta = a.isOpen
      ? `${Math.round(a.ramMb)} MB · ${a.cpuPct.toFixed(1)}% · ${a.effFps} FPS · ${a.effMuted ? 'Mudo' : 'Som'}`
      : 'Desligada (0 MB)';
    return `
      <div class="acct-card ${sel ? 'selected' : ''}" onclick="send({cmd:'select_account',id:'${a.id}'})">
        <div class="avatar">${initials(a.name)}<span class="dot ${a.isOpen ? 'on' : ''}"></span></div>
        <div class="acct-info">
          <div class="acct-name">${a.name} ${a.useIndividual ? '<span style="color:#c084fc;font-size:9.5px">[Ind]</span>' : ''}</div>
          <div class="acct-meta">${meta}</div>
        </div>
        <button class="pwr-btn ${a.isOpen ? 'on' : ''}" onclick="event.stopPropagation();send({cmd:'toggle_account_power',id:'${a.id}'})" title="${a.isOpen ? 'Desligar aba (0 MB)' : 'Ligar aba'}">⏻</button>
      </div>`;
  }).join('');

  // Right sidebar telemetry
  document.getElementById('t-tot').textContent = `${Math.round(t.totalMb)} MB · ${t.totalCpu.toFixed(1)}%`;
  document.getElementById('t-break').innerHTML =
    `Rust: <b>${Math.round(t.rustMb)} MB</b> · WebView2 (GPU+Rede): <b>${Math.round(t.wv2CoreMb)} MB</b><br/>` +
    `Abas (${openCnt}): <b>${Math.round(t.tabsTotalMb)} MB</b> · ${t.procCount} processos`;
  document.getElementById('sp-ram-v').textContent = `${Math.round(t.totalMb)} MB`;
  document.getElementById('sp-cpu-v').textContent = `${t.totalCpu.toFixed(1)}%`;
  drawSpark('sp-ram', t.totalRamHist, '#38bdf8', 200);
  drawSpark('sp-cpu', t.totalCpuHist, '#f59e0b', 10);

  // Selected account details
  const acc = getSelectedAcct();
  if (acc) {
    document.getElementById('r-name').textContent = acc.name;
    document.getElementById('r-uptime').textContent = `Sessão ativa há ${Math.floor(st.uptimeSec / 60)} min · ${st.packetCount} pacotes`;
    document.getElementById('r-badge').textContent = acc.useIndividual ? 'IND' : 'GLOBAL';
    const stEl = document.getElementById('a-status');
    stEl.textContent = acc.isOpen ? 'Ligada' : 'Desligada (0 MB)';
    stEl.style.color = acc.isOpen ? 'var(--green)' : 'var(--muted)';

    document.getElementById('sa-ram-v').textContent = `${Math.round(acc.ramMb)} MB`;
    document.getElementById('sa-cpu-v').textContent = `${acc.cpuPct.toFixed(1)}%`;
    drawSpark('sa-ram', acc.ramHist, '#38bdf8', 150);
    drawSpark('sa-cpu', acc.cpuHist, '#22c55e', 8);

    document.getElementById('a-pwr').textContent = acc.isOpen ? '⏻ Desligar' : '⏻ Ligar';
    document.getElementById('a-fill').disabled = !(acc.username || acc.hasPass);

    const indBtn = document.getElementById('ind-toggle');
    indBtn.textContent = acc.useIndividual ? 'Individual: ON (Personalizado)' : 'Individual: OFF (seguindo Global)';
    indBtn.classList.toggle('active', acc.useIndividual);

    document.getElementById('i-fpsf').value = String(acc.useIndividual ? acc.indFpsFocus : c.fps_focus);
    document.getElementById('i-res').value = String(acc.useIndividual ? acc.indRes3d : c.res_3d);
    document.getElementById('i-zoom').value = String(acc.useIndividual ? acc.indZoomPct : c.zoom_pct);

    const curMode = acc.useIndividual
      ? (acc.normalPlay ? 'normal' : (acc.zeroDPure ? 'zero_d' : (acc.indStatic ? 'static' : 'farm')))
      : (c.normal_play ? 'normal' : (c.static_mode ? 'static' : 'farm'));
    document.getElementById('m-normal').classList.toggle('active', curMode === 'normal');
    document.getElementById('m-farm').classList.toggle('active', curMode === 'farm');
    document.getElementById('m-static').classList.toggle('active', curMode === 'static');
    document.getElementById('m-zerod').classList.toggle('active', curMode === 'zero_d');

    const iMute = document.getElementById('i-mute');
    const muVal = acc.useIndividual ? acc.indMuted : c.muted;
    iMute.textContent = muVal ? '🔇 Mudo' : '🔊 Som';
    iMute.classList.toggle('active', !muVal);

    document.getElementById('a-logs').innerHTML = (acc.logs && acc.logs.length)
      ? acc.logs.slice().reverse().map(l => `<div>• ${l}</div>`).join('')
      : '<div>• Sem eventos ainda</div>';
  }

  renderCenterCells();
};

function setAcctMode(mode) { const a = getSelectedAcct(); if (a) send({cmd:'set_account_mode', id: a.id, mode}); }
function toggleGlobalMute() { if (S) send({cmd:'set_global', muted: !S.cfg.muted}); }
function setInd(patch) { const a = getSelectedAcct(); if (a) send(Object.assign({cmd:'set_individual', id: a.id}, patch)); }
function toggleIndividualMode() { const a = getSelectedAcct(); if (a) send({cmd:'set_individual', id: a.id, useIndividual: !a.useIndividual, copyGlobal: true}); }
function toggleIndStatic() { const a = getSelectedAcct(); if (a) send({cmd:'set_individual', id: a.id, staticMode: !(a.useIndividual ? a.indStatic : S.cfg.static_mode)}); }
function toggleIndMute() { const a = getSelectedAcct(); if (a) send({cmd:'set_individual', id: a.id, muted: !(a.useIndividual ? a.indMuted : S.cfg.muted)}); }
function toggleNormalPlay() { const a = getSelectedAcct(); if (a) send({cmd:'toggle_normal_play', id: a.id}); }
function toggleZeroDPure() { const a = getSelectedAcct(); if (a) send({cmd:'toggle_zero_d_pure', id: a.id}); }
function fillSelectedLogin() { const a = getSelectedAcct(); if (a) send({cmd:'fill_login', id: a.id}); }
function focusSelected() { const a = getSelectedAcct(); if (a) send({cmd:'focus_account', id: a.id}); }
function reloadSelected() { const a = getSelectedAcct(); if (a) send({cmd:'reload_tab', id: a.id}); }
function toggleSelectedPower() { const a = getSelectedAcct(); if (a) send({cmd:'toggle_account_power', id: a.id}); }
function gcSelected() { const a = getSelectedAcct(); if (a) send({cmd:'gc_one', id: a.id}); }
function recreateSelected() { const a = getSelectedAcct(); if (a) send({cmd:'recreate_tab', id: a.id}); }
function editSelected() { const a = getSelectedAcct(); if (a) openModal(a); }
function deleteSelected() { const a = getSelectedAcct(); if (a) send({cmd:'delete_account', id: a.id}); }

function openModal(acc) {
  document.getElementById('m-title').textContent = acc ? 'Editar Conta' : 'Nova Conta';
  document.getElementById('m-id').value = acc ? acc.id : '';
  document.getElementById('m-name').value = acc ? acc.name : '';
  document.getElementById('m-url').value = acc ? acc.url : 'https://blockidle.io/play';
  document.getElementById('m-user').value = acc ? (acc.username || '') : '';
  document.getElementById('m-pass').value = '';
  document.getElementById('m-cap').checked = acc ? !!acc.captureAnalyst : true;
  document.getElementById('modal-bg').classList.add('open');
  send({cmd:'set_modal', open: true});
}
function closeModal() {
  document.getElementById('modal-bg').classList.remove('open');
  send({cmd:'set_modal', open: false});
}
function saveModal() {
  send({
    cmd: 'save_account',
    id: document.getElementById('m-id').value,
    name: document.getElementById('m-name').value || 'Conta',
    url: document.getElementById('m-url').value || 'https://blockidle.io/play',
    username: document.getElementById('m-user').value,
    password: document.getElementById('m-pass').value,
    captureAnalyst: document.getElementById('m-cap').checked
  });
  document.getElementById('modal-bg').classList.remove('open');
}

function openTgModal() {
  const tg = (S && S.tg) ? S.tg : {};
  document.getElementById('dc-en').checked = !!tg.discord_enabled;
  document.getElementById('dc-url').value = tg.discord_webhook_url || '';
  document.getElementById('dc-uid').value = tg.discord_mention_id || '';
  document.getElementById('tg-en').checked = !!tg.enabled;
  document.getElementById('tg-tok').value = tg.bot_token || '';
  document.getElementById('tg-cid').value = tg.chat_id || '';
  document.getElementById('tg-drops').checked = tg.alert_drops !== false;
  document.getElementById('tg-gems').checked = tg.alert_gems !== false;
  document.getElementById('tg-dg').checked = tg.alert_dg !== false;
  document.getElementById('tg-off').checked = tg.alert_offline !== false;
  document.getElementById('tg-maint').checked = tg.alert_maint !== false;
  document.getElementById('tg-status').textContent = '';
  document.getElementById('tg-modal-bg').style.display = 'flex';
  send({cmd:'set_modal', open: true});
}
function closeTgModal() {
  document.getElementById('tg-modal-bg').style.display = 'none';
  send({cmd:'set_modal', open: false});
}
function detectTgChat() {
  document.getElementById('tg-status').textContent = 'Buscando seu Chat ID...';
  send({cmd:'detect_tg_chat', botToken: document.getElementById('tg-tok').value});
}
function testTg() {
  document.getElementById('tg-status').textContent = 'Enviando mensagem de teste no Telegram...';
  send({cmd:'test_tg', botToken: document.getElementById('tg-tok').value, chatId: document.getElementById('tg-cid').value});
}
function testDiscord() {
  document.getElementById('tg-status').textContent = 'Enviando card de teste no Discord...';
  send({
    cmd: 'test_discord',
    webhookUrl: document.getElementById('dc-url').value,
    mentionId: document.getElementById('dc-uid').value
  });
}
function saveTgModal() {
  send({
    cmd: 'save_telegram',
    enabled: document.getElementById('tg-en').checked,
    botToken: document.getElementById('tg-tok').value,
    chatId: document.getElementById('tg-cid').value,
    discordEnabled: document.getElementById('dc-en').checked,
    discordWebhookUrl: document.getElementById('dc-url').value,
    discordMentionId: document.getElementById('dc-uid').value,
    alertDrops: document.getElementById('tg-drops').checked,
    alertGems: document.getElementById('tg-gems').checked,
    alertDg: document.getElementById('tg-dg').checked,
    alertOffline: document.getElementById('tg-off').checked,
    alertMaint: document.getElementById('tg-maint').checked
  });
  document.getElementById('tg-modal-bg').style.display = 'none';
}
window.__onTgStatus = function(res) {
  const el = document.getElementById('tg-status');
  if (el) {
    el.style.color = res.ok ? '#86efac' : '#fca5a5';
    el.textContent = res.msg || '';
  }
  if (res.chatId) {
    document.getElementById('tg-cid').value = res.chatId;
  }
};

window.addEventListener('resize', () => renderCenterCells());
send({cmd:'get_state'});
</script>
</body>
</html>
"##;
