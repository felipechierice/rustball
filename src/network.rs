//! Networking via Matchbox para WebRTC P2P.
//! 
//! Este módulo gerencia:
//! - Conexão com servidor de sinalização
//! - Estabelecimento de conexão P2P via WebRTC
//! - Integração do socket com a sessão GGRS
//! - Suporte a "late join" (jogadores entrando em partidas em andamento)

use crate::game_state::{advance_frame_with_script, FrameInput, GameState};
use crate::physics::{FieldWalls, GameInput};

use ggrs::{
    Config, GgrsError, GgrsRequest, InputStatus, Message, P2PSession, PlayerHandle, PlayerType,
    SessionBuilder, SessionState,
};
use matchbox_socket::{
    ChannelConfig, MultipleChannels, PeerId, WebRtcChannel, WebRtcSocket,
    WebRtcSocketBuilder, RtcIceServerConfig,
};
use uuid::Uuid;

// ============================================================
// Channel Index Constants
// ============================================================

/// Channel 0: Unreliable (UDP-like) — exclusive for GGRS input/sync data.
/// High frequency, low latency, packet loss tolerated.
const UNRELIABLE_CHANNEL: usize = 0;

/// Channel 1: Reliable (TCP-like) — exclusive for Lobby control messages.
/// Low frequency, guaranteed delivery, used for LobbyJoin/Ack/Update/GameStart.
const RELIABLE_CHANNEL: usize = 1;

// ============================================================
// Game / Spawn Constants
// ============================================================

/// Team colors (RGBA u32): Red team, Blue team
const TEAM_COLORS: [u32; 2] = [0xE56E56FF, 0x5689E5FF];

/// Fraction of field width where each team spawns (0.0–1.0)
const TEAM_SPAWN_X_FRACTION: [f32; 2] = [0.25, 0.75];

/// Vertical margin ratio for distributing players within a team
const SPAWN_VERTICAL_MARGIN_RATIO: f32 = 0.15;

/// Maximum number of frames GGRS is allowed to predict ahead
const GGRS_MAX_PREDICTION_WINDOW: usize = 12;

/// Target simulation rate for GGRS (frames per second)
const GGRS_FPS: usize = 60;

/// Interval (ms) between LobbyJoin retransmissions
const LOBBY_JOIN_RETRY_MS: f64 = 2000.0;

// Função auxiliar para logging no console do navegador
fn log(s: &str) {
    web_sys::console::log_1(&s.into());
}

// Obtém timestamp em ms desde o início da página (performance.now())
fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

/// Configuração do GGRS para networking - usa PeerId do Matchbox
#[derive(Debug)]
pub struct MatchboxGgrsConfig;

impl Config for MatchboxGgrsConfig {
    type Input = u8;
    type State = Vec<u8>;
    type Address = PeerId;
}

// ============================================================
// Star Topology Socket Wrapper
// ============================================================

/// Marker byte for relay messages in star topology.
/// Guaranteed to never collide with a valid bincode-serialized GGRS Message
/// (which starts with a u32 LE enum variant index 0-6).
const RELAY_MARKER: u8 = 0xFF;

/// Star topology socket wrapper for GGRS.
///
/// Implements `NonBlockingSocket<PeerId>` by routing all peer-to-peer
/// communication through the host node, creating a star topology.
///
/// ## Relay Protocol
///
/// Relay packets: `[0xFF][peer_uuid:16][payload:N]`
///
/// - **Peer → Host (relay):** `[0xFF][dest_uuid][ggrs_payload]`
/// - **Host → Peer (forwarded):** `[0xFF][source_uuid][ggrs_payload]`
/// - **Direct messages** (host↔peer): no prefix, processed normally.
pub struct StarSocket {
    /// The unreliable WebRTC channel (taken from Channel 0).
    /// Exclusive for GGRS input/sync traffic — low latency, no guaranteed delivery.
    inner: WebRtcChannel,
    /// Whether this node is the host (central star node)
    is_host: bool,
    /// PeerId of the host (None if we ARE the host)
    host_peer_id: Option<PeerId>,
}

impl StarSocket {
    /// Creates a StarSocket for the host node.
    /// The host relays messages between peers that aren't directly connected.
    pub fn new_host(channel: WebRtcChannel) -> Self {
        log("[STAR] Created host StarSocket (relay node) on unreliable channel");
        Self {
            inner: channel,
            is_host: true,
            host_peer_id: None,
        }
    }

    /// Creates a StarSocket for a peer node.
    /// The peer routes all non-host messages through the host.
    pub fn new_peer(channel: WebRtcChannel, host_peer_id: PeerId) -> Self {
        log(&format!("[STAR] Created peer StarSocket (relay via host {:?}) on unreliable channel", host_peer_id));
        Self {
            inner: channel,
            is_host: false,
            host_peer_id: Some(host_peer_id),
        }
    }
}

