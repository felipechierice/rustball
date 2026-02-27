# 🏗️ Rustball - System Architecture & Codebase Map

Este documento descreve a estrutura de diretórios, as responsabilidades dos módulos e o fluxo de execução (Pipeline) entre o Frontend (JavaScript) e o Core Lógico (Rust/WASM) do Rustball. Ele serve como o mapa principal para navegação e manutenção do código-fonte.

## 1. Visão Geral Arquitetural

O Rustball adota um padrão de arquitetura de **Separação de Preocupações Estrita (Strict Separation of Concerns)** na fronteira da linguagem:

* **O Cérebro (Rust/WASM):** Único responsável pelo estado do jogo, passagem do tempo (Fixed Timestep), matemática de colisões e sincronização de rede (Rollback). É cego para cores, texturas ou pixels.
* **A Interface (JavaScript/HTML5):** Funciona estritamente como um terminal "burro". Captura entradas do usuário (teclado) e desenha primitivas visuais no Canvas baseadas nos arrays de dados crus recebidos do WASM. Não toma nenhuma decisão lógica.

---

## 2. Estrutura de Diretórios

O projeto segue um monorepo que divide claramente a camada de simulação da camada de apresentação.

```text
rustball/
├── Cargo.toml           # Dependências do Rust (ggrs, matchbox, wasm-bindgen, serde)
├── src/                 # Código-fonte Rust (Simulação e Rede)
│   ├── lib.rs           # Ponto de entrada e declaração de módulos públicos
│   ├── wasm_api.rs      # A "Ponte" FFI (Foreign Function Interface) para o JavaScript
│   ├── network.rs       # Gerenciamento do GGRS (Rollback) e Matchbox (WebRTC P2P)
│   ├── game_state.rs    # Estrutura do estado, Snapshots e função advance_frame
│   ├── physics.rs       # Motor de colisão puramente matemático e determinístico
│   └── math.rs          # Estruturas vetoriais (Vec2) otimizadas
├── web/                 # Código-fonte Frontend (Apresentação e Input)
│   ├── index.html       # UI, Canvas e painel de conexão
│   └── game.js          # Loop de renderização e captura de eventos do DOM
└── pkg/                 # (Gerado) Código compilado via wasm-pack

```

*(Nota: O sistema de parsing e construção de estádios é omitido aqui e detalhado no documento `MAP_SYSTEM.md`).*

---

## 3. Responsabilidades dos Módulos (Rust Core)

Cada arquivo no Core possui fronteiras muito bem definidas para garantir que a rede não quebre a física e vice-versa.

* **`wasm_api.rs` (O Maestro):** Mantém o estado global do jogo e expõe funções para o JavaScript. É o dono do **Acumulador de Tempo**. Recebe o `delta_ms` do JS, decide quantos "Ticks" de física devem rodar e constrói o `RenderState` extrapolado para o JS desenhar.
* **`network.rs` (O Controlador de Tempo):** Encapsula o GGRS e o protocolo WebRTC. Ele gerencia a recepção de inputs remotos e instrui o jogo a salvar estados, carregar estados ou avançar frames. Ele trata a rede, mas não entende as regras do jogo.
* **`game_state.rs` (O Universo Lógico):** Define a struct `GameState`. Contém a função de mutação de estado `advance_frame(state, inputs)`. Esta struct deve ser facilmente serializável (`bincode`) para a criação de snapshots ultra-rápidos pelo GGRS.
* **`physics.rs` (O Motor Matemático):** Funções *stateless* (sem estado) para detecção e resolução de colisões (Círculo-Círculo, Círculo-Segmento). Usa matemática determinística para garantir que todos os nós da rede calculem trajetórias idênticas.

---

## 4. O Fluxo de Execução e Gerenciamento de Tempo

A estabilidade da física do Rustball depende da desvinculação da taxa de atualização do monitor do usuário (FPS) da taxa de atualização da física (Ticks).

### O Loop Principal (Pipeline)

1. **Input Capture (JS):** O navegador detecta o teclado e gera um `bitmask` de input.
2. **Atualização de Tempo (JS -> WASM):** O `game.js` chama `wasm.update(delta_ms)` no seu loop de renderização nativo (`requestAnimationFrame`).
3. **Acumulador (Rust):** O `wasm_api.rs` adiciona o `delta_ms` a um acumulador. Enquanto houver tempo suficiente para um frame de 60Hz (16.666ms), ele consome esse tempo e dispara um Tick Lógico.
4. **Sincronia de Rede (Rust):** Durante um Tick Lógico, o `network.rs` envia o input local e verifica o GGRS. Se necessário, o GGRS executa *Rollbacks* instantâneos (Re-simulando o `game_state.rs`).
5. **Pedido de Renderização (JS -> WASM):** O `game.js` chama `wasm.get_render_state()`.
6. **Simulação de Futuro (Rust):** O Rust clona o `GameState` oficial mais recente, injeta os últimos inputs conhecidos dos adversários e simula a física $N$ frames no futuro (Extrapolação). Transforma isso num `RenderState`.
7. **Desenho e Limpeza (JS):** O JS lê o `RenderState`, desenha no Canvas e chama `state.free()` para liberar a memória no WASM.

---

## 5. A Ponte FFI (Rust <-> JS Boundary)

A comunicação entre WebAssembly e JavaScript tem um custo. Passar objetos complexos ou arrays de objetos causa *overhead* de serialização.

**Padrão de Flattening:**
O `RenderState` entregue ao JS não é uma árvore de objetos (`[{x, y}, {x, y}]`). É uma estrutura "achatada" usando arrays primitivos puros:

```rust
pub struct RenderState {
    player_positions: Vec<f32>, // [p1_x, p1_y, p2_x, p2_y, ...]
    player_teams: Vec<u8>,      // [0, 1, 0, ...]
    ball_x: f32,
    ball_y: f32,
    tick: u32,
}

```

Isso permite que o JS leia os dados diretamente da memória compartilhada usando TypedArrays (ex: `Float32Array`), atingindo performance máxima necessária para rodar a 144Hz+.

---

## 6. Diretrizes de Manutenção da Arquitetura

Qualquer modificação no código deve passar por estas regras de validação arquitetural:

1. **JS é Estritamente Visual:** O `game.js` não pode conter variáveis de estado lógico (como placar calculado localmente ou timers). Todo dado exibido deve vir exclusivamente do `RenderState`.
2. **Isolamento de Estado no Rust:** O `physics.rs` não deve acessar variáveis globais ou temporizadores do sistema. Funções de colisão devem receber parâmetros de entrada e retornar resultados de saída puramente.
3. **Gestão de Memória:** Como as structs do WASM precisam ser liberadas explicitamente pelo chamador, qualquer nova struct exportada para o JS (com `#[wasm_bindgen]`) deve ter seu ciclo de vida rastreado para evitar vazamentos de memória (Memory Leaks).
4. **Respeito ao Fixed Timestep:** Nenhuma lógica de física deve ser vinculada ao `delta_ms` passado pelo JS. A física assume sempre que cada passo ocorre em exatamente `1/60` segundos (constante `DT`).
