//! Estado do jogo e função de avanço determinística.
//! 
//! Este módulo contém o GameState principal e a função `advance_frame`
//! que evolui o jogo de forma 100% determinística para suportar rollback.

use crate::math::Vec2;
use crate::physics::{
    apply_kick, constants::*, Ball, CollisionSystem, FieldWalls, Player, PlayerInput,
};
use serde::{Deserialize, Serialize};

/// Número máximo de jogadores por partida
pub const MAX_PLAYERS: usize = 6;

/// Input de todos os jogadores em um frame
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

/// Placar do jogo
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    pub red: u8,
    pub blue: u8,
}

/// Estado completo do jogo (serializável para rollback)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameState {
    /// Frame/tick atual
    pub tick: u32,
    
    /// Jogadores na partida (até MAX_PLAYERS)
    pub players: Vec<Player>,
    
    /// Bola
    pub ball: Ball,
    
    /// Placar
    pub score: Score,
    
    /// Flag para indicar se um gol acabou de acontecer (para reset)
    pub goal_scored: u8, // 0 = sem gol, 1 = red marcou, 2 = blue marcou
    
    /// Cooldown após gol (frames até reset)
    pub goal_cooldown: u8,
}

impl Default for GameState {
    fn default() -> Self {
        Self::new(2) // Padrão: 2 jogadores (1v1)
    }
}

impl GameState {
    /// Cria um novo estado de jogo
    pub fn new(num_players: usize) -> Self {
        let num_players = num_players.min(MAX_PLAYERS);
        let mut players = Vec::with_capacity(num_players);
        
        // Posiciona jogadores iniciais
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

    /// Calcula posição inicial de um jogador
    fn initial_player_position(index: usize, team: u8) -> Vec2 {
        let center_y = FIELD_HEIGHT / 2.0;
        
        if team == 0 {
            // Time vermelho (esquerda)
            Vec2::new(FIELD_WIDTH * 0.25, center_y + (index as f32 - 1.0) * 50.0)
        } else {
            // Time azul (direita)
            Vec2::new(FIELD_WIDTH * 0.75, center_y + (index as f32 - 1.0) * 50.0)
        }
    }

    /// Reseta posições após um gol
    pub fn reset_positions(&mut self) {
        for (i, player) in self.players.iter_mut().enumerate() {
            player.pos = Self::initial_player_position(i, player.team);
            player.vel = Vec2::ZERO;
            player.is_holding_kick = false;
            player.kick_ready = false;
        }
        self.ball.reset();
        self.goal_scored = 0;
    }

    /// Serializa o estado para bytes (usado pelo GGRS para snapshots)
    pub fn serialize(&self) -> Vec<u8> {
        bincode::serialize(self).expect("Failed to serialize GameState")
    }

    /// Deserializa bytes para estado (usado pelo GGRS para rollback)
    pub fn deserialize(bytes: &[u8]) -> Self {
        bincode::deserialize(bytes).expect("Failed to deserialize GameState")
    }

    /// Calcula um checksum do estado (para verificação de dessincronização)
    pub fn checksum(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        use std::collections::hash_map::DefaultHasher;
        
        let mut hasher = DefaultHasher::new();
        
        self.tick.hash(&mut hasher);
        
        for player in &self.players {
            // Converte floats para bits para hash determinístico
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

/// Função pura de avanço de frame - NÚCLEO DETERMINÍSTICO
/// 
/// Esta função DEVE ser 100% determinística:
/// - Mesmo input + mesmo estado = mesmo resultado
/// - Sem uso de random não-seedado
/// - Sem uso de tempo real
/// - Cuidado com operações de ponto flutuante
pub fn advance_frame(state: &mut GameState, inputs: &FrameInput, walls: &FieldWalls) {
    state.tick += 1;
    
    // Verifica se está em cooldown de gol
    if state.goal_cooldown > 0 {
        state.goal_cooldown -= 1;
        if state.goal_cooldown == 0 {
            state.reset_positions();
        }
        return; // Não processa física durante cooldown
    }
    
    // 1. Aplica inputs aos jogadores (movimento)
    for (i, player) in state.players.iter_mut().enumerate() {
        let input = inputs.get_input(i);
        player.apply_input(input);
    }
    
    // 2. Atualiza estado do chute (segurando tecla / carregado)
    for (i, player) in state.players.iter_mut().enumerate() {
        let input = inputs.get_input(i);
        player.update_kick_state(input);
    }
    
    // 3. Aplica chutes (detecta proximidade com bola)
    for player in state.players.iter_mut() {
        apply_kick(player, &mut state.ball);
    }
    
    // 4. Atualiza posições (integração de velocidade)
    for player in state.players.iter_mut() {
        player.update();
    }
    state.ball.update();
    
    // 5. Resolve colisões jogador-jogador
    let num_players = state.players.len();
    for i in 0..num_players {
        for j in (i + 1)..num_players {
            // Precisamos de acesso mutável a dois elementos diferentes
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
    
    // 6. Resolve colisões jogador-bola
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
    
    // 7. Resolve colisões com paredes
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
    
    // 8. Resolve colisões bola-paredes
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
    
    // 8. Verifica gols
    let goal = walls.check_goal(state.ball.pos);
    if goal > 0 {
        state.goal_scored = goal;
        if goal == 1 {
            state.score.red += 1;
        } else {
            state.score.blue += 1;
        }
        state.goal_cooldown = 120; // 2 segundos de espera
    }
}

/// Simula múltiplos frames no futuro (para extrapolação visual)
/// IMPORTANTE: Não modifica o estado original, trabalha em um clone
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
        
        // Simula dois estados idênticos
        let mut state1 = GameState::new(2);
        let mut state2 = GameState::new(2);
        
        for _ in 0..100 {
            advance_frame(&mut state1, &inputs, &walls);
            advance_frame(&mut state2, &inputs, &walls);
        }
        
        // Devem ser idênticos
        assert_eq!(state1.checksum(), state2.checksum());
    }

    #[test]
    fn test_ball_collision() {
        let walls = FieldWalls::new();
        let mut state = GameState::new(2);
        
        // Move a bola em direção à parede
        state.ball.vel = Vec2::new(10.0, 0.0);
        state.ball.pos = Vec2::new(FIELD_WIDTH - 20.0, FIELD_HEIGHT / 2.0);
        
        let inputs = FrameInput::new();
        
        for _ in 0..10 {
            advance_frame(&mut state, &inputs, &walls);
        }
        
        // A bola deve ter quicado (velocidade x negativa)
        assert!(state.ball.vel.x < 0.0);
    }
}
