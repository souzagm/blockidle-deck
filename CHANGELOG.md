# Changelog

Todas as mudanças notáveis do **BlockIdle Deck (Rust Edition)** são documentadas aqui.

## [v2.9.2] - 2026-12-18
### Corrigido
- **Alerta de Broca sem combustível / Fallback para Picareta (`server.rs`):**
  - Detecta quando o jogo desequipa a broca por falta de combustível (`broca == null` e ferramenta cai para picareta comum enquanto a conta possui uma broca e está na `mina`), disparando alerta imediato **`🚨 Broca sem combustível — Usando picareta comum!`** com ping no Discord.
  - Alerta de tanque baixo alterado para `f <= 1500.0` (incluindo `0`) e com ping no Discord (`⚠️⛽`).

## [v2.9.1] - 2026-12-11
### Corrigido
- **Alerta de Combustível da Broca (`server.rs`):** agora só dispara quando o tanque estiver abaixo de `1.500` **e não houver nenhum combustível de reposição** (`oil_barrel`, `biofuel` ou `volta`) no inventário para reabastecimento automático.

## [v2.9.0] - 2026-12-10
### Adicionado
- **Tempo Restante do Combustível da Broca no Dashboard:** cálculo real da taxa de consumo (`/min`) nas últimas 24h em `mina`, exibindo duração estimada (`~1h 32m`, etc.) do tanque atual + Barris de Óleo / Biocombustível na mochila.
### Corrigido
- **Alerta de Broca Baixa (`server.rs`):** corrigido para ler `estado.broca.comb` corretamente.
- **Limpeza dos Setores de Farm (`resolve_owner`):** removidos vazamentos de minions/itens fora do lugar em **Campos de Magma / Crystal Hollows** (`Creme de Magma`, `Linha`, `Carne Podre`, `Olho de Aranha`, `Pedregulho`), **Catacumbas**, **Ruínas**, **Masmorra**, **Minas** e **Floresta** (redirecionados para `Ilha (Passivo)`).

## [v2.8.6] - 2026-12-09
### Melhorado
- **Fluidez no Modo Normal (redução de engasgos / stutters):**
  - Reativado o cache de shaders da GPU em disco (removida `--disable-gpu-shader-disk-cache`) e ativado `powerPreference: 'high-performance'` no WebGL quando em Modo Normal.
  - **Batching de captura de pacotes (500 ms) + thread worker única fixa no Rust:** substitui o envio 1-por-1 (que abria 1 IPC + 1 thread + 1 socket TCP por golpe em combate), cortando >90% do overhead durante Kuudra/Catacumbas.
  - **Proteção do Modo Normal contra Auto-Limpeza:** abas em Modo Normal usam `MemoryUsageLevel::Normal` e são poupadas do GC agressivo / `EmptyWorkingSet` periódico (mantendo economia máxima nas abas em Farm 3D, Estático e 0D Puro).

## [v2.8.5] - 2026-12-08
### Corrigido
- **Filtro de drops das Catacumbas:** removida `Essência de Morto-Vivo` (`essence_undead`), chaves (`chave_*`) e ouro dos alertas (pois caem sempre/comumente), disparando alerta para **todo o restante** que dropar no baú (outras essências raras, armas, armaduras, livros, núcleos, etc.).

## [v2.8.4] - 2026-12-07
### Corrigido
- Eliminado alerta duplicado ao dropar equipamentos/itens raros em Kuudra ou Catacumbas: quando `🎁 Drop na DG` (`cataPremio`) já avisa o item, o detector de inventário (`🗡️ EQUIPAMENTO / DROP RARO!`) silencia a repetição nos próximos 2 minutos para a mesma conta/item (mantendo avisos normais para drops fora de DG).