impl ggrs::NonBlockingSocket<PeerId> for StarSocket {
    fn send_to(&mut self, msg: &Message, addr: &PeerId) {
        let payload = bincode::serialize(msg).expect("Failed to serialize GGRS message");

        if self.is_host {
            // Host: always send directly (connected to all peers)
            self.inner.send(payload.into_boxed_slice(), *addr);
        } else if Some(*addr) == self.host_peer_id {
            // Peer: direct to host (no relay needed)
            self.inner.send(payload.into_boxed_slice(), *addr);
        } else {
            // Peer: relay through host to reach another peer
            let host = self.host_peer_id.expect("Peer must know host PeerId");
            let mut buf = Vec::with_capacity(1 + 16 + payload.len());
            buf.push(RELAY_MARKER);
            buf.extend_from_slice(addr.0.as_bytes()); // destination UUID (16 bytes)
            buf.extend_from_slice(&payload);
            self.inner.send(buf.into_boxed_slice(), host);
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(PeerId, Message)> {
        let raw_messages = self.inner.receive();
        let mut ggrs_messages = Vec::new();

        for (sender, packet) in raw_messages {
            if !packet.is_empty() && packet[0] == RELAY_MARKER {
                // Relay packet
                if packet.len() < 17 {
                    log("[STAR] Malformed relay packet (too short), skipping");
                    continue;
                }

                let uuid_bytes: [u8; 16] = packet[1..17].try_into().unwrap();
                let peer_uuid = PeerId(Uuid::from_bytes(uuid_bytes));
                let payload = &packet[17..];

                if self.is_host {
                    // HOST: packet from peer, destined for another peer → forward
                    let mut fwd = Vec::with_capacity(1 + 16 + payload.len());
                    fwd.push(RELAY_MARKER);
                    fwd.extend_from_slice(sender.0.as_bytes()); // original source UUID
                    fwd.extend_from_slice(payload);
                    self.inner.send(fwd.into_boxed_slice(), peer_uuid);
                    // NOT for host's GGRS — don't add to ggrs_messages
                } else {
                    // PEER: packet relayed by host from another peer
                    match bincode::deserialize::<Message>(payload) {
                        Ok(msg) => ggrs_messages.push((peer_uuid, msg)),
                        Err(e) => log(&format!("[STAR] Deserialize relayed msg failed: {:?}", e)),
                    }
                }
            } else {
                // Direct (non-relay) message
                match bincode::deserialize::<Message>(&packet) {
                    Ok(msg) => ggrs_messages.push((sender, msg)),
                    Err(e) => log(&format!("[STAR] Deserialize direct msg failed: {:?}", e)),
                }
            }
        }

        ggrs_messages
    }
}

/// Estado da conexão de rede
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    /// Desconectado
    Disconnected,
    /// Conectando ao servidor de sinalização
    Connecting,
    /// No lobby aguardando mais jogadores (host espera para iniciar)
    InLobby,
    /// Host iniciou o jogo, preparando estado
    StartingGame,
    /// Sincronizando com peers (GGRS handshake)
    Synchronizing,
    /// Conectado e jogando
    Connected,
    /// Erro de conexão
    Error,
}

/// Resultado do avanço de frame para sincronização de timing
#[derive(Debug, Clone, Copy)]
pub enum AdvanceResult {
    /// Frame avançou normalmente
    Advanced,
    /// Esperando peer (estamos muito à frente) - desacelerar
    WaitingForPeer,
    /// Houve rollback (estávamos atrás) - considerar acelerar
    Rollback(u8),
    /// Erro
    Error,
}

/// Estatísticas de rede para debugging
#[derive(Debug, Clone, Copy, Default)]
pub struct NetworkStats {
    /// Contagem de rollbacks desde a conexão
    pub rollback_count: u32,
    /// Último frame de rollback
    pub last_rollback_frame: i32,
    /// Frames de rollback máximo observado
    pub max_rollback_frames: u8,
    /// Ping atual em ms
    pub ping_ms: u32,
    /// Frames preditos atualmente
    pub predicted_frames: u8,
}

/// Configuração de física para spawn de jogadores em multiplayer
/// Contém apenas propriedades de física; posição, cor, IDs e colisão são calculados automaticamente
#[derive(Debug, Clone)]
pub struct PeerSpawnConfig {
    /// Raio da entidade
    pub radius: f32,
    /// Massa da entidade
    pub mass: f32,
    /// Coeficiente de restituição (0.0 = sem quique, 1.0 = quique perfeito)
    pub restitution: f32,
    /// Aceleração do jogador
    pub acceleration: f32,
    /// Velocidade máxima
    pub max_speed: f32,
    /// Damping (atrito)
    pub damping: f32,
}

impl Default for PeerSpawnConfig {
    fn default() -> Self {
        Self {
            radius: 15.0,
            mass: 1.0,
            restitution: 0.0,
            acceleration: 0.1,
            max_speed: 5.0,
            damping: 0.96,
        }
    }
}

/// Informações de um jogador no lobby
#[derive(Debug, Clone)]
pub struct LobbyPlayer {
    /// PeerId do jogador (None para o host local)
    pub peer_id: Option<PeerId>,
    /// Índice do jogador (0 = host, 1+ = peers por ordem de entrada)
    pub player_index: usize,
    /// Nome do jogador
    pub username: String,
    /// Time atribuído (0 = vermelho, 1 = azul)
    pub team: u8,
}

/// Tipos de mensagem do protocolo de lobby
#[repr(u8)]
pub enum LobbyMessageType {
    /// Estado do jogo (já existia)
    GameState = 0x01,
    /// Peer quer entrar no lobby
    LobbyJoin = 0x02,
    /// Host aceita peer no lobby
    LobbyAck = 0x03,
    /// Atualização da lista de jogadores
    LobbyUpdate = 0x04,
    /// Host inicia a partida
    GameStart = 0x05,
}

/// Gerenciador de rede com Matchbox
pub struct NetworkManager {
    /// Socket WebRTC (MultipleChannels: CH0=unreliable/GGRS, CH1=reliable/lobby)
    socket: Option<WebRtcSocket<MultipleChannels>>,
    
    /// Sessão GGRS P2P
    session: Option<P2PSession<MatchboxGgrsConfig>>,
    
    /// Estado atual da conexão
    state: ConnectionState,
    
    /// Handle do jogador local
    local_handle: Option<PlayerHandle>,
    
    /// Estado do jogo
    game_state: GameState,
    
    /// Paredes do campo
    walls: FieldWalls,
    
    /// Últimos inputs conhecidos de todos os jogadores (para extrapolação)
    last_inputs: FrameInput,
    
    /// Canal para receber mensagens de erro
    error_message: Option<String>,
    
    /// Se somos o "host" (player 0) - definido baseado em quem criou a sala
    is_host: bool,
    
    /// Jogadores no lobby (incluindo o host local)
    lobby_players: Vec<LobbyPlayer>,
    
    /// Dimensões do campo (carregadas do mapa)
    field_width: f32,
    field_height: f32,
    
    /// Username do jogador local
    local_username: String,
    
    /// Estatísticas de rede
    net_stats: NetworkStats,
    
    /// Input delay do GGRS (configurável pelo usuário)
    ggrs_input_delay: usize,
    
    /// Script de lógica do jogo (Rhai)
    game_script: Option<String>,
    
    /// Configuração de spawn para peers (extraída do mapa)
    peer_spawn_config: PeerSpawnConfig,
    
    /// Flag para indicar se já processamos o primeiro frame online
    first_frame_processed: bool,
    
