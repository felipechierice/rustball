# Rust code snapshot

Gerado em: 2026-03-03T19:35:06.903Z

## src/network.rs

```rust
use crate::game_state::{advance_frame_with_script, FrameInput, GameState};
use crate::physics::{FieldWalls, GameInput};

use std::collections::HashMap;

use ggrs::{
    Config, GgrsError, GgrsRequest, InputStatus, P2PSession, PlayerHandle, PlayerType,
    SessionBuilder, SessionState,
};
use matchbox_socket::{PeerId, WebRtcSocket, WebRtcSocketBuilder, RtcIceServerConfig};

fn log(s: &str) {
    web_sys::console::log_1(&s.into());
}

fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

#[derive(Debug)]
pub struct MatchboxGgrsConfig;

impl Config for MatchboxGgrsConfig {
    type Input = u8;
    type State = Vec<u8>;
    type Address = PeerId;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {

    Disconnected,

    Connecting,

    InLobby,

    StartingGame,

    Synchronizing,

    Connected,

    Error,
}

#[derive(Debug, Clone, Copy)]
pub enum AdvanceResult {

    Advanced,

    WaitingForPeer,

    Rollback(u8),

    Error,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NetworkStats {

    pub rollback_count: u32,

    pub last_rollback_frame: i32,

    pub max_rollback_frames: u8,

    pub ping_ms: u32,

    pub predicted_frames: u8,
}

#[derive(Debug, Clone)]
pub struct PeerSpawnConfig {

    pub entity_id: u32,

    pub x: f32,

    pub y: f32,

    pub radius: f32,

    pub mass: f32,

    pub color: u32,

    pub controller_id: usize,

    pub c_group: u32,

    pub c_mask: u32,

    pub acceleration: f32,

    pub max_speed: f32,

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
            c_group: 2,
            c_mask: 11,
            acceleration: 0.1,
            max_speed: 5.0,
            damping: 0.96,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LobbyPlayer {

    pub peer_id: Option<PeerId>,

    pub player_index: usize,

    pub username: String,

    pub team: u8,

    pub ready: bool,
}

#[repr(u8)]
pub enum LobbyMessageType {

    GameState = 0x01,

    LobbyJoin = 0x02,

    LobbyAck = 0x03,

    LobbyUpdate = 0x04,

    GameStart = 0x05,

    LobbyLeave = 0x06,
}

pub struct NetworkManager {

    socket: Option<WebRtcSocket>,

    session: Option<P2PSession<MatchboxGgrsConfig>>,

    state: ConnectionState,

    local_handle: Option<PlayerHandle>,

    peer_handles: HashMap<PeerId, PlayerHandle>,

    game_state: GameState,

    walls: FieldWalls,

    last_inputs: FrameInput,

    error_message: Option<String>,

    is_host: bool,

    is_room_creator: bool,

    lobby_players: Vec<LobbyPlayer>,

    field_width: f32,
    field_height: f32,

    local_username: String,

    net_stats: NetworkStats,

    ggrs_input_delay: usize,

    game_script: Option<String>,

    peer_spawn_config: PeerSpawnConfig,

    first_frame_processed: bool,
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
            is_host: false,
            is_room_creator: false,
            lobby_players: Vec::new(),
            field_width,
            field_height,
            local_username: String::from("Player"),
            net_stats: NetworkStats::default(),
            ggrs_input_delay: 0,
            game_script: None,
            peer_spawn_config: PeerSpawnConfig::default(),
            first_frame_processed: false,
        }
    }

    pub fn set_peer_spawn_config(&mut self, entity_id: u32, x: f32, y: f32,
                                  radius: f32, mass: f32, color: u32, controller_id: usize,
                                  c_group: u32, c_mask: u32, acceleration: f32,
                                  max_speed: f32, damping: f32) {
        self.peer_spawn_config = PeerSpawnConfig {
            entity_id, x, y, radius, mass, color, controller_id, c_group, c_mask,
            acceleration, max_speed, damping
        };
    }

    pub fn set_game_script(&mut self, script: String) {
        self.game_script = Some(script);
    }

    pub fn get_game_script(&self) -> Option<&String> {
        self.game_script.as_ref()
    }

    pub fn set_local_username(&mut self, username: String) {
        self.local_username = username;
    }

    pub async fn create_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.is_room_creator = true;
        self.is_host = true;
        self.local_handle = Some(0);
        self.connect_internal(signaling_url, room_id).await?;

        self.lobby_players.clear();
        self.lobby_players.push(LobbyPlayer {
            peer_id: None,
            player_index: 0,
            username: self.local_username.clone(),
            team: 0,
            ready: true,
        });

        Ok(())
    }

    pub async fn join_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.is_room_creator = false;
        self.is_host = false;
        self.lobby_players.clear();
        self.connect_internal(signaling_url, room_id).await
    }

    async fn connect_internal(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.state = ConnectionState::Connecting;

        let full_url = format!("{}/{}", signaling_url, room_id);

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
            .add_reliable_channel()
            .build();

        wasm_bindgen_futures::spawn_local(async move {
            let _ = loop_fut.await;
        });

        self.socket = Some(socket);
        self.state = ConnectionState::InLobby;

        Ok(())
    }

    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.create_room(signaling_url, room_id).await
    }

    pub fn get_lobby_players(&self) -> &[LobbyPlayer] {
        &self.lobby_players
    }

    pub fn lobby_player_count(&self) -> usize {
        self.lobby_players.len()
    }

    pub fn update(&mut self) -> ConnectionState {

        if self.state == ConnectionState::Synchronizing || self.state == ConnectionState::Connected {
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
            return self.state;
        }

        let socket = match &mut self.socket {
            Some(s) => s,
            None => return self.state,
        };

        socket.update_peers();

        let connected_peers: Vec<PeerId> = socket.connected_peers().collect();

        match self.state {
            ConnectionState::InLobby => {

                for (peer_id, message) in socket.receive() {
                    if message.is_empty() { continue; }

                    match message[0] {
                        0x02 => {
                            if self.is_host {
                                self.handle_lobby_join(peer_id, &message);
                            }
                        }
                        0x03 => {
                            if !self.is_host {
                                self.handle_lobby_ack(&message);
                            }
                        }
                        0x04 => {
                            if !self.is_host {
                                self.handle_lobby_update(&message);
                            }
                        }
                        0x05 => {
                            if !self.is_host {
                                self.handle_game_start(&message, &connected_peers);
                            }
                        }
                        _ => {}
                    }
                }

                if !self.is_host && !connected_peers.is_empty() && self.lobby_players.is_empty() {
                    self.send_lobby_join(&connected_peers[0]);
                }

            }
            ConnectionState::StartingGame => {

            }
            _ => {}
        }

        self.state
    }

    fn handle_lobby_join(&mut self, peer_id: PeerId, message: &[u8]) {
        if message.len() < 2 { return; }

        let username_len = message[1] as usize;
        let username = if message.len() >= 2 + username_len {
            String::from_utf8_lossy(&message[2..2 + username_len]).to_string()
        } else {
            "Player".to_string()
        };

        let player_index = self.lobby_players.len();
        let team = (player_index % 2) as u8;

        self.lobby_players.push(LobbyPlayer {
            peer_id: Some(peer_id),
            player_index,
            username: username.clone(),
            team,
            ready: true,
        });

        log(&format!("[LOBBY] Player {} joined: {} (team {})", player_index, username, team));

        self.peer_handles.insert(peer_id, player_index);

        self.send_lobby_ack(peer_id, player_index, team);

        self.broadcast_lobby_update();
    }

    fn handle_lobby_ack(&mut self, message: &[u8]) {
        if message.len() < 4 { return; }

        let player_index = message[1] as usize;
        let team = message[2];
        let total_players = message[3] as usize;

        self.local_handle = Some(player_index);

        self.lobby_players.clear();
        for i in 0..total_players {
            self.lobby_players.push(LobbyPlayer {
                peer_id: None,
                player_index: i,
                username: if i == player_index { self.local_username.clone() } else { format!("Player {}", i) },
                team: (i % 2) as u8,
                ready: true,
            });
        }

        log(&format!("[LOBBY] Joined as player {} (team {}), {} players total", player_index, team, total_players));
    }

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
                ready: true,
            });
        }

        log(&format!("[LOBBY] Update: {} players", self.lobby_players.len()));
    }

    fn handle_game_start(&mut self, message: &[u8], connected_peers: &[PeerId]) {
        if message.len() < 10 { return; }

        let num_players = message[1] as usize;
        let tick = u32::from_le_bytes([message[2], message[3], message[4], message[5]]);
        let state_len = u32::from_le_bytes([message[6], message[7], message[8], message[9]]) as usize;

        if message.len() >= 10 + state_len {
            let state_bytes = &message[10..10 + state_len];
            self.game_state = GameState::deserialize(state_bytes);

            log(&format!("[LOBBY] Game starting! tick={}, {} players", tick, num_players));

            if let Err(e) = self.start_session_as_peer(connected_peers.to_vec(), num_players) {
                log(&format!("[ERROR] Failed to start GGRS session: {:?}", e));
                self.state = ConnectionState::Error;
            } else {
                self.state = ConnectionState::Synchronizing;
            }
        }
    }

    fn send_lobby_join(&mut self, host_peer_id: &PeerId) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };

        let username_bytes = self.local_username.as_bytes();
        let mut message = Vec::with_capacity(2 + username_bytes.len());
        message.push(0x02);
        message.push(username_bytes.len() as u8);
        message.extend_from_slice(username_bytes);

        socket.send(message.into_boxed_slice(), *host_peer_id);
        log(&format!("[LOBBY] Sent join request to host"));
    }

    fn send_lobby_ack(&mut self, peer_id: PeerId, player_index: usize, team: u8) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };

        let message = vec![
            0x03,
            player_index as u8,
            team,
            self.lobby_players.len() as u8,
        ];

        socket.send(message.into_boxed_slice(), peer_id);
    }

    fn broadcast_lobby_update(&mut self) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };

        let mut message = vec![0x04, self.lobby_players.len() as u8];

        for player in &self.lobby_players {
            let username_bytes = player.username.as_bytes();
            message.push(username_bytes.len().min(255) as u8);
            message.extend_from_slice(&username_bytes[..username_bytes.len().min(255)]);
            message.push(player.team);
        }

        let message_box = message.into_boxed_slice();

        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                socket.send(message_box.clone(), peer_id);
            }
        }
    }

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

        self.spawn_all_players();

        self.game_state.tick = 0;

        let state_bytes = self.game_state.serialize();

        self.send_game_start(&state_bytes);

        let peer_ids: Vec<PeerId> = self.lobby_players.iter()
            .filter_map(|p| p.peer_id)
            .collect();

        if let Err(e) = self.start_session_as_host(peer_ids) {
            self.state = ConnectionState::Error;
            return Err(format!("Failed to start GGRS: {:?}", e));
        }

        self.state = ConnectionState::Synchronizing;
        Ok(())
    }

    fn send_game_start(&mut self, state_bytes: &[u8]) {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return,
        };

        let mut message = Vec::with_capacity(10 + state_bytes.len());
        message.push(0x05);
        message.push(self.lobby_players.len() as u8);
        message.extend_from_slice(&self.game_state.tick.to_le_bytes());
        message.extend_from_slice(&(state_bytes.len() as u32).to_le_bytes());
        message.extend_from_slice(state_bytes);

        let message_box = message.into_boxed_slice();

        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                socket.send(message_box.clone(), peer_id);
            }
        }

        log(&format!("[LOBBY] Sent GameStart to {} peers", self.lobby_players.len() - 1));
    }

    fn spawn_all_players(&mut self) {
        use crate::entity::Entity;
        use crate::math::Vec2;

        self.game_state.entities.retain(|e| e.controller_id.is_none());

        let field_w = self.field_width;
        let field_h = self.field_height;

        let team_colors = [0xE56E56FF, 0x5689E5FF];

        let team0_x = field_w * 0.25;
        let team1_x = field_w * 0.75;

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

            let mut entity = Entity::new_dynamic(
                player.player_index as u32,
                Vec2::new(x, y),
                config.radius,
                config.mass,
                1 << player.player_index,
                0xFFFFFFFF,
            );

            entity.set_controller(player.player_index);
            entity.set_color(team_colors[player.team as usize]);
            entity.acceleration = config.acceleration;
            entity.max_speed = config.max_speed;
            entity.damping = config.damping;

            self.game_state.entities.push(entity);

            log(&format!("[SPAWN] Player {} at ({:.0}, {:.0}), team {}",
                player.player_index, x, y, player.team));
        }
    }

    fn calculate_spawn_y(index: usize, total: usize, field_height: f32) -> f32 {
        if total == 1 {
            field_height / 2.0
        } else {
            let margin = field_height * 0.15;
            let available = field_height - 2.0 * margin;
            margin + (index as f32 / (total - 1) as f32) * available
        }
    }

    pub fn set_ggrs_input_delay(&mut self, frames: usize) {
        self.ggrs_input_delay = frames.min(20);
    }

    pub fn ggrs_input_delay(&self) -> usize {
        self.ggrs_input_delay
    }

    fn start_session_as_host(&mut self, _peers: Vec<PeerId>) -> Result<(), GgrsError> {
        let socket = self.socket.take().ok_or(GgrsError::InvalidRequest {
            info: "No socket available".to_string(),
        })?;

        let num_players = self.lobby_players.len();
        self.local_handle = Some(0);

        let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
            .with_num_players(num_players)
            .with_max_prediction_window(12)
            .expect("Invalid prediction window")
            .with_fps(60)
            .expect("Invalid FPS")
            .with_input_delay(self.ggrs_input_delay);

        builder = builder
            .add_player(PlayerType::Local, 0)
            .expect("Failed to add local player");

        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                builder = builder
                    .add_player(PlayerType::Remote(peer_id), player.player_index)
                    .expect("Failed to add remote player");
            }
        }

        let session = builder.start_p2p_session(socket)?;
        self.session = Some(session);

        log(&format!("[GGRS] Host started session with {} players", num_players));
        Ok(())
    }

    fn start_session_as_peer(&mut self, peers: Vec<PeerId>, num_players: usize) -> Result<(), GgrsError> {
        let socket = self.socket.take().ok_or(GgrsError::InvalidRequest {
            info: "No socket available".to_string(),
        })?;

        let local_handle = self.local_handle.unwrap_or(1);

        let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
            .with_num_players(num_players)
            .with_max_prediction_window(12)
            .expect("Invalid prediction window")
            .with_fps(60)
            .expect("Invalid FPS")
            .with_input_delay(self.ggrs_input_delay);

        builder = builder
            .add_player(PlayerType::Local, local_handle)
            .expect("Failed to add local player");

        for (i, &peer_id) in peers.iter().enumerate() {

            let remote_handle = if i == 0 { 0 } else { i };

            if remote_handle == local_handle {
                continue;
            }

            builder = builder
                .add_player(PlayerType::Remote(peer_id), remote_handle)
                .expect("Failed to add remote player");

            self.peer_handles.insert(peer_id, remote_handle);
        }

        let session = builder.start_p2p_session(socket)?;
        self.session = Some(session);

        log(&format!("[GGRS] Peer started session as player {}", local_handle));
        Ok(())
    }

    pub fn advance_game(&mut self, local_input: u8) -> Result<AdvanceResult, String> {
        if self.state != ConnectionState::Connected {
            return Err("Not connected".to_string());
        }

        let session = self.session.as_mut().ok_or("No session")?;
        let local_handle = self.local_handle.ok_or("No local handle")?;

        session
            .add_local_input(local_handle, local_input)
            .map_err(|e| format!("Failed to add input: {:?}", e))?;

        let mut had_rollback = false;
        let mut rollback_frames = 0u8;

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

                            had_rollback = true;
                            let current_frame = self.game_state.tick as i32;
                            rollback_frames = (current_frame - frame).max(0) as u8;

                            if let Some(state_bytes) = cell.load() {
                                self.game_state = GameState::deserialize(&state_bytes);
                            }
                        }
                        GgrsRequest::AdvanceFrame { inputs } => {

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

                if had_rollback {
                }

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

    pub fn game_state(&self) -> &GameState {
        &self.game_state
    }

    pub fn last_inputs(&self) -> FrameInput {
        self.last_inputs
    }

    pub fn connection_state(&self) -> ConnectionState {
        self.state
    }

    pub fn is_host(&self) -> bool {
        self.is_host
    }

    pub fn local_player_handle(&self) -> Option<PlayerHandle> {
        self.local_handle
    }

    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }

    pub fn disconnect(&mut self) {
        self.session = None;
        self.socket = None;
        self.state = ConnectionState::Disconnected;
        self.local_handle = None;
        self.peer_handles.clear();
        self.lobby_players.clear();
        self.error_message = None;
        self.first_frame_processed = false;
    }

    pub fn get_ping(&self) -> Option<u128> {
        let session = self.session.as_ref()?;

        let remote_handle = if self.is_host { 1 } else { 0 };

        match session.network_stats(remote_handle) {
            Ok(stats) => {

                let ping_ms = stats.ping / 1000;
                Some(ping_ms)
            },
            Err(_) => None
        }
    }

    pub fn get_net_stats(&self) -> NetworkStats {
        let mut stats = self.net_stats;

        if let Some(ping) = self.get_ping() {
            stats.ping_ms = ping as u32;
        }

        if let Some(session) = &self.session {
            let remote_handle = if self.is_host { 1 } else { 0 };
            if let Ok(ggrs_stats) = session.network_stats(remote_handle) {

                stats.predicted_frames = ggrs_stats.local_frames_behind as u8;
            }
        }

        stats
    }

    pub fn update_game_config(
        &mut self,
        walls: FieldWalls,
    ) {
        self.field_width = walls.field_width;
        self.field_height = walls.field_height;
        self.walls = walls.clone();

        self.game_state = GameState::new();
        self.game_state.field = walls;
    }

    pub fn sync_game_state(&mut self, state: &GameState) {
        self.game_state = state.clone();
    }
}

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
```

