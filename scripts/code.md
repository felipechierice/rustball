# Rust code snapshot

Gerado em: 2026-02-27T16:48:10.502Z

## src/game_state.rs

```rust
use crate::math::Vec2;
use crate::physics::{
    apply_kick, constants::*, Ball, CollisionSystem, FieldWalls, Player, PlayerInput,
};
use serde::{Deserialize, Serialize};

pub const MAX_PLAYERS: usize = 6;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameInput {
    pub inputs: [PlayerInput; MAX_PLAYERS],
}

impl FrameInput {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_input(&mut self, player_idx: usize, input: PlayerInput) {
        if player_idx < MAX_PLAYERS {
            self.inputs[player_idx] = input;
        }
    }

    pub fn get_input(&self, player_idx: usize) -> PlayerInput {
        if player_idx < MAX_PLAYERS {
            self.inputs[player_idx]
        } else {
            PlayerInput::default()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    pub red: u8,
    pub blue: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameState {

    pub tick: u32,

    pub players: Vec<Player>,

    pub ball: Ball,

    pub score: Score,

    pub goal_scored: u8,

    pub goal_cooldown: u8,
}

impl Default for GameState {
    fn default() -> Self {
        Self::new(2)
    }
}

impl GameState {

    pub fn new(num_players: usize) -> Self {
        let num_players = num_players.min(MAX_PLAYERS);
        let mut players = Vec::with_capacity(num_players);

        for i in 0..num_players {
            let team = if i % 2 == 0 { 0 } else { 1 };
            let pos = Self::initial_player_position(i, team);
            players.push(Player::new(pos, team));
        }

        Self {
            tick: 0,
            players,
            ball: Ball::default(),
            score: Score::default(),
            goal_scored: 0,
            goal_cooldown: 0,
        }
    }

    fn initial_player_position(index: usize, team: u8) -> Vec2 {
        let center_y = FIELD_HEIGHT / 2.0;

        if team == 0 {

            Vec2::new(FIELD_WIDTH * 0.25, center_y + (index as f32 - 1.0) * 50.0)
        } else {

            Vec2::new(FIELD_WIDTH * 0.75, center_y + (index as f32 - 1.0) * 50.0)
        }
    }

    pub fn reset_positions(&mut self) {
        for (i, player) in self.players.iter_mut().enumerate() {
            player.pos = Self::initial_player_position(i, player.team);
            player.vel = Vec2::ZERO;
            player.kick_cooldown = 0;
        }
        self.ball.reset();
        self.goal_scored = 0;
    }

    pub fn serialize(&self) -> Vec<u8> {
        bincode::serialize(self).expect("Failed to serialize GameState")
    }

    pub fn deserialize(bytes: &[u8]) -> Self {
        bincode::deserialize(bytes).expect("Failed to deserialize GameState")
    }

    pub fn checksum(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        use std::collections::hash_map::DefaultHasher;

        let mut hasher = DefaultHasher::new();

        self.tick.hash(&mut hasher);

        for player in &self.players {

            player.pos.x.to_bits().hash(&mut hasher);
            player.pos.y.to_bits().hash(&mut hasher);
            player.vel.x.to_bits().hash(&mut hasher);
            player.vel.y.to_bits().hash(&mut hasher);
        }

        self.ball.pos.x.to_bits().hash(&mut hasher);
        self.ball.pos.y.to_bits().hash(&mut hasher);
        self.ball.vel.x.to_bits().hash(&mut hasher);
        self.ball.vel.y.to_bits().hash(&mut hasher);

        hasher.finish()
    }
}

pub fn advance_frame(state: &mut GameState, inputs: &FrameInput, walls: &FieldWalls) {
    state.tick += 1;

    if state.goal_cooldown > 0 {
        state.goal_cooldown -= 1;
        if state.goal_cooldown == 0 {
            state.reset_positions();
        }
        return;
    }

    for (i, player) in state.players.iter_mut().enumerate() {
        let input = inputs.get_input(i);
        player.apply_input(input);
    }

    for (i, player) in state.players.iter_mut().enumerate() {
        let input = inputs.get_input(i);
        apply_kick(player, &mut state.ball, input);
    }

    for player in state.players.iter_mut() {
        player.update();
    }
    state.ball.update();

    let num_players = state.players.len();
    for i in 0..num_players {
        for j in (i + 1)..num_players {

            let (left, right) = state.players.split_at_mut(j);
            let p1 = &mut left[i];
            let p2 = &mut right[0];

            if let Some((penetration, normal)) =
                CollisionSystem::circle_circle(p1.pos, p1.radius, p2.pos, p2.radius)
            {
                CollisionSystem::resolve_collision(
                    &mut p1.pos,
                    &mut p1.vel,
                    p1.mass,
                    &mut p2.pos,
                    &mut p2.vel,
                    p2.mass,
                    penetration,
                    normal,
                    RESTITUTION_PLAYER_PLAYER,
                );
            }
        }
    }

    for player in state.players.iter_mut() {
        if let Some((penetration, normal)) = CollisionSystem::circle_circle(
            player.pos,
            player.radius,
            state.ball.pos,
            state.ball.radius,
        ) {
            CollisionSystem::resolve_collision(
                &mut player.pos,
                &mut player.vel,
                player.mass,
                &mut state.ball.pos,
                &mut state.ball.vel,
                state.ball.mass,
                penetration,
                normal,
                RESTITUTION_PLAYER_BALL,
            );
        }
    }

    for player in state.players.iter_mut() {
        for wall in &walls.walls {
            if let Some((penetration, normal)) =
                CollisionSystem::circle_segment(player.pos, player.radius, wall)
            {
                CollisionSystem::resolve_wall_collision(
                    &mut player.pos,
                    &mut player.vel,
                    penetration,
                    normal,
                    RESTITUTION_WALL,
                );
            }
        }
    }

    for wall in &walls.walls {
        if let Some((penetration, normal)) =
            CollisionSystem::circle_segment(state.ball.pos, state.ball.radius, wall)
        {
            CollisionSystem::resolve_wall_collision(
                &mut state.ball.pos,
                &mut state.ball.vel,
                penetration,
                normal,
                RESTITUTION_WALL,
            );
        }
    }

    let goal = walls.check_goal(state.ball.pos);
    if goal > 0 {
        state.goal_scored = goal;
        if goal == 1 {
            state.score.red += 1;
        } else {
            state.score.blue += 1;
        }
        state.goal_cooldown = 120;
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_game_state_serialization() {
        let state = GameState::new(2);
        let bytes = state.serialize();
        let restored = GameState::deserialize(&bytes);
        assert_eq!(state, restored);
    }

    #[test]
    fn test_determinism() {
        let walls = FieldWalls::new();
        let mut inputs = FrameInput::new();
        inputs.set_input(0, PlayerInput::new(PlayerInput::RIGHT));

        let mut state1 = GameState::new(2);
        let mut state2 = GameState::new(2);

        for _ in 0..100 {
            advance_frame(&mut state1, &inputs, &walls);
            advance_frame(&mut state2, &inputs, &walls);
        }

        assert_eq!(state1.checksum(), state2.checksum());
    }

    #[test]
    fn test_ball_collision() {
        let walls = FieldWalls::new();
        let mut state = GameState::new(2);

        state.ball.vel = Vec2::new(10.0, 0.0);
        state.ball.pos = Vec2::new(FIELD_WIDTH - 20.0, FIELD_HEIGHT / 2.0);

        let inputs = FrameInput::new();

        for _ in 0..10 {
            advance_frame(&mut state, &inputs, &walls);
        }

        assert!(state.ball.vel.x < 0.0);
    }
}
```

