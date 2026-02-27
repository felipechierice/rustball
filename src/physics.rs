//! Motor de física determinístico para o jogo estilo Haxball.
//! 
//! Este módulo implementa:
//! - Colisão círculo-círculo (jogadores e bola)
//! - Colisão círculo-segmento (paredes e gols)
//! - Resolução de colisões com coeficiente de restituição
//! - Fricção e damping

use crate::math::Vec2;
use serde::{Deserialize, Serialize};

/// Constantes de física do jogo (ajustáveis para gameplay)
pub mod constants {
    /// Tempo de um frame em segundos (60 FPS)
    pub const DT: f32 = 1.0 / 60.0;
    
    /// Dimensões do campo
    pub const FIELD_WIDTH: f32 = 840.0;
    pub const FIELD_HEIGHT: f32 = 400.0;
    
    /// Dimensões do gol
    pub const GOAL_WIDTH: f32 = 10.0;
    pub const GOAL_HEIGHT: f32 = 140.0;
    
    /// Propriedades do jogador
    pub const PLAYER_RADIUS: f32 = 15.0;
    pub const PLAYER_MASS: f32 = 1.0;
    pub const PLAYER_ACCELERATION: f32 = 0.1;
    pub const PLAYER_MAX_SPEED: f32 = 5.0;
    pub const PLAYER_DAMPING: f32 = 0.96;
    pub const PLAYER_KICK_STRENGTH: f32 = 5.0;
    pub const PLAYER_KICK_RADIUS: f32 = 28.0; // Aumentado para garantir chute quando encostado (15 + 10 + margem)
    
    /// Propriedades da bola
    pub const BALL_RADIUS: f32 = 10.0;
    pub const BALL_MASS: f32 = 0.5;
    pub const BALL_DAMPING: f32 = 0.99;
    pub const BALL_MAX_SPEED: f32 = 15.0;
    
    /// Coeficiente de restituição (elasticidade das colisões)
    pub const RESTITUTION_PLAYER_BALL: f32 = 0.5;
    pub const RESTITUTION_PLAYER_PLAYER: f32 = 0.5;
    pub const RESTITUTION_WALL: f32 = 0.7;
    
    /// Separação mínima após colisão (evita overlap)
    pub const COLLISION_BIAS: f32 = 0.01;
}

use constants::*;

/// Bitmask de inputs do jogador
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
        // Normaliza a diagonal para evitar movimento mais rápido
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

/// Estado de um jogador
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Player {
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub mass: f32,
    pub team: u8, // 0 = time vermelho, 1 = time azul
    pub is_holding_kick: bool, // Se está segurando a tecla de chute
    pub kick_ready: bool, // Se o chute está "carregado" (pronto para disparar no contato)
}

impl Default for Player {
    fn default() -> Self {
        Self {
            pos: Vec2::ZERO,
            vel: Vec2::ZERO,
            radius: PLAYER_RADIUS,
            mass: PLAYER_MASS,
            team: 0,
            is_holding_kick: false,
            kick_ready: false,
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
            is_holding_kick: false,
            kick_ready: false,
        }
    }

    /// Aplica input ao jogador
    pub fn apply_input(&mut self, input: PlayerInput) {
        let dir = input.get_direction();
        self.vel += dir * PLAYER_ACCELERATION;
        
        // Limita velocidade máxima
        let speed_sq = self.vel.length_squared();
        let max_sq = PLAYER_MAX_SPEED * PLAYER_MAX_SPEED;
        if speed_sq > max_sq {
            self.vel = self.vel.normalize_with_length_sq(speed_sq) * PLAYER_MAX_SPEED;
        }
    }

    /// Atualiza estado do chute baseado no input
    pub fn update_kick_state(&mut self, input: PlayerInput) {
        let is_pressing_kick = input.is_kicking();
        
        if is_pressing_kick && !self.is_holding_kick {
            // Acabou de pressionar a tecla: carrega o chute
            self.kick_ready = true;
        }
        
        self.is_holding_kick = is_pressing_kick;
        
        // Se soltou a tecla, descarrega o chute
        if !is_pressing_kick {
            self.kick_ready = false;
        }
    }

    /// Atualiza posição e aplica damping
    pub fn update(&mut self) {
        self.pos += self.vel;
        self.vel *= PLAYER_DAMPING;
    }

    /// Verifica se pode chutar (está segurando tecla e chute está carregado)
    pub fn can_kick(&self) -> bool {
        self.is_holding_kick && self.kick_ready
    }
}

/// Estado da bola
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

    /// Atualiza posição e aplica damping
    pub fn update(&mut self) {
        self.pos += self.vel;
        self.vel *= BALL_DAMPING;
        
        // Limita velocidade máxima
        let speed_sq = self.vel.length_squared();
        let max_sq = BALL_MAX_SPEED * BALL_MAX_SPEED;
        if speed_sq > max_sq {
            self.vel = self.vel.normalize_with_length_sq(speed_sq) * BALL_MAX_SPEED;
        }
    }

    /// Reseta a bola para o centro
    pub fn reset(&mut self) {
        self.pos = Vec2::new(FIELD_WIDTH / 2.0, FIELD_HEIGHT / 2.0);
        self.vel = Vec2::ZERO;
    }
}

/// Segmento de linha para paredes
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub start: Vec2,
    pub end: Vec2,
}

impl Segment {
    pub fn new(start: Vec2, end: Vec2) -> Self {
        Self { start, end }
    }

    /// Calcula o ponto mais próximo do segmento a um ponto dado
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

