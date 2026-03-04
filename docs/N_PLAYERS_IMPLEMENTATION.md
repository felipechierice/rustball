# 🎮 Implementação de N Jogadores - Plano Técnico

## Status da Implementação

### ✅ Concluído
- [x] Novos estados de conexão (`InLobby`, `StartingGame`)
- [x] Estrutura `LobbyPlayer` com peer_id, player_index, username, team
- [x] Protocolo de mensagens (LobbyJoin, LobbyAck, LobbyUpdate, GameStart)
- [x] NetworkManager reestruturado para N peers
- [x] GGRS SessionBuilder para N jogadores
- [x] WASM API: `lobby_player_count()`, `get_lobby_players_json()`, `start_game()`, `is_host()`
- [x] UI de lobby no HTML (seção de jogadores, botão "Começar")
- [x] CSS para lista de jogadores do lobby
- [x] client.js: polling de estado do lobby, atualização da lista de jogadores
- [x] client.js: handler do botão "Começar Partida"
- [x] scripting.rs: inputs para 6 jogadores (INPUT_0..INPUT_5)
- [x] scripting.rs: `get_input(controller_id)` e `is_button_pressed` para 6 jogadores
- [x] scripting.rs: `NUM_PLAYERS` exposta para scripts
- [x] soccer.rhai: loop sobre `get_players()` para chute e cores
- [x] soccer.rhai: reset de N jogadores com posições por time
- [x] Compilação WASM sem erros

### 🔄 Pendente
- [ ] Testes de integração multiplayer com 3+ jogadores

---

## 1. Resumo da Mudança

### Estado Atual (1v1)
- Um host cria sala e joga sozinho enquanto espera
- Um peer conecta via late-join
- GGRS configurado para 2 jogadores fixos
- Estado: `WaitingForPeer` → `EstablishingP2P` → `SendingGameState` → `Connected`

### Estado Desejado (N Jogadores)
- Host cria sala e fica em **lobby** (sem jogar, apenas esperando)
- N peers conectam e ficam no lobby
- Host clica "Começar" para iniciar partida com todos
- Jogadores são distribuídos em times (metade cada, ímpar = +1 no time 1)
- Se um peer desconecta durante a partida, jogo continua sem interrupção

---

## 2. Arquitetura do Sistema de Lobby

### 2.1 Novos Estados de Conexão
```rust
pub enum ConnectionState {
    Disconnected,
    Connecting,
    // REMOVIDO: WaitingForPeer (era para 1v1)
    
    // NOVO: Sistema de Lobby
    InLobby,                    // Dentro da sala, aguardando host iniciar
    WaitingToStart,             // Host decidiu iniciar, sincronizando estado
    
    EstablishingP2P,            // Estabelecendo conexões P2P (mantém)
    Synchronizing,              // GGRS handshake (mantém)
    Connected,                  // Jogando (mantém)
    Error,
}
```

### 2.2 Estrutura do Lobby
```rust
pub struct Lobby {
    /// Lista de peers conectados (PeerId -> PlayerInfo)
    pub peers: HashMap<PeerId, PlayerInfo>,
    
    /// Se somos o host
    pub is_host: bool,
    
    /// Número mínimo de jogadores para começar (default: 2)
    pub min_players: usize,
    
    /// Número máximo de jogadores (default: MAX_PLAYERS = 6)
    pub max_players: usize,
}

pub struct PlayerInfo {
    pub peer_id: PeerId,
    pub username: String,
    pub team: Option<u8>,  // None = não atribuído, 0 = vermelho, 1 = azul
    pub ready: bool,
}
```

### 2.3 Protocolo de Mensagens
```
MSG_TYPE (1 byte):
0x01 = GameState (existente - usado no início da partida)
0x02 = LobbyJoin (peer -> host: "quero entrar")
0x03 = LobbyAck (host -> peer: "aceito, seu player_index é X")
0x04 = LobbyUpdate (host -> all: "lista atualizada de jogadores")
0x05 = GameStart (host -> all: "partida começando, aqui está o estado inicial")
0x06 = LobbyLeave (peer -> host: "estou saindo")
```

---

## 3. Fluxo de Conexão N Jogadores

### Host (Criador da Sala)
1. `create_room()` → Estado: `InLobby`
2. Aguarda peers conectarem via WebRTC
3. Para cada peer que conecta:
   - Recebe MSG `LobbyJoin` com username
   - Responde MSG `LobbyAck` com player_index atribuído
   - Broadcast MSG `LobbyUpdate` para todos
4. Quando host clica "Começar":
   - Valida: `num_players >= min_players`
   - Distribui jogadores em times
   - Cria entidades para cada jogador
   - Broadcast MSG `GameStart` com estado inicial
   - Inicia sessão GGRS com todos os peers
   - Estado: `Synchronizing` → `Connected`