## src/lib.rs

```rust
pub mod math;
pub mod physics;
pub mod game_state;
pub mod rollback;
pub mod network;
pub mod wasm_api;

pub use game_state::{GameState, FrameInput, advance_frame, simulate_future};
pub use math::Vec2;
pub use physics::{Player, Ball, PlayerInput, FieldWalls};
pub use wasm_api::RustballGame;

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::physics::constants::*;

    #[test]
    fn test_full_game_simulation() {
        let walls = FieldWalls::default();
        let mut state = GameState::new(2);
        let mut inputs = FrameInput::new();

        inputs.set_input(0, PlayerInput::new(PlayerInput::RIGHT));
        inputs.set_input(1, PlayerInput::new(PlayerInput::LEFT));

        for _ in 0..300 {
            advance_frame(&mut state, &inputs, &walls);
        }

        assert!(state.players[0].pos.x > FIELD_WIDTH * 0.25);
        assert!(state.players[1].pos.x < FIELD_WIDTH * 0.75);
    }

    #[test]
    fn test_future_simulation_consistency() {
        let walls = FieldWalls::default();
        let initial_state = GameState::new(2);
        let inputs = FrameInput::new();

        let future1 = simulate_future(&initial_state, &inputs, &walls, 10);

        let mut future2 = initial_state.clone();
        for _ in 0..10 {
            advance_frame(&mut future2, &inputs, &walls);
        }

        assert_eq!(future1.checksum(), future2.checksum());
    }

    #[test]
    fn test_serialization_roundtrip() {
        let walls = FieldWalls::default();
        let mut state = GameState::new(2);
        let mut inputs = FrameInput::new();

        inputs.set_input(0, PlayerInput::new(PlayerInput::RIGHT | PlayerInput::KICK));
        for _ in 0..50 {
            advance_frame(&mut state, &inputs, &walls);
        }

        let bytes = state.serialize();
        let restored = GameState::deserialize(&bytes);

        assert_eq!(state.checksum(), restored.checksum());
    }
}
```

## src/math.rs