    /// Calcula a normal do segmento (perpendicular)
    pub fn normal(&self) -> Vec2 {
        let dir = self.end - self.start;
        Vec2::new(-dir.y, dir.x).normalize()
    }
}

/// Sistema de colisão
pub struct CollisionSystem;

impl CollisionSystem {
    /// Verifica colisão entre dois círculos usando distância ao quadrado
    /// Retorna (colidiu, profundidade_penetração, normal)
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
            // Colisão detectada
            let dist = dist_sq.sqrt(); // sqrt necessário apenas quando há colisão
            let penetration = min_dist - dist;
            let normal = delta / dist; // Normalizado
            Some((penetration, normal))
        } else {
            None
        }
    }

    /// Verifica colisão círculo-segmento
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

    /// Resolve colisão entre dois corpos circulares (conservação de momento)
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
        // Separa os corpos
        let total_mass = mass1 + mass2;
        let separation = penetration + COLLISION_BIAS;
        *pos1 -= normal * (separation * mass2 / total_mass);
        *pos2 += normal * (separation * mass1 / total_mass);

        // Calcula velocidade relativa
        let rel_vel = *vel1 - *vel2;
        let rel_vel_normal = rel_vel.dot(normal);

        // Não resolve se os objetos estão se separando
        if rel_vel_normal > 0.0 {
            return;
        }

        // Calcula impulso
        let j = -(1.0 + restitution) * rel_vel_normal / (1.0 / mass1 + 1.0 / mass2);

        // Aplica impulso
        let impulse = normal * j;
        *vel1 += impulse / mass1;
        *vel2 -= impulse / mass2;
    }

    /// Resolve colisão de um corpo com uma parede estática
    pub fn resolve_wall_collision(
        pos: &mut Vec2,
        vel: &mut Vec2,
        penetration: f32,
        normal: Vec2,
        restitution: f32,
    ) {
        // Separa da parede
        *pos += normal * (penetration + COLLISION_BIAS);

        // Reflete velocidade
        let vel_normal = vel.dot(normal);
        if vel_normal < 0.0 {
            *vel -= normal * vel_normal * (1.0 + restitution);
        }
    }
}

/// Paredes do campo (geradas uma vez)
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

        // Parede superior
        walls.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(w, 0.0)));
        
        // Parede inferior
        walls.push(Segment::new(Vec2::new(0.0, h), Vec2::new(w, h)));
        
        // Parede esquerda (com abertura para o gol)
        walls.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, goal_y_start)));
        walls.push(Segment::new(Vec2::new(0.0, goal_y_end), Vec2::new(0.0, h)));
        
        // Gol esquerdo (fundo e lados)
        walls.push(Segment::new(Vec2::new(-gw, goal_y_start), Vec2::new(-gw, goal_y_end)));
        walls.push(Segment::new(Vec2::new(-gw, goal_y_start), Vec2::new(0.0, goal_y_start)));
        walls.push(Segment::new(Vec2::new(-gw, goal_y_end), Vec2::new(0.0, goal_y_end)));
        
        // Parede direita (com abertura para o gol)
        walls.push(Segment::new(Vec2::new(w, 0.0), Vec2::new(w, goal_y_start)));
        walls.push(Segment::new(Vec2::new(w, goal_y_end), Vec2::new(w, h)));
        
        // Gol direito (fundo e lados)
        walls.push(Segment::new(Vec2::new(w + gw, goal_y_start), Vec2::new(w + gw, goal_y_end)));
        walls.push(Segment::new(Vec2::new(w, goal_y_start), Vec2::new(w + gw, goal_y_start)));
        walls.push(Segment::new(Vec2::new(w, goal_y_end), Vec2::new(w + gw, goal_y_end)));

        Self { walls }
    }
    
    /// Verifica se a bola está dentro de um dos gols
    /// Retorna: 0 = sem gol, 1 = gol do time vermelho (bola no gol esquerdo), 2 = gol do time azul
    pub fn check_goal(&self, ball_pos: Vec2) -> u8 {
        let gh = GOAL_HEIGHT;
        let goal_y_start = (FIELD_HEIGHT - gh) / 2.0;
        let goal_y_end = goal_y_start + gh;
        
        // Gol esquerdo (time azul marca)
        if ball_pos.x < 0.0 && ball_pos.y > goal_y_start && ball_pos.y < goal_y_end {
            return 2; // Time azul marcou
        }
        
        // Gol direito (time vermelho marca)
        if ball_pos.x > FIELD_WIDTH && ball_pos.y > goal_y_start && ball_pos.y < goal_y_end {
            return 1; // Time vermelho marcou
        }
        
        0
    }
}

/// Aplica chute do jogador na bola
/// 
/// Nova mecânica:
/// - Jogador deve segurar tecla de chute para "carregar"
/// - Quando a bola entra no raio de chute, o chute é executado
/// - Após chutar, precisa soltar e pressionar novamente para chutar de novo
pub fn apply_kick(player: &mut Player, ball: &mut Ball) {
    // Só chuta se o chute estiver carregado (segurando tecla + não chutou ainda)
    if !player.can_kick() {
        return;
    }

    let dist_sq = player.pos.distance_squared(ball.pos);
    let kick_range = PLAYER_KICK_RADIUS;
    let kick_range_sq = kick_range * kick_range;

    if dist_sq <= kick_range_sq && dist_sq > 0.0 {
        // Direção do chute: do jogador para a bola
        let kick_dir = (ball.pos - player.pos).normalize();
        
        // Aplica força do chute
        ball.vel += kick_dir * PLAYER_KICK_STRENGTH;
        
        // Descarrega o chute (precisa soltar e pressionar de novo)
        player.kick_ready = false;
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