## src/scripting.rs

```rust
use crate::game_state::{GameState, FrameInput};
use crate::physics::{GameInput, Joint, JointId, CollisionSystem};
use crate::entity::{Entity, Shape};
use crate::math::Vec2;
use rhai::{Engine, Scope, Dynamic, Map, ImmutableString, AST, Array};
use std::sync::{Arc, Mutex};
use std::cell::RefCell;

thread_local! {
    static SCRIPT_CACHE: RefCell<Option<CachedScript>> = RefCell::new(None);
}

struct CachedScript {
    source_hash: u64,
    ast: AST,
}

fn hash_string(s: &str) -> u64 {
    let mut hash: u64 = 5381;
    for byte in s.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(byte as u64);
    }
    hash
}

pub struct ScriptEngine {
    engine: Engine,
}

impl ScriptEngine {

    pub fn new() -> Result<Self, String> {
        let mut engine = Engine::new();

        engine.register_fn("distance", |x1: f64, y1: f64, x2: f64, y2: f64| -> f64 {
            let dx = x2 - x1;
            let dy = y2 - y1;
            (dx * dx + dy * dy).sqrt()
        });

        engine.register_fn("normalize", |x: f64, y: f64| -> Dynamic {
            let len = (x * x + y * y).sqrt();
            let mut map = Map::new();
            if len > 0.0001 {
                map.insert("x".into(), Dynamic::from(x / len));
                map.insert("y".into(), Dynamic::from(y / len));
            } else {
                map.insert("x".into(), Dynamic::from(0.0));
                map.insert("y".into(), Dynamic::from(0.0));
            }
            Dynamic::from(map)
        });

        Ok(Self { engine })
    }

    pub fn load_script(&mut self, _script: &str) -> Result<(), String> {

        Ok(())
    }

    fn get_or_compile_ast(&self, script: &str) -> Result<AST, String> {
        let script_hash = hash_string(script);

        let cached = SCRIPT_CACHE.with(|cache| {
            let cache = cache.borrow();
            if let Some(cached) = cache.as_ref() {
                if cached.source_hash == script_hash {
                    return Some(cached.ast.clone());
                }
            }
            None
        });

        if let Some(ast) = cached {
            return Ok(ast);
        }

        let ast = self.engine.compile(script)
            .map_err(|e| format!("Rhai compile error: {}", e))?;

        SCRIPT_CACHE.with(|cache| {
            *cache.borrow_mut() = Some(CachedScript {
                source_hash: script_hash,
                ast: ast.clone(),
            });
        });

        Ok(ast)
    }

    pub fn on_tick(
        &mut self,
        state: &mut GameState,
        inputs: &FrameInput,
        script: &str,
        local_player_index: Option<usize>
    ) -> Result<(), String> {

        let ast = self.get_or_compile_ast(script)?;

        let commands = Arc::new(Mutex::new(ScriptCommands::default()));

        let entities_snapshot: Vec<EntitySnapshot> = state.entities.iter()
            .map(|e| EntitySnapshot {
                id: e.id,
                pos: e.pos,
                vel: e.vel,
                rotation: e.rotation,
                angular_vel: e.angular_vel,
                shape: e.shape.clone(),
                bounding_radius: e.bounding_radius(),
                controller_id: e.controller_id,
                c_group: e.c_group,
            })
            .collect();

        let player1_id: i64 = entities_snapshot.iter()
            .find(|e| e.controller_id == Some(0))
            .map(|e| e.id as i64)
            .unwrap_or(-1);

        let player2_id: i64 = entities_snapshot.iter()
            .find(|e| e.controller_id == Some(1))
            .map(|e| e.id as i64)
            .unwrap_or(-1);

        let ball_id: i64 = entities_snapshot.iter()
            .find(|e| e.controller_id.is_none() && (e.c_group & 4) != 0)
            .or_else(|| entities_snapshot.iter().find(|e| e.controller_id.is_none()))
            .map(|e| e.id as i64)
            .unwrap_or(-1);

        let local_player_id: i64 = if let Some(index) = local_player_index {
            entities_snapshot.iter()
                .find(|e| e.controller_id == Some(index))
                .map(|e| e.id as i64)
                .unwrap_or(-1)
        } else {

            player1_id
        };

        let global_vars = state.global_vars.clone();
        let field_width = state.field.field_width;
        let field_height = state.field.field_height;
        let current_tick = state.tick;

        let input_0: i64 = inputs.get_input(0).0 as i64;
        let input_1: i64 = inputs.get_input(1).0 as i64;
        let input_2: i64 = inputs.get_input(2).0 as i64;
        let input_3: i64 = inputs.get_input(3).0 as i64;
        let input_4: i64 = inputs.get_input(4).0 as i64;
        let input_5: i64 = inputs.get_input(5).0 as i64;

        let next_entity_id = Arc::new(Mutex::new(state.next_entity_id));
        let next_joint_id = Arc::new(Mutex::new(state.next_joint_id));

        let mut scope = Scope::new();

        scope.push("BTN_UP", GameInput::UP as i64);
        scope.push("BTN_DOWN", GameInput::DOWN as i64);
        scope.push("BTN_LEFT", GameInput::LEFT as i64);
        scope.push("BTN_RIGHT", GameInput::RIGHT as i64);
        scope.push("BTN_1", GameInput::BTN_1 as i64);
        scope.push("BTN_2", GameInput::BTN_2 as i64);
        scope.push("BTN_3", GameInput::BTN_3 as i64);

        scope.push("PLAYER1_ID", player1_id);
        scope.push("PLAYER2_ID", player2_id);
        scope.push("BALL_ID", ball_id);

        scope.push("LOCAL_PLAYER_ID", local_player_id);

        scope.push("INPUT_0", input_0);
        scope.push("INPUT_1", input_1);
        scope.push("INPUT_2", input_2);
        scope.push("INPUT_3", input_3);
        scope.push("INPUT_4", input_4);
        scope.push("INPUT_5", input_5);

        let num_players = entities_snapshot.iter().filter(|e| e.controller_id.is_some()).count() as i64;
        scope.push("NUM_PLAYERS", num_players);

        scope.push("field_width", field_width as f64);
        scope.push("field_height", field_height as f64);
        scope.push("tick", current_tick as i64);

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("entity_exists", move |id: i64| -> bool {
                snapshot.iter().any(|e| e.id == id as u32)
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_pos", move |id: i64| -> Dynamic {
                if let Some(entity) = snapshot.iter().find(|e| e.id == id as u32) {
                    let mut map = Map::new();
                    map.insert("x".into(), Dynamic::from(entity.pos.x as f64));
                    map.insert("y".into(), Dynamic::from(entity.pos.y as f64));
                    Dynamic::from(map)
                } else {
                    Dynamic::UNIT
                }
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_vel", move |id: i64| -> Dynamic {
                if let Some(entity) = snapshot.iter().find(|e| e.id == id as u32) {
                    let mut map = Map::new();
                    map.insert("x".into(), Dynamic::from(entity.vel.x as f64));
                    map.insert("y".into(), Dynamic::from(entity.vel.y as f64));
                    Dynamic::from(map)
                } else {
                    Dynamic::UNIT
                }
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_radius", move |id: i64| -> f64 {
                snapshot.iter()
                    .find(|e| e.id == id as u32)
                    .map(|e| e.bounding_radius as f64)
                    .unwrap_or(0.0)
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_controller", move |id: i64| -> Dynamic {
                if let Some(entity) = snapshot.iter().find(|e| e.id == id as u32) {
                    if let Some(controller_id) = entity.controller_id {
                        Dynamic::from(controller_id as i64)
                    } else {
                        Dynamic::UNIT
                    }
                } else {
                    Dynamic::UNIT
                }
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_rotation", move |id: i64| -> f64 {
                snapshot.iter()
                    .find(|e| e.id == id as u32)
                    .map(|e| e.rotation as f64)
                    .unwrap_or(0.0)
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_angular_vel", move |id: i64| -> f64 {
                snapshot.iter()
                    .find(|e| e.id == id as u32)
                    .map(|e| e.angular_vel as f64)
                    .unwrap_or(0.0)
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("exists", move |id: i64| -> bool {
                snapshot.iter().any(|e| e.id == id as u32)
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_all_entities", move || -> Array {
                snapshot.iter().map(|e| Dynamic::from(e.id as i64)).collect()
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_players", move || -> Array {
                snapshot.iter()
                    .filter(|e| e.controller_id.is_some())
                    .map(|e| Dynamic::from(e.id as i64))
                    .collect()
            });
        }

        {
            self.engine.register_fn("is_button_pressed", move |controller_id: i64, button: i64| -> bool {
                let input = match controller_id {
                    0 => input_0,
                    1 => input_1,
                    2 => input_2,
                    3 => input_3,
                    4 => input_4,
                    5 => input_5,
                    _ => 0,
                };
                (input & button) != 0
            });
        }
        {
            self.engine.register_fn("is_button_down", move |controller_id: i64, button: i64| -> bool {
                let input = match controller_id {
                    0 => input_0,
                    1 => input_1,
                    2 => input_2,
                    3 => input_3,
                    4 => input_4,
                    5 => input_5,
                    _ => 0,
                };
                (input & button) != 0
            });
        }

        {
            self.engine.register_fn("get_input", move |controller_id: i64| -> i64 {
                match controller_id {
                    0 => input_0,
                    1 => input_1,
                    2 => input_2,
                    3 => input_3,
                    4 => input_4,
                    5 => input_5,
                    _ => 0,
                }
            });
        }

        {
            let vars = global_vars.clone();
            self.engine.register_fn("get_global", move |key: ImmutableString| -> f64 {
                vars.get(key.as_str())
                    .copied()
                    .unwrap_or(0.0) as f64
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("apply_impulse", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.apply_force.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_vel", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_vel.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("teleport", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.teleport.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_global", move |key: ImmutableString, value: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_global.insert(key.to_string(), value as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_global", move |key: ImmutableString, value: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_global.insert(key.to_string(), value as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_rotation", move |id: i64, angle: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_rotation.insert(id as u32, angle as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_angular_vel", move |id: i64, w: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_angular_vel.insert(id as u32, w as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_pos", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.teleport.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_shape_circle", move |id: i64, radius: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_shape.insert(id as u32, Shape::Circle { radius: radius as f32 });
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_shape_rect", move |id: i64, width: f64, height: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_shape.insert(id as u32, Shape::Box { width: width as f32, height: height as f32 });
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_collision_group", move |id: i64, group: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_collision_group.insert(id as u32, group as u32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_collision_mask", move |id: i64, mask: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_collision_mask.insert(id as u32, mask as u32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_mass", move |id: i64, mass: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_mass.insert(id as u32, mass as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_restitution", move |id: i64, restitution: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_restitution.insert(id as u32, restitution as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_damping", move |id: i64, damping: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_damping.insert(id as u32, damping as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_color", move |id: i64, color: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_color.insert(id as u32, color as u32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_border_color", move |id: i64, color: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_border_color.insert(id as u32, color as u32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            let next_id = Arc::clone(&next_entity_id);
            self.engine.register_fn("spawn_entity", move |type_id: i64, x: f64, y: f64| -> i64 {
                let mut id_guard = next_id.lock().unwrap();
                let new_id = *id_guard;
                *id_guard += 1;

                let shape = match type_id {
                    1 => Shape::Box { width: 20.0, height: 20.0 },
                    _ => Shape::Circle { radius: 10.0 },
                };

                let mut entity = Entity::new_with_shape(
                    new_id,
                    Vec2::new(x as f32, y as f32),
                    shape,
                    1.0,
                    1,
                    0xFFFFFFFF,
                );
                entity.id = new_id;

                if let Ok(mut buffer) = cmds.lock() {
                    buffer.spawn_cmds.push(entity);
                }

                new_id as i64
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("destroy_entity", move |id: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.destroy_cmds.push(id as u32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            let next_jid = Arc::clone(&next_joint_id);
            self.engine.register_fn("create_distance_joint", move |id_a: i64, id_b: i64, length: f64| -> i64 {
                let mut jid_guard = next_jid.lock().unwrap();
                let joint_id = *jid_guard;
                *jid_guard += 1;

                let joint = Joint::distance(joint_id, id_a as u32, id_b as u32, length as f32);

                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_cmds.push(joint);
                }

                joint_id as i64
            });
        }

        {
            let cmds = Arc::clone(&commands);
            let next_jid = Arc::clone(&next_joint_id);
            self.engine.register_fn("create_weld_joint", move |id_a: i64, id_b: i64| -> i64 {
                let mut jid_guard = next_jid.lock().unwrap();
                let joint_id = *jid_guard;
                *jid_guard += 1;

                let joint = Joint::weld(joint_id, id_a as u32, id_b as u32);

                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_cmds.push(joint);
                }

                joint_id as i64
            });
        }

        {
            let cmds = Arc::clone(&commands);
            let next_jid = Arc::clone(&next_joint_id);
            self.engine.register_fn("create_revolute_joint", move |id_a: i64, id_b: i64| -> i64 {
                let mut jid_guard = next_jid.lock().unwrap();
                let joint_id = *jid_guard;
                *jid_guard += 1;

                let joint = Joint::revolute(joint_id, id_a as u32, id_b as u32);

                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_cmds.push(joint);
                }

                joint_id as i64
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("destroy_joint", move |joint_id: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_destroy_cmds.push(joint_id as u32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_track", move |entity_id: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_track_id = Some(entity_id as i32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_set_pos", move |x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_pos = Some(Vec2::new(x as f32, y as f32));

                    buffer.camera_track_id = Some(-1);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_set_zoom", move |scale: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_zoom = Some(scale as f32);
                }
            });
        }

        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_set_smoothing", move |smoothness: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_smoothing = Some(smoothness as f32);
                }
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("raycast", move |sx: f64, sy: f64, ex: f64, ey: f64| -> Dynamic {
                let ray_start = Vec2::new(sx as f32, sy as f32);
                let ray_end = Vec2::new(ex as f32, ey as f32);

                let mut closest_t = f32::MAX;
                let mut hit_id: Option<u32> = None;
                let mut hit_normal = Vec2::ZERO;

                for entity in &snapshot {
                    if let Some((t, normal)) = CollisionSystem::ray_shape(
                        ray_start,
                        ray_end,
                        entity.pos,
                        &entity.shape,
                        entity.rotation,
                    ) {
                        if t < closest_t {
                            closest_t = t;
                            hit_id = Some(entity.id);
                            hit_normal = normal;
                        }
                    }
                }

                let mut result = Map::new();
                if let Some(id) = hit_id {
                    let ray_dir = ray_end - ray_start;
                    let hit_point = ray_start + ray_dir * closest_t;

                    result.insert("hit".into(), Dynamic::from(true));
                    result.insert("id".into(), Dynamic::from(id as i64));
                    result.insert("x".into(), Dynamic::from(hit_point.x as f64));
                    result.insert("y".into(), Dynamic::from(hit_point.y as f64));
                    result.insert("nx".into(), Dynamic::from(hit_normal.x as f64));
                    result.insert("ny".into(), Dynamic::from(hit_normal.y as f64));
                } else {
                    result.insert("hit".into(), Dynamic::from(false));
                    result.insert("id".into(), Dynamic::from(-1_i64));
                    result.insert("x".into(), Dynamic::from(0.0_f64));
                    result.insert("y".into(), Dynamic::from(0.0_f64));
                    result.insert("nx".into(), Dynamic::from(0.0_f64));
                    result.insert("ny".into(), Dynamic::from(0.0_f64));
                }

                Dynamic::from(result)
            });
        }

        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("query_circle", move |x: f64, y: f64, radius: f64, mask: i64| -> Array {
                let center = Vec2::new(x as f32, y as f32);
                let r = radius as f32;
                let filter_mask = mask as u32;

                snapshot.iter()
                    .filter(|e| {

                        if (e.c_group & filter_mask) == 0 {
                            return false;
                        }

                        let dist = (e.pos - center).length();
                        dist <= r + e.bounding_radius
                    })
                    .map(|e| Dynamic::from(e.id as i64))
                    .collect()
            });
        }

        self.engine.run_ast_with_scope(&mut scope, &ast)
            .map_err(|e| format!("Rhai execution error: {}", e))?;

        state.next_entity_id = *next_entity_id.lock().unwrap();
        state.next_joint_id = *next_joint_id.lock().unwrap();

        let final_commands = commands.lock().unwrap();

        for (id, force) in &final_commands.apply_force {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.vel.x += force.x;
                entity.vel.y += force.y;
            }
        }

        for (id, vel) in &final_commands.set_vel {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.vel = *vel;
            }
        }

        for (id, pos) in &final_commands.teleport {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.pos = *pos;
            }
        }

        for (key, value) in &final_commands.set_global {
            state.global_vars.insert(key.clone(), *value);
        }

        for (id, rotation) in &final_commands.set_rotation {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.rotation = *rotation;
            }
        }

        for (id, angular_vel) in &final_commands.set_angular_vel {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.angular_vel = *angular_vel;
            }
        }

        for (id, shape) in &final_commands.set_shape {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.shape = shape.clone();
            }
        }

        for (id, group) in &final_commands.set_collision_group {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.c_group = *group;
            }
        }

        for (id, mask) in &final_commands.set_collision_mask {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.c_mask = *mask;
            }
        }

        for (id, mass) in &final_commands.set_mass {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.mass = *mass;
            }
        }

        for (id, restitution) in &final_commands.set_restitution {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.restitution = *restitution;
            }
        }

        for (id, damping) in &final_commands.set_damping {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.damping = *damping;
            }
        }

        for (id, color) in &final_commands.set_color {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.color = *color;
            }
        }

        for (id, border_color) in &final_commands.set_border_color {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.border_color = Some(*border_color);
            }
        }

        if let Some(target_id) = final_commands.camera_track_id {
            state.camera.target_id = target_id;
        }

        if let Some(pos) = final_commands.camera_pos {
            state.camera.x = pos.x;
            state.camera.y = pos.y;
        }

        if let Some(zoom) = final_commands.camera_zoom {
            state.camera.zoom = zoom.max(0.1).min(10.0);
        }

        if let Some(smoothing) = final_commands.camera_smoothing {
            state.camera.smoothing = smoothing.max(0.0).min(1.0);
        }

        for entity in &final_commands.spawn_cmds {
            state.pending_spawns.push(entity.clone());
        }

        for id in &final_commands.destroy_cmds {
            state.queue_despawn(*id);
        }

        for joint in &final_commands.joint_cmds {
            state.pending_joint_spawns.push(joint.clone());
        }

        for joint_id in &final_commands.joint_destroy_cmds {
            state.queue_joint_despawn(*joint_id);
        }

        Ok(())
    }
}

#[derive(Debug, Default)]
struct ScriptCommands {

    apply_force: std::collections::HashMap<u32, Vec2>,
    set_vel: std::collections::HashMap<u32, Vec2>,
    teleport: std::collections::HashMap<u32, Vec2>,
    set_global: std::collections::HashMap<String, f32>,
    set_rotation: std::collections::HashMap<u32, f32>,
    set_angular_vel: std::collections::HashMap<u32, f32>,
    set_shape: std::collections::HashMap<u32, Shape>,
    set_collision_group: std::collections::HashMap<u32, u32>,
    set_collision_mask: std::collections::HashMap<u32, u32>,
    set_mass: std::collections::HashMap<u32, f32>,
    set_restitution: std::collections::HashMap<u32, f32>,
    set_damping: std::collections::HashMap<u32, f32>,
    set_color: std::collections::HashMap<u32, u32>,
    set_border_color: std::collections::HashMap<u32, u32>,

    camera_track_id: Option<i32>,
    camera_pos: Option<Vec2>,
    camera_zoom: Option<f32>,
    camera_smoothing: Option<f32>,

    spawn_cmds: Vec<Entity>,

    destroy_cmds: Vec<u32>,

    joint_cmds: Vec<Joint>,

    joint_destroy_cmds: Vec<JointId>,
}

#[derive(Debug, Clone)]
struct EntitySnapshot {
    id: u32,
    pos: Vec2,
    vel: Vec2,
    rotation: f32,
    angular_vel: f32,

    shape: Shape,

    bounding_radius: f32,
    controller_id: Option<usize>,
    c_group: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_state::GameState;

    #[test]
    fn test_engine_creation() {
        let engine = ScriptEngine::new();
        assert!(engine.is_ok());
    }

    #[test]
    fn test_simple_script() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        let script = r#"
            set_global("test", 42.0);
        "#;

        let result = engine.on_tick(&mut state, &inputs, script, None);
        assert!(result.is_ok(), "Script failed: {:?}", result);

        let test_val = state.global_vars.get("test").copied().unwrap_or(0.0);
        assert_eq!(test_val, 42.0);
    }

    #[test]
    fn test_distance_function() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        let script = r#"
            let dist = distance(0.0, 0.0, 3.0, 4.0);
            set_global("distance_result", dist);
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        let dist = state.global_vars.get("distance_result").copied().unwrap_or(0.0);
        assert!((dist - 5.0).abs() < 0.01);
    }

    #[test]
    fn test_spawn_entity() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        let script = r#"
            let id = spawn_entity(0, 100.0, 200.0);
            set_global("spawned_id", id);
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        assert_eq!(state.entities.len(), 0);
        assert_eq!(state.pending_spawns.len(), 1);

        state.process_commands();

        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities[0].pos.x, 100.0);
        assert_eq!(state.entities[0].pos.y, 200.0);

        let spawned_id = state.global_vars.get("spawned_id").copied().unwrap_or(0.0) as u32;
        assert_eq!(state.entities[0].id, spawned_id);
    }

    #[test]
    fn test_destroy_entity() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        let mut entity = Entity::new_dynamic(42, Vec2::new(100.0, 100.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        entity.id = 42;
        state.add_entity(entity);

        assert_eq!(state.entities.len(), 1);

        let script = r#"
            destroy_entity(42);
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        assert_eq!(state.entities.len(), 1);

        state.process_commands();

        assert_eq!(state.entities.len(), 0);
    }

    #[test]
    fn test_set_rotation() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        let entity = Entity::new_dynamic(1, Vec2::new(100.0, 100.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        state.add_entity(entity);

        let script = r#"
            set_rotation(1, 1.57);  // ~90 graus
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        assert!((state.entities[0].rotation - 1.57).abs() < 0.01);
    }

    #[test]
    fn test_raycast() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        let entity = Entity::new_dynamic(42, Vec2::new(100.0, 0.0), 20.0, 1.0, 1, 0xFFFFFFFF);
        state.add_entity(entity);

        let script = r#"
            let result = raycast(0.0, 0.0, 200.0, 0.0);
            if result.hit {
                set_global("hit", 1.0);
                set_global("hit_id", result.id);
                set_global("hit_x", result.x);
            } else {
                set_global("hit", 0.0);
            }
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        let hit = state.global_vars.get("hit").copied().unwrap_or(0.0);
        assert_eq!(hit, 1.0);

        let hit_id = state.global_vars.get("hit_id").copied().unwrap_or(0.0) as u32;
        assert_eq!(hit_id, 42);

        let hit_x = state.global_vars.get("hit_x").copied().unwrap_or(0.0);
        assert!((hit_x - 80.0).abs() < 1.0, "hit_x was {} expected ~80", hit_x);
    }

    #[test]
    fn test_create_distance_joint() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        let e1 = Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        let e2 = Entity::new_dynamic(2, Vec2::new(100.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        state.add_entity(e1);
        state.add_entity(e2);

        let script = r#"
            let joint_id = create_distance_joint(1, 2, 50.0);
            set_global("joint_id", joint_id);
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        assert_eq!(state.joints.len(), 0);
        assert_eq!(state.pending_joint_spawns.len(), 1);

        state.process_commands();

        assert_eq!(state.joints.len(), 1);

        let joint_id = state.global_vars.get("joint_id").copied().unwrap_or(0.0) as u32;
        assert_eq!(state.joints[0].id(), joint_id);
    }

    #[test]
    fn test_get_all_entities() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        state.add_entity(Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(2, Vec2::new(50.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(3, Vec2::new(100.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));

        let script = r#"
            let entities = get_all_entities();
            set_global("count", entities.len());
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        let count = state.global_vars.get("count").copied().unwrap_or(0.0);
        assert_eq!(count, 3.0);
    }

    #[test]
    fn test_query_circle() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();

        state.add_entity(Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(2, Vec2::new(30.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(3, Vec2::new(200.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));

        let script = r#"
            // Busca em círculo de raio 50 centrado em (0,0)
            // Máscara 0xFFFFFFFF para pegar todas
            let found = query_circle(0.0, 0.0, 50.0, 0xFFFFFFFF);
            set_global("found_count", found.len());
        "#;

        engine.on_tick(&mut state, &inputs, script, None).unwrap();

        let found_count = state.global_vars.get("found_count").copied().unwrap_or(0.0);
        assert_eq!(found_count, 2.0);
    }
}
```