```rust
use serde::{Deserialize, Serialize};
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };
    pub const UP: Vec2 = Vec2 { x: 0.0, y: -1.0 };
    pub const DOWN: Vec2 = Vec2 { x: 0.0, y: 1.0 };
    pub const LEFT: Vec2 = Vec2 { x: -1.0, y: 0.0 };
    pub const RIGHT: Vec2 = Vec2 { x: 1.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn length_squared(&self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    #[inline]
    pub fn length(&self) -> f32 {
        self.length_squared().sqrt()
    }

    #[inline]
    pub fn dot(&self, other: Vec2) -> f32 {
        self.x * other.x + self.y * other.y
    }

    #[inline]
    pub fn cross(&self, other: Vec2) -> f32 {
        self.x * other.y - self.y * other.x
    }

    #[inline]
    pub fn normalize(&self) -> Vec2 {
        let len_sq = self.length_squared();
        if len_sq > 0.0 {
            let inv_len = fast_inv_sqrt(len_sq);
            Vec2 {
                x: self.x * inv_len,
                y: self.y * inv_len,
            }
        } else {
            Vec2::ZERO
        }
    }

    #[inline]
    pub fn normalize_with_length_sq(&self, len_sq: f32) -> Vec2 {
        if len_sq > 0.0 {
            let inv_len = fast_inv_sqrt(len_sq);
            Vec2 {
                x: self.x * inv_len,
                y: self.y * inv_len,
            }
        } else {
            Vec2::ZERO
        }
    }

    #[inline]
    pub fn reflect(&self, normal: Vec2) -> Vec2 {
        *self - normal * 2.0 * self.dot(normal)
    }

    #[inline]
    pub fn distance_squared(&self, other: Vec2) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    #[inline]
    pub fn clamp_length(&self, max_length: f32) -> Vec2 {
        let len_sq = self.length_squared();
        let max_sq = max_length * max_length;
        if len_sq > max_sq {
            self.normalize_with_length_sq(len_sq) * max_length
        } else {
            *self
        }
    }

    #[inline]
    pub fn lerp(&self, other: Vec2, t: f32) -> Vec2 {
        Vec2 {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
        }
    }

    #[inline]
    pub fn rotate(&self, angle: f32) -> Vec2 {
        let (sin, cos) = (angle.sin(), angle.cos());
        Vec2 {
            x: self.x * cos - self.y * sin,
            y: self.x * sin + self.y * cos,
        }
    }

    #[inline]
    pub fn perpendicular(&self) -> Vec2 {
        Vec2 {
            x: -self.y,
            y: self.x,
        }
    }
}

#[inline]
fn fast_inv_sqrt(x: f32) -> f32 {
    let half_x = 0.5 * x;
    let i = x.to_bits();
    let i = 0x5f375a86 - (i >> 1);
    let y = f32::from_bits(i);
    y * (1.5 - half_x * y * y)
}

impl Add for Vec2 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self::Output {
        Vec2 {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
        }
    }
}

impl AddAssign for Vec2 {
    #[inline]
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl Sub for Vec2 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self::Output {
        Vec2 {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
        }
    }
}

impl SubAssign for Vec2 {
    #[inline]
    fn sub_assign(&mut self, rhs: Self) {
        self.x -= rhs.x;
        self.y -= rhs.y;
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: f32) -> Self::Output {
        Vec2 {
            x: self.x * rhs,
            y: self.y * rhs,
        }
    }
}

impl MulAssign<f32> for Vec2 {
    #[inline]
    fn mul_assign(&mut self, rhs: f32) {
        self.x *= rhs;
        self.y *= rhs;
    }
}

impl Div<f32> for Vec2 {
    type Output = Self;
    #[inline]
    fn div(self, rhs: f32) -> Self::Output {
        Vec2 {
            x: self.x / rhs,
            y: self.y / rhs,
        }
    }
}

impl DivAssign<f32> for Vec2 {
    #[inline]
    fn div_assign(&mut self, rhs: f32) {
        self.x /= rhs;
        self.y /= rhs;
    }
}

impl Neg for Vec2 {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self::Output {
        Vec2 {
            x: -self.x,
            y: -self.y,
        }
    }
}

impl Mul<Vec2> for f32 {
    type Output = Vec2;
    #[inline]
    fn mul(self, rhs: Vec2) -> Self::Output {
        Vec2 {
            x: self * rhs.x,
            y: self * rhs.y,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vec2_operations() {
        let a = Vec2::new(3.0, 4.0);
        let b = Vec2::new(1.0, 2.0);

        assert_eq!(a + b, Vec2::new(4.0, 6.0));
        assert_eq!(a - b, Vec2::new(2.0, 2.0));
        assert_eq!(a * 2.0, Vec2::new(6.0, 8.0));
        assert_eq!(a.dot(b), 11.0);
        assert_eq!(a.length_squared(), 25.0);
    }

    #[test]
    fn test_distance_squared() {
        let a = Vec2::new(0.0, 0.0);
        let b = Vec2::new(3.0, 4.0);
        assert_eq!(a.distance_squared(b), 25.0);
    }
}
```

## src/network.rs

