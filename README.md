# Rustball 🎮⚽

Um clone do Haxball escrito em Rust, compilado para WebAssembly, com netcode P2P baseado em **Rollback Determinístico**.

## 🎯 Características

- **Motor de Física Determinístico**: Colisões círculo-círculo e círculo-segmento com resolução baseada em impulso
- **Rollback Netcode**: Integração com GGRS para latência quase-zero em jogos online
- **P2P via WebRTC**: Conexão direta entre jogadores usando Matchbox para sinalização
- **Extrapolação Visual**: Simulação futura para renderização suave mesmo com latência
- **Compilado para WASM**: Roda diretamente no navegador

## 📁 Estrutura do Projeto

```
rustball/
├── src/
│   ├── lib.rs           # Entry point e exports
│   ├── math.rs          # Vec2 e operações matemáticas
│   ├── physics.rs       # Motor de física determinístico
│   ├── game_state.rs    # Estado do jogo e advance_frame
│   ├── rollback.rs      # Integração com GGRS
│   ├── network.rs       # Matchbox e WebRTC
│   └── wasm_api.rs      # Exports para JavaScript
├── web/
│   ├── index.html       # Página principal
│   └── game.js          # Renderer e input handler
├── Cargo.toml           # Dependências Rust
└── README.md            # Este arquivo
```

## 🚀 Como Executar

### Pré-requisitos

```bash
# Instala Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Instala wasm-pack
cargo install wasm-pack

# (Opcional) Instala um servidor HTTP simples
cargo install miniserve
```

### Build e Execução

```bash
# Build do WASM
wasm-pack build --target web --out-dir pkg

# Inicia servidor de desenvolvimento
miniserve . --index web/index.html -p 8080

# Ou usando Python
python3 -m http.server 8080 --directory .
```

Acesse `http://localhost:8080/web/index.html` no navegador.

## 🎮 Controles

| Tecla | Ação |
|-------|------|
| W / ↑ | Mover para cima |
| S / ↓ | Mover para baixo |
| A / ← | Mover para esquerda |
| D / → | Mover para direita |
| Space / X | Chutar |

## 🏗️ Arquitetura

### Motor de Física Determinístico

O núcleo do jogo é 100% determinístico:

```rust
pub fn advance_frame(state: &mut GameState, inputs: &FrameInput, walls: &FieldWalls) {
    // 1. Aplica inputs aos jogadores
    // 2. Processa chutes
    // 3. Atualiza posições (integração)
    // 4. Resolve colisões jogador-jogador
    // 5. Resolve colisões jogador-bola
    // 6. Resolve colisões com paredes
    // 7. Verifica gols
}
```

Detecção de colisão usa distância ao quadrado para evitar `sqrt`:

```rust
let dist_sq = (dx * dx) + (dy * dy);
let min_dist_sq = (r1 + r2) * (r1 + r2);
if dist_sq < min_dist_sq {
    // Colisão!
}
```

### Integração GGRS (Rollback)

O GGRS gerencia:
- Predição de inputs remotos
- Salvamento/restauração de snapshots
- Rollback quando inputs divergem

```rust
impl Config for RustballConfig {
    type Input = u8;      // Bitmask de teclas
    type State = Vec<u8>; // Estado serializado
    type Address = String; // WebRTC peer ID
}
```

### Extrapolação Visual (Modelo Haxball)

O renderer simula frames no futuro para suavizar a visualização:

```rust
pub fn simulate_future(
    state: &GameState,
    inputs: &FrameInput,
    walls: &FieldWalls,
    frames: u32,
) -> GameState {
    let mut future_state = state.clone();
    for _ in 0..frames {
        advance_frame(&mut future_state, inputs, walls);
    }
    future_state
}
```

### Networking (Matchbox)

1. Conecta ao servidor de sinalização
2. Estabelece conexão WebRTC P2P
3. Determina quem é "host" (menor peer ID)
4. Inicia sessão GGRS

## 🔧 Configuração

Constantes ajustáveis em `src/physics.rs`:

```rust
pub const PLAYER_RADIUS: f32 = 15.0;
pub const PLAYER_MAX_SPEED: f32 = 5.0;
pub const PLAYER_KICK_STRENGTH: f32 = 5.0;
pub const BALL_DAMPING: f32 = 0.99;
pub const RESTITUTION_WALL: f32 = 0.7;
// ...
```

## 📝 TODO

- [ ] Suporte a mais de 2 jogadores
- [ ] Sistema de salas/lobby
- [ ] Mapas customizados
- [ ] Power-ups
- [ ] Replay system
- [ ] Matchmaking
- [ ] Leaderboard

## 📚 Referências

- [GGRS - Good Game Rollback Simulator](https://github.com/gschup/ggrs)
- [Matchbox - WebRTC for Rust games](https://github.com/johanhelsing/matchbox)
- [Haxball](https://www.haxball.com/) - O jogo original

## 📄 Licença

MIT License - Sinta-se livre para usar e modificar!