## src/wasm_api.rs

```rust
use crate::game_state::{advance_frame_with_script, simulate_future_with_script, FrameInput, GameState};
use crate::network::{ConnectionState, NetworkManager};
use crate::physics::{FieldWalls, GameInput};
use crate::stadium::{BakedStadium, RenderShape, Stadium};

use wasm_bindgen::prelude::*;
use std::cell::RefCell;

thread_local! {
    static GAME: RefCell<Option<RustballGame>> = RefCell::new(None);
}

#[wasm_bindgen]
pub struct RustballGame {

    game_state: GameState,

    walls: FieldWalls,

    stadium: Option<BakedStadium>,

    game_script: Option<String>,

    network: NetworkManager,

    local_input: u8,

    extrapolation_ms: f32,

    accumulated_time: f32,

    offline_mode: bool,

    previous_connection_state: ConnectionState,

    input_delay_frames: u8,

    input_buffer: Vec<u8>,

    input_buffer_index: usize,

    waiting_for_peer_count: u32,

    recent_rollback_count: u32,

    timing_adjustment_ms: f32,
}

#[wasm_bindgen]
impl RustballGame {

    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {

        #[cfg(feature = "console_error_panic_hook")]
        console_error_panic_hook::set_once();

        let walls = FieldWalls::new();

        Self {
            game_state: GameState::new(),
            walls,

            stadium: None,
            game_script: None,
            network: NetworkManager::new(),
            local_input: 0,
            extrapolation_ms: 50.0,
            accumulated_time: 0.0,
            offline_mode: true,
            previous_connection_state: ConnectionState::Disconnected,
            input_delay_frames: 0,
            input_buffer: vec![0; 20],
            input_buffer_index: 0,
            waiting_for_peer_count: 0,
            recent_rollback_count: 0,
            timing_adjustment_ms: 0.0,
        }
    }

    #[wasm_bindgen]
    pub fn load_stadium(&mut self, json_str: &str) -> Result<(), JsValue> {
        let stadium = Stadium::from_json(json_str)
            .map_err(|e| JsValue::from_str(&e))?;

        let baked = stadium.bake();

        self.walls = baked.physics_colliders.clone();

        self.game_state = GameState::new();
        self.game_state.field = baked.physics_colliders.clone();

        self.game_state.solver_settings.collision_iterations = baked.physics_solver.collision_iterations;
        self.game_state.solver_settings.max_substeps = baked.physics_solver.max_substeps;

        self.network.update_game_config(baked.physics_colliders.clone());

        self.stadium = Some(baked);

        Ok(())
    }

    #[wasm_bindgen]
    pub fn load_game_script(&mut self, script: &str) -> Result<(), JsValue> {

        let mut engine = crate::scripting::ScriptEngine::new()
            .map_err(|e| JsValue::from_str(&format!("Failed to create script engine: {}", e)))?;

        let inputs = FrameInput::new();
        let local_player = self.network.local_player_handle().map(|h| h as usize);
        engine.on_tick(&mut self.game_state, &inputs, script, local_player)
            .map_err(|e| JsValue::from_str(&format!("Script error: {}", e)))?;

        self.game_script = Some(script.to_string());

        self.network.set_game_script(script.to_string());

        web_sys::console::log_1(&format!("✅ Game script loaded ({} bytes)", script.len()).into());

        Ok(())
    }

    #[wasm_bindgen]
    pub fn set_peer_spawn_config(&mut self, entity_id: u32, x: f32, y: f32,
                                  radius: f32, mass: f32, color: u32, controller_id: u32,
                                  c_group: u32, c_mask: u32, acceleration: f32,
                                  max_speed: f32, damping: f32) {
        self.network.set_peer_spawn_config(
            entity_id, x, y, radius, mass, color, controller_id as usize, c_group, c_mask,
            acceleration, max_speed, damping
        );
    }

    #[wasm_bindgen]
    pub fn get_game_script(&self) -> Option<String> {
        self.game_script.clone()
    }

    #[wasm_bindgen]
    pub fn get_global_var(&self, key: &str) -> f32 {
        if self.offline_mode {
            self.game_state.global_vars.get(key).copied().unwrap_or(0.0)
        } else {
            self.network.game_state().global_vars.get(key).copied().unwrap_or(0.0)
        }
    }

    #[wasm_bindgen]
    pub fn add_entity(
        &mut self,
        id: u32,
        x: f32,
        y: f32,
        radius: f32,
        mass: f32,
        color: u32,
        controller_id: i32,
        c_group: u32,
        c_mask: u32,
    ) {
        use crate::entity::Entity;
        use crate::math::Vec2;

        let mut entity = Entity::new_dynamic(
            id,
            Vec2::new(x, y),
            radius,
            mass,
            c_group,
            c_mask,
        );

        entity.set_color(color);

        if controller_id >= 0 {
            entity.set_controller(controller_id as usize);
            entity.set_physics(0.5, 0.96, 5.0, 0.1);
        } else {
            entity.set_physics(0.7, 0.99, 15.0, 0.0);
        }

        self.game_state.add_entity(entity);
    }

    #[wasm_bindgen]
    pub fn set_global_var(&mut self, key: &str, value: f32) {
        self.game_state.set_global_var(key.to_string(), value);
    }

    #[wasm_bindgen]
    pub fn set_entity_physics(&mut self, id: u32, restitution: f32, damping: f32, max_speed: f32, acceleration: f32) {
        if let Some(entity) = self.game_state.entities.iter_mut().find(|e| e.id == id) {
            entity.set_physics(restitution, damping, max_speed, acceleration);
        }
    }

    #[wasm_bindgen]
    pub fn set_entity_border_color(&mut self, id: u32, border_color: u32) {
        if let Some(entity) = self.game_state.entities.iter_mut().find(|e| e.id == id) {
            entity.border_color = Some(border_color);
        }
    }

    #[wasm_bindgen]
    pub fn entity_count(&self) -> usize {
        if self.offline_mode {
            self.game_state.entities.len()
        } else {
            self.network.game_state().entities.len()
        }
    }

    #[wasm_bindgen]
    pub fn get_stadium_visuals(&self) -> JsValue {
        if let Some(stadium) = &self.stadium {
            serde_wasm_bindgen::to_value(&StadiumVisuals {
                name: stadium.name.clone(),
                width: stadium.width,
                height: stadium.height,
                goal_width: stadium.goal_width,
                goal_height: stadium.goal_height,
                bg_color: stadium.bg_color.clone(),
                ball_color: "#ffffff".to_string(),
                shapes: stadium.render_shapes.clone(),
            }).unwrap_or(JsValue::NULL)
        } else {

            serde_wasm_bindgen::to_value(&StadiumVisuals {
                name: "Default".to_string(),
                width: 840.0,
                height: 400.0,
                goal_width: 10.0,
                goal_height: 140.0,
                bg_color: "#2d5a27".to_string(),
                ball_color: "#ffffff".to_string(),
                shapes: Vec::new(),
            }).unwrap_or(JsValue::NULL)
        }
    }

    #[wasm_bindgen]
    pub fn set_offline_mode(&mut self, offline: bool) {
        self.offline_mode = offline;
    }

    #[wasm_bindgen]
    pub async fn create_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {

        self.network.sync_game_state(&self.game_state);

        self.offline_mode = false;
        self.network
            .create_room(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen]
    pub async fn join_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {
        self.offline_mode = false;
        self.network
            .join_room(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen]
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {

        self.create_room(signaling_url, room_id).await
    }

    #[wasm_bindgen]
    pub fn disconnect(&mut self) {
        self.network.disconnect();
        self.offline_mode = true;
    }

    #[wasm_bindgen]
    pub fn connection_state(&self) -> String {
        format!("{:?}", self.network.connection_state())
    }

    #[wasm_bindgen]
    pub fn lobby_player_count(&self) -> usize {
        self.network.lobby_player_count()
    }

    #[wasm_bindgen]
    pub fn get_lobby_players_json(&self) -> String {
        let players = self.network.get_lobby_players();
        let local_handle = self.network.local_player_handle().unwrap_or(0);

        let json: Vec<serde_json::Value> = players.iter().map(|p| {
            serde_json::json!({
                "index": p.player_index,
                "name": p.username,
                "team": p.team,
                "is_host": p.player_index == 0,
                "is_local": p.player_index == local_handle
            })
        }).collect();
        serde_json::to_string(&json).unwrap_or_else(|_| "[]".to_string())
    }

    #[wasm_bindgen]
    pub fn start_game(&mut self) -> Result<(), JsValue> {
        self.network.start_game()
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen]
    pub fn is_host(&self) -> bool {
        self.network.is_host()
    }

    #[wasm_bindgen]
    pub fn set_input(&mut self, input: u8) {
        self.local_input = input;
    }

    #[wasm_bindgen]
    pub fn set_extrapolation(&mut self, ms: f32) {
        self.extrapolation_ms = ms.max(0.0).min(500.0);
    }

    #[wasm_bindgen]
    pub fn set_input_delay(&mut self, frames: u8) {
        self.input_delay_frames = frames.min(20);

        self.network.set_ggrs_input_delay(frames as usize);
    }

    #[wasm_bindgen]
    pub fn set_username(&mut self, username: String) {
        let username = username.trim();
        let username = if username.is_empty() {
            "Player".to_string()
        } else {
            username.chars().take(20).collect()
        };

        self.network.set_local_username(username);
    }

    #[wasm_bindgen]
    pub fn set_camera_zoom(&mut self, zoom: f32) {
        let clamped_zoom = zoom.max(0.1).min(10.0);

        if self.offline_mode {
            self.game_state.camera.zoom = clamped_zoom;
        } else {

            self.game_state.camera.zoom = clamped_zoom;
        }
    }

    #[wasm_bindgen]
    pub fn set_camera_viewport(&mut self, width: f32, height: f32) {
        self.game_state.camera.viewport_width = width;
        self.game_state.camera.viewport_height = height;
    }

    #[wasm_bindgen]
    pub fn update(&mut self, delta_ms: f32) {
        const FIXED_DT_MS: f32 = 1000.0 / 60.0;

        self.accumulated_time += delta_ms;

        while self.accumulated_time >= FIXED_DT_MS {
            if self.offline_mode {
                self.tick_offline();
            } else {
                self.tick_online();
            }
            self.accumulated_time -= FIXED_DT_MS;
        }
    }

    fn tick_offline(&mut self) {

        self.input_buffer[self.input_buffer_index] = self.local_input;

        let delay = self.input_delay_frames as usize;
        let buffer_size = self.input_buffer.len();
        let delayed_index = if delay >= buffer_size {
            self.input_buffer_index
        } else {
            (self.input_buffer_index + buffer_size - delay) % buffer_size
        };

        let delayed_input = self.input_buffer[delayed_index];

        self.input_buffer_index = (self.input_buffer_index + 1) % buffer_size;

        let mut frame_input = FrameInput::new();
        frame_input.set_input(0, GameInput::new(delayed_input));
        advance_frame_with_script(
            &mut self.game_state,
            &frame_input,
            self.game_script.as_deref(),
            None,
        );
    }

    fn tick_online(&mut self) {
        let state = self.network.connection_state();

        if state == ConnectionState::Connected {

            let _ = self.network.advance_game(self.local_input);
        }

    }

    #[wasm_bindgen]
    pub fn poll_network(&mut self) -> bool {
        if !self.offline_mode {
            let state = self.network.update();
            let prev_state = self.previous_connection_state;

            let should_reset =

                state == ConnectionState::Connected &&
                 prev_state != ConnectionState::Connected;

            if should_reset {
                let old_acc = self.accumulated_time;
                self.accumulated_time = 0.0;
                self.waiting_for_peer_count = 0;
                self.recent_rollback_count = 0;
                self.timing_adjustment_ms = 0.0;

                web_sys::console::log_1(&format!(
                    "[TIMING] ACCUMULATOR_RESET old={:.2}ms {:?}->{:?}",
                    old_acc, prev_state, state
                ).into());
                self.previous_connection_state = state;
                return true;
            }

            self.previous_connection_state = state;
        }
        false
    }

    #[wasm_bindgen]
    pub fn get_render_state(&self) -> RenderState {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };

        let base_frames_ahead = (self.extrapolation_ms / 16.666).ceil() as u32;

        let frames_ahead = base_frames_ahead;

        let mut display_state = if frames_ahead > 0 {
            if self.offline_mode {

                let mut future_input = FrameInput::new();
                future_input.set_input(0, GameInput::new(self.local_input));

                simulate_future_with_script(
                    state,
                    &future_input,
                    frames_ahead,
                    self.game_script.as_deref(),
                )
            } else {

                let mut future_input = self.network.last_inputs();

                let local_handle = self.network.local_player_handle().unwrap_or(0);
                future_input.set_input(local_handle, GameInput::new(self.local_input));

                simulate_future_with_script(
                    state,
                    &future_input,
                    frames_ahead,
                    self.game_script.as_deref(),
                )
            }
        } else {
            state.clone()
        };

        display_state.camera.zoom = self.game_state.camera.zoom;

        RenderState::from_game_state(&display_state)
    }

    #[wasm_bindgen]
    pub fn current_tick(&self) -> u32 {
        if self.offline_mode {
            self.game_state.tick
        } else {
            self.network.game_state().tick
        }
    }

    #[wasm_bindgen]
    pub fn field_width(&self) -> f32 {
        self.walls.field_width
    }

    #[wasm_bindgen]
    pub fn field_height(&self) -> f32 {
        self.walls.field_height
    }

    #[wasm_bindgen]
    pub fn local_player_index(&self) -> usize {
        if self.offline_mode {
            0
        } else {
            self.network.local_player_handle().unwrap_or(0)
        }
    }

    #[wasm_bindgen]
    pub fn get_ping(&self) -> i32 {

        if self.offline_mode {
            return -1;
        }

        match self.network.get_ping() {
            Some(ping) => {
                let ping_i32 = ping as i32;

                ping_i32
            },
            None => {

                -1
            }
        }
    }

    #[wasm_bindgen]
    pub fn get_rollback_count(&self) -> u32 {
        if self.offline_mode {
            return 0;
        }
        self.network.get_net_stats().rollback_count
    }

    #[wasm_bindgen]
    pub fn get_max_rollback_frames(&self) -> u8 {
        if self.offline_mode {
            return 0;
        }
        self.network.get_net_stats().max_rollback_frames
    }

    #[wasm_bindgen]
    pub fn reset(&mut self) {
        if self.offline_mode {
            self.game_state = GameState::new();
        }
    }
}

impl Default for RustballGame {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(serde::Serialize)]
struct StadiumVisuals {
    name: String,
    width: f32,
    height: f32,
    goal_width: f32,
    goal_height: f32,
    bg_color: String,
    ball_color: String,
    shapes: Vec<RenderShape>,
}

#[allow(dead_code)]
fn rgba_to_hex(rgba: &[f32; 4]) -> String {
    let r = (rgba[0] * 255.0) as u8;
    let g = (rgba[1] * 255.0) as u8;
    let b = (rgba[2] * 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

#[wasm_bindgen]
pub struct RenderState {

    ids: Vec<u32>,

    positions: Vec<f32>,

    radii: Vec<f32>,

    widths: Vec<f32>,

    heights: Vec<f32>,

    rotations: Vec<f32>,

    shape_types: Vec<u8>,

    colors: Vec<u32>,

    border_colors: Vec<u32>,

    controller_ids: Vec<i32>,

    tick: u32,

    camera_x: f32,
    camera_y: f32,
    camera_zoom: f32,
}

impl RenderState {

    pub fn from_game_state(state: &GameState) -> Self {
        use crate::entity::Shape;

        let count = state.entities.len();
        let mut ids = Vec::with_capacity(count);
        let mut positions = Vec::with_capacity(count * 2);
        let mut radii = Vec::with_capacity(count);
        let mut widths = Vec::with_capacity(count);
        let mut heights = Vec::with_capacity(count);
        let mut rotations = Vec::with_capacity(count);
        let mut shape_types = Vec::with_capacity(count);
        let mut colors = Vec::with_capacity(count);
        let mut border_colors = Vec::with_capacity(count);
        let mut controller_ids = Vec::with_capacity(count);

        for entity in &state.entities {
            ids.push(entity.id);
            positions.push(entity.pos.x);
            positions.push(entity.pos.y);
            rotations.push(entity.rotation);

            match &entity.shape {
                Shape::Circle { radius } => {
                    radii.push(*radius);
                    widths.push(radius * 2.0);
                    heights.push(radius * 2.0);
                    shape_types.push(0);
                }
                Shape::Box { width, height } => {
                    radii.push(entity.bounding_radius());
                    widths.push(*width);
                    heights.push(*height);
                    shape_types.push(1);
                }
            }

            colors.push(entity.color);
            border_colors.push(entity.border_color.unwrap_or(0));
            controller_ids.push(entity.controller_id.map(|c| c as i32).unwrap_or(-1));
        }

        Self {
            ids,
            positions,
            radii,
            widths,
            heights,
            rotations,
            shape_types,
            colors,
            border_colors,
            controller_ids,
            tick: state.tick,
            camera_x: state.camera.x,
            camera_y: state.camera.y,
            camera_zoom: state.camera.zoom,
        }
    }
}

#[wasm_bindgen]
impl RenderState {

    #[wasm_bindgen]
    pub fn entity_count(&self) -> usize {
        self.ids.len()
    }

    #[wasm_bindgen]
    pub fn entity_id(&self, i: usize) -> u32 {
        self.ids.get(i).copied().unwrap_or(0)
    }

    #[wasm_bindgen]
    pub fn entity_x(&self, i: usize) -> f32 {
        self.positions.get(i * 2).copied().unwrap_or(0.0)
    }

    #[wasm_bindgen]
    pub fn entity_y(&self, i: usize) -> f32 {
        self.positions.get(i * 2 + 1).copied().unwrap_or(0.0)
    }

    #[wasm_bindgen]
    pub fn entity_radius(&self, i: usize) -> f32 {
        self.radii.get(i).copied().unwrap_or(15.0)
    }

    #[wasm_bindgen]
    pub fn entity_width(&self, i: usize) -> f32 {
        self.widths.get(i).copied().unwrap_or(30.0)
    }

    #[wasm_bindgen]
    pub fn entity_height(&self, i: usize) -> f32 {
        self.heights.get(i).copied().unwrap_or(30.0)
    }

    #[wasm_bindgen]
    pub fn entity_rotation(&self, i: usize) -> f32 {
        self.rotations.get(i).copied().unwrap_or(0.0)
    }

    #[wasm_bindgen]
    pub fn entity_shape_type(&self, i: usize) -> u8 {
        self.shape_types.get(i).copied().unwrap_or(0)
    }

    #[wasm_bindgen]
    pub fn entity_color(&self, i: usize) -> u32 {
        self.colors.get(i).copied().unwrap_or(0xFFFFFFFF)
    }

    #[wasm_bindgen]
    pub fn entity_border_color(&self, i: usize) -> u32 {
        self.border_colors.get(i).copied().unwrap_or(0)
    }

    #[wasm_bindgen]
    pub fn entity_controller_id(&self, i: usize) -> i32 {
        self.controller_ids.get(i).copied().unwrap_or(-1)
    }

    #[wasm_bindgen]
    pub fn tick(&self) -> u32 {
        self.tick
    }

    #[wasm_bindgen(getter)]
    pub fn ids(&self) -> Vec<u32> {
        self.ids.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.positions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn radii(&self) -> Vec<f32> {
        self.radii.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn widths(&self) -> Vec<f32> {
        self.widths.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn heights(&self) -> Vec<f32> {
        self.heights.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn rotations(&self) -> Vec<f32> {
        self.rotations.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn shape_types(&self) -> Vec<u8> {
        self.shape_types.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Vec<u32> {
        self.colors.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn border_colors(&self) -> Vec<u32> {
        self.border_colors.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn controller_ids(&self) -> Vec<i32> {
        self.controller_ids.clone()
    }

    #[wasm_bindgen]
    pub fn camera_x(&self) -> f32 {
        self.camera_x
    }

    #[wasm_bindgen]
    pub fn camera_y(&self) -> f32 {
        self.camera_y
    }

    #[wasm_bindgen]
    pub fn camera_zoom(&self) -> f32 {
        self.camera_zoom
    }
}

#[wasm_bindgen]
pub fn input_up() -> u8 {
    GameInput::UP
}

#[wasm_bindgen]
pub fn input_down() -> u8 {
    GameInput::DOWN
}

#[wasm_bindgen]
pub fn input_left() -> u8 {
    GameInput::LEFT
}

#[wasm_bindgen]
pub fn input_right() -> u8 {
    GameInput::RIGHT
}

#[wasm_bindgen]
pub fn input_btn1() -> u8 {
    GameInput::BTN_1
}

#[wasm_bindgen]
pub fn input_btn2() -> u8 {
    GameInput::BTN_2
}

#[wasm_bindgen]
pub fn input_btn3() -> u8 {
    GameInput::BTN_3
}

#[wasm_bindgen(start)]
pub fn wasm_main() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}
```
