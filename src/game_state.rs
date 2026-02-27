//! Estado do jogo e função de avanço determinística.
//! 
//! Este módulo contém o GameState principal e a função `advance_frame`
//! que evolui o jogo de forma 100% determinística para suportar rollback.

use crate::math::Vec2;
use crate::physics::{
    apply_kick, Ball, BallConfig, CollisionSystem, FieldWalls, Player, PlayerConfig, PlayerInput,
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
    
    /// Configuração do jogador (para reset de posições)
    #[serde(skip)]
    pub player_config: PlayerConfig,
    
    /// Configuração da bola
    #[serde(skip)]
    pub ball_config: BallConfig,
    
    /// Dimensões do campo (para reset)
    pub field_width: f32,
    pub field_height: f32,
}

impl Default for GameState {
    fn default() -> Self {
        Self::new(2, &PlayerConfig::default(), &BallConfig::default(), 840.0, 400.0)
    }
}

impl GameState {
    /// Cria um novo estado de jogo
    pub fn new(
        num_players: usize,
        player_config: &PlayerConfig,
        ball_config: &BallConfig,
        field_width: f32,
        field_height: f32,
    ) -> Self {
        let num_players = num_players.min(MAX_PLAYERS);
        let mut players = Vec::with_capacity(num_players);
        
        // Posiciona jogadores iniciais
        for i in 0..num_players {
            let team = if i % 2 == 0 { 0 } else { 1 };
            let pos = Self::initial_player_position(i, team, field_width, field_height);
            players.push(Player::new(pos, team, player_config));
        }
        
        Self {
            tick: 0,
            players,
            ball: Ball::new(Vec2::new(field_width / 2.0, field_height / 2.0), ball_config),
            score: Score::default(),
            goal_scored: 0,
            goal_cooldown: 0,
            player_config: *player_config,
            ball_config: *ball_config,
            field_width,
            field_height,
        }
    }

    /// Calcula posição inicial de um jogador
    fn initial_player_position(index: usize, team: u8, field_width: f32, field_height: f32) -> Vec2 {
        let center_y = field_height / 2.0;
        
        if team == 0 {
            // Time vermelho (esquerda)
            Vec2::new(field_width * 0.25, center_y + (index as f32 - 1.0) * 50.0)
        } else {
            // Time azul (direita)
            Vec2::new(field_width * 0.75, center_y + (index as f32 - 1.0) * 50.0)
        }
    }

