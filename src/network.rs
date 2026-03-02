//! Networking via Matchbox para WebRTC P2P.
//! 
//! Este módulo gerencia:
//! - Conexão com servidor de sinalização
//! - Estabelecimento de conexão P2P via WebRTC
//! - Integração do socket com a sessão GGRS
//! - Suporte a "late join" (jogadores entrando em partidas em andamento)

use crate::game_state::{advance_frame_with_script, FrameInput, GameState};
use crate::physics::{FieldWalls, GameInput};

use std::collections::HashMap;

use ggrs::{
    Config, GgrsError, GgrsRequest, InputStatus, P2PSession, PlayerHandle, PlayerType,
    SessionBuilder, SessionState,
};
use matchbox_socket::{PeerId, WebRtcSocket, WebRtcSocketBuilder, RtcIceServerConfig};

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

/// Estado da conexão de rede
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    /// Desconectado
    Disconnected,
    /// Conectando ao servidor de sinalização
    Connecting,
    /// Aguardando peer (host roda o jogo sozinho)
    WaitingForPeer,
    /// Estabelecendo conexão P2P
    EstablishingP2P,
    /// Host enviando estado do jogo para o peer (late join sync)
    SendingGameState,
    /// Peer recebendo estado do jogo do host (late join sync)
    ReceivingGameState,
    /// Sincronizando com peer (GGRS handshake)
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

/// Configuração de spawn para novos jogadores (late join)
/// Define como uma nova entidade controlável é criada quando um peer conecta
#[derive(Debug, Clone)]
pub struct PeerSpawnConfig {
    /// ID da entidade a criar
    pub entity_id: u32,
    /// Posição inicial X
    pub x: f32,
    /// Posição inicial Y
    pub y: f32,
    /// Raio da entidade
    pub radius: f32,
    /// Massa da entidade
    pub mass: f32,
    /// Cor em formato RGBA hex (0xRRGGBBAA)
    pub color: u32,
    /// ID do controlador (deve ser diferente do host)
    pub controller_id: usize,
    /// Grupo de colisão (bitmask)
    pub c_group: u32,
    /// Máscara de colisão (bitmask)
    pub c_mask: u32,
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
            entity_id: 1,
            x: 640.0,
            y: 200.0,
            radius: 15.0,
            mass: 1.0,
            color: 0x3333FFFF,
            controller_id: 1,
            c_group: 2,   // bit 1
            c_mask: 11,   // bits 0,1,3 = players + paredes externas
            acceleration: 0.1,
            max_speed: 5.0,
            damping: 0.96,
        }
    }
}

/// Gerenciador de rede com Matchbox
pub struct NetworkManager {
    /// Socket WebRTC
    socket: Option<WebRtcSocket>,
    
    /// Sessão GGRS P2P
    session: Option<P2PSession<MatchboxGgrsConfig>>,
    
    /// Estado atual da conexão
    state: ConnectionState,
    
    /// Handle do jogador local
    local_handle: Option<PlayerHandle>,
    
    /// PeerIds conectados mapeados para handles
    peer_handles: HashMap<PeerId, PlayerHandle>,
    
    /// Estado do jogo
    game_state: GameState,
    
    /// Paredes do campo
    walls: FieldWalls,
    
    /// Últimos inputs conhecidos de todos os jogadores (para extrapolação)
    last_inputs: FrameInput,
    
    /// Canal para receber mensagens de erro
    error_message: Option<String>,
    
    /// Número de jogadores esperados (deprecado, usar game_state.entities)
    _num_players: usize,
    
    /// Se somos o "host" (player 0) - definido baseado em quem criou a sala
    is_host: bool,
    
    /// Se criamos a sala (vs entrar em sala existente)
    /// Isso garante que o criador seja sempre o host, independente de IDs do WebRTC
    is_room_creator: bool,
    
    /// PeerId do peer remoto (para enviar mensagens)
    remote_peer_id: Option<PeerId>,
    
    /// Buffer para receber estado do jogo (late join)
    pending_game_state: Option<Vec<u8>>,
    
    /// Se já enviamos o estado do jogo para o peer
    game_state_sent: bool,
    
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
    
    /// Configuração de spawn para peers (late join)
    peer_spawn_config: PeerSpawnConfig,
    
    /// Flag para indicar se já processamos o primeiro frame online
    first_frame_processed: bool,
    
    /// Último tick recebido do host (para peers se sincronizarem)
    /// O host usa isso para enviar seu tick, peers usam para comparar
    #[allow(dead_code)]
    host_tick_reference: u32,
    
    /// Contador para envio periódico de sync (host envia a cada N ticks)
    #[allow(dead_code)]
    sync_send_counter: u32,
    