```rust
use crate::game_state::{advance_frame, FrameInput, GameState};
use crate::physics::{FieldWalls, PlayerInput};

use std::collections::HashMap;

use ggrs::{
    Config, GgrsError, GgrsRequest, InputStatus, P2PSession, PlayerHandle, PlayerType,
    SessionBuilder, SessionState,
};
use matchbox_socket::{PeerId, WebRtcSocket};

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

    WaitingForPeer,

    EstablishingP2P,

    Synchronizing,

    Connected,

    Error,
}

pub struct NetworkManager {

    socket: Option<WebRtcSocket>,

    session: Option<P2PSession<MatchboxGgrsConfig>>,

    state: ConnectionState,

    local_handle: Option<PlayerHandle>,

    peer_handles: HashMap<PeerId, PlayerHandle>,

    game_state: GameState,

    walls: FieldWalls,

    error_message: Option<String>,

    num_players: usize,

    is_host: bool,
}

impl Default for NetworkManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NetworkManager {
    pub fn new() -> Self {
        Self {
            socket: None,
            session: None,
            state: ConnectionState::Disconnected,
            local_handle: None,
            peer_handles: HashMap::new(),
            game_state: GameState::default(),
            walls: FieldWalls::new(),
            error_message: None,
            num_players: 2,
            is_host: false,
        }
    }

    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), String> {
        self.state = ConnectionState::Connecting;

        let full_url = format!("{}/{}", signaling_url, room_id);

        log::info!("Connecting to signaling server: {}", full_url);

        let (socket, loop_fut) = WebRtcSocket::new_reliable(&full_url);

        wasm_bindgen_futures::spawn_local(async move {
            let _ = loop_fut.await;
        });

        self.socket = Some(socket);
        self.state = ConnectionState::WaitingForPeer;

        Ok(())
    }

    pub fn update(&mut self) -> ConnectionState {
        let socket = match &mut self.socket {
            Some(s) => s,
            None => return self.state,
        };

        socket.update_peers();

        let connected_peers: Vec<PeerId> = socket
            .connected_peers()
            .collect();

        match self.state {
            ConnectionState::WaitingForPeer => {
                if !connected_peers.is_empty() {
                    log::info!("Peer connected! Starting session...");
                    self.state = ConnectionState::EstablishingP2P;

                    let local_id = socket.id().expect("Should have local ID");
                    let remote_id = connected_peers[0];
                    self.is_host = local_id < remote_id;

                    log::info!("Local ID: {:?}, Remote ID: {:?}, Is host: {}",
                        local_id, remote_id, self.is_host);

                    if let Err(e) = self.start_session(connected_peers) {
                        log::error!("Failed to start session: {:?}", e);
                        self.state = ConnectionState::Error;
                        self.error_message = Some(format!("Failed to start session: {:?}", e));
                    } else {
                        self.state = ConnectionState::Synchronizing;
                    }
                }
            }
            ConnectionState::Synchronizing => {
                if let Some(session) = &self.session {
                    if matches!(session.current_state(), SessionState::Running) {
                        log::info!("Session synchronized! Starting game.");
                        self.state = ConnectionState::Connected;
                    }
                }
            }
            ConnectionState::Connected => {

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

        builder = builder
            .add_player(PlayerType::Local, local_handle)
            .expect("Failed to add local player");

        builder = builder
            .add_player(PlayerType::Remote(peers[0]), remote_handle)
            .expect("Failed to add remote player");

        self.local_handle = Some(local_handle);
        self.peer_handles.insert(peers[0], remote_handle);

        let session = builder.start_p2p_session(socket)?;

        self.session = Some(session);
        self.game_state = GameState::new(self.num_players);

        Ok(())
    }

    pub fn advance_game(&mut self, local_input: u8) -> Result<(), String> {
        if self.state != ConnectionState::Connected {
            return Err("Not connected".to_string());
        }

        let session = self.session.as_mut().ok_or("No session")?;
        let local_handle = self.local_handle.ok_or("No local handle")?;

        session
            .add_local_input(local_handle, local_input)
            .map_err(|e| format!("Failed to add input: {:?}", e))?;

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
                            advance_frame(&mut self.game_state, &frame_input, &self.walls);
                        }
                    }
                }
            }
            Err(GgrsError::PredictionThreshold) => {

                log::debug!("Waiting for remote inputs...");
            }
            Err(e) => {
                return Err(format!("GGRS error: {:?}", e));
            }
        }

        for event in session.events() {
            log::debug!("GGRS Event: {:?}", event);
        }

        Ok(())
    }

    pub fn game_state(&self) -> &GameState {
        &self.game_state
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
        self.error_message = None;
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

## src/physics.rs

```rust
use crate::math::Vec2;
use serde::{Deserialize, Serialize};

pub mod constants {

    pub const DT: f32 = 1.0 / 60.0;

    pub const FIELD_WIDTH: f32 = 840.0;
    pub const FIELD_HEIGHT: f32 = 400.0;

    pub const GOAL_WIDTH: f32 = 10.0;
    pub const GOAL_HEIGHT: f32 = 140.0;

    pub const PLAYER_RADIUS: f32 = 15.0;
    pub const PLAYER_MASS: f32 = 1.0;
    pub const PLAYER_ACCELERATION: f32 = 0.1;
    pub const PLAYER_MAX_SPEED: f32 = 5.0;
    pub const PLAYER_DAMPING: f32 = 0.96;
    pub const PLAYER_KICK_STRENGTH: f32 = 5.0;
    pub const PLAYER_KICK_RADIUS: f32 = 25.0;

    pub const BALL_RADIUS: f32 = 10.0;
    pub const BALL_MASS: f32 = 0.5;
    pub const BALL_DAMPING: f32 = 0.99;
    pub const BALL_MAX_SPEED: f32 = 15.0;

    pub const RESTITUTION_PLAYER_BALL: f32 = 0.5;
    pub const RESTITUTION_PLAYER_PLAYER: f32 = 0.5;
    pub const RESTITUTION_WALL: f32 = 0.7;

    pub const COLLISION_BIAS: f32 = 0.01;
}

use constants::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerInput(pub u8);

impl PlayerInput {
    pub const UP: u8 = 1 << 0;
    pub const DOWN: u8 = 1 << 1;
    pub const LEFT: u8 = 1 << 2;
    pub const RIGHT: u8 = 1 << 3;
    pub const KICK: u8 = 1 << 4;

    #[inline]
    pub fn new(bits: u8) -> Self {
        Self(bits)
    }

    #[inline]
    pub fn is_pressed(&self, flag: u8) -> bool {
        (self.0 & flag) != 0
    }

