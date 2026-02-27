//! Networking via Matchbox para WebRTC P2P.
//! 
//! Este módulo gerencia:
//! - Conexão com servidor de sinalização
//! - Estabelecimento de conexão P2P via WebRTC
//! - Integração do socket com a sessão GGRS

use crate::game_state::{advance_frame, FrameInput, GameState};
use crate::physics::{BallConfig, FieldWalls, PlayerConfig, PlayerInput};

use std::collections::HashMap;

use ggrs::{
    Config, GgrsError, GgrsRequest, InputStatus, P2PSession, PlayerHandle, PlayerType,
    SessionBuilder, SessionState,
};
use matchbox_socket::{PeerId, WebRtcSocket};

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
    /// Aguardando peer
    WaitingForPeer,
    /// Estabelecendo conexão P2P
    EstablishingP2P,
    /// Sincronizando com peer
    Synchronizing,
    /// Conectado e jogando
    Connected,
    /// Erro de conexão
    Error,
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
    
    /// Número de jogadores esperados
    num_players: usize,
    
    /// Se somos o "host" (player 0)
    is_host: bool,
    
    /// Configuração do jogador
    player_config: PlayerConfig,
    
    /// Configuração da bola
    ball_config: BallConfig,
    
    /// Dimensões do campo
    field_width: f32,
    field_height: f32,
}

impl Default for NetworkManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkManager {
    pub fn new() -> Self {
        let player_config = PlayerConfig::default();
        let ball_config = BallConfig::default();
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
            num_players: 2,
            is_host: false,
            player_config,
            ball_config,
            field_width,
            field_height,
        }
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
        
        log::info!("Connecting to signaling server: {}", full_url);
        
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
                        log::info!("Session synchronized! Starting game.");
                        self.state = ConnectionState::Connected;
                    }
                }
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
                    log::info!("Peer connected! Starting session...");
                    self.state = ConnectionState::EstablishingP2P;
                    
                    // Determina quem é o host (peer com ID menor)
                    let local_id = socket.id().expect("Should have local ID");
                    let remote_id = connected_peers[0];
                    self.is_host = local_id < remote_id;
                    
                    log::info!("Local ID: {:?}, Remote ID: {:?}, Is host: {}", 
                        local_id, remote_id, self.is_host);
                    
                    // Inicia sessão GGRS
                    if let Err(e) = self.start_session(connected_peers) {
                        log::error!("Failed to start session: {:?}", e);
                        self.state = ConnectionState::Error;
                        self.error_message = Some(format!("Failed to start session: {:?}", e));
                    } else {
                        self.state = ConnectionState::Synchronizing;
                    }
                }
            }
            ConnectionState::Connected => {
                // Verifica desconexões
                if connected_peers.is_empty() {
                    log::warn!("Peer disconnected!");
                    self.state = ConnectionState::Disconnected;
                    self.session = None;
                }
            }
            _ => {}
        }

        self.state
    }

    /// Inicia a sessão GGRS com os peers conectados
    fn start_session(&mut self, peers: Vec<PeerId>) -> Result<(), GgrsError> {
        let socket = self.socket.take().ok_or(GgrsError::InvalidRequest {
            info: "No socket available".to_string(),
        })?;

        let local_handle = if self.is_host { 0 } else { 1 };
        let remote_handle = if self.is_host { 1 } else { 0 };

        let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
            .with_num_players(self.num_players)
            .with_max_prediction_window(8)
            .expect("Invalid prediction window")
            .with_fps(60)
            .expect("Invalid FPS")
            .with_input_delay(2);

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
        self.game_state = GameState::new(
            self.num_players,
            &self.player_config,
            &self.ball_config,
            self.field_width,
            self.field_height,
        );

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
                        GgrsRequest::LoadGameState { cell, frame: _ } => {
                            if let Some(state_bytes) = cell.load() {
                                self.game_state = GameState::deserialize(&state_bytes);
                            }
                        }
                        GgrsRequest::AdvanceFrame { inputs } => {
                            let mut frame_input = FrameInput::new();
                            for (player_idx, (input, status)) in inputs.iter().enumerate() {
                                match status {
                                    InputStatus::Confirmed | InputStatus::Predicted => {
                                        frame_input.set_input(player_idx, PlayerInput::new(*input));
                                    }
                                    InputStatus::Disconnected => {
                                        frame_input.set_input(player_idx, PlayerInput::default());
                                    }
                                }
                            }
                            // Salva os últimos inputs para extrapolação visual
                            self.last_inputs = frame_input;
                            advance_frame(
                                &mut self.game_state,
                                &frame_input,
                                &self.walls,
                                &self.player_config,
                                &self.ball_config,
                            );
                        }
                    }
                }
            }
            Err(GgrsError::PredictionThreshold) => {
                // Aguardando inputs remotos - não é erro fatal
                log::debug!("Waiting for remote inputs...");
            }
            Err(e) => {
                return Err(format!("GGRS error: {:?}", e));
            }
        }

        // Processa eventos
        for event in session.events() {
            log::debug!("GGRS Event: {:?}", event);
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

    /// Desconecta da sessão
    pub fn disconnect(&mut self) {
        self.session = None;
        self.socket = None;
        self.state = ConnectionState::Disconnected;
        self.local_handle = None;
        self.peer_handles.clear();
        self.error_message = None;
    }
    
    /// Atualiza as configurações do jogo (chamado quando um stadium é carregado)
    pub fn update_game_config(
        &mut self,
        walls: FieldWalls,
        player_config: PlayerConfig,
        ball_config: BallConfig,
    ) {
        self.walls = walls;
        self.player_config = player_config;
        self.ball_config = ball_config;
        self.field_width = self.walls.field_width;
        self.field_height = self.walls.field_height;
        
        // Recria o estado do jogo com as novas configurações
        self.game_state = GameState::new(
            self.num_players,
            &self.player_config,
            &self.ball_config,
            self.field_width,
            self.field_height,
        );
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
