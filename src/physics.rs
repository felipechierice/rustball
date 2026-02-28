//! Motor de física determinístico para o jogo estilo Haxball.
//! 
//! Este módulo implementa:
//! - Colisão círculo-círculo (jogadores e bola)
//! - Colisão círculo-segmento (paredes e gols)
//! - Resolução de colisões com coeficiente de restituição
//! - Fricção e damping
//! - Sistema de filtros de colisão via bitmasks

use crate::math::Vec2;
use serde::{Deserialize, Serialize};

/// Constantes de física do jogo (apenas timestep e bias)
pub mod constants {
    /// Tempo de um frame em segundos (60 FPS)
    pub const DT: f32 = 1.0 / 60.0;
    
    /// Separação mínima após colisão (evita overlap)
    pub const COLLISION_BIAS: f32 = 0.01;
}

/// Bitmasks de colisão para o sistema de filtros
pub mod collision_groups {
    /// Bola
    pub const C_BALL: u32 = 1;
    /// Time vermelho
    pub const C_RED: u32 = 2;
    /// Time azul
    pub const C_BLUE: u32 = 4;
    /// Paredes estáticas
    pub const C_WALL: u32 = 8;
    /// Todos os grupos (máscara universal)
    pub const C_ALL: u32 = 255;
}

use collision_groups::*;
use constants::*;

/// Configuração do jogador (carregada do JSON)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlayerConfig {
    pub radius: f32,
    pub mass: f32,
    pub acceleration: f32,
    pub max_speed: f32,
    pub damping: f32,
    pub kick_strength: f32,
    pub kick_radius: f32,
    pub kick_speed_factor: f32,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            radius: 15.0,
            mass: 1.0,
            acceleration: 0.1,
            max_speed: 5.0,
            damping: 0.96,
            kick_strength: 5.0,
            kick_radius: 28.0,
            kick_speed_factor: 0.9,
        }
    }
}

/// Configuração da bola (carregada do JSON)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BallConfig {
    pub radius: f32,
    pub mass: f32,
    pub damping: f32,
    pub max_speed: f32,
    pub bounciness: f32,
    pub color: [f32; 4], // RGBA normalizado (usado no frontend)
}

impl Default for BallConfig {
    fn default() -> Self {
        Self {
            radius: 10.0,
            mass: 0.5,
            damping: 0.99,
            max_speed: 15.0,
            bounciness: 0.5,
            color: [1.0, 1.0, 1.0, 1.0], // Branco
        }
    }
}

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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Player {
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub mass: f32,
    pub team: u8, // 0 = time vermelho, 1 = time azul
    pub is_holding_kick: bool, // Se está segurando a tecla de chute
    pub kick_ready: bool, // Se o chute está "carregado" (pronto para disparar no contato)
    /// Nome do jogador (username) - NÃO serializado para evitar desync
    #[serde(skip, default = "default_username")]
    pub username: String,
    /// Grupo de colisão (quem eu sou)
    pub c_group: u32,
    /// Máscara de colisão (com quem eu colido)
    pub c_mask: u32,
}

/// Função auxiliar para valor padrão do username na deserialização
fn default_username() -> String {
    String::from("Player")
}

impl Default for Player {
    fn default() -> Self {
        Self {
            pos: Vec2::ZERO,
            vel: Vec2::ZERO,
            radius: 15.0,
            mass: 1.0,
            team: 0,
            is_holding_kick: false,
            kick_ready: false,
            username: String::from("Player"),
            c_group: C_RED,
            c_mask: C_ALL,
        }
    }
}

impl Player {
    pub fn new(pos: Vec2, team: u8, config: &PlayerConfig) -> Self {
        let c_group = if team == 0 { C_RED } else { C_BLUE };
        Self {
            pos,
            vel: Vec2::ZERO,
            radius: config.radius,
            mass: config.mass,
            team,
            is_holding_kick: false,
            kick_ready: false,
            username: String::from("Player"),
            c_group,
            c_mask: C_ALL,
        }
    }