    /// Timestamp (ms) do último envio de LobbyJoin (0.0 = nunca enviou).
    /// Usado para retransmitir periodicamente até receber LobbyAck,
    /// protegendo contra perda silenciosa no reliable channel.
    lobby_join_sent_at: f64,
    
    /// Todos os PeerIds que detectamos via connected_peers() durante a fase Connecting.
    /// Necessário porque connected_peers() é um drain e porque numa sala com N jogadores,
    /// não sabemos qual peer é o host. Enviamos LobbyJoin para TODOS; só o host responde.
    lobby_target_peers: Vec<PeerId>,
    
    /// PeerId do host (armazenado pelos peers para relay na star topology)
    host_peer_id: Option<PeerId>,
}

impl Default for NetworkManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkManager {
    pub fn new() -> Self {
        let field_width = 840.0;
        let field_height = 400.0;
        
        Self {
            socket: None,
            session: None,
            state: ConnectionState::Disconnected,
            local_handle: None,
            game_state: GameState::default(),
            walls: FieldWalls::new(),
            last_inputs: FrameInput::new(),
            error_message: None,
            is_host: false,
            lobby_players: Vec::new(),
            field_width,
            field_height,
            local_username: String::from("Player"),
            net_stats: NetworkStats::default(),
            ggrs_input_delay: 0,
            game_script: None,
            peer_spawn_config: PeerSpawnConfig::default(),
            first_frame_processed: false,
            lobby_join_sent_at: 0.0,
            lobby_target_peers: Vec::new(),
            host_peer_id: None,
        }
    }
    
    /// Configura propriedades de física para spawn de jogadores em multiplayer
    /// Chamado pelo JS com propriedades da seção "player" do mapa
    pub fn set_peer_spawn_config(&mut self, radius: f32, mass: f32, restitution: f32,
                                  acceleration: f32, max_speed: f32, damping: f32) {
        self.peer_spawn_config = PeerSpawnConfig {
            radius, mass, restitution, acceleration, max_speed, damping
        };
    }
    
    /// Define o script de lógica do jogo
    pub fn set_game_script(&mut self, script: String) {
        self.game_script = Some(script);
    }
    
    /// Retorna o script de jogo atual
    pub fn get_game_script(&self) -> Option<&String> {
        self.game_script.as_ref()
    }
    
    /// Define o username do jogador local
    /// Nota: Usernames são armazenados no lado JS por enquanto
    pub fn set_local_username(&mut self, username: String) {
        self.local_username = username;
    }

    /// Cria uma nova sala (somos o host)
    /// 
    /// # Arguments
    /// * `signaling_url` - URL do servidor de sinalização
    /// * `room_id` - ID da sala para matchmaking
    pub async fn create_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.is_host = true;
        self.local_handle = Some(0); // Host é sempre player 0
        self.connect_internal(signaling_url, room_id).await?;
        
        // Host entra no lobby imediatamente (ele É o lobby)
        self.state = ConnectionState::InLobby;
        
        // Host se adiciona como primeiro jogador no lobby
        self.lobby_players.clear();
        self.lobby_players.push(LobbyPlayer {
            peer_id: None, // Host não tem PeerId para si mesmo
            player_index: 0,
            username: self.local_username.clone(),
            team: 0, // Host começa no time vermelho
        });
        
        Ok(())
    }
    
