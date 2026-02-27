//! Integração com GGRS (Good Game Rollback Simulator).
//! 
//! Este módulo implementa a configuração do GGRS e gerencia
//! sessões de jogo P2P com rollback determinístico.

use crate::game_state::{advance_frame, FrameInput, GameState, MAX_PLAYERS};
use crate::physics::{FieldWalls, PlayerInput};

use ggrs::{
    Config, GgrsError, GgrsEvent, GgrsRequest, InputStatus, P2PSession, PlayerHandle,
    PlayerType, SessionBuilder, SessionState, SyncTestSession,
};

/// Configuração do GGRS para nosso jogo
#[derive(Debug)]
pub struct RustballConfig;

impl Config for RustballConfig {
    /// Tipo do input - bitmask de 8 bits para teclas
    type Input = u8;
    
    /// Tipo do estado (não usado diretamente, GGRS trabalha com bytes)
    type State = Vec<u8>;
    
    /// Tipo do endereço de rede - string para WebRTC
    type Address = String;
}

/// Número máximo de frames de atraso de input permitido
pub const MAX_PREDICTION_FRAMES: usize = 8;

/// Intervalo entre verificações de checksum
pub const CHECKSUM_INTERVAL: u32 = 30;

/// Gerenciador de sessão GGRS
pub struct RollbackSession {
    /// Sessão P2P do GGRS
    session: P2PSession<RustballConfig>,
    
    /// Handle do jogador local
    local_handle: PlayerHandle,
    
    /// Estado atual do jogo
    game_state: GameState,
    
    /// Paredes do campo (imutáveis)
    walls: FieldWalls,
    
    /// Último input local enviado
    last_local_input: u8,
    
    /// Callbacks de eventos (para notificar JS)
    /// Mapeia tipo de evento -> callback
    event_log: Vec<RollbackEvent>,
}

/// Eventos de rollback para notificar a camada de renderização
#[derive(Debug, Clone)]
pub enum RollbackEvent {
    /// Sincronização completa com o peer
    Synchronized { peer_id: String },
    
    /// Rollback executado
    RolledBack { frames: usize },
    
    /// Dessincronização detectada
    Desync { frame: u32, local_checksum: u64, remote_checksum: u64 },
    
    /// Conexão interrompida
    Disconnected { peer_id: String },
    
    /// Waiting for input (muito atraso)
    WaitingForInput { frame: u32 },
}

impl RollbackSession {
    /// Cria uma nova sessão P2P
    /// 
    /// # Arguments
    /// * `num_players` - Número total de jogadores
    /// * `local_player_idx` - Índice do jogador local (0 ou 1 para 1v1)
    /// * `remote_addresses` - Endereços dos jogadores remotos
    pub fn new(
        num_players: usize,
        local_player_idx: usize,
        remote_addresses: Vec<String>,
    ) -> Result<Self, GgrsError> {
        let num_players = num_players.min(MAX_PLAYERS);
        
        let mut builder = SessionBuilder::<RustballConfig>::new()
            .with_num_players(num_players)
            .with_max_prediction_window(MAX_PREDICTION_FRAMES)
            .expect("Invalid prediction window")
            .with_fps(60)
            .expect("Invalid FPS")
            .with_input_delay(2); // 2 frames de input delay local
        
        let mut _local_handle = 0;
        let mut remote_idx = 0;
        
        for player_idx in 0..num_players {
            if player_idx == local_player_idx {
                builder = builder
                    .add_player(PlayerType::Local, player_idx)
                    .expect("Failed to add local player");
                _local_handle = player_idx;
            } else {
                let address = remote_addresses
                    .get(remote_idx)
                    .cloned()
                    .unwrap_or_else(|| format!("remote_{}", remote_idx));
                builder = builder
                    .add_player(PlayerType::Remote(address), player_idx)
                    .expect("Failed to add remote player");
                remote_idx += 1;
            }
        }
        
        // Nota: A sessão será iniciada quando o socket for conectado
        // Por enquanto retornamos um placeholder
        
        Err(GgrsError::InvalidRequest {
            info: "Session must be started with a socket".to_string(),
        })
    }