    /// Aplica input ao jogador
    pub fn apply_input(&mut self, input: PlayerInput, config: &PlayerConfig) {
        let dir = input.get_direction();
        self.vel += dir * config.acceleration;
        
        // Limita velocidade máxima
        // Se estiver segurando chute, aplica o fator de redução
        let effective_max_speed = if input.is_kicking() {
            config.max_speed * config.kick_speed_factor
        } else {
            config.max_speed
        };
        
        let speed_sq = self.vel.length_squared();
        let max_sq = effective_max_speed * effective_max_speed;
        if speed_sq > max_sq {
            self.vel = self.vel.normalize_with_length_sq(speed_sq) * effective_max_speed;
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
    pub fn update(&mut self, config: &PlayerConfig) {
        self.pos += self.vel;
        self.vel *= config.damping;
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
    /// Grupo de colisão (quem eu sou)
    pub c_group: u32,
    /// Máscara de colisão (com quem eu colido)
    pub c_mask: u32,
}

impl Default for Ball {
    fn default() -> Self {
        Self {
            pos: Vec2::new(420.0, 200.0),
            vel: Vec2::ZERO,
            radius: 10.0,
            mass: 0.5,
            c_group: C_BALL,
            c_mask: C_ALL,
        }
    }
}

impl Ball {
    pub fn new(pos: Vec2, config: &BallConfig) -> Self {
        Self {
            pos,
            vel: Vec2::ZERO,
            radius: config.radius,
            mass: config.mass,
            c_group: C_BALL,
            c_mask: C_ALL,
        }
    }

    /// Atualiza posição e aplica damping
    pub fn update(&mut self, config: &BallConfig) {
        self.pos += self.vel;
        self.vel *= config.damping;
        
        // Limita velocidade máxima
        let speed_sq = self.vel.length_squared();
        let max_sq = config.max_speed * config.max_speed;
        if speed_sq > max_sq {
            self.vel = self.vel.normalize_with_length_sq(speed_sq) * config.max_speed;
        }
    }

    /// Reseta a bola para o centro
    pub fn reset(&mut self, field_width: f32, field_height: f32) {
        self.pos = Vec2::new(field_width / 2.0, field_height / 2.0);
        self.vel = Vec2::ZERO;
    }
}

/// Segmento de linha para paredes
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Segment {
    pub start: Vec2,
    pub end: Vec2,
    /// Grupo de colisão (quem eu sou)
    pub c_group: u32,
    /// Máscara de colisão (com quem eu colido)
    pub c_mask: u32,
    /// Coeficiente de restituição (bounciness)
    pub bounciness: f32,
}

impl Segment {
    pub fn new(start: Vec2, end: Vec2) -> Self {
        Self { 
            start, 
            end,
            c_group: C_WALL,
            c_mask: C_ALL,
            bounciness: 0.7,
        }
    }
    
    pub fn with_collision(start: Vec2, end: Vec2, c_group: u32, c_mask: u32, bounciness: f32) -> Self {
        Self { start, end, c_group, c_mask, bounciness }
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

/// Círculo estático para colisão (decorativo como postes de gol)
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CircleCollider {
    pub pos: Vec2,
    pub radius: f32,
    /// Grupo de colisão (quem eu sou)
    pub c_group: u32,
    /// Máscara de colisão (com quem eu colido)
    pub c_mask: u32,
    /// Coeficiente de restituição (bounciness)
    pub bounciness: f32,
}

impl CircleCollider {
    pub fn new(pos: Vec2, radius: f32) -> Self {
        Self {
            pos,
            radius,
            c_group: C_WALL,
            c_mask: C_ALL,
            bounciness: 0.7,
        }
    }
    
    pub fn with_collision(pos: Vec2, radius: f32, c_group: u32, c_mask: u32, bounciness: f32) -> Self {
        Self { pos, radius, c_group, c_mask, bounciness }
    }
}

/// Sistema de colisão
pub struct CollisionSystem;

impl CollisionSystem {
    /// Verifica se dois objetos devem colidir baseado em suas bitmasks
    #[inline]
    pub fn should_collide(a_group: u32, a_mask: u32, b_group: u32, b_mask: u32) -> bool {
        (a_mask & b_group) != 0 && (b_mask & a_group) != 0
    }
    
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
    
    /// Verifica colisão entre dois círculos com filtro de bitmask
    #[inline]
    pub fn circle_circle_filtered(
        pos1: Vec2,
        radius1: f32,
        c_group1: u32,
        c_mask1: u32,
        pos2: Vec2,
        radius2: f32,
        c_group2: u32,
        c_mask2: u32,
    ) -> Option<(f32, Vec2)> {
        // Early exit se as máscaras não permitem colisão
        if !Self::should_collide(c_group1, c_mask1, c_group2, c_mask2) {
            return None;
        }
        Self::circle_circle(pos1, radius1, pos2, radius2)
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
    
    /// Verifica colisão círculo-segmento com filtro de bitmask
    #[inline]
    pub fn circle_segment_filtered(
        pos: Vec2,
        radius: f32,
        c_group: u32,
        c_mask: u32,
        segment: &Segment,
    ) -> Option<(f32, Vec2)> {
        // Early exit se as máscaras não permitem colisão
        if !Self::should_collide(c_group, c_mask, segment.c_group, segment.c_mask) {
            return None;
        }
        Self::circle_segment(pos, radius, segment)
    }
    
    /// Verifica colisão círculo-círculo estático (collider)
    /// A normal retornada aponta DO collider PARA o objeto móvel (para empurrá-lo para fora)
    #[inline]
    pub fn circle_collider_filtered(
        pos: Vec2,
        radius: f32,
        c_group: u32,
        c_mask: u32,
        collider: &CircleCollider,
    ) -> Option<(f32, Vec2)> {
        // Early exit se as máscaras não permitem colisão
        if !Self::should_collide(c_group, c_mask, collider.c_group, collider.c_mask) {
            return None;
        }
        // Inverte a ordem para que a normal aponte do collider para o objeto móvel
        if let Some((penetration, normal)) = Self::circle_circle(collider.pos, collider.radius, pos, radius) {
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

        // Calcula velocidade relativa (velocidade do corpo 2 em relação ao corpo 1)
        let rel_vel = *vel2 - *vel1;
        let rel_vel_normal = rel_vel.dot(normal);

        // Não resolve se os objetos estão se separando (rel_vel_normal > 0 significa separação)
        if rel_vel_normal > 0.0 {
            return;
        }

        // Calcula impulso
        let j = -(1.0 + restitution) * rel_vel_normal / (1.0 / mass1 + 1.0 / mass2);

        // Aplica impulso
        let impulse = normal * j;
        *vel1 -= impulse / mass1;
        *vel2 += impulse / mass2;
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

/// Paredes do campo (agora carregadas do Stadium)
/// Esta estrutura é mantida para retrocompatibilidade e é usada quando não há Stadium carregado
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FieldWalls {
    pub segments: Vec<Segment>,
    pub circles: Vec<CircleCollider>,
    pub field_width: f32,
    pub field_height: f32,
    pub goal_width: f32,
    pub goal_height: f32,
}

impl FieldWalls {
    /// Cria um campo padrão (usado quando não há Stadium carregado)
    pub fn new() -> Self {
        Self::with_dimensions(840.0, 400.0, 10.0, 140.0)
    }
    
    /// Cria um campo com dimensões customizadas
    pub fn with_dimensions(field_width: f32, field_height: f32, goal_width: f32, goal_height: f32) -> Self {
        let mut segments = Vec::new();
        
        let w = field_width;
        let h = field_height;
        let gw = goal_width;
        let gh = goal_height;
        let goal_y_start = (h - gh) / 2.0;
        let goal_y_end = goal_y_start + gh;

        // Parede superior
        segments.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(w, 0.0)));
        
        // Parede inferior
        segments.push(Segment::new(Vec2::new(0.0, h), Vec2::new(w, h)));
        
        // Parede esquerda (com abertura para o gol)
        segments.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, goal_y_start)));
        segments.push(Segment::new(Vec2::new(0.0, goal_y_end), Vec2::new(0.0, h)));
        
        // Gol esquerdo (fundo e lados)
        segments.push(Segment::new(Vec2::new(-gw, goal_y_start), Vec2::new(-gw, goal_y_end)));
        segments.push(Segment::new(Vec2::new(-gw, goal_y_start), Vec2::new(0.0, goal_y_start)));
        segments.push(Segment::new(Vec2::new(-gw, goal_y_end), Vec2::new(0.0, goal_y_end)));
        
        // Parede direita (com abertura para o gol)
        segments.push(Segment::new(Vec2::new(w, 0.0), Vec2::new(w, goal_y_start)));
        segments.push(Segment::new(Vec2::new(w, goal_y_end), Vec2::new(w, h)));
        
        // Gol direito (fundo e lados)
        segments.push(Segment::new(Vec2::new(w + gw, goal_y_start), Vec2::new(w + gw, goal_y_end)));
        segments.push(Segment::new(Vec2::new(w, goal_y_start), Vec2::new(w + gw, goal_y_start)));
        segments.push(Segment::new(Vec2::new(w, goal_y_end), Vec2::new(w + gw, goal_y_end)));

        Self { 
            segments, 
            circles: Vec::new(),
            field_width,
            field_height,
            goal_width,
            goal_height,
        }
    }
    
    /// Verifica se a bola está dentro de um dos gols
    /// Retorna: 0 = sem gol, 1 = gol do time vermelho (bola no gol esquerdo), 2 = gol do time azul
    pub fn check_goal(&self, ball_pos: Vec2) -> u8 {
        let goal_y_start = (self.field_height - self.goal_height) / 2.0;
        let goal_y_end = goal_y_start + self.goal_height;
        
        // Gol esquerdo (time azul marca)
        if ball_pos.x < 0.0 && ball_pos.y > goal_y_start && ball_pos.y < goal_y_end {
            return 2; // Time azul marcou
        }
        
        // Gol direito (time vermelho marca)
        if ball_pos.x > self.field_width && ball_pos.y > goal_y_start && ball_pos.y < goal_y_end {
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
pub fn apply_kick(player: &mut Player, ball: &mut Ball, config: &PlayerConfig) {
    // Só chuta se o chute estiver carregado (segurando tecla + não chutou ainda)
    if !player.can_kick() {
        return;
    }

    let dist_sq = player.pos.distance_squared(ball.pos);
    let kick_range = config.kick_radius;
    let kick_range_sq = kick_range * kick_range;

    if dist_sq <= kick_range_sq && dist_sq > 0.0 {
        // Direção do chute: do jogador para a bola
        let kick_dir = (ball.pos - player.pos).normalize();
        
        // Aplica força do chute
        ball.vel += kick_dir * config.kick_strength;
        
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