    /// Entra em uma sala existente (somos o peer)
    /// 
    /// # Arguments
    /// * `signaling_url` - URL do servidor de sinalização
    /// * `room_id` - ID da sala para matchmaking
    pub async fn join_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.is_host = false;
        self.lobby_players.clear();
        self.lobby_join_sent_at = 0.0; // Reset para nova tentativa de join
        self.lobby_target_peers.clear(); // Limpa peers conhecidos da sessão anterior
        self.connect_internal(signaling_url, room_id).await
    }

    /// Conecta ao servidor de sinalização (método interno)
    async fn connect_internal(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.state = ConnectionState::Connecting;
        
        let full_url = format!("{}/{}", signaling_url, room_id);
        
        // Configura servidores ICE (STUN/TURN) para atravessar NAT
        let ice_config = RtcIceServerConfig {
            urls: vec![
                "stun:stun.l.google.com:19302".to_string(),
                "stun:stun1.l.google.com:19302".to_string(),
                "stun:stun2.l.google.com:19302".to_string(),
                "stun:stun3.l.google.com:19302".to_string(),
                "stun:stun4.l.google.com:19302".to_string(),
                "stun:stun.stunprotocol.org:3478".to_string(),
            ],
            username: None,
            credential: None,
        };
        
        let (socket, loop_fut) = WebRtcSocketBuilder::new(&full_url)
            .ice_server(ice_config)
            .add_channel(ChannelConfig::unreliable()) // CH0: GGRS inputs (low latency)
            .add_channel(ChannelConfig::reliable())   // CH1: Lobby control (guaranteed delivery)
            .build();
        
        wasm_bindgen_futures::spawn_local(async move {
            let _ = loop_fut.await;
        });
        
        self.socket = Some(socket);
        // State permanece como Connecting.
        // - Host: create_room() seta InLobby logo após retornar.
        // - Peer: transiciona para InLobby somente ao receber LobbyAck do host.
        
        Ok(())
    }
    
    /// Conecta ao servidor de sinalização (método legado)
    #[deprecated(note = "Use create_room ou join_room")]
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.create_room(signaling_url, room_id).await
    }
    
    /// Retorna a lista de jogadores no lobby (para UI)
    pub fn get_lobby_players(&self) -> &[LobbyPlayer] {
        &self.lobby_players
    }
    
    /// Retorna o número de jogadores no lobby
    pub fn lobby_player_count(&self) -> usize {
        self.lobby_players.len()
    }

    /// Atualiza o estado da rede (deve ser chamado a cada frame)
    pub fn update(&mut self) -> ConnectionState {
        // Se em jogo (sincronizando ou conectado), processa GGRS
        if self.state == ConnectionState::Synchronizing || self.state == ConnectionState::Connected {
            self.poll_ggrs_session();
            return self.state;
        }
        
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return self.state,
        };

        socket.update_peers();
        let connected_peers: Vec<PeerId> = socket.connected_peers().collect();

        match self.state {
            ConnectionState::Connecting | ConnectionState::InLobby => {
                self.poll_lobby_messages();
                self.handle_peer_discovery(&connected_peers);
            }
            ConnectionState::StartingGame => {
                // Estado intermediário enquanto todos recebem GameStart
                // A transição para Synchronizing acontece em start_game_internal
            }
            _ => {}
        }

        self.state
    }
    
    /// Polls the active GGRS session, updating connection state as needed.
    /// Handles transitions between Synchronizing ↔ Connected.
    fn poll_ggrs_session(&mut self) {
        if let Some(session) = &mut self.session {
            session.poll_remote_clients();
            
            if self.state == ConnectionState::Synchronizing {
                if matches!(session.current_state(), SessionState::Running) {
                    self.state = ConnectionState::Connected;
                    log(&format!("[LOBBY] Game started! {} players", self.lobby_players.len()));
                }
            }
            
            if self.state == ConnectionState::Connected {
                match session.current_state() {
                    SessionState::Running => {}
                    SessionState::Synchronizing => {
                        self.state = ConnectionState::Synchronizing;
                    }
                }
            }
        } else {
            self.state = ConnectionState::Disconnected;
        }
    }
    
    /// Processes incoming lobby control messages from the reliable channel.
    /// Dispatches LobbyJoin, LobbyAck, LobbyUpdate, and GameStart messages.
    fn poll_lobby_messages(&mut self) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };
        
        // Coleta mensagens antes de processar (evita borrow mut conflito)
        let messages: Vec<(PeerId, Vec<u8>)> = socket
            .channel_mut(RELIABLE_CHANNEL)
            .receive()
            .into_iter()
            .map(|(id, data)| (id, data.to_vec()))
            .collect();
        
        for (peer_id, message) in messages {
            if message.is_empty() { continue; }
            
            match message[0] {
                msg_type if msg_type == LobbyMessageType::LobbyJoin as u8 => {
                    if self.is_host {
                        self.handle_lobby_join(peer_id, &message);
                    }
                }
                msg_type if msg_type == LobbyMessageType::LobbyAck as u8 => {
                    if !self.is_host {
                        self.handle_lobby_ack(&message);
                    }
                }
                msg_type if msg_type == LobbyMessageType::LobbyUpdate as u8 => {
                    if !self.is_host {
                        self.handle_lobby_update(&message);
                    }
                }
                msg_type if msg_type == LobbyMessageType::GameStart as u8 => {
                    if !self.is_host {
                        self.handle_game_start(peer_id, &message);
                    }
                }
                _ => {}
            }
        }
    }
    
    /// Discovers new peers and retransmits LobbyJoin requests.
    /// Peers broadcast LobbyJoin to all known peers because the host's PeerId
    /// is unknown until LobbyAck is received. Retransmits every LOBBY_JOIN_RETRY_MS.
    fn handle_peer_discovery(&mut self, connected_peers: &[PeerId]) {
        if self.is_host || self.state != ConnectionState::Connecting {
            return;
        }
        
        // Acumula novos peers detectados neste tick
        for &peer_id in connected_peers {
            if !self.lobby_target_peers.contains(&peer_id) {
                self.lobby_target_peers.push(peer_id);
                log(&format!("[LOBBY] Discovered peer {:?} (total: {})", peer_id, self.lobby_target_peers.len()));
            }
        }
        
        if !self.lobby_target_peers.is_empty() {
            let now = now_ms();
            if self.lobby_join_sent_at == 0.0 || (now - self.lobby_join_sent_at) >= LOBBY_JOIN_RETRY_MS {
                self.lobby_join_sent_at = now;
                let targets = self.lobby_target_peers.clone();
                for peer_id in &targets {
                    self.send_lobby_join(peer_id);
                }
            }
        }
    }
    
    /// Host: processa um peer querendo entrar no lobby
    fn handle_lobby_join(&mut self, peer_id: PeerId, message: &[u8]) {
        if message.len() < 2 { return; }
        
        // IDEMPOTÊNCIA: Verifica se este peer já está no lobby
        // Isso evita o bug de "ghost player" quando o peer envia múltiplos LobbyJoin
        if let Some(existing_player) = self.lobby_players.iter().find(|p| p.peer_id == Some(peer_id)) {
            log(&format!("[LOBBY] Ignoring duplicate LobbyJoin from peer {:?} (already player {})", 
                peer_id, existing_player.player_index));
            // Re-envia LobbyAck caso o peer não tenha recebido da primeira vez
            self.send_lobby_ack(peer_id, existing_player.player_index, existing_player.team);
            return;
        }
        
        let username_len = message[1] as usize;
        let username = if message.len() >= 2 + username_len {
            String::from_utf8_lossy(&message[2..2 + username_len]).to_string()
        } else {
            "Player".to_string()
        };
        
        // Atribui índice e time
        let player_index = self.lobby_players.len();
        let team = (player_index % 2) as u8; // Alterna times
        
        // Adiciona ao lobby
        self.lobby_players.push(LobbyPlayer {
            peer_id: Some(peer_id),
            player_index,
            username: username.clone(),
            team,
        });
        
        log(&format!("[LOBBY] Player {} joined: {} (team {})", player_index, username, team));
        
        // Envia LobbyAck para o novo peer
        self.send_lobby_ack(peer_id, player_index, team);
        
        // Envia LobbyUpdate para todos os peers
        self.broadcast_lobby_update();
    }
    
    /// Peer: processa confirmação de entrada no lobby
    fn handle_lobby_ack(&mut self, message: &[u8]) {
        if message.len() < 4 { return; }
        
        let player_index = message[1] as usize;
        let team = message[2];
        let total_players = message[3] as usize;
        
        self.local_handle = Some(player_index);
        
        // Agora sim estamos confirmados no lobby do host
        self.state = ConnectionState::InLobby;
        log(&format!("[LOBBY] ✅ State changed to InLobby (player {}, team {})", player_index, team));
        
        // Reconstrói lista do lobby (será atualizada pelo LobbyUpdate)
        self.lobby_players.clear();
        for i in 0..total_players {
            self.lobby_players.push(LobbyPlayer {
                peer_id: None, // Não sabemos os PeerIds dos outros
                player_index: i,
                username: if i == player_index { self.local_username.clone() } else { format!("Player {}", i) },
                team: (i % 2) as u8,
            });
        }
        
        log(&format!("[LOBBY] Joined as player {} (team {}), {} players total", player_index, team, total_players));
    }
    
    /// Peer: atualiza lista do lobby
    fn handle_lobby_update(&mut self, message: &[u8]) {
        if message.len() < 2 { return; }
        
        let num_players = message[1] as usize;
        let mut offset = 2;
        
        self.lobby_players.clear();
        
        for i in 0..num_players {
            if offset >= message.len() { break; }
            
            let username_len = message[offset] as usize;
            offset += 1;
            
            let username = if offset + username_len <= message.len() {
                String::from_utf8_lossy(&message[offset..offset + username_len]).to_string()
            } else {
                format!("Player {}", i)
            };
            offset += username_len;
            
            let team = if offset < message.len() { message[offset] } else { (i % 2) as u8 };
            offset += 1;
            
            self.lobby_players.push(LobbyPlayer {
                peer_id: None,
                player_index: i,
                username,
                team,
            });
        }
        
        log(&format!("[LOBBY] Update: {} players", self.lobby_players.len()));
    }
    
    /// Peer: recebe comando de início do jogo
    fn handle_game_start(&mut self, host_peer_id: PeerId, message: &[u8]) {
        if message.len() < 10 { return; }
        
        // Parse: [0x05][num_players:1][tick:4][state_len:4][state:...][peer_mappings...]
        let num_players = message[1] as usize;
        let tick = u32::from_le_bytes([message[2], message[3], message[4], message[5]]);
        let state_len = u32::from_le_bytes([message[6], message[7], message[8], message[9]]) as usize;
        
        if message.len() >= 10 + state_len {
            let state_bytes = &message[10..10 + state_len];
            self.game_state = GameState::deserialize(state_bytes);
            
            // Armazena PeerId do host para relay na star topology
            self.host_peer_id = Some(host_peer_id);
            
            // Parse peer mappings: [player_index:1][peer_id:16 bytes] para cada peer
            let mut offset = 10 + state_len;
            let mut peer_mapping_count: usize = 0;
            
            // O remetente da mensagem é o host (player 0)
            // Atualiza lobby_players com o peer_id do host
            if let Some(host_player) = self.lobby_players.iter_mut().find(|p| p.player_index == 0) {
                host_player.peer_id = Some(host_peer_id);
            }
            log(&format!("[LOBBY] Mapped HOST player 0 -> peer {:?}", host_peer_id));
            
            // Parse os outros mapeamentos (peers que não são o host)
            while offset + 17 <= message.len() {
                let player_index = message[offset] as usize;
                offset += 1;
                
                // Reconstrói PeerId a partir dos 16 bytes do UUID
                let uuid_bytes: [u8; 16] = message[offset..offset + 16].try_into().unwrap_or([0; 16]);
                let uuid = Uuid::from_bytes(uuid_bytes);
                let peer_id = PeerId(uuid);
                offset += 16;
                
                // Atualiza lobby_players com o peer_id correto
                if let Some(player) = self.lobby_players.iter_mut().find(|p| p.player_index == player_index) {
                    player.peer_id = Some(peer_id);
                }
                peer_mapping_count += 1;
                
                log(&format!("[LOBBY] Mapped player {} -> peer {:?}", player_index, peer_id));
            }
            
            log(&format!("[LOBBY] Game starting! tick={}, {} players, {} peer mappings", 
                tick, num_players, peer_mapping_count + 1)); // +1 for host
            
            // Inicia sessão GGRS usando lobby_players como fonte da verdade
            if let Err(e) = self.start_session_as_peer(num_players) {
                log(&format!("[ERROR] Failed to start GGRS session: {:?}", e));
                self.state = ConnectionState::Error;
            } else {
                self.state = ConnectionState::Synchronizing;
            }
        }
    }
    
    /// Host: envia LobbyJoin (peer -> host)
    fn send_lobby_join(&mut self, host_peer_id: &PeerId) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };
        
        let username_bytes = self.local_username.as_bytes();
        let mut message = Vec::with_capacity(2 + username_bytes.len());
        message.push(LobbyMessageType::LobbyJoin as u8);
        message.push(username_bytes.len() as u8);
        message.extend_from_slice(username_bytes);
        
        socket.channel_mut(RELIABLE_CHANNEL).send(message.into_boxed_slice(), *host_peer_id);
        log("[LOBBY] Sent join request to host (reliable)");
    }
    
    /// Host: envia LobbyAck (host -> peer)
    fn send_lobby_ack(&mut self, peer_id: PeerId, player_index: usize, team: u8) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };
        
        let message = vec![
            LobbyMessageType::LobbyAck as u8,
            player_index as u8,
            team,
            self.lobby_players.len() as u8,
        ];
        
        socket.channel_mut(RELIABLE_CHANNEL).send(message.into_boxed_slice(), peer_id);
    }
    
    /// Host: envia LobbyUpdate para todos os peers
    fn broadcast_lobby_update(&mut self) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };
        
        // Formato: [LobbyUpdate][num_players:1][for each: username_len:1, username:N, team:1]
        let mut message = vec![LobbyMessageType::LobbyUpdate as u8, self.lobby_players.len() as u8];
        
        for player in &self.lobby_players {
            let username_bytes = player.username.as_bytes();
            message.push(username_bytes.len().min(255) as u8);
            message.extend_from_slice(&username_bytes[..username_bytes.len().min(255)]);
            message.push(player.team);
        }
        
        let message_box = message.into_boxed_slice();
        
        // Envia para todos os peers (não para si mesmo) via canal confiável
        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                socket.channel_mut(RELIABLE_CHANNEL).send(message_box.clone(), peer_id);
            }
        }
    }
    
    /// Host: inicia o jogo com todos os jogadores no lobby
    pub fn start_game(&mut self) -> Result<(), String> {
        if !self.is_host {
            return Err("Only host can start the game".to_string());
        }
        
        if self.lobby_players.len() < 1 {
            return Err("Need at least 1 player to start".to_string());
        }
        
        if self.state != ConnectionState::InLobby {
            return Err("Can only start from lobby".to_string());
        }
        
        log(&format!("[LOBBY] Starting game with {} players", self.lobby_players.len()));
        
        // Cria entidades para todos os jogadores
        self.spawn_all_players();
        
        // Reseta tick para sincronização perfeita
        self.game_state.tick = 0;
        
        // Serializa estado
        let state_bytes = self.game_state.serialize();
        
        // Envia GameStart para todos os peers
        self.send_game_start(&state_bytes);
        
        // Coleta PeerIds dos peers para GGRS
        let peer_ids: Vec<PeerId> = self.lobby_players.iter()
            .filter_map(|p| p.peer_id)
            .collect();
        
        // Inicia sessão GGRS como host
        if let Err(e) = self.start_session_as_host(peer_ids) {
            self.state = ConnectionState::Error;
            return Err(format!("Failed to start GGRS: {:?}", e));
        }
        
        self.state = ConnectionState::Synchronizing;
        Ok(())
    }
    
    /// Host: envia GameStart para todos os peers
    fn send_game_start(&mut self, state_bytes: &[u8]) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };
        
        // Formato: [GameStart][num_players:1][tick:4][state_len:4][state:...][peer_mappings...]
        // peer_mappings: para cada player (exceto host): [player_index:1][peer_id:16 bytes UUID]
        let mut message = Vec::with_capacity(10 + state_bytes.len() + self.lobby_players.len() * 17);
        message.push(LobbyMessageType::GameStart as u8);
        message.push(self.lobby_players.len() as u8);
        message.extend_from_slice(&self.game_state.tick.to_le_bytes());
        message.extend_from_slice(&(state_bytes.len() as u32).to_le_bytes());
        message.extend_from_slice(state_bytes);
        
        // Adiciona mapeamento de player_index -> peer_id para cada peer (não o host)
        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                message.push(player.player_index as u8);
                message.extend_from_slice(peer_id.0.as_bytes()); // UUID = 16 bytes
            }
        }
        
        let message_box = message.into_boxed_slice();
        
        // GameStart é crítico — enviar via canal confiável
        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                socket.channel_mut(RELIABLE_CHANNEL).send(message_box.clone(), peer_id);
            }
        }
        
        log(&format!("[LOBBY] Sent GameStart to {} peers (reliable)", self.lobby_players.len() - 1));
    }
    
    /// Cria entidades para todos os jogadores no lobby
    fn spawn_all_players(&mut self) {
        use crate::entity::Entity;
        use crate::math::Vec2;
        
        // Remove entidades de jogadores existentes (mas mantém a bola e outras entidades)
        self.game_state.entities.retain(|e| e.controller_id.is_none());
        
        let field_w = self.field_width;
        let field_h = self.field_height;
        
        // Spawn positions para cada time (múltiplos jogadores por time)
        let team0_x = field_w * TEAM_SPAWN_X_FRACTION[0];
        let team1_x = field_w * TEAM_SPAWN_X_FRACTION[1];
        
        // Conta jogadores por time para posicionamento vertical
        let mut team0_count = 0;
        let mut team1_count = 0;
        
        for player in &self.lobby_players {
            if player.team == 0 { team0_count += 1; }
            else { team1_count += 1; }
        }
        
        let mut team0_spawned = 0;
        let mut team1_spawned = 0;
        
        for player in &self.lobby_players {
            let (x, y) = if player.team == 0 {
                let y = Self::calculate_spawn_y(team0_spawned, team0_count, field_h);
                team0_spawned += 1;
                (team0_x, y)
            } else {
                let y = Self::calculate_spawn_y(team1_spawned, team1_count, field_h);
                team1_spawned += 1;
                (team1_x, y)
            };
            
            let config = &self.peer_spawn_config;
            
            let entity_id = self.game_state.generate_entity_id();
            
            let mut entity = Entity::new_dynamic(
                entity_id,
                Vec2::new(x, y),
                config.radius,
                config.mass,
                1,           // c_group: todos os jogadores no grupo 1 (bit 0)
                0xFFFFFFFF,  // c_mask: colide com tudo
            );
            
            entity.set_controller(player.player_index);
            entity.set_color(TEAM_COLORS[player.team as usize]);
            entity.restitution = config.restitution;
            entity.acceleration = config.acceleration;
            entity.max_speed = config.max_speed;
            entity.damping = config.damping;
            
            self.game_state.add_entity(entity);
            
            log(&format!("[SPAWN] Player {} (entity_id={}) at ({:.0}, {:.0}), team {}", 
                player.player_index, entity_id, x, y, player.team));
        }
    }
    
    /// Calcula posição Y para spawn baseado em quantos jogadores no time
    fn calculate_spawn_y(index: usize, total: usize, field_height: f32) -> f32 {
        if total == 1 {
            field_height / 2.0
        } else {
            let margin = field_height * SPAWN_VERTICAL_MARGIN_RATIO;
            let available = field_height - 2.0 * margin;
            margin + (index as f32 / (total - 1) as f32) * available
        }
    }

    /// Define o input delay do GGRS (deve ser chamado ANTES de conectar)
    pub fn set_ggrs_input_delay(&mut self, frames: usize) {
        self.ggrs_input_delay = frames.min(20);
    }
    
    /// Retorna o input delay do GGRS configurado
    pub fn ggrs_input_delay(&self) -> usize {
        self.ggrs_input_delay
    }

    /// Inicia a sessão GGRS como HOST (star topology: host é o nó central)
    fn start_session_as_host(&mut self, _peers: Vec<PeerId>) -> Result<(), GgrsError> {
        let socket = self.socket.as_mut().ok_or(GgrsError::InvalidRequest {
            info: "No socket available".to_string(),
        })?;
        
        // Take the unreliable channel (CH0) for GGRS — socket retains CH1 for lobby
        let unreliable_ch = socket.take_channel(UNRELIABLE_CHANNEL).map_err(|_| {
            GgrsError::InvalidRequest { info: "Failed to take unreliable channel".to_string() }
        })?;

        let num_players = self.lobby_players.len();
        self.local_handle = Some(0); // Host é sempre player 0
        
        let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
            .with_num_players(num_players)
            .with_max_prediction_window(GGRS_MAX_PREDICTION_WINDOW)
            .expect("Invalid prediction window")
            .with_fps(GGRS_FPS)
            .expect("Invalid FPS")
            .with_input_delay(self.ggrs_input_delay);

        // Adiciona jogador local (host = 0)
        builder = builder
            .add_player(PlayerType::Local, 0)
            .expect("Failed to add local player");

        // Adiciona jogadores remotos
        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                builder = builder
                    .add_player(PlayerType::Remote(peer_id), player.player_index)
                    .expect("Failed to add remote player");
            }
        }

        // Star topology: host wraps the unreliable channel to relay messages between peers
        let star_socket = StarSocket::new_host(unreliable_ch);
        let session = builder.start_p2p_session(star_socket)?;
        self.session = Some(session);

        log(&format!("[GGRS] Host started STAR session with {} players (unreliable CH0)", num_players));
        Ok(())
    }
    
    /// Inicia a sessão GGRS como PEER (star topology: peer roteia via host)
    /// Usa self.lobby_players como fonte da verdade (sincronizado via GameStart)
    fn start_session_as_peer(&mut self, num_players: usize) -> Result<(), GgrsError> {
        let socket = self.socket.as_mut().ok_or(GgrsError::InvalidRequest {
            info: "No socket available".to_string(),
        })?;
        
        // Take the unreliable channel (CH0) for GGRS — socket retains CH1 for lobby
        let unreliable_ch = socket.take_channel(UNRELIABLE_CHANNEL).map_err(|_| {
            GgrsError::InvalidRequest { info: "Failed to take unreliable channel".to_string() }
        })?;

        let local_handle = self.local_handle.ok_or(GgrsError::InvalidRequest {
            info: "No local handle assigned".to_string(),
        })?;
        
        // Star topology: peer needs host PeerId for relay routing
        let host_peer = self.host_peer_id.ok_or(GgrsError::InvalidRequest {
            info: "Host PeerId not known for star topology".to_string(),
        })?;
        
        let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
            .with_num_players(num_players)
            .with_max_prediction_window(GGRS_MAX_PREDICTION_WINDOW)
            .expect("Invalid prediction window")
            .with_fps(GGRS_FPS)
            .expect("Invalid FPS")
            .with_input_delay(self.ggrs_input_delay);

        // Itera sobre lobby_players (fonte da verdade) - igual ao host
        for player in &self.lobby_players {
            if player.player_index == local_handle {
                // Sou eu - adiciona como Local
                builder = builder
                    .add_player(PlayerType::Local, player.player_index)
                    .expect("Failed to add local player");
                log(&format!("[GGRS] Added LOCAL player {}", player.player_index));
            } else if let Some(peer_id) = player.peer_id {
                // Outro jogador com PeerId conhecido - adiciona como Remote
                builder = builder
                    .add_player(PlayerType::Remote(peer_id), player.player_index)
                    .expect("Failed to add remote player");
                log(&format!("[GGRS] Added REMOTE player {} -> {:?}", player.player_index, peer_id));
            } else {
                // Não deveria acontecer - todos os peer_ids devem estar preenchidos
                log(&format!("[ERROR] Player {} has no peer_id!", player.player_index));
                return Err(GgrsError::InvalidRequest {
                    info: format!("Player {} has no peer_id", player.player_index),
                });
            }
        }

        // Star topology: peer wraps the unreliable channel to route non-host messages through host
        let star_socket = StarSocket::new_peer(unreliable_ch, host_peer);
        let session = builder.start_p2p_session(star_socket)?;
        self.session = Some(session);

        log(&format!("[GGRS] Peer started STAR session as player {} with {} total players (unreliable CH0)", 
            local_handle, num_players));
        Ok(())
    }

    /// Avança o jogo com o input local
    /// Retorna informação sobre o estado da sincronização para ajuste de timing
    pub fn advance_game(&mut self, local_input: u8) -> Result<AdvanceResult, String> {
        if self.state != ConnectionState::Connected {
            return Err("Not connected".to_string());
        }

        let session = self.session.as_mut().ok_or("No session")?;
        let local_handle = self.local_handle.ok_or("No local handle")?;

        // Adiciona input local
        session
            .add_local_input(local_handle, local_input)
            .map_err(|e| format!("Failed to add input: {:?}", e))?;

        // Rastreia se houve rollback neste frame
        let mut had_rollback = false;
        let mut rollback_frames = 0u8;

        // Processa frame
        match session.advance_frame() {
            Ok(requests) => {
                for request in requests {
                    match request {
                        GgrsRequest::SaveGameState { cell, frame } => {
                            let state_bytes = self.game_state.serialize();
                            let checksum = Some(self.game_state.checksum() as u128);
                            cell.save(frame, Some(state_bytes), checksum);
                        }
                        GgrsRequest::LoadGameState { cell, frame } => {
                            // Rollback detectado!
                            had_rollback = true;
                            let current_frame = self.game_state.tick as i32;
                            rollback_frames = (current_frame - frame).max(0) as u8;
                            
                            if let Some(state_bytes) = cell.load() {
                                self.game_state = GameState::deserialize(&state_bytes);
                            }
                        }
                        GgrsRequest::AdvanceFrame { inputs } => {
                            // LOG ESTRATÉGICO: Primeiro frame processado pelo GGRS
                            if !self.first_frame_processed {
                                self.first_frame_processed = true;
                                log(&format!("[TIMING] FIRST_FRAME t={:.2}ms tick={} is_host={}", 
                                    now_ms(), self.game_state.tick, self.is_host));
                            }
                            
                            let mut frame_input = FrameInput::new();
                            for (player_idx, (input, status)) in inputs.iter().enumerate() {
                                match status {
                                    InputStatus::Confirmed | InputStatus::Predicted => {
                                        frame_input.set_input(player_idx, GameInput::new(*input));
                                    }
                                    InputStatus::Disconnected => {
                                        frame_input.set_input(player_idx, GameInput::default());
                                    }
                                }
                            }
                            // Salva os últimos inputs para extrapolação visual
                            self.last_inputs = frame_input;
                            advance_frame_with_script(
                                &mut self.game_state,
                                &frame_input,
                                self.game_script.as_deref(),
                                self.local_handle.map(|h| h as usize),
                            );
                        }
                    }
                }
                
                // Atualiza estatísticas de rollback
                if had_rollback {
                    self.net_stats.rollback_count += 1;
                    self.net_stats.last_rollback_frame = self.game_state.tick as i32;
                    if rollback_frames > self.net_stats.max_rollback_frames {
                        self.net_stats.max_rollback_frames = rollback_frames;
                    }
                    return Ok(AdvanceResult::Rollback(rollback_frames));
                }
                
                return Ok(AdvanceResult::Advanced);
            }
            Err(GgrsError::PredictionThreshold) => {
                return Ok(AdvanceResult::WaitingForPeer);
            }
            Err(GgrsError::NotSynchronized) => {
                self.state = ConnectionState::Disconnected;
                return Err("Connection lost - not synchronized".to_string());
            }
            Err(GgrsError::SpectatorTooFarBehind) => {
                self.state = ConnectionState::Disconnected;
                return Err("Connection lost - too far behind".to_string());
            }
            Err(e) => {
                return Err(format!("GGRS error: {:?}", e));
            }
        }
    }

    /// Retorna o estado atual do jogo
    pub fn game_state(&self) -> &GameState {
        &self.game_state
    }

    /// Retorna os últimos inputs conhecidos de todos os jogadores
    pub fn last_inputs(&self) -> FrameInput {
        self.last_inputs
    }

    /// Retorna o estado da conexão
    pub fn connection_state(&self) -> ConnectionState {
        self.state
    }

    /// Retorna se somos o host (player 0)
    pub fn is_host(&self) -> bool {
        self.is_host
    }

    /// Retorna o handle do jogador local
    pub fn local_player_handle(&self) -> Option<PlayerHandle> {
        self.local_handle
    }

    /// Retorna mensagem de erro, se houver
    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }

    /// Desconecta da sessão
    pub fn disconnect(&mut self) {
        self.session = None;
        self.socket = None;
        self.state = ConnectionState::Disconnected;
        self.local_handle = None;
        self.lobby_players.clear();
        self.error_message = None;
        self.first_frame_processed = false;
        self.lobby_join_sent_at = 0.0;
        self.lobby_target_peers.clear();
        self.host_peer_id = None;
    }
    
    /// Retorna o ping (RTT) médio em milissegundos para todos os peers remotos
    /// Retorna None se não estiver conectado ou se não houver stats disponíveis
    pub fn get_ping(&self) -> Option<u128> {
        let session = self.session.as_ref()?;
        let local_handle = self.local_handle?;
        
        // Coleta pings de todos os peers remotos
        let mut pings = Vec::new();
        let num_players = self.lobby_players.len();
        
        for handle in 0..num_players {
            // Pula nosso próprio handle (jogador local)
            if handle == local_handle {
                continue;
            }
            
            // Tenta obter network stats do GGRS
            if let Ok(stats) = session.network_stats(handle) {
                // O GGRS retorna ping em microssegundos, convertemos para ms
                let ping_ms = stats.ping / 1000;
                pings.push(ping_ms);
            }
        }
        
        // Retorna a média dos pings (ou None se não há peers)
        if pings.is_empty() {
            None
        } else {
            let avg = pings.iter().sum::<u128>() / pings.len() as u128;
            Some(avg)
        }
    }
    
    /// Retorna estatísticas de rede (rollbacks, ping, etc.)
    pub fn get_net_stats(&self) -> NetworkStats {
        let mut stats = self.net_stats;
        
        // Atualiza ping atual (média de todos os peers)
        if let Some(ping) = self.get_ping() {
            stats.ping_ms = ping as u32;
        }
        
        // Obtém frames preditos do GGRS se disponível
        // Usa o máximo de local_frames_behind entre todos os peers
        if let Some(session) = &self.session {
            if let Some(local_handle) = self.local_handle {
                let mut max_frames_behind = 0u8;
                let num_players = self.lobby_players.len();
                
                for handle in 0..num_players {
                    // Pula nosso próprio handle (jogador local)
                    if handle == local_handle {
                        continue;
                    }
                    
                    if let Ok(ggrs_stats) = session.network_stats(handle) {
                        // local_frames_behind é quantos frames estamos atrás do peer
                        // Isso indica o "lag" percebido
                        let frames_behind = ggrs_stats.local_frames_behind as u8;
                        if frames_behind > max_frames_behind {
                            max_frames_behind = frames_behind;
                        }
                    }
                }
                
                stats.predicted_frames = max_frames_behind;
            }
        }
        
        stats
    }
    
    /// Atualiza as configurações do jogo (chamado quando um stadium é carregado)
    pub fn update_game_config(
        &mut self,
        walls: FieldWalls,
    ) {
        self.field_width = walls.field_width;
        self.field_height = walls.field_height;
        self.walls = walls.clone();
        
        // Recria o estado do jogo com as novas paredes
        self.game_state = GameState::new();
        self.game_state.field = walls;
    }
    
    /// Sincroniza o estado do jogo do modo offline para o modo online
    /// Deve ser chamado antes de conectar para garantir que as entidades existam
    pub fn sync_game_state(&mut self, state: &GameState) {
        self.game_state = state.clone();
    }
}