    /// Reseta posições após um gol
    pub fn reset_positions(&mut self) {
        for (i, player) in self.players.iter_mut().enumerate() {
            player.pos = Self::initial_player_position(i, player.team, self.field_width, self.field_height);
            player.vel = Vec2::ZERO;
            player.is_holding_kick = false;
            player.kick_ready = false;
        }
        self.ball.reset(self.field_width, self.field_height);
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
/// - NUNCA usa sin/cos - todas as curvas já foram decompostas em segmentos
pub fn advance_frame(
    state: &mut GameState,
    inputs: &FrameInput,
    walls: &FieldWalls,
    player_config: &PlayerConfig,
    ball_config: &BallConfig,
) {
    state.tick += 1;
    
    // Número de iterações do solver para resolver snagging em cantos
    const COLLISION_ITERATIONS: usize = 3;
    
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
        player.apply_input(input, player_config);
    }
    
    // 2. Atualiza estado do chute (segurando tecla / carregado)
    for (i, player) in state.players.iter_mut().enumerate() {
        let input = inputs.get_input(i);
        player.update_kick_state(input);
    }
    
    // 3. Aplica chutes (detecta proximidade com bola)
    for player in state.players.iter_mut() {
        apply_kick(player, &mut state.ball, player_config);
    }
    
    // 4. Atualiza posições (integração de velocidade)
    for player in state.players.iter_mut() {
        player.update(player_config);
    }
    state.ball.update(ball_config);
    
    // 5. Resolve colisões jogador-jogador (com filtro de bitmask)
    let num_players = state.players.len();
    for i in 0..num_players {
        for j in (i + 1)..num_players {
            // Precisamos de acesso mutável a dois elementos diferentes
            let (left, right) = state.players.split_at_mut(j);
            let p1 = &mut left[i];
            let p2 = &mut right[0];
            
            // Usa versão filtrada com bitmasks
            if let Some((penetration, normal)) = CollisionSystem::circle_circle_filtered(
                p1.pos, p1.radius, p1.c_group, p1.c_mask,
                p2.pos, p2.radius, p2.c_group, p2.c_mask,
            ) {
                // Jogador-jogador usa valor fixo de 0.5
                CollisionSystem::resolve_collision(
                    &mut p1.pos,
                    &mut p1.vel,
                    p1.mass,
                    &mut p2.pos,
                    &mut p2.vel,
                    p2.mass,
                    penetration,
                    normal,
                    0.5,
                );
            }
        }
    }
    
    // 6. Resolve colisões jogador-bola (com filtro de bitmask)
    for player in state.players.iter_mut() {
        if let Some((penetration, normal)) = CollisionSystem::circle_circle_filtered(
            player.pos, player.radius, player.c_group, player.c_mask,
            state.ball.pos, state.ball.radius, state.ball.c_group, state.ball.c_mask,
        ) {
            // Usa bounciness da bola (carregado do JSON)
            CollisionSystem::resolve_collision(
                &mut player.pos,
                &mut player.vel,
                player.mass,
                &mut state.ball.pos,
                &mut state.ball.vel,
                state.ball.mass,
                penetration,
                normal,
                ball_config.bounciness,
            );
        }
    }
    
    // 7 e 8. Resolve colisões com paredes (múltiplas iterações para evitar snagging)
    // 
    // Snagging acontece quando a bola bate em um canto de 90 graus:
    // - Iteração 1: resolve parede A, empurra para dentro de parede B
    // - Iteração 2: resolve parede B, corrige a posição
    // - Iteração 3+: converge para posição estável
    //
    // IMPORTANTE: Resolve apenas a PENETRAÇÃO MAIS PROFUNDA por iteração para
    // evitar múltiplas resoluções simultâneas que causam não-determinismo no multiplayer.
    //
    // Threshold mínimo para considerar uma colisão (evita micro-colisões de arredondamento)
    const MIN_PENETRATION_THRESHOLD: f32 = 0.001;
    
    for _ in 0..COLLISION_ITERATIONS {
        // Colisões jogador-segmentos
        for player in state.players.iter_mut() {
            let mut deepest_penetration = 0.0_f32;
            let mut deepest_normal = Vec2::ZERO;
            let mut deepest_bounciness = 0.5;
            
            // Encontra a colisão mais profunda
            for segment in &walls.segments {
                if let Some((penetration, normal)) = CollisionSystem::circle_segment_filtered(
                    player.pos, player.radius, player.c_group, player.c_mask,
                    segment,
                ) {
                    if penetration > deepest_penetration {
                        deepest_penetration = penetration;
                        deepest_normal = normal;
                        deepest_bounciness = segment.bounciness;
                    }
                }
            }
            
            // Colisões com círculos estáticos
            for circle in &walls.circles {
                if let Some((penetration, normal)) = CollisionSystem::circle_collider_filtered(
                    player.pos, player.radius, player.c_group, player.c_mask,
                    circle,
                ) {
                    if penetration > deepest_penetration {
                        deepest_penetration = penetration;
                        deepest_normal = normal;
                        deepest_bounciness = circle.bounciness;
                    }
                }
            }
            
            // Resolve apenas se houver colisão significativa
            if deepest_penetration > MIN_PENETRATION_THRESHOLD {
                CollisionSystem::resolve_wall_collision(
                    &mut player.pos,
                    &mut player.vel,
                    deepest_penetration,
                    deepest_normal,
                    deepest_bounciness,
                );
            }
        }
        
        // Colisões bola-segmentos e círculos (mesma lógica)
        {
            let mut deepest_penetration = 0.0_f32;
            let mut deepest_normal = Vec2::ZERO;
            let mut deepest_bounciness = 0.5;
            
            // Verifica segmentos
            for segment in &walls.segments {
                if let Some((penetration, normal)) = CollisionSystem::circle_segment_filtered(
                    state.ball.pos, state.ball.radius, state.ball.c_group, state.ball.c_mask,
                    segment,
                ) {
                    if penetration > deepest_penetration {
                        deepest_penetration = penetration;
                        deepest_normal = normal;
                        deepest_bounciness = segment.bounciness;
                    }
                }
            }
            
            // Verifica círculos estáticos
            for circle in &walls.circles {
                if let Some((penetration, normal)) = CollisionSystem::circle_collider_filtered(
                    state.ball.pos, state.ball.radius, state.ball.c_group, state.ball.c_mask,
                    circle,
                ) {
                    if penetration > deepest_penetration {
                        deepest_penetration = penetration;
                        deepest_normal = normal;
                        deepest_bounciness = circle.bounciness;
                    }
                }
            }
            
            // Resolve apenas se houver colisão significativa
            if deepest_penetration > MIN_PENETRATION_THRESHOLD {
                CollisionSystem::resolve_wall_collision(
                    &mut state.ball.pos,
                    &mut state.ball.vel,
                    deepest_penetration,
                    deepest_normal,
                    deepest_bounciness,
                );
            }
        }
    }
    
    // 9. Verifica gols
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
    player_config: &PlayerConfig,
    ball_config: &BallConfig,
    frames: u32,
) -> GameState {
    let mut future_state = state.clone();
    // Restaura configs que não são serializadas
    future_state.player_config = *player_config;
    future_state.ball_config = *ball_config;
    
    for _ in 0..frames {
        advance_frame(&mut future_state, inputs, walls, player_config, ball_config);
    }
    
    future_state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_game_state_serialization() {
        let player_config = PlayerConfig::default();
        let ball_config = BallConfig::default();
        let state = GameState::new(2, &player_config, &ball_config, 840.0, 400.0);
        let bytes = state.serialize();
        let restored = GameState::deserialize(&bytes);
        assert_eq!(state.tick, restored.tick);
        assert_eq!(state.players.len(), restored.players.len());
    }

    #[test]
    fn test_determinism() {
        let walls = FieldWalls::new();
        let player_config = PlayerConfig::default();
        let ball_config = BallConfig::default();
        let mut inputs = FrameInput::new();
        inputs.set_input(0, PlayerInput::new(PlayerInput::RIGHT));
        
        // Simula dois estados idênticos
        let mut state1 = GameState::new(2, &player_config, &ball_config, 840.0, 400.0);
        let mut state2 = GameState::new(2, &player_config, &ball_config, 840.0, 400.0);
        
        for _ in 0..100 {
            advance_frame(&mut state1, &inputs, &walls, &player_config, &ball_config);
            advance_frame(&mut state2, &inputs, &walls, &player_config, &ball_config);
        }
        
        // Devem ser idênticos
        assert_eq!(state1.checksum(), state2.checksum());
    }

    #[test]
    fn test_ball_collision() {
        let walls = FieldWalls::new();
        let player_config = PlayerConfig::default();
        let ball_config = BallConfig::default();
        let mut state = GameState::new(2, &player_config, &ball_config, 840.0, 400.0);
        
        // Move a bola em direção à parede
        state.ball.vel = Vec2::new(10.0, 0.0);
        state.ball.pos = Vec2::new(820.0, 200.0);
        
        let inputs = FrameInput::new();
        
        for _ in 0..10 {
            advance_frame(&mut state, &inputs, &walls, &player_config, &ball_config);
        }
        
        // A bola deve ter quicado (velocidade x negativa)
        assert!(state.ball.vel.x < 0.0);
    }
}
