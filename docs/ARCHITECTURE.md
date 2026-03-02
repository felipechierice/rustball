# 🏗️ Vector Flow - System Architecture & Codebase Map

Este documento descreve a estrutura de diretórios, as responsabilidades dos módulos e o fluxo de execução (Pipeline) do **Vector Flow**.
Diferente de um jogo monolítico, o Vector Flow é arquitetado como uma **Engine de Jogo Multiplayer P2P Genérica**.

## 1. Visão Geral Arquitetural

O sistema adota um padrão de arquitetura em três camadas estritas:

1.  **Core Engine (Rust/WASM):** O "Kernel" do sistema. Gerencia o Fixed Timestep (60Hz), o Rollback Netcode (GGRS), a Física Determinística e o gerenciamento de Entidades Genéricas. É agnóstico às regras do jogo.
2.  **Scripting Layer (Lua Embedded):** O "Cérebro" do Gameplay. Uma VM Lua leve (via `mlua` ou similar) roda dentro do Rust. Ela define as regras do jogo (ex: "Se colidir com X, marque gol" ou "Se colidir com Y, cause dano"). O estado da VM Lua é salvo e restaurado durante o Rollback.
3.  **Presentation Layer (JavaScript/Canvas):** O "Terminal". Apenas renderiza formas geométricas baseadas no estado atual e captura inputs brutos.

### 1.1 Background Game Loop (Web Worker)

Para garantir que o jogo continue funcionando mesmo quando a aba do navegador está inativa, o sistema utiliza um **Web Worker** dedicado (`tick-worker.js`):

```
┌─────────────────────────────────────────────────────────┐
│  Web Worker (tick-worker.js) - 60Hz constante           │
│  └── setInterval não é throttled em Workers             │
│      └── Envia mensagens 'tick' para thread principal   │
└─────────────────────────────────────────────────────────┘
           │
           ▼ (postMessage)
┌─────────────────────────────────────────────────────────┐
│  Thread Principal (game.js)                             │
│  ├── Aba VISÍVEL:                                       │
│  │   └── requestAnimationFrame processa tudo            │
│  │       (ticks + renderização + interpolação)          │
│  │                                                      │
│  └── Aba em BACKGROUND:                                 │
│      └── Worker ticks processam:                        │
│          ├── poll_network() - mantém WebRTC vivo        │
│          └── update() - mantém física sincronizada      │
└─────────────────────────────────────────────────────────┘
```

**Por que Web Worker?**
- `requestAnimationFrame` é **pausado** pelo navegador em abas inativas
- `setInterval` na thread principal é **throttled** para ~1Hz em background
- `setInterval` dentro de um **Web Worker não é throttled** - roda a 60Hz constante

Isso resolve o problema de conexões WebRTC morrendo quando o usuário troca de aba.



---

## 2. Estrutura de Diretórios

O projeto segue um monorepo organizado para separar a infraestrutura da lógica de script.

```text
vector_flow/
├── Cargo.toml           # Dependências (ggrs, matchbox, mlua, serde)
├── src/                 # Código-fonte Rust (Engine)
│   ├── lib.rs           # Exports e Entry Point
│   ├── wasm_api.rs      # Ponte FFI e Controle de Tempo
│   ├── network.rs       # Gerenciamento de Sessão GGRS e WebRTC
│   ├── game_state.rs    # Gerenciador de Entidades e Snapshotting da VM Lua
│   ├── physics.rs       # Motor de Colisão (Broadphase/Narrowphase) e Filtros
│   ├── entity.rs        # Definição de Generic RigidBody (Pos, Vel, Mass, Shape)
│   ├── scripting.rs     # Integração com Lua e definição de Hooks
│   ├── stadium.rs       # Parser de Mapas (JSON) e Baking Geométrico
│   └── math.rs          # Vetores e Matemática Determinística
├── web/                 # Frontend e Assets
│   ├── game.js          # Renderer Genérico, Input Capture e Game Loop
│   ├── tick-worker.js   # Web Worker para game loop em background (60Hz)
│   ├── maps/            # JSONs de definição de cenários
│   └── scripts/         # Scripts Lua (.lua) dos modos de jogo (ex: soccer.lua, shooter.lua)
└── pkg/                 # Binário WASM compilado

```

---

## 3. Responsabilidades dos Módulos (Rust Core)

* **`wasm_api.rs`:** O Maestro. Mantém o loop de tempo. Recebe inputs do JS, roda os ticks da engine e retorna um `RenderState` genérico (lista de formas para desenhar).
* **`entity.rs`:** Define a estrutura `Entity`. No Vector Flow, não existem mais "Players" ou "Balls" hardcoded. Existem Entidades com propriedades físicas (massa, restituição, colisão) e dados customizados (`user_data`) manipuláveis pelo script Lua.
* **`physics.rs`:** Resolve a realidade física. Aplica forças, resolve penetrações e calcula reflexões. Quando uma colisão ocorre, ele **não** aplica regras de jogo (gol/dano), apenas notifica o sistema de eventos.
* **`scripting.rs`:** A ponte para o Lua. Responsável por carregar o script do modo de jogo e expor uma API segura (API Sandbox) para que o Lua possa ler/escrever posições e criar entidades, sem quebrar o determinismo.

