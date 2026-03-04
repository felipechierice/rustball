# Rust code snapshot

Gerado em: 2026-03-04T17:35:24.041Z

## src/network.rs

```rust
use crate::game_state::{advance_frame_with_script, FrameInput, GameState};
use crate::physics::{FieldWalls, GameInput};

use std::collections::HashMap;

use ggrs::{
    Config, GgrsError, GgrsRequest, InputStatus, Message, P2PSession, PlayerHandle, PlayerType,
    SessionBuilder, SessionState,
};
use matchbox_socket::{PeerId, WebRtcSocket, WebRtcSocketBuilder, RtcIceServerConfig};
use uuid::Uuid;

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

const RELAY_MARKER: u8 = 0xFF;

pub struct StarSocket {

    inner: WebRtcSocket,

    is_host: bool,

    host_peer_id: Option<PeerId>,
}

impl StarSocket {

    pub fn new_host(socket: WebRtcSocket) -> Self {
        log("[STAR] Created host StarSocket (relay node)");
        Self {
            inner: socket,
            is_host: true,
            host_peer_id: None,
        }
    }

    pub fn new_peer(socket: WebRtcSocket, host_peer_id: PeerId) -> Self {
        log(&format!("[STAR] Created peer StarSocket (relay via host {:?})", host_peer_id));
        Self {
            inner: socket,
            is_host: false,
            host_peer_id: Some(host_peer_id),
        }
    }
}

impl ggrs::NonBlockingSocket<PeerId> for StarSocket {
    fn send_to(&mut self, msg: &Message, addr: &PeerId) {
        let payload = bincode::serialize(msg).expect("Failed to serialize GGRS message");

        if self.is_host {

            self.inner.send(payload.into_boxed_slice(), *addr);
        } else if Some(*addr) == self.host_peer_id {

            self.inner.send(payload.into_boxed_slice(), *addr);
        } else {

            let host = self.host_peer_id.expect("Peer must know host PeerId");
            let mut buf = Vec::with_capacity(1 + 16 + payload.len());
            buf.push(RELAY_MARKER);
            buf.extend_from_slice(addr.0.as_bytes());
            buf.extend_from_slice(&payload);
            self.inner.send(buf.into_boxed_slice(), host);
        }
    }

    fn receive_all_messages(&mut self) -> Vec<(PeerId, Message)> {
        let raw_messages = self.inner.receive();
        let mut ggrs_messages = Vec::new();

        for (sender, packet) in raw_messages {
            if !packet.is_empty() && packet[0] == RELAY_MARKER {

                if packet.len() < 17 {
                    log("[STAR] Malformed relay packet (too short), skipping");
                    continue;
                }

                let uuid_bytes: [u8; 16] = packet[1..17].try_into().unwrap();
                let peer_uuid = PeerId(Uuid::from_bytes(uuid_bytes));
                let payload = &packet[17..];

                if self.is_host {

                    let mut fwd = Vec::with_capacity(1 + 16 + payload.len());
                    fwd.push(RELAY_MARKER);
                    fwd.extend_from_slice(sender.0.as_bytes());
                    fwd.extend_from_slice(payload);
                    self.inner.send(fwd.into_boxed_slice(), peer_uuid);

                } else {

                    match bincode::deserialize::<Message>(payload) {
                        Ok(msg) => ggrs_messages.push((peer_uuid, msg)),
                        Err(e) => log(&format!("[STAR] Deserialize relayed msg failed: {:?}", e)),
                    }
                }
            } else {

                match bincode::deserialize::<Message>(&packet) {
                    Ok(msg) => ggrs_messages.push((sender, msg)),
                    Err(e) => log(&format!("[STAR] Deserialize direct msg failed: {:?}", e)),
                }
            }
        }

        ggrs_messages
    }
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

    pub radius: f32,

    pub mass: f32,

    pub restitution: f32,

    pub acceleration: f32,

    pub max_speed: f32,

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

    lobby_join_sent: bool,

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
            lobby_join_sent: false,
            host_peer_id: None,
        }
    }

    pub fn set_peer_spawn_config(&mut self, radius: f32, mass: f32, restitution: f32,
                                  acceleration: f32, max_speed: f32, damping: f32) {
        self.peer_spawn_config = PeerSpawnConfig {
            radius, mass, restitution, acceleration, max_speed, damping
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
        self.lobby_join_sent = false;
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
                                self.handle_game_start(peer_id, &message);
                            }
                        }
                        _ => {}
                    }
                }

                if !self.is_host && !connected_peers.is_empty() && !self.lobby_join_sent {
                    self.lobby_join_sent = true;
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

        if let Some(existing_player) = self.lobby_players.iter().find(|p| p.peer_id == Some(peer_id)) {
            log(&format!("[LOBBY] Ignoring duplicate LobbyJoin from peer {:?} (already player {})",
                peer_id, existing_player.player_index));

            self.send_lobby_ack(peer_id, existing_player.player_index, existing_player.team);
            return;
        }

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

    fn handle_game_start(&mut self, host_peer_id: PeerId, message: &[u8]) {
        if message.len() < 10 { return; }

        let num_players = message[1] as usize;
        let tick = u32::from_le_bytes([message[2], message[3], message[4], message[5]]);
        let state_len = u32::from_le_bytes([message[6], message[7], message[8], message[9]]) as usize;

        if message.len() >= 10 + state_len {
            let state_bytes = &message[10..10 + state_len];
            self.game_state = GameState::deserialize(state_bytes);

            self.host_peer_id = Some(host_peer_id);

            let mut offset = 10 + state_len;
            self.peer_handles.clear();

            self.peer_handles.insert(host_peer_id, 0);

            if let Some(host_player) = self.lobby_players.iter_mut().find(|p| p.player_index == 0) {
                host_player.peer_id = Some(host_peer_id);
            }
            log(&format!("[LOBBY] Mapped HOST player 0 -> peer {:?}", host_peer_id));

            while offset + 17 <= message.len() {
                let player_index = message[offset] as usize;
                offset += 1;

                let uuid_bytes: [u8; 16] = message[offset..offset + 16].try_into().unwrap_or([0; 16]);
                let uuid = Uuid::from_bytes(uuid_bytes);
                let peer_id = PeerId(uuid);
                offset += 16;

                self.peer_handles.insert(peer_id, player_index);

                if let Some(player) = self.lobby_players.iter_mut().find(|p| p.player_index == player_index) {
                    player.peer_id = Some(peer_id);
                }

                log(&format!("[LOBBY] Mapped player {} -> peer {:?}", player_index, peer_id));
            }

            log(&format!("[LOBBY] Game starting! tick={}, {} players, {} peer mappings",
                tick, num_players, self.peer_handles.len()));

            if let Err(e) = self.start_session_as_peer(num_players) {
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

        let mut message = Vec::with_capacity(10 + state_bytes.len() + self.lobby_players.len() * 17);
        message.push(0x05);
        message.push(self.lobby_players.len() as u8);
        message.extend_from_slice(&self.game_state.tick.to_le_bytes());
        message.extend_from_slice(&(state_bytes.len() as u32).to_le_bytes());
        message.extend_from_slice(state_bytes);

        for player in &self.lobby_players {
            if let Some(peer_id) = player.peer_id {
                message.push(player.player_index as u8);
                message.extend_from_slice(peer_id.0.as_bytes());
            }
        }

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

            let entity_id = self.game_state.generate_entity_id();

            let mut entity = Entity::new_dynamic(
                entity_id,
                Vec2::new(x, y),
                config.radius,
                config.mass,
                1,
                0xFFFFFFFF,
            );

            entity.set_controller(player.player_index);
            entity.set_color(team_colors[player.team as usize]);
            entity.restitution = config.restitution;
            entity.acceleration = config.acceleration;
            entity.max_speed = config.max_speed;
            entity.damping = config.damping;

            self.game_state.add_entity(entity);

            log(&format!("[SPAWN] Player {} (entity_id={}) at ({:.0}, {:.0}), team {}",
                player.player_index, entity_id, x, y, player.team));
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

        let star_socket = StarSocket::new_host(socket);
        let session = builder.start_p2p_session(star_socket)?;
        self.session = Some(session);

        log(&format!("[GGRS] Host started STAR session with {} players", num_players));
        Ok(())
    }

    fn start_session_as_peer(&mut self, num_players: usize) -> Result<(), GgrsError> {
        let socket = self.socket.take().ok_or(GgrsError::InvalidRequest {
            info: "No socket available".to_string(),
        })?;

        let local_handle = self.local_handle.ok_or(GgrsError::InvalidRequest {
            info: "No local handle assigned".to_string(),
        })?;

        let host_peer = self.host_peer_id.ok_or(GgrsError::InvalidRequest {
            info: "Host PeerId not known for star topology".to_string(),
        })?;

        let mut builder = SessionBuilder::<MatchboxGgrsConfig>::new()
            .with_num_players(num_players)
            .with_max_prediction_window(12)
            .expect("Invalid prediction window")
            .with_fps(60)
            .expect("Invalid FPS")
            .with_input_delay(self.ggrs_input_delay);

        for player in &self.lobby_players {
            if player.player_index == local_handle {

                builder = builder
                    .add_player(PlayerType::Local, player.player_index)
                    .expect("Failed to add local player");
                log(&format!("[GGRS] Added LOCAL player {}", player.player_index));
            } else if let Some(peer_id) = player.peer_id {

                builder = builder
                    .add_player(PlayerType::Remote(peer_id), player.player_index)
                    .expect("Failed to add remote player");
                log(&format!("[GGRS] Added REMOTE player {} -> {:?}", player.player_index, peer_id));
            } else {

                log(&format!("[ERROR] Player {} has no peer_id!", player.player_index));
                return Err(GgrsError::InvalidRequest {
                    info: format!("Player {} has no peer_id", player.player_index),
                });
            }
        }

        let star_socket = StarSocket::new_peer(socket, host_peer);
        let session = builder.start_p2p_session(star_socket)?;
        self.session = Some(session);

        log(&format!("[GGRS] Peer started STAR session as player {} with {} total players",
            local_handle, num_players));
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
        self.host_peer_id = None;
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