### Peer (Entrando na Sala)
1. `join_room()` → Estado: `Connecting`
2. Conecta via WebRTC ao host
3. Envia MSG `LobbyJoin` com username
4. Recebe MSG `LobbyAck` com seu player_index
5. Estado: `InLobby`
6. Recebe MSG `LobbyUpdate` conforme outros entram/saem
7. Recebe MSG `GameStart`:
   - Carrega estado inicial do jogo
   - Inicia sessão GGRS
   - Estado: `Synchronizing` → `Connected`

---

## 4. Alterações por Arquivo

### 4.1 `src/network.rs`
- [ ] Adicionar novos estados `InLobby`, `WaitingToStart`
- [ ] Criar struct `Lobby` e `PlayerInfo`
- [ ] Implementar handlers para novas mensagens
- [ ] Modificar `start_session()` para N jogadores
- [ ] Implementar `start_game()` que host chama
- [ ] Tratar desconexão de peers (GGRS `InputStatus::Disconnected`)

### 4.2 `src/wasm_api.rs`
- [ ] Expor `start_game()` para JS
- [ ] Expor `get_lobby_players()` para UI
- [ ] Expor `get_player_count()` 
- [ ] Modificar `poll_network()` para novos estados
- [ ] Remover lógica de "host joga sozinho"

### 4.3 `src/game_state.rs`
- [ ] Verificar MAX_PLAYERS (já é 6, OK)
- [ ] Função para criar N entidades de jogadores

### 4.4 `web/client.js`
- [ ] Adicionar UI de lobby (lista de jogadores, botão começar)
- [ ] Modificar status de conexão para "Em lobby (X jogadores)"
- [ ] Handler para botão "Começar" (só host vê)
- [ ] Mostrar/esconder UI baseado em estado

### 4.5 `web/index.html`
- [ ] Adicionar elementos de UI do lobby

### 4.6 `web/soccer.rhai`
- [ ] Descobrir jogadores dinamicamente via `get_players()`
- [ ] Ajustar lógica de reset para N jogadores
- [ ] Cores por time (vermelho/azul)

### 4.7 `web/default_map.json`
- [ ] Adicionar mais spawn_points (ex: 6 por time)
- [ ] Configuração de spawn por time

---

## 5. Tratamento de Desconexão

### Durante a Partida
- GGRS retorna `InputStatus::Disconnected` para peers que desconectam
- O sistema trata como input zerado (jogador para de se mover)
- Opcionalmente: remover entidade do jogador desconectado
- Partida continua sem interrupção

### Implementação
```rust
// Em advance_game(), já existe:
InputStatus::Disconnected => {
    frame_input.set_input(player_idx, GameInput::default());
}
```

A partida não é interrompida porque inputs vazios são válidos.

---

## 6. Distribuição de Times

### Algoritmo Simples
```rust
fn assign_teams(num_players: usize) -> Vec<u8> {
    let mut teams = Vec::with_capacity(num_players);
    for i in 0..num_players {
        // Alterna: 0, 1, 0, 1, ...
        // Se ímpar, time 0 (vermelho) fica com +1
        teams.push((i % 2) as u8);
    }
    teams
}
```

### Spawn Points
- Time 0 (vermelho): lado esquerdo do campo
- Time 1 (azul): lado direito do campo

---

## 7. Considerações GGRS

### SessionBuilder para N Jogadores
```rust
let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
    .with_num_players(num_players)  // Dinâmico, não fixo em 2
    .with_max_prediction_window(12)
    .with_fps(60)
    .with_input_delay(self.ggrs_input_delay);

// Adiciona jogador local
builder = builder.add_player(PlayerType::Local, local_handle)?;

// Adiciona todos os peers remotos
for (peer_id, player_handle) in &self.peer_handles {
    builder = builder.add_player(PlayerType::Remote(*peer_id), *player_handle)?;
}
```

### Full Mesh Topology
- Cada peer mantém conexão com todos os outros
- Matchbox/WebRTC estabelece conexões automaticamente
- Funcional para até ~6-8 jogadores (banda razoável)

---

## 8. Ordem de Implementação

1. **Rust - Estados e Estruturas** (network.rs)
   - Novos ConnectionState
   - Struct Lobby/PlayerInfo
   - Mensagens do protocolo

2. **Rust - Fluxo de Lobby** (network.rs)
   - Handler de `LobbyJoin`, `LobbyAck`, `LobbyUpdate`
   - Função `start_game()`

3. **Rust - API WASM** (wasm_api.rs)
   - Expor novas funções
   - Remover "host solo"

4. **JavaScript - UI** (client.js, index.html)
   - Lista de jogadores no lobby
   - Botão "Começar" para host

5. **Script - N Jogadores** (soccer.rhai)
   - Lógica genérica para N jogadores
   - Times e cores

6. **Mapa - Spawn Points** (default_map.json)
   - Múltiplos pontos de spawn

---

## 9. Escopo NÃO Incluído (Futuro)

- Sistema de espectador (GGRS Spectator)
- Topologia star (relay server)
- Late join durante partida
- Matchmaking automático
- Persistência de salas
