# BlockIdle Deck (Rust Edition)

Navegador multi-contas ultra-otimizado + painel de telemetria passiva (**BlockIdle Analyst**) e bot integrado do **Telegram**, construído em **Rust + Win32 + WebView2** para [blockidle.io](https://blockidle.io/play).

> **100% Passivo & Fair-Play:** Não contém macros, auto-clickers ou automação de jogabilidade. Apenas otimiza o motor gráfico/memória e coleta estatísticas passivas (somente leitura) dos pacotes recebidos.

---

## Principais Recursos

* **Binário Único Ultra-Leve (~`2,2 MB`):** Todo o app (janela Win32, servidor HTTP Analyst, banco **SQLite em C** embutido e bot do Telegram via `WinHTTP` nativo) compilado em um único `.exe` com LTO, consumindo ~`6 MB` no processo Rust.
* **Ambiente WebView2 Único (`SetProfileName`):** Todas as contas compartilham **1 único `Gerenciador WebView2` e 1 única GPU** mantendo logins/cookies 100% isolados por perfil — economizando ~100–150 MB por conta extra.
* **4 Modos de Desempenho (Global e Individual):**
  1. `🎮 Normal` — 100% nativo (`60 FPS · Resolução Nativa · Zoom 100%`).
  2. `🌾 Farm 3D` — Controle independente de **FPS (`1–60`)**, **Resolução 3D (`144p` a `Nativo` sem embaçar menus HTML)** e **Zoom**, com corte de MSAA 4x e Mipmaps (`-33%` de VRAM).
  3. `🧊 Estático` — Oculta o 3D com 1 tick leve de limpeza a cada 1,5s + `UI Lite` + `EcoQoS` (Windows 11) sem recarregar a página.
  4. `⚡ 0D Puro` — Proxy WebGL No-Op (0 bytes na GPU) para contas 100% AFK.
* **Memória Controlada:** Heap V8 enxuto (`128 MB`), `MemoryUsageTargetLevel::Low` e **Auto-Limpeza Sem Reload** (`GC V8 + EmptyWorkingSet`).
* **Telemetria em Tempo Real:** Medição nativa via Win32 (`GetProcessMemoryInfo` + `GetProcessTimes`) com gráficos *sparkline* de RAM e CPU por conta.
* **BlockIdle Analyst Embutido:** Dashboard local sob demanda (`0 MB` quando fechado) com Farm ao Vivo, Catacumbas & Kuudra, Combate, **🎲 RNG Meter** e Estoque Consolidado.
* **Bot do Telegram Integrado (`WinHTTP` TLS 1.3 nativo):**
  * Alertas em tempo real: Equipamentos/Drops raros (com suporte ao Guarda-Roupa), Gemas Impecáveis/Perfeitas, **Alerta DG** (Kuudra Andares 1–5 / Catacumbas), Conta Desconectada (`> 3 min`) e Manutenção.
  * Comandos no chat: `/status`, `/item <nome>`, `/skill`, `/kuudra`, `/rng`, `/farm`, `/ajuda`.

---

## Compilação (Windows x64)

Requer Rust (`stable-x86_64-pc-windows-msvc`) e MSVC Build Tools:

```powershell
cargo build --release
```

O binário final é gerado em `target/release/blockidle-deck-rust.exe`.