/// Handshake inicial entre peers
#[derive(Debug, Clone)]
pub struct HandshakeMessage {
    pub player_name: String,
    pub protocol_version: u32,
    pub ready: bool,
}

impl HandshakeMessage {
    pub fn new(player_name: String) -> Self {
        Self {
            player_name,
            protocol_version: 1,
            ready: false,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        // Formato simples: version(4) + name_len(4) + name + ready(1)
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&self.protocol_version.to_le_bytes());
        bytes.extend_from_slice(&(self.player_name.len() as u32).to_le_bytes());
        bytes.extend_from_slice(self.player_name.as_bytes());
        bytes.push(if self.ready { 1 } else { 0 });
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 9 {
            return None;
        }
        
        let protocol_version = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let name_len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        
        if bytes.len() < 8 + name_len + 1 {
            return None;
        }
        
        let player_name = String::from_utf8_lossy(&bytes[8..8 + name_len]).to_string();
        let ready = bytes[8 + name_len] == 1;
        
        Some(Self {
            player_name,
            protocol_version,
            ready,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handshake_serialization() {
        let msg = HandshakeMessage::new("TestPlayer".to_string());
        let bytes = msg.to_bytes();
        let restored = HandshakeMessage::from_bytes(&bytes).unwrap();
        
        assert_eq!(msg.player_name, restored.player_name);
        assert_eq!(msg.protocol_version, restored.protocol_version);
        assert_eq!(msg.ready, restored.ready);
    }
}