## [v2.8.3] - 2026-12-05
### Adicionado
- **Gerenciamento Automático de Espaço no SQLite (`server.rs`):**
  - Retenção automática de **7 dias** para `farm_events` e `combat_hits`, **48 horas** para `state_snapshots` (sempre preservando o snapshot mais recente de cada conta) e limpeza da tabela obsoleta `raw_packets`.
  - **`dungeon_runs`, `players`, `bazar_prices` e `item_names` permanecem preservados para sempre.**
  - Throttle inteligente de `state_snapshots` (atualiza a linha atual em tempo real no lugar e insere novo registro histórico apenas a cada **60 segundos** por conta).
  - Compactação automática (`VACUUM` + `wal_checkpoint(TRUNCATE)`) na inicialização caso o banco ultrapasse `80 MB`, além de faxina periódica a cada **6 horas** em runtime (reduzindo bancos antigos de ~`2,8 GB` para `< 30 MB`).

## [v2.8.2] - 2026-12-05
### Adicionado
- **Menção (`@ping`) no Discord para alertas importantes:** novo campo opcional no modal **🔔 Alertas** para informar seu ID de usuário do Discord (ou `@everyone`), marcando você automaticamente com notificação sonora em **Drops de Equipamentos/DG**, **Gemas Raras**, **Falhas de Run**, **Nota < S+**, **Bloqueios (sem chave/ouro)**, **Crash** e **Conta Offline**.

## [v2.8.1] - 2026-12-03
### Corrigido
- Blindado o detector de erros de run contra mensagens de chat do jogo/grupo (eliminando falsos positivos de texto de jogadores).
- Cooldown anti-spam para o **mesmo erro repetido** ajustado de 1 min para **10 minutos** (com reset automático ao iniciar nova run; outros avisos diferentes continuam chegando imediatamente).
### Melhorado
- No modal **🔔 Alertas**, colar uma URL válida de Webhook do Discord agora marca automaticamente a caixinha **Ativar Alertas no Discord**.

## [v2.8.0] - 2026-12-03
### Adicionado
- **Suporte Híbrido Discord Webhook + Telegram:** envio nativo via `WinHTTP` (0 KB extra de RAM) de **cards/embeds coloridos** para canais do Discord, podendo usar só Discord, só Telegram (com comandos `/status`, `/item`, `/rng`, etc.) ou ambos ao mesmo tempo.
- **Detector de Bloqueios/Erros de Run:** captura passiva de erros HTTP/SSE (alguém sem chave, sem dinheiro/ouro, party cancelada ou erro que impede continuar a run) com anti-spam de 60 segundos.
### Melhorado
- **Alertas de DG (Kuudra & Catacumbas) sem spam:** runs concluídas com nota `S+` e sem drop relevante ficam silenciosas; o bot só alerta quando houver **Falha (`ok: false`)**, **Nota fora de `S+`**, **Bloqueio de continuação**, **Armaduras/Equipamentos no Kuudra** ou **Armas, Armaduras, Itens Raros e Essências nas Catacumbas**.

## [v2.7.1] - 2026-12-01
### Corrigido
- Corrigido bug onde clicar nos botões internos da aba Craft (`Favorito`, `+`, `-`, `1`, `5`, `10`, `64`, `Máx`, categorias) saía da aba Craft (isolados em classe `craft-btn` e listener restrito a `nav.tabs .tab[data-tab]`).
### Melhorado
- Unificado busca e seleção de receitas em **1 único campo Combobox** com lista suspensa filtrada instantaneamente ao digitar.

## [v2.7.0] - 2026-12-01
### Adicionado
- Nova aba **⚒️ Craft & Cascata** no Dashboard Local com catálogo completo de **971 receitas oficiais** (`GET /api/recipes` + `GET /api/craft/context`).
- Árvore recursiva até o item base com reserva compartilhada de estoque (`Precisa / Tem / Falta / ✅ Pronto`), botão **`Máx`** por busca binária, filtros de categoria, favoritos e seleção de fontes de estoque (Mochila, Ilha/Baús, Saco/Bolsas, Fazenda, Ender Chest, Minions).
- Cálculo de **Tempo Total de Forja em cascata** (1 slot e slots paralelos), **ETA real de Farm** cruzado com o SQLite e **Custo Estimado no Bazar** para os itens faltantes.