    #[inline]
    pub fn get_direction(&self) -> Vec2 {
        let mut dir = Vec2::ZERO;
        if self.is_pressed(Self::UP) {
            dir.y -= 1.0;
        }
        if self.is_pressed(Self::DOWN) {
            dir.y += 1.0;
        }
        if self.is_pressed(Self::LEFT) {
            dir.x -= 1.0;
        }
        if self.is_pressed(Self::RIGHT) {
            dir.x += 1.0;
        }

        let len_sq = dir.length_squared();
        if len_sq > 1.0 {
            dir = dir.normalize_with_length_sq(len_sq);
        }
        dir
    }

    #[inline]
    pub fn is_kicking(&self) -> bool {
        self.is_pressed(Self::KICK)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Player {
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub mass: f32,
    pub team: u8,
    pub kick_cooldown: u8,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            pos: Vec2::ZERO,
            vel: Vec2::ZERO,
            radius: PLAYER_RADIUS,
            mass: PLAYER_MASS,
            team: 0,
            kick_cooldown: 0,
        }
    }
}

impl Player {
    pub fn new(pos: Vec2, team: u8) -> Self {
        Self {
            pos,
            vel: Vec2::ZERO,
            radius: PLAYER_RADIUS,
            mass: PLAYER_MASS,
            team,
            kick_cooldown: 0,
        }
    }

    pub fn apply_input(&mut self, input: PlayerInput) {
        let dir = input.get_direction();
        self.vel += dir * PLAYER_ACCELERATION;

        let speed_sq = self.vel.length_squared();
        let max_sq = PLAYER_MAX_SPEED * PLAYER_MAX_SPEED;
        if speed_sq > max_sq {
            self.vel = self.vel.normalize_with_length_sq(speed_sq) * PLAYER_MAX_SPEED;
        }
    }

    pub fn update(&mut self) {
        self.pos += self.vel;
        self.vel *= PLAYER_DAMPING;

        if self.kick_cooldown > 0 {
            self.kick_cooldown -= 1;
        }
    }