### 3.1 Responsabilidades dos Módulos (JavaScript Frontend)

* **`game.js`:** O Renderizador e Controlador. Captura inputs do teclado, gerencia o game loop dual (foreground/background), e renderiza o estado do jogo no Canvas.
* **`tick-worker.js`:** O Timer de Background. Um Web Worker dedicado que envia ticks de 60Hz para a thread principal, garantindo que física e rede continuem rodando mesmo com a aba inativa.

---

## 4. O Pipeline de Execução (The Hook System)

Para suportar qualquer jogo (futebol, corrida, tiro), o loop lógico (`advance_frame`) foi alterado para um sistema baseado em **Hooks**.

### O Ciclo de um Tick (16.666ms):

1. **Network Sync:** GGRS aplica inputs locais e remotos.
2. **Lua Pre-Tick Hook:** O Rust chama `OnUpdate()` no Lua. O script pode aplicar forças (ex: gravidade, aceleração de carro) ou processar inputs (ex: "Se apertou Espaço, pule").
3. **Physics Step:** O motor Rust move todas as entidades e resolve colisões físicas (empurra objetos para não se sobreporem).
4. **Collision Events:** Para cada colisão detectada, o Rust chama `OnCollision(entityA, entityB)` no Lua.
* *Exemplo Futebol:* `if B.tag == "goal" then Score() end`
* *Exemplo Shooter:* `if B.tag == "bullet" then Damage(A) end`


5. **Lua Post-Tick Hook:** O script verifica condições de vitória ou timers.
6. **Snapshot:** O estado das Entidades Rust + O estado da memória Lua são serializados juntos para permitir o Rollback.

---

## 5. A Ponte Visual (Rust <-> JS)

O Frontend agora é um **Renderizador de Formas Genéricas**. O Rust não envia mais "A posição da bola", mas sim "Uma lista de formas para desenhar".

**Estrutura do RenderState (Flattened):**

```rust
pub struct RenderState {
    // Arrays paralelos para performance (Data-Oriented Design)
    entity_ids: Vec<u32>,
    positions: Vec<f32>,   // [x, y, x, y...]
    rotations: Vec<f32>,   // Ângulo em radianos
    shape_types: Vec<u8>,  // 0=Circle, 1=Rect, 2=Poly
    sizes: Vec<f32>,       // [radius] ou [width, height]
    colors: Vec<u32>,      // RGBA hex
    visual_layers: Vec<u8> // 0=Background, 1=Playfield, 2=Foreground
}

```

Isso permite que o `game.js` desenhe carros, personagens, caixas ou bolas usando o mesmo loop de renderização, apenas mudando as primitivas do Canvas.

---

## 6. Game Loop Dual (Foreground/Background)

O sistema utiliza dois mecanismos de timing para garantir funcionamento contínuo:

### Foreground (Aba Visível)
```javascript
requestAnimationFrame(gameLoop)
├── poll_network()      // WebRTC
├── set_input()         // Input do jogador
├── update()            // Física (60Hz via accumulator)
├── captureSnapshot()   // Estado para renderização
└── render()            // Canvas drawing + interpolação
```

### Background (Aba Inativa)
```javascript
Web Worker (tick-worker.js) @ 60Hz
└── postMessage('tick') ──────────────┐
                                      ▼
handleWorkerTick()
├── poll_network()      // Mantém WebRTC vivo
├── set_input()         // Input (geralmente 0 em background)
└── update()            // Física continua sincronizada
                        // (sem renderização - economia de CPU)
```

### Sincronização de Accumulators

Quando a aba muda de visibilidade, os accumulators são sincronizados:

```javascript
// Aba volta ao foco
accumulator = workerTickAccumulator;  // Continua de onde parou
lastTime = performance.now();          // Reset do timestamp

// Aba perde foco  
workerTickAccumulator = accumulator;   // Worker assume
```

Isso garante que não haja "pulos" na física ou interpolação quando o usuário troca de aba.

---

## 7. Diretrizes de Manutenção

1. **Determinismo no Script:** A VM Lua deve ser configurada para ser estritamente determinística. O acesso a funções como `os.time()` ou `math.random()` (sem seed) deve ser bloqueado ou substituído por versões determinísticas da Engine.
2. **Segurança (Sandboxing):** O script Lua nunca deve ter acesso a I/O (ler arquivos, acessar rede) diretamente. Toda interação externa deve passar pela API da Engine.
3. **Data-Driven:** Se uma regra pode ser variável (gravidade, atrito, tamanho do mapa), ela **deve** ser definida no JSON ou no Lua, nunca hardcoded no Rust.
4. **Background Resilience:** Qualquer código crítico para multiplayer (polling de rede) deve funcionar tanto via `requestAnimationFrame` quanto via Web Worker, garantindo que conexões P2P sobrevivam a trocas de aba.