    /// Processa um frame do jogo
    pub fn advance(&mut self, local_input: u8) -> Result<Vec<RollbackEvent>, GgrsError> {
        self.last_local_input = local_input;
        self.event_log.clear();
        
        // Envia input local para o GGRS
        self.session
            .add_local_input(self.local_handle, local_input)?;
        
        // Processa requests do GGRS
        match self.session.advance_frame() {
            Ok(requests) => {
                for request in requests {
                    match request {
                        GgrsRequest::SaveGameState { cell, frame } => {
                            // Salva snapshot do estado
                            let state_bytes = self.game_state.serialize();
                            let checksum = if (frame as u32) % CHECKSUM_INTERVAL == 0 {
                                Some(self.game_state.checksum() as u128)
                            } else {
                                None
                            };
                            cell.save(frame, Some(state_bytes), checksum);
                        }
                        
                        GgrsRequest::LoadGameState { cell, frame: _ } => {
                            // Restaura estado do snapshot (rollback)
                            if let Some(state_bytes) = cell.load() {
                                self.game_state = GameState::deserialize(&state_bytes);
                            }
                        }
                        
                        GgrsRequest::AdvanceFrame { inputs } => {
                            // Avança a simulação com os inputs
                            let mut frame_input = FrameInput::new();
                            
                            for (player_idx, (input, status)) in inputs.iter().enumerate() {
                                match status {
                                    InputStatus::Confirmed | InputStatus::Predicted => {
                                        frame_input.set_input(player_idx, PlayerInput::new(*input));
                                    }
                                    InputStatus::Disconnected => {
                                        // Jogador desconectado - usa input neutro
                                        frame_input.set_input(player_idx, PlayerInput::default());
                                    }
                                }
                            }
                            
                            advance_frame(&mut self.game_state, &frame_input, &self.walls);
                        }
                    }
                }
            }
            Err(GgrsError::PredictionThreshold) => {
                // Muito atraso - aguardando inputs remotos
                self.event_log.push(RollbackEvent::WaitingForInput {
                    frame: self.game_state.tick,
                });
            }
            Err(e) => return Err(e),
        }
        
        // Processa eventos do GGRS
        for event in self.session.events() {
            match event {
                GgrsEvent::Synchronizing { addr, total, count } => {
                    log::info!(
                        "Synchronizing with {}: {}/{}",
                        addr,
                        count,
                        total
                    );
                }
                GgrsEvent::Synchronized { addr } => {
                    self.event_log.push(RollbackEvent::Synchronized {
                        peer_id: addr.to_string(),
                    });
                }
                GgrsEvent::Disconnected { addr } => {
                    self.event_log.push(RollbackEvent::Disconnected {
                        peer_id: addr.to_string(),
                    });
                }
                GgrsEvent::NetworkInterrupted { addr, disconnect_timeout: _ } => {
                    log::warn!("Network interrupted with {}", addr);
                }
                GgrsEvent::NetworkResumed { addr } => {
                    log::info!("Network resumed with {}", addr);
                }
                GgrsEvent::WaitRecommendation { skip_frames } => {
                    log::debug!("GGRS recommends waiting {} frames", skip_frames);
                }
                GgrsEvent::DesyncDetected {
                    frame,
                    local_checksum,
                    remote_checksum,
                    addr: _,
                } => {
                    self.event_log.push(RollbackEvent::Desync {
                        frame: frame as u32,
                        local_checksum: local_checksum as u64,
                        remote_checksum: remote_checksum as u64,
                    });
                }
            }
        }
        
        Ok(self.event_log.clone())
    }

    /// Retorna o estado atual do jogo
    pub fn state(&self) -> &GameState {
        &self.game_state
    }

    /// Retorna o frame atual
    pub fn current_frame(&self) -> u32 {
        self.game_state.tick
    }

    /// Retorna estatísticas de rede
    pub fn network_stats(&self, player: PlayerHandle) -> Option<ggrs::NetworkStats> {
        self.session.network_stats(player).ok()
    }

    /// Verifica se a sessão está sincronizada
    pub fn is_synchronized(&self) -> bool {
        matches!(self.session.current_state(), SessionState::Running)
    }
}

/// Sessão local para teste de sincronização
pub struct SyncTestSessionWrapper {
    session: SyncTestSession<RustballConfig>,
    game_state: GameState,
    walls: FieldWalls,
}

impl SyncTestSessionWrapper {
    /// Cria uma sessão de teste de sincronização
    pub fn new(num_players: usize, check_distance: usize) -> Self {
        let session = SessionBuilder::<RustballConfig>::new()
            .with_num_players(num_players)
            .with_check_distance(check_distance)
            .with_fps(60)
            .expect("Invalid FPS")
            .start_synctest_session()
            .expect("Failed to create sync test session");
        
        Self {
            session,
            game_state: GameState::new(num_players),
            walls: FieldWalls::new(),
        }
    }

    /// Avança o frame com os inputs fornecidos
    pub fn advance(&mut self, inputs: Vec<u8>) -> Result<(), GgrsError> {
        // Adiciona inputs locais
        for (handle, input) in inputs.iter().enumerate() {
            self.session.add_local_input(handle, *input)?;
        }
        
        // Processa requests
        match self.session.advance_frame() {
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
                            for (player_idx, (input, _)) in inputs.iter().enumerate() {
                                frame_input.set_input(player_idx, PlayerInput::new(*input));
                            }
                            advance_frame(&mut self.game_state, &frame_input, &self.walls);
                        }
                    }
                }
            }
            Err(e) => return Err(e),
        }
        
        Ok(())
    }

    pub fn state(&self) -> &GameState {
        &self.game_state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sync_test_session() {
        let mut session = SyncTestSessionWrapper::new(2, 7);
        
        // Simula 100 frames
        for i in 0..100 {
            let input0 = if i % 10 < 5 { PlayerInput::RIGHT } else { PlayerInput::LEFT };
            let input1 = if i % 10 < 5 { PlayerInput::LEFT } else { PlayerInput::RIGHT };
            
            session.advance(vec![input0, input1]).expect("Sync test failed");
        }
        
        // Se chegou aqui sem erro, o determinismo está funcionando
        assert!(session.state().tick > 0);
    }
}