    pub fn can_kick(&self) -> bool {
        self.kick_cooldown == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ball {
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub mass: f32,
}

impl Default for Ball {
    fn default() -> Self {
        Self {
            pos: Vec2::new(FIELD_WIDTH / 2.0, FIELD_HEIGHT / 2.0),
            vel: Vec2::ZERO,
            radius: BALL_RADIUS,
            mass: BALL_MASS,
        }
    }
}

impl Ball {
    pub fn new(pos: Vec2) -> Self {
        Self {
            pos,
            vel: Vec2::ZERO,
            radius: BALL_RADIUS,
            mass: BALL_MASS,
        }
    }

    pub fn update(&mut self) {
        self.pos += self.vel;
        self.vel *= BALL_DAMPING;

        let speed_sq = self.vel.length_squared();
        let max_sq = BALL_MAX_SPEED * BALL_MAX_SPEED;
        if speed_sq > max_sq {
            self.vel = self.vel.normalize_with_length_sq(speed_sq) * BALL_MAX_SPEED;
        }
    }

    pub fn reset(&mut self) {
        self.pos = Vec2::new(FIELD_WIDTH / 2.0, FIELD_HEIGHT / 2.0);
        self.vel = Vec2::ZERO;
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub start: Vec2,
    pub end: Vec2,
}

impl Segment {
    pub fn new(start: Vec2, end: Vec2) -> Self {
        Self { start, end }
    }

    pub fn closest_point(&self, point: Vec2) -> Vec2 {
        let ab = self.end - self.start;
        let ap = point - self.start;

        let ab_len_sq = ab.length_squared();
        if ab_len_sq == 0.0 {
            return self.start;
        }

        let t = (ap.dot(ab) / ab_len_sq).clamp(0.0, 1.0);
        self.start + ab * t
    }

    pub fn normal(&self) -> Vec2 {
        let dir = self.end - self.start;
        Vec2::new(-dir.y, dir.x).normalize()
    }
}

pub struct CollisionSystem;

impl CollisionSystem {

    #[inline]
    pub fn circle_circle(
        pos1: Vec2,
        radius1: f32,
        pos2: Vec2,
        radius2: f32,
    ) -> Option<(f32, Vec2)> {
        let delta = pos2 - pos1;
        let dist_sq = delta.length_squared();
        let min_dist = radius1 + radius2;
        let min_dist_sq = min_dist * min_dist;

        if dist_sq < min_dist_sq && dist_sq > 0.0001 {

            let dist = dist_sq.sqrt();
            let penetration = min_dist - dist;
            let normal = delta / dist;
            Some((penetration, normal))
        } else {
            None
        }
    }

    #[inline]
    pub fn circle_segment(pos: Vec2, radius: f32, segment: &Segment) -> Option<(f32, Vec2)> {
        let closest = segment.closest_point(pos);
        let delta = pos - closest;
        let dist_sq = delta.length_squared();
        let radius_sq = radius * radius;

        if dist_sq < radius_sq && dist_sq > 0.0001 {
            let dist = dist_sq.sqrt();
            let penetration = radius - dist;
            let normal = delta / dist;
            Some((penetration, normal))
        } else {
            None
        }
    }

    pub fn resolve_collision(
        pos1: &mut Vec2,
        vel1: &mut Vec2,
        mass1: f32,
        pos2: &mut Vec2,
        vel2: &mut Vec2,
        mass2: f32,
        penetration: f32,
        normal: Vec2,
        restitution: f32,
    ) {

        let total_mass = mass1 + mass2;
        let separation = penetration + COLLISION_BIAS;
        *pos1 -= normal * (separation * mass2 / total_mass);
        *pos2 += normal * (separation * mass1 / total_mass);

        let rel_vel = *vel1 - *vel2;
        let rel_vel_normal = rel_vel.dot(normal);

        if rel_vel_normal > 0.0 {
            return;
        }

        let j = -(1.0 + restitution) * rel_vel_normal / (1.0 / mass1 + 1.0 / mass2);

        let impulse = normal * j;
        *vel1 += impulse / mass1;
        *vel2 -= impulse / mass2;
    }

    pub fn resolve_wall_collision(
        pos: &mut Vec2,
        vel: &mut Vec2,
        penetration: f32,
        normal: Vec2,
        restitution: f32,
    ) {

        *pos += normal * (penetration + COLLISION_BIAS);

        let vel_normal = vel.dot(normal);
        if vel_normal < 0.0 {
            *vel -= normal * vel_normal * (1.0 + restitution);
        }
    }
}

pub struct FieldWalls {
    pub walls: Vec<Segment>,
}

impl Default for FieldWalls {
    fn default() -> Self {
        Self::new()
    }
}

impl FieldWalls {
    pub fn new() -> Self {
        let mut walls = Vec::new();

        let w = FIELD_WIDTH;
        let h = FIELD_HEIGHT;
        let gw = GOAL_WIDTH;
        let gh = GOAL_HEIGHT;
        let goal_y_start = (h - gh) / 2.0;
        let goal_y_end = goal_y_start + gh;

        walls.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(w, 0.0)));

        walls.push(Segment::new(Vec2::new(0.0, h), Vec2::new(w, h)));

        walls.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, goal_y_start)));
        walls.push(Segment::new(Vec2::new(0.0, goal_y_end), Vec2::new(0.0, h)));

        walls.push(Segment::new(Vec2::new(-gw, goal_y_start), Vec2::new(-gw, goal_y_end)));
        walls.push(Segment::new(Vec2::new(-gw, goal_y_start), Vec2::new(0.0, goal_y_start)));
        walls.push(Segment::new(Vec2::new(-gw, goal_y_end), Vec2::new(0.0, goal_y_end)));

        walls.push(Segment::new(Vec2::new(w, 0.0), Vec2::new(w, goal_y_start)));
        walls.push(Segment::new(Vec2::new(w, goal_y_end), Vec2::new(w, h)));

        walls.push(Segment::new(Vec2::new(w + gw, goal_y_start), Vec2::new(w + gw, goal_y_end)));
        walls.push(Segment::new(Vec2::new(w, goal_y_start), Vec2::new(w + gw, goal_y_start)));
        walls.push(Segment::new(Vec2::new(w, goal_y_end), Vec2::new(w + gw, goal_y_end)));

        Self { walls }
    }

    pub fn check_goal(&self, ball_pos: Vec2) -> u8 {
        let gh = GOAL_HEIGHT;
        let goal_y_start = (FIELD_HEIGHT - gh) / 2.0;
        let goal_y_end = goal_y_start + gh;

        if ball_pos.x < 0.0 && ball_pos.y > goal_y_start && ball_pos.y < goal_y_end {
            return 2;
        }

        if ball_pos.x > FIELD_WIDTH && ball_pos.y > goal_y_start && ball_pos.y < goal_y_end {
            return 1;
        }

        0
    }
}

