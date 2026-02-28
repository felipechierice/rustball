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
use matchbox_socket::{PeerId, WebRtcSocket};

// Função auxiliar para logging no console do navegador
fn log(s: &str) {
    web_sys::console::log_1(&s.into());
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
    
    /// Se somos o "host" (player 0)
    is_host: bool,
    
    /// PeerId do peer remoto (para enviar mensagens)
    remote_peer_id: Option<PeerId>,
    
    /// Buffer para receber estado do jogo (late join)
    pending_game_state: Option<Vec<u8>>,
    
    /// Se já enviamos o estado do jogo para o peer
    game_state_sent: bool,
    
    // TODO: Remover configs hardcoded - usar Entity properties
    // player_config: PlayerConfig,
    // ball_config: BallConfig,
    
    /// Dimensões do campo (deprecado, usar field.field_width/height)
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
            remote_peer_id: None,
            pending_game_state: None,
            game_state_sent: false,
            field_width,
            field_height,
            local_username: String::from("Player"),
            net_stats: NetworkStats::default(),
            ggrs_input_delay: 0, // Sem delay adicional por padrão
            game_script: None,
        }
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
    pub fn set_local_username(&mut self, username: String) {
        self.local_username = username.clone();
        // TODO: Refatorar para usar sistema de entidades genéricas
        // As entidades controláveis não têm mais campo "username" hardcoded
        /*
        if let Some(handle) = self.local_handle {
            let idx = handle as usize;
            if idx < self.game_state.entities.len() {
                // Precisaríamos de um campo metadata ou custom_properties na Entity
            }
        }
        */
    }

    /// Conecta ao servidor de sinalização
    /// 
    /// # Arguments
    /// * `signaling_url` - URL do servidor de sinalização (ex: "wss://matchbox.example.com/rustball")
    /// * `room_id` - ID da sala para matchmaking
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.state = ConnectionState::Connecting;
        
        // Constrói URL com room ID
        let full_url = format!("{}/{}", signaling_url, room_id);
        
        // Cria o socket WebRTC
        let (socket, loop_fut) = WebRtcSocket::new_reliable(&full_url);
        
        // O loop do socket precisa rodar em background
        wasm_bindgen_futures::spawn_local(async move {
            let _ = loop_fut.await;
        });
        
        self.socket = Some(socket);
        self.state = ConnectionState::WaitingForPeer;
        
        Ok(())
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
                        log("GGRS session running - Connected!");
                    }
                }
                
                // Verifica se a sessão GGRS detectou desconexão
                // O GGRS marca a sessão como não-Running quando perde conexão
                if self.state == ConnectionState::Connected {
                    match session.current_state() {
                        SessionState::Running => {
                            // Tudo OK
                        }
                        SessionState::Synchronizing => {
                            // Ainda sincronizando, pode acontecer após reconexão
                            log("GGRS re-synchronizing...");
                            self.state = ConnectionState::Synchronizing;
                        }
                    }
                }
            } else {
                // Sessão foi perdida
                log("GGRS session lost!");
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
                    
                    // Determina quem é o host (peer com ID menor)
                    let local_id = socket.id().expect("Should have local ID");
                    let remote_id = connected_peers[0];
                    self.is_host = local_id < remote_id;
                    self.remote_peer_id = Some(remote_id);
                    
                    log(&format!("Peer conectado! is_host={}", self.is_host));
                    
                    // Passa para a fase de sincronização de estado
                    if self.is_host {
                        // HOST: Adiciona o jogador 2 (peer) antes de enviar o estado
                        self.spawn_player_for_peer();
                        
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
                        // Log de debug: verificar entidades antes de enviar
                        log(&format!("DEBUG: Estado antes de enviar - {} entidades:", 
                            self.game_state.entities.len()));
                        for (i, e) in self.game_state.entities.iter().enumerate() {
                            log(&format!("  Entity {}: id={}, pos=({:.1},{:.1}), controller={:?}, color={:#X}", 
                                i, e.id, e.pos.x, e.pos.y, e.controller_id, e.color));
                        }
                        
                        let state_bytes = self.game_state.serialize();
                        
                        // Protocolo: [MSG_TYPE:1][TICK:4][STATE_LEN:4][STATE:...]
                        let mut message = Vec::with_capacity(9 + state_bytes.len());
                        message.push(0x01); // MSG_TYPE: GameState sync
                        message.extend_from_slice(&(self.game_state.tick as u32).to_le_bytes());
                        message.extend_from_slice(&(state_bytes.len() as u32).to_le_bytes());
                        message.extend_from_slice(&state_bytes);
                        
                        // Envia via canal confiável do Matchbox
                        socket.send(message.into_boxed_slice(), remote_id);
                        log(&format!("Host enviou estado do jogo (tick={}, {} bytes)", 
                            self.game_state.tick, state_bytes.len()));
                        
                        self.game_state_sent = true;
                    }
                }
                
                // Aguarda confirmação do peer (ou timeout)
                // Por simplicidade, vamos direto para iniciar sessão após enviar
                // O peer vai receber e aplicar antes de iniciar sua sessão
                for (peer_id, message) in socket.receive() {
                    if message.len() >= 1 && message[0] == 0x02 {
                        // MSG_TYPE: ACK do peer
                        log("Host recebeu ACK do peer, iniciando GGRS...");
                        
                        // Inicia sessão GGRS
                        if let Err(e) = self.start_session(vec![peer_id]) {
                            self.state = ConnectionState::Error;
                            self.error_message = Some(format!("Failed to start session: {:?}", e));
                        } else {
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
                            
                            log(&format!("Peer recebeu estado do jogo (tick={}, {} bytes)", 
                                tick, state_len));
                            
                            // Log de debug: verificar entidades recebidas
                            log(&format!("DEBUG: Estado recebido - {} entidades:", 
                                self.game_state.entities.len()));
                            for (i, e) in self.game_state.entities.iter().enumerate() {
                                log(&format!("  Entity {}: id={}, pos=({:.1},{:.1}), controller={:?}, color={:#X}", 
                                    i, e.id, e.pos.x, e.pos.y, e.controller_id, e.color));
                            }
                            
                            // Envia ACK para o host
                            let ack = vec![0x02u8]; // MSG_TYPE: ACK
                            socket.send(ack.into_boxed_slice(), peer_id);
                            
                            // Inicia sessão GGRS
                            if let Err(e) = self.start_session(vec![peer_id]) {
                                self.state = ConnectionState::Error;
                                self.error_message = Some(format!("Failed to start session: {:?}", e));
                            } else {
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
                    log("All peers disconnected!");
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

        // Parâmetros otimizados:
        // - max_prediction_window: 12 frames (~200ms) permite latências maiores sem travar
        // - input_delay: configurável pelo usuário (0 = mais responsivo, mais rollbacks)
        log(&format!("Iniciando sessão GGRS com input_delay={}", self.ggrs_input_delay));
        
        // TODO: Calcular num_players dinamicamente de game_state.entities com controller_id
        let num_players = 2; // Hardcoded por hora
        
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
    pub fn advance_game(&mut self, local_input: u8) -> Result<(), String> {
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
                }
            }
            Err(GgrsError::PredictionThreshold) => {
                // Aguardando inputs remotos - não é erro fatal
                // Isso acontece quando estamos muito à frente do peer remoto
            }
            Err(GgrsError::NotSynchronized) => {
                // Conexão perdida ou dessincronizada
                log("GGRS: Not synchronized - connection may be lost");
                self.state = ConnectionState::Disconnected;
                return Err("Connection lost - not synchronized".to_string());
            }
            Err(GgrsError::SpectatorTooFarBehind) => {
                // Spectador ficou muito para trás
                log("GGRS: Spectator too far behind");
                self.state = ConnectionState::Disconnected;
                return Err("Connection lost - too far behind".to_string());
            }
            Err(e) => {
                log(&format!("GGRS error: {:?}", e));
                return Err(format!("GGRS error: {:?}", e));
            }
        }

        // Processa eventos
        for _event in session.events() {
        }

        Ok(())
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
    /// O host chama isso quando um peer conecta para adicionar o P2 ao estado
    fn spawn_player_for_peer(&mut self) {
        use crate::entity::Entity;
        use crate::math::Vec2;
        use crate::physics::collision_groups::{C_ALL, C_GROUP_1};
        
        // Verifica se P2 já existe
        let p2_exists = self.game_state.entities.iter().any(|e| e.controller_id == Some(1));
        
        if !p2_exists {
            // Cria Player 2 (azul, lado direito)
            let mut player2 = Entity::new_dynamic(
                1,                          // id
                Vec2::new(640.0, 200.0),    // posição inicial lado direito
                15.0,                        // radius
                1.0,                         // mass
                C_GROUP_1,                   // collision group (players)
                C_ALL,                       // collision mask (colide com tudo)
            );
            player2.set_controller(1);       // Controlado pelo player 2
            player2.set_color(0x3333FFFF);   // Azul
            
            self.game_state.entities.push(player2);
            log(&format!("Host spawnou Player 2 para o peer (total entities: {})", 
                self.game_state.entities.len()));
        } else {
            log("Player 2 já existe, não precisa spawnar");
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
                // log(&format!("Ping obtido: {}ms (raw: {}μs)", ping_ms, stats.ping));
                Some(ping_ms)
            },
            Err(e) => {
                // log(&format!("Erro ao obter ping: {:?}", e));
                None
            }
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
                stats.predicted_frames = ggrs_stats.send_queue_len as u8;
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