    /// Diferença de ticks detectada (positivo = peer atrasado, negativo = peer adiantado)
    #[allow(dead_code)]
    tick_drift: i32,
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
            peer_handles: HashMap::new(),
            game_state: GameState::default(),
            walls: FieldWalls::new(),
            last_inputs: FrameInput::new(),
            error_message: None,
            _num_players: 2, // Deprecado
            is_host: false,
            is_room_creator: false,
            remote_peer_id: None,
            pending_game_state: None,
            game_state_sent: false,
            field_width,
            field_height,
            local_username: String::from("Player"),
            net_stats: NetworkStats::default(),
            ggrs_input_delay: 0, // Sem delay adicional por padrão
            game_script: None,
            peer_spawn_config: PeerSpawnConfig::default(),
            first_frame_processed: false,
            host_tick_reference: 0,
            sync_send_counter: 0,
            tick_drift: 0,
        }
    }
    
    /// Configura o spawn de peer (late join)
    /// Chamado pelo JS com base nas configurações do mapa
    pub fn set_peer_spawn_config(&mut self, entity_id: u32, x: f32, y: f32, 
                                  radius: f32, mass: f32, color: u32, controller_id: usize,
                                  c_group: u32, c_mask: u32, acceleration: f32, 
                                  max_speed: f32, damping: f32) {
        self.peer_spawn_config = PeerSpawnConfig {
            entity_id, x, y, radius, mass, color, controller_id, c_group, c_mask,
            acceleration, max_speed, damping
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
        self.is_room_creator = true;
        self.connect_internal(signaling_url, room_id).await
    }
    
    /// Entra em uma sala existente (somos o peer)
    /// 
    /// # Arguments
    /// * `signaling_url` - URL do servidor de sinalização
    /// * `room_id` - ID da sala para matchmaking
    pub async fn join_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.is_room_creator = false;
        self.connect_internal(signaling_url, room_id).await
    }

    /// Conecta ao servidor de sinalização (método interno)
    /// 
    /// # Arguments
    /// * `signaling_url` - URL do servidor de sinalização (ex: "wss://matchbox.example.com/rustball")
    /// * `room_id` - ID da sala para matchmaking
    async fn connect_internal(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.state = ConnectionState::Connecting;
        
        // Constrói URL com room ID
        let full_url = format!("{}/{}", signaling_url, room_id);
        
        // Configura servidores ICE (STUN/TURN) para atravessar NAT
        // STUN é suficiente para a maioria dos casos, TURN é necessário para NATs simétricos
        let ice_config = RtcIceServerConfig {
            urls: vec![
                // Servidores STUN públicos do Google
                "stun:stun.l.google.com:19302".to_string(),
                "stun:stun1.l.google.com:19302".to_string(),
                "stun:stun2.l.google.com:19302".to_string(),
                "stun:stun3.l.google.com:19302".to_string(),
                "stun:stun4.l.google.com:19302".to_string(),
                // Outros servidores STUN públicos como fallback
                "stun:stun.stunprotocol.org:3478".to_string(),
                "stun:stun.voip.blackberry.com:3478".to_string(),
            ],
            username: None,
            credential: None,
        };
        
        // Cria o socket WebRTC usando o builder com configuração ICE
        let (socket, loop_fut) = WebRtcSocketBuilder::new(&full_url)
            .ice_server(ice_config)
            .add_reliable_channel()
            .build();
        
        // O loop do socket precisa rodar em background
        wasm_bindgen_futures::spawn_local(async move {
            let _ = loop_fut.await;
        });
        
        self.socket = Some(socket);
        self.state = ConnectionState::WaitingForPeer;
        
        Ok(())
    }
    
    /// Conecta ao servidor de sinalização (método legado - assume criação de sala)
    /// @deprecated Use create_room ou join_room
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        // Por compatibilidade, assume que quem chama connect é o criador
        self.create_room(signaling_url, room_id).await
    }

    /// Atualiza o estado da rede (deve ser chamado a cada frame)
    pub fn update(&mut self) -> ConnectionState {
        // Se estamos sincronizando ou conectados, precisamos pollar a sessão GGRS
        // (o socket foi movido para dentro da sessão)
        if self.state == ConnectionState::Synchronizing || self.state == ConnectionState::Connected {
            if let Some(session) = &mut self.session {
                // Poll da sessão GGRS para processar mensagens de rede
                session.poll_remote_clients();
                
                if self.state == ConnectionState::Synchronizing {
                    if matches!(session.current_state(), SessionState::Running) {
                        self.state = ConnectionState::Connected;
                        // LOG ESTRATÉGICO: Momento exato da transição para Connected
                        log(&format!("[TIMING] CONNECTED! t={:.2}ms tick={} is_host={}", 
                            now_ms(), self.game_state.tick, self.is_host));
                    }
                }
                
                // Verifica se a sessão GGRS detectou desconexão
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
            return self.state;
        }
        
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return self.state,
        };

        // Processa atualizações de peers
        socket.update_peers();

        // Verifica novos peers conectados
        let connected_peers: Vec<PeerId> = socket
            .connected_peers()
            .collect();

        match self.state {
            ConnectionState::WaitingForPeer => {
                if !connected_peers.is_empty() {
                    self.state = ConnectionState::EstablishingP2P;
                    
                    // Host é quem CRIOU a sala, não baseado em IDs do WebRTC
                    // Isso garante que o criador sempre seja player 0 (vermelho)
                    self.is_host = self.is_room_creator;
                    self.remote_peer_id = Some(connected_peers[0]);
                    
                    // LOG ESTRATÉGICO: Momento do P2P estabelecido
                    log(&format!("[TIMING] P2P_ESTABLISHED t={:.2}ms is_host={} is_room_creator={}", 
                        now_ms(), self.is_host, self.is_room_creator));
                    
                    // Passa para a fase de sincronização de estado
                    if self.is_host {
                        // HOST: Adiciona o jogador 2 (peer) antes de enviar o estado
                        self.spawn_player_for_peer();
                        
                        // CRÍTICO: Reseta o tick para 0 para sincronização perfeita
                        self.game_state.tick = 0;
                        
                        self.state = ConnectionState::SendingGameState;
                        self.game_state_sent = false;
                    } else {
                        self.state = ConnectionState::ReceivingGameState;
                        self.pending_game_state = None;
                    }
                }
            }
            ConnectionState::SendingGameState => {
                // Host envia o estado atual do jogo para o peer
                if !self.game_state_sent {
                    if let Some(remote_id) = self.remote_peer_id {
                        let state_bytes = self.game_state.serialize();
                        
                        // Protocolo: [MSG_TYPE:1][TICK:4][STATE_LEN:4][STATE:...]
                        let mut message = Vec::with_capacity(9 + state_bytes.len());
                        message.push(0x01); // MSG_TYPE: GameState sync
                        message.extend_from_slice(&(self.game_state.tick as u32).to_le_bytes());
                        message.extend_from_slice(&(state_bytes.len() as u32).to_le_bytes());
                        message.extend_from_slice(&state_bytes);
                        
                        // Envia via canal confiável do Matchbox
                        socket.send(message.into_boxed_slice(), remote_id);
                        
                        // LOG ESTRATÉGICO: Host enviou estado e vai iniciar GGRS
                        log(&format!("[TIMING] HOST_SENT_STATE t={:.2}ms tick={}", now_ms(), self.game_state.tick));
                        
                        self.game_state_sent = true;
                        
                        // Host inicia GGRS imediatamente após enviar o estado
                        if let Err(_e) = self.start_session(vec![remote_id]) {
                            self.state = ConnectionState::Error;
                        } else {
                            // LOG ESTRATÉGICO: Host iniciou sessão GGRS
                            log(&format!("[TIMING] HOST_GGRS_STARTED t={:.2}ms", now_ms()));
                            self.state = ConnectionState::Synchronizing;
                        }
                        return self.state;
                    }
                }
            }
            ConnectionState::ReceivingGameState => {
                // Peer aguarda receber o estado do jogo do host
                for (peer_id, message) in socket.receive() {
                    if message.len() >= 9 && message[0] == 0x01 {
                        // MSG_TYPE: GameState sync
                        let tick = u32::from_le_bytes([message[1], message[2], message[3], message[4]]);
                        let state_len = u32::from_le_bytes([message[5], message[6], message[7], message[8]]) as usize;
                        
                        if message.len() >= 9 + state_len {
                            let state_bytes = &message[9..9 + state_len];
                            self.game_state = GameState::deserialize(state_bytes);
                            
                            // LOG ESTRATÉGICO: Peer recebeu estado
                            log(&format!("[TIMING] PEER_RECEIVED_STATE t={:.2}ms tick={}", now_ms(), tick));
                            
                            // Peer inicia GGRS imediatamente após receber o estado
                            if let Err(_e) = self.start_session(vec![peer_id]) {
                                self.state = ConnectionState::Error;
                            } else {
                                // LOG ESTRATÉGICO: Peer iniciou sessão GGRS
                                log(&format!("[TIMING] PEER_GGRS_STARTED t={:.2}ms", now_ms()));
                                self.state = ConnectionState::Synchronizing;
                            }
                            return self.state;
                        }
                    }
                }
            }
            ConnectionState::Connected => {
                // Verifica desconexões
                if connected_peers.is_empty() {
                    self.state = ConnectionState::Disconnected;
                    self.session = None;
                }
            }
            _ => {}
        }

        self.state
    }

    /// Define o input delay do GGRS (deve ser chamado ANTES de conectar)
    pub fn set_ggrs_input_delay(&mut self, frames: usize) {
        self.ggrs_input_delay = frames.min(20);
    }
    
    /// Retorna o input delay do GGRS configurado
    pub fn ggrs_input_delay(&self) -> usize {
        self.ggrs_input_delay
    }

    /// Inicia a sessão GGRS com os peers conectados
    fn start_session(&mut self, peers: Vec<PeerId>) -> Result<(), GgrsError> {
        let socket = self.socket.take().ok_or(GgrsError::InvalidRequest {
            info: "No socket available".to_string(),
        })?;

        let local_handle = if self.is_host { 0 } else { 1 };
        let remote_handle = if self.is_host { 1 } else { 0 };

        // Conta entidades controláveis para determinar número de jogadores
        let num_players = 2; // Fixo em 2 para P2P (host + peer)
        
        let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
            .with_num_players(num_players)
            .with_max_prediction_window(12)
            .expect("Invalid prediction window")
            .with_fps(60)
            .expect("Invalid FPS")
            .with_input_delay(self.ggrs_input_delay);

        // Adiciona jogador local
        builder = builder
            .add_player(PlayerType::Local, local_handle)
            .expect("Failed to add local player");

        // Adiciona jogador remoto usando PeerId diretamente
        builder = builder
            .add_player(PlayerType::Remote(peers[0]), remote_handle)
            .expect("Failed to add remote player");

        // Armazena mapeamentos
        self.local_handle = Some(local_handle);
        self.peer_handles.insert(peers[0], remote_handle);

        // Cria a sessão P2P usando o WebRtcSocket como NonBlockingSocket
        let session = builder.start_p2p_session(socket)?;

        self.session = Some(session);
        // NÃO resetar game_state aqui! O estado já foi sincronizado via late join
        // self.game_state = GameState::new(); // REMOVIDO - mantém estado transferido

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
    
    /// Spawna o jogador para o peer que está conectando (late join)
    /// O host chama isso quando um peer conecta para adicionar a entidade do peer ao estado
    /// Usa as configurações definidas em `peer_spawn_config`
    fn spawn_player_for_peer(&mut self) {
        use crate::entity::Entity;
        use crate::math::Vec2;
        
        let config = &self.peer_spawn_config;
        
        // Verifica se entidade com esse controller_id já existe
        let peer_exists = self.game_state.entities.iter()
            .any(|e| e.controller_id == Some(config.controller_id));
        
        if !peer_exists {
            let mut peer_entity = Entity::new_dynamic(
                config.entity_id,
                Vec2::new(config.x, config.y),
                config.radius,
                config.mass,
                config.c_group,
                config.c_mask,
            );
            peer_entity.set_controller(config.controller_id);
            peer_entity.set_color(config.color);
            
            // Aplica propriedades de física configuradas no mapa
            peer_entity.acceleration = config.acceleration;
            peer_entity.max_speed = config.max_speed;
            peer_entity.damping = config.damping;
            
            self.game_state.entities.push(peer_entity);
        }
    }

    /// Desconecta da sessão
    pub fn disconnect(&mut self) {
        self.session = None;
        self.socket = None;
        self.state = ConnectionState::Disconnected;
        self.local_handle = None;
        self.peer_handles.clear();
        self.error_message = None;
        self.remote_peer_id = None;
        self.pending_game_state = None;
        self.game_state_sent = false;
    }
    
    /// Retorna o ping (RTT) em milissegundos para o peer remoto
    /// Retorna None se não estiver conectado ou se não houver stats disponíveis
    pub fn get_ping(&self) -> Option<u128> {
        let session = self.session.as_ref()?;
        
        // Pega o handle do jogador remoto (o que não somos nós)
        let remote_handle = if self.is_host { 1 } else { 0 };
        
        // Tenta obter network stats do GGRS
        match session.network_stats(remote_handle) {
            Ok(stats) => {
                // O GGRS retorna ping em microssegundos, convertemos para ms
                let ping_ms = stats.ping / 1000;
                Some(ping_ms)
            },
            Err(_) => None
        }
    }
    
    /// Retorna estatísticas de rede (rollbacks, ping, etc.)
    pub fn get_net_stats(&self) -> NetworkStats {
        let mut stats = self.net_stats;
        
        // Atualiza ping atual
        if let Some(ping) = self.get_ping() {
            stats.ping_ms = ping as u32;
        }
        
        // Obtém frames preditos do GGRS se disponível
        if let Some(session) = &self.session {
            let remote_handle = if self.is_host { 1 } else { 0 };
            if let Ok(ggrs_stats) = session.network_stats(remote_handle) {
                // local_frames_behind é quantos frames estamos atrás do peer
                // Isso indica o "lag" percebido
                stats.predicted_frames = ggrs_stats.local_frames_behind as u8;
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
