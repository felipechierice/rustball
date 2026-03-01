//! Motor de física determinístico 2D para jogos multiplayer.
//! 
//! Este módulo implementa:
//! - Colisão círculo-círculo (entidades dinâmicas)
//! - Colisão círculo-segmento (paredes e obstáculos)
//! - Resolução de colisões com coeficiente de restituição
//! - Fricção e damping
//! - Sistema de filtros de colisão via bitmasks

use crate::math::Vec2;
use serde::{Deserialize, Serialize};

/// Constantes de física do jogo
/// 
/// Estas constantes são "implementation details" do motor de física.
/// Valores cuidadosamente escolhidos para funcionar bem em qualquer tipo de jogo.
/// Para ajustes específicos de gameplay, use as configurações do Stadium JSON.
pub mod constants {
    /// Tempo de um frame em segundos (60 FPS fixo para determinismo)
    pub const DT: f32 = 1.0 / 60.0;
    
    /// Separação mínima após colisão (evita overlap residual)
    pub const COLLISION_BIAS: f32 = 0.01;
    
    /// Threshold mínimo de penetração para considerar colisão válida.
    /// Valores menores são ruído numérico de ponto flutuante.
    pub const MIN_PENETRATION_THRESHOLD: f32 = 0.001;
    
    /// Fator de movimento seguro por sub-step (70% do raio).
    /// Garante que entidades nunca "pulem" através de paredes finas.
    /// Valor derivado empiricamente: 0.7 oferece boa margem de segurança
    /// sem criar sub-steps desnecessários.
    pub const SAFE_MOVE_FACTOR: f32 = 0.7;
    
    /// Quadrado do fator de movimento seguro (pré-calculado para evitar multiplicação)
    pub const SAFE_MOVE_FACTOR_SQ: f32 = SAFE_MOVE_FACTOR * SAFE_MOVE_FACTOR;
}

/// Bitmasks de colisão para o sistema de filtros
pub mod collision_groups {
    /// Grupo genérico 1
    pub const C_GROUP_1: u32 = 1 << 0;
    /// Grupo genérico 2
    pub const C_GROUP_2: u32 = 1 << 1;
    /// Grupo genérico 3
    pub const C_GROUP_3: u32 = 1 << 2;
    /// Grupo genérico 4 (paredes estáticas)
    pub const C_GROUP_4: u32 = 1 << 3;
    /// Todos os grupos (máscara universal)
    pub const C_ALL: u32 = 0xFFFFFFFF;
}

use collision_groups::*;
use constants::*;

/// Bitmask de inputs genéricos (controles)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameInput(pub u8);

impl GameInput {
    pub const BTN_1: u8 = 1 << 0;  // Botão de ação 1
    pub const BTN_2: u8 = 1 << 1;  // Botão de ação 2
    pub const BTN_3: u8 = 1 << 2;  // Botão de ação 3
    pub const UP: u8 = 1 << 3;
    pub const DOWN: u8 = 1 << 4;
    pub const LEFT: u8 = 1 << 5;
    pub const RIGHT: u8 = 1 << 6;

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

    /// Verifica se um botão específico está pressionado
    #[inline]
    pub fn is_button_pressed(&self, button: u8) -> bool {
        self.is_pressed(button)
    }
}



/// Segmento de linha para paredes
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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
            c_group: C_GROUP_4, // Padrão: grupo de paredes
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

/// Círculo estático para colisão (obstáculos fixos, postes, etc.)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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
            c_group: C_GROUP_4, // Padrão: grupo de paredes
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

/// Estrutura genérica de paredes e colisores estáticos do campo.
/// 
/// Esta estrutura mantém geometria estática do mundo (paredes, bordas, etc).
/// Simplificada para remover lógica específica de futebol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldWalls {
    pub segments: Vec<Segment>,
    pub circles: Vec<CircleCollider>,
    pub field_width: f32,
    pub field_height: f32,
}

impl Default for FieldWalls {
    fn default() -> Self {
        Self::new() // Usa as dimensões padrão 840x400
    }
}

impl FieldWalls {
    /// Cria um campo retangular fechado simples (arena genérica)
    pub fn new() -> Self {
        Self::with_dimensions(840.0, 400.0)
    }
    
    /// Cria uma arena retangular fechada com dimensões customizadas
    pub fn with_dimensions(field_width: f32, field_height: f32) -> Self {
        let mut segments = Vec::new();
        
        let w = field_width;
        let h = field_height;

        // Parede superior
        segments.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(w, 0.0)));
        
        // Parede inferior
        segments.push(Segment::new(Vec2::new(0.0, h), Vec2::new(w, h)));
        
        // Parede esquerda (completa)
        segments.push(Segment::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, h)));
        
        // Parede direita (completa)
        segments.push(Segment::new(Vec2::new(w, 0.0), Vec2::new(w, h)));

        Self { 
            segments, 
            circles: Vec::new(),
            field_width,
            field_height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_game_input() {
        let input = GameInput::new(GameInput::UP | GameInput::RIGHT);
        assert!(input.is_pressed(GameInput::UP));
        assert!(input.is_pressed(GameInput::RIGHT));
        assert!(!input.is_pressed(GameInput::DOWN));
        assert!(!input.is_pressed(GameInput::BTN_1));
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
