# 🏗️ Vector Flow - System Architecture & Codebase Map

Este documento descreve a estrutura de diretórios, as responsabilidades dos módulos e o fluxo de execução (Pipeline) do **Vector Flow**.
Diferente de um jogo monolítico, o Vector Flow é arquitetado como uma **Engine de Jogo Multiplayer P2P Genérica**.

## 1. Visão Geral Arquitetural

O sistema adota um padrão de arquitetura em três camadas estritas:

1.  **Core Engine (Rust/WASM):** O "Kernel" do sistema. Gerencia o Fixed Timestep (60Hz), o Rollback Netcode (GGRS), a Física Determinística e o gerenciamento de Entidades Genéricas. É agnóstico às regras do jogo.
2.  **Scripting Layer (Lua Embedded):** O "Cérebro" do Gameplay. Uma VM Lua leve (via `mlua` ou similar) roda dentro do Rust. Ela define as regras do jogo (ex: "Se colidir com X, marque gol" ou "Se colidir com Y, cause dano"). O estado da VM Lua é salvo e restaurado durante o Rollback.
3.  **Presentation Layer (JavaScript/Canvas):** O "Terminal". Apenas renderiza formas geométricas baseadas no estado atual e captura inputs brutos.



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
│   ├── game.js          # Renderer Genérico e Input Capture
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

## 6. Diretrizes de Manutenção

1. **Determinismo no Script:** A VM Lua deve ser configurada para ser estritamente determinística. O acesso a funções como `os.time()` ou `math.random()` (sem seed) deve ser bloqueado ou substituído por versões determinísticas da Engine.
2. **Segurança (Sandboxing):** O script Lua nunca deve ter acesso a I/O (ler arquivos, acessar rede) diretamente. Toda interação externa deve passar pela API da Engine.
3. **Data-Driven:** Se uma regra pode ser variável (gravidade, atrito, tamanho do mapa), ela **deve** ser definida no JSON ou no Lua, nunca hardcoded no Rust.