## [v2.6.0] - 2026-12-01
### Corrigido
- Corrigido crash *Out of Memory* em contas grandes/Kuudra subindo o teto V8 de `128 MB` para `512 MB` (mantendo `--optimize-for-size` e Auto-Limpeza).
### Adicionado
- Hook direto em `window.__renderizador` (Three.js): vence o hardcode `GRAF_LEVE` na Grade e pula `r.render()` no Modo Estático mantendo a última imagem congelada (atualizando ao clicar/digitar) sem vazar RAM.
- GC profundo via CDP (`HeapProfiler.collectGarbage`) limpando V8 + Blink DOM sem recarregar a página.
- Detecção automática de crash/OOM (`ProcessFailed`) com alerta imediato no Telegram e recuperação automática da aba.
- Corte de MSAA oculto em `renderbufferStorageMultisample`, suspensão de `AudioContext` quando mudo, bloqueio seletivo de `blur` e watchdog de `rAF` (280ms) na Bandeja.

## [v2.5.0] - 2026-12-01
### Adicionado
- Painel visual **🎲 RNG Meter** na aba *Meu Estado & Estoque* do Dashboard (Kuudra A1–A5, Catacumbas e Slayers com filtro rápido e barras de progresso).
- Comando `/rng` no Bot do Telegram.
### Melhorado
- Estoque Consolidado agora agrupa todos os baús (`bau:x,y,z`) em **`Ilha`** (e `bolsa*` em `Mochila`, `guarda*` em `Guarda-Roupa`, `fazenda:*` em `Fazenda`).

## [v2.4.3] - 2026-12-01
### Corrigido
- Corrigido vazamento de RAM no Modo Estático / 0D Puro causado pelo acúmulo de callbacks em `0 FPS` absoluto; implementado tick leve de limpeza a cada 1,5s com canvas oculto (~`4×2 px`).
### Adicionado
- Opções de Auto-Limpeza a cada `1 min` e `2 min`.

## [v2.4.2] - 2026-12-01
### Corrigido
- Exibição real dos andares do Kuudra (`1–5` com nome do tier: Básico, Quente, Ardente, Feroz, Infernal) e formatação de ouro (`1.92M`) no Alerta DG e `/kuudra`.

## [v2.4.1] - 2026-12-01
### Melhorado
- Interface lateral simplificada: unificação dos modos em um único seletor limpo (`🎮 Normal`, `🌾 Farm 3D`, `🧊 Estático`, `⚡ 0D Puro`).

## [v2.4.0] - 2026-12-01
### Adicionado
- Corte de Mipmaps WebGL (`-33%` de VRAM em texturas), `UI Lite` CSS, `EcoQoS` nativo do Windows 11, flags anti-ruído do WebView2 e modo experimental `0D Puro (Sem GPU)`.

## [v2.3.0 – v2.3.3] - 2026-12-01
### Adicionado
- Bot do Telegram 100% nativo em Rust via `WinHTTP` (alertas de equipamentos, gemas Impecáveis/Perfeitas, Alerta DG unificado, conta desconectada e comandos `/status`, `/item`, `/skill`, `/kuudra`, `/farm`).
- Simplificação para 1 único seletor de FPS (Global e Individual).
- Menu da bandeja enxuto (`Otimizar RAM Agora` e `Sair`) + duplo clique no ícone do Enderman para reabrir o app.
### Corrigido
- Filtro de equipamentos por palavra inteira (eliminando falsos alertas de `string`/Linha) e inclusão de slots de `armadura`/Guarda-Roupa na contagem total.

## [v2.0.0 – v2.2.0] - 2026-11-30
### Adicionado
- Reescrita completa para arquitetura de **Ambiente WebView2 Único** (`wry-patched` com `SetProfileName`), fundindo serviços de Rede e Áudio in-process.
- Cockpit 3 colunas com controles independentes de FPS, Resolução 3D (`144p` a `Nativo`), Zoom, Som nativo (`SetIsMuted`), telemetria RAM/CPU com *sparklines* e Dashboard Zero-RAM sob demanda.