pub fn apply_kick(player: &mut Player, ball: &mut Ball, input: PlayerInput) {
    if !input.is_kicking() || !player.can_kick() {
        return;
    }

    let dist_sq = player.pos.distance_squared(ball.pos);
    let kick_range = PLAYER_KICK_RADIUS;
    let kick_range_sq = kick_range * kick_range;

    if dist_sq < kick_range_sq {

        let kick_dir = (ball.pos - player.pos).normalize();

        ball.vel += kick_dir * PLAYER_KICK_STRENGTH;

        player.kick_cooldown = 15;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_player_input() {
        let input = PlayerInput::new(PlayerInput::UP | PlayerInput::RIGHT);
        assert!(input.is_pressed(PlayerInput::UP));
        assert!(input.is_pressed(PlayerInput::RIGHT));
        assert!(!input.is_pressed(PlayerInput::DOWN));
        assert!(!input.is_pressed(PlayerInput::KICK));
    }

    #[test]
    fn test_circle_collision() {
        let p1 = Vec2::new(0.0, 0.0);
        let p2 = Vec2::new(10.0, 0.0);
        let r1 = 8.0;
        let r2 = 8.0;

        let result = CollisionSystem::circle_circle(p1, r1, p2, r2);
        assert!(result.is_some());

        let (penetration, normal) = result.unwrap();
        assert!(penetration > 0.0);
        assert!((normal.x - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_no_collision() {
        let p1 = Vec2::new(0.0, 0.0);
        let p2 = Vec2::new(100.0, 0.0);
        let r1 = 5.0;
        let r2 = 5.0;

        let result = CollisionSystem::circle_circle(p1, r1, p2, r2);
        assert!(result.is_none());
    }
}
```

## src/rollback.rs

```rust
use crate::game_state::{advance_frame, FrameInput, GameState, MAX_PLAYERS};
use crate::physics::{FieldWalls, PlayerInput};

use ggrs::{
    Config, GgrsError, GgrsEvent, GgrsRequest, InputStatus, P2PSession, PlayerHandle,
    PlayerType, SessionBuilder, SessionState, SyncTestSession,
};

#[derive(Debug)]
pub struct RustballConfig;

impl Config for RustballConfig {

    type Input = u8;

    type State = Vec<u8>;

    type Address = String;
}

pub const MAX_PREDICTION_FRAMES: usize = 8;

pub const CHECKSUM_INTERVAL: u32 = 30;

pub struct RollbackSession {

    session: P2PSession<RustballConfig>,

    local_handle: PlayerHandle,

    game_state: GameState,

    walls: FieldWalls,

    last_local_input: u8,

    event_log: Vec<RollbackEvent>,
}

#[derive(Debug, Clone)]
pub enum RollbackEvent {

    Synchronized { peer_id: String },

    RolledBack { frames: usize },

    Desync { frame: u32, local_checksum: u64, remote_checksum: u64 },

    Disconnected { peer_id: String },

    WaitingForInput { frame: u32 },
}

impl RollbackSession {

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
            .with_input_delay(2);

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

        Err(GgrsError::InvalidRequest {
            info: "Session must be started with a socket".to_string(),
        })
    }

    pub fn advance(&mut self, local_input: u8) -> Result<Vec<RollbackEvent>, GgrsError> {
        self.last_local_input = local_input;
        self.event_log.clear();

        self.session
            .add_local_input(self.local_handle, local_input)?;

        match self.session.advance_frame() {
            Ok(requests) => {
                for request in requests {
                    match request {
                        GgrsRequest::SaveGameState { cell, frame } => {

                            let state_bytes = self.game_state.serialize();
                            let checksum = if (frame as u32) % CHECKSUM_INTERVAL == 0 {
                                Some(self.game_state.checksum() as u128)
                            } else {
                                None
                            };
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

                            advance_frame(&mut self.game_state, &frame_input, &self.walls);
                        }
                    }
                }
            }
            Err(GgrsError::PredictionThreshold) => {

                self.event_log.push(RollbackEvent::WaitingForInput {
                    frame: self.game_state.tick,
                });
            }
            Err(e) => return Err(e),
        }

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

    pub fn state(&self) -> &GameState {
        &self.game_state
    }

    pub fn current_frame(&self) -> u32 {
        self.game_state.tick
    }

    pub fn network_stats(&self, player: PlayerHandle) -> Option<ggrs::NetworkStats> {
        self.session.network_stats(player).ok()
    }

    pub fn is_synchronized(&self) -> bool {
        matches!(self.session.current_state(), SessionState::Running)
    }
}

pub struct SyncTestSessionWrapper {
    session: SyncTestSession<RustballConfig>,
    game_state: GameState,
    walls: FieldWalls,
}

impl SyncTestSessionWrapper {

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

    pub fn advance(&mut self, inputs: Vec<u8>) -> Result<(), GgrsError> {

        for (handle, input) in inputs.iter().enumerate() {
            self.session.add_local_input(handle, *input)?;
        }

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

        for i in 0..100 {
            let input0 = if i % 10 < 5 { PlayerInput::RIGHT } else { PlayerInput::LEFT };
            let input1 = if i % 10 < 5 { PlayerInput::LEFT } else { PlayerInput::RIGHT };

            session.advance(vec![input0, input1]).expect("Sync test failed");
        }

        assert!(session.state().tick > 0);
    }
}
```

## src/wasm_api.rs

```rust
use crate::game_state::{advance_frame, simulate_future, FrameInput, GameState};
use crate::network::{ConnectionState, NetworkManager};
use crate::physics::{constants::*, FieldWalls, PlayerInput};

use wasm_bindgen::prelude::*;
use std::cell::RefCell;

thread_local! {
    static GAME: RefCell<Option<RustballGame>> = RefCell::new(None);
}

#[wasm_bindgen]
pub struct RustballGame {

    game_state: GameState,

    walls: FieldWalls,

    network: NetworkManager,

    local_input: u8,

    extrapolation_ms: f32,

    accumulated_time: f32,

    offline_mode: bool,
}

#[wasm_bindgen]
impl RustballGame {

    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {

        #[cfg(feature = "console_error_panic_hook")]
        console_error_panic_hook::set_once();

        let _ = console_log::init_with_level(log::Level::Debug);

        log::info!("RustballGame initialized!");

        Self {
            game_state: GameState::new(2),
            walls: FieldWalls::new(),
            network: NetworkManager::new(),
            local_input: 0,
            extrapolation_ms: 50.0,
            accumulated_time: 0.0,
            offline_mode: true,
        }
    }

    #[wasm_bindgen]
    pub fn set_offline_mode(&mut self, offline: bool) {
        self.offline_mode = offline;
    }

    #[wasm_bindgen]
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {
        self.offline_mode = false;
        self.network
            .connect(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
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
    pub fn set_input(&mut self, input: u8) {
        self.local_input = input;
    }

    #[wasm_bindgen]
    pub fn set_extrapolation(&mut self, ms: f32) {
        self.extrapolation_ms = ms.max(0.0).min(200.0);
    }

    #[wasm_bindgen]
    pub fn update(&mut self, delta_ms: f32) {
        if self.offline_mode {

            self.update_offline(delta_ms);
        } else {

            self.update_online();
        }
    }

    fn update_offline(&mut self, delta_ms: f32) {
        const FIXED_DT_MS: f32 = 1000.0 / 60.0;

        self.accumulated_time += delta_ms;

        while self.accumulated_time >= FIXED_DT_MS {
            let mut frame_input = FrameInput::new();
            frame_input.set_input(0, PlayerInput::new(self.local_input));

            advance_frame(&mut self.game_state, &frame_input, &self.walls);

            self.accumulated_time -= FIXED_DT_MS;
        }
    }

    fn update_online(&mut self) {

        let state = self.network.update();

        if state == ConnectionState::Connected {

            if let Err(e) = self.network.advance_game(self.local_input) {
                log::error!("Game advance error: {}", e);
            }
        }
    }

    #[wasm_bindgen]
    pub fn get_render_state(&self) -> RenderState {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };

        let frames_ahead = (self.extrapolation_ms / 16.666).ceil() as u32;

        let display_state = if frames_ahead > 0 && !self.offline_mode {

            let mut future_input = FrameInput::new();
            future_input.set_input(0, PlayerInput::new(self.local_input));
            simulate_future(state, &future_input, &self.walls, frames_ahead)
        } else {
            state.clone()
        };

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
    pub fn score(&self) -> String {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };
        format!("{}-{}", state.score.red, state.score.blue)
    }

    #[wasm_bindgen]
    pub fn field_width(&self) -> f32 {
        FIELD_WIDTH
    }

    #[wasm_bindgen]
    pub fn field_height(&self) -> f32 {
        FIELD_HEIGHT
    }

    #[wasm_bindgen]
    pub fn goal_width(&self) -> f32 {
        GOAL_WIDTH
    }

    #[wasm_bindgen]
    pub fn goal_height(&self) -> f32 {
        GOAL_HEIGHT
    }

    #[wasm_bindgen]
    pub fn reset(&mut self) {
        if self.offline_mode {
            self.game_state = GameState::new(2);
        }
    }
}

impl Default for RustballGame {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
pub struct RenderState {

    player_positions: Vec<f32>,

    player_radii: Vec<f32>,

    player_teams: Vec<u8>,

    ball_x: f32,
    ball_y: f32,
    ball_radius: f32,

    score_red: u8,
    score_blue: u8,

    tick: u32,
}

impl RenderState {

    pub fn from_game_state(state: &GameState) -> Self {
        let mut player_positions = Vec::with_capacity(state.players.len() * 2);
        let mut player_radii = Vec::with_capacity(state.players.len());
        let mut player_teams = Vec::with_capacity(state.players.len());

        for player in &state.players {
            player_positions.push(player.pos.x);
            player_positions.push(player.pos.y);
            player_radii.push(player.radius);
            player_teams.push(player.team);
        }

        Self {
            player_positions,
            player_radii,
            player_teams,
            ball_x: state.ball.pos.x,
            ball_y: state.ball.pos.y,
            ball_radius: state.ball.radius,
            score_red: state.score.red,
            score_blue: state.score.blue,
            tick: state.tick,
        }
    }
}

#[wasm_bindgen]
impl RenderState {

    #[wasm_bindgen]
    pub fn player_count(&self) -> usize {
        self.player_teams.len()
    }

    #[wasm_bindgen]
    pub fn player_x(&self, i: usize) -> f32 {
        self.player_positions.get(i * 2).copied().unwrap_or(0.0)
    }

    #[wasm_bindgen]
    pub fn player_y(&self, i: usize) -> f32 {
        self.player_positions.get(i * 2 + 1).copied().unwrap_or(0.0)
    }

    #[wasm_bindgen]
    pub fn player_radius(&self, i: usize) -> f32 {
        self.player_radii.get(i).copied().unwrap_or(PLAYER_RADIUS)
    }

    #[wasm_bindgen]
    pub fn player_team(&self, i: usize) -> u8 {
        self.player_teams.get(i).copied().unwrap_or(0)
    }

    #[wasm_bindgen]
    pub fn ball_x(&self) -> f32 {
        self.ball_x
    }

    #[wasm_bindgen]
    pub fn ball_y(&self) -> f32 {
        self.ball_y
    }

    #[wasm_bindgen]
    pub fn ball_radius(&self) -> f32 {
        self.ball_radius
    }

    #[wasm_bindgen]
    pub fn score_red(&self) -> u8 {
        self.score_red
    }

    #[wasm_bindgen]
    pub fn score_blue(&self) -> u8 {
        self.score_blue
    }

    #[wasm_bindgen]
    pub fn tick(&self) -> u32 {
        self.tick
    }
}

#[wasm_bindgen]
pub fn input_up() -> u8 {
    PlayerInput::UP
}

#[wasm_bindgen]
pub fn input_down() -> u8 {
    PlayerInput::DOWN
}

#[wasm_bindgen]
pub fn input_left() -> u8 {
    PlayerInput::LEFT
}

#[wasm_bindgen]
pub fn input_right() -> u8 {
    PlayerInput::RIGHT
}

#[wasm_bindgen]
pub fn input_kick() -> u8 {
    PlayerInput::KICK
}

#[wasm_bindgen(start)]
pub fn wasm_main() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();

    let _ = console_log::init_with_level(log::Level::Info);

    log::info!("Rustball WASM module initialized!");
}
```
