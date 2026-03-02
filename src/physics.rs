//! Motor de física determinístico 2D para jogos multiplayer.
//! 
//! Este módulo implementa:
//! - Colisão círculo-círculo (entidades dinâmicas)
//! - Colisão círculo-segmento (paredes e obstáculos)
//! - Colisão círculo-box (OBB - Oriented Bounding Box)
//! - Colisão box-box (AABB fallback, SAT preparado para v2)
//! - Raycasting para queries de linha de visão
//! - Resolução de colisões com coeficiente de restituição
//! - Fricção e damping
//! - Sistema de filtros de colisão via bitmasks

use crate::math::Vec2;
use crate::entity::Shape;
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

// ============================================================================
// MÓDULO DE GEOMETRIA
// ============================================================================

/// Rotaciona um ponto em torno de um centro por um ângulo (em radianos).
/// 
/// # Argumentos
/// * `point` - Ponto a ser rotacionado
/// * `center` - Centro de rotação
/// * `angle` - Ângulo em radianos (positivo = sentido horário)
#[inline]
pub fn rotate_point(point: Vec2, center: Vec2, angle: f32) -> Vec2 {
    let translated = point - center;
    let rotated = translated.rotate(angle);
    rotated + center
}

/// Calcula os 4 vértices de um retângulo rotacionado (OBB).
/// 
/// Retorna os vértices no sentido horário começando pelo canto superior esquerdo.
/// 
/// # Argumentos
/// * `pos` - Centro do retângulo
/// * `width` - Largura total
/// * `height` - Altura total
/// * `angle` - Rotação em radianos
#[inline]
pub fn get_box_vertices(pos: Vec2, width: f32, height: f32, angle: f32) -> [Vec2; 4] {
    let hw = width * 0.5;
    let hh = height * 0.5;
    
    // Vértices locais (sem rotação)
    let corners = [
        Vec2::new(-hw, -hh), // Top-left
        Vec2::new(hw, -hh),  // Top-right
        Vec2::new(hw, hh),   // Bottom-right
        Vec2::new(-hw, hh),  // Bottom-left
    ];
    
    // Pré-calcula sin/cos uma vez
    let (sin, cos) = (angle.sin(), angle.cos());
    
    // Rotaciona e translada cada vértice
    [
        Vec2::new(
            pos.x + corners[0].x * cos - corners[0].y * sin,
            pos.y + corners[0].x * sin + corners[0].y * cos,
        ),
        Vec2::new(
            pos.x + corners[1].x * cos - corners[1].y * sin,
            pos.y + corners[1].x * sin + corners[1].y * cos,
        ),
        Vec2::new(
            pos.x + corners[2].x * cos - corners[2].y * sin,
            pos.y + corners[2].x * sin + corners[2].y * cos,
        ),
        Vec2::new(
            pos.x + corners[3].x * cos - corners[3].y * sin,
            pos.y + corners[3].x * sin + corners[3].y * cos,
        ),
    ]
}

/// Calcula os eixos de projeção para SAT de um OBB.
/// Retorna 2 eixos normais perpendiculares às arestas.
#[inline]
pub fn get_box_axes(angle: f32) -> [Vec2; 2] {
    let (sin, cos) = (angle.sin(), angle.cos());
    [
        Vec2::new(cos, sin),   // Eixo horizontal rotacionado
        Vec2::new(-sin, cos),  // Eixo vertical rotacionado
    ]
}

/// Projeta um conjunto de pontos em um eixo e retorna (min, max).
#[inline]
fn project_vertices(vertices: &[Vec2], axis: Vec2) -> (f32, f32) {
    let mut min = f32::MAX;
    let mut max = f32::MIN;
    
    for v in vertices {
        let projection = v.dot(axis);
        if projection < min { min = projection; }
        if projection > max { max = projection; }
    }
    
    (min, max)
}

/// Projeta um círculo em um eixo e retorna (min, max).
#[inline]
#[allow(dead_code)]
fn project_circle(center: Vec2, radius: f32, axis: Vec2) -> (f32, f32) {
    let center_proj = center.dot(axis);
    (center_proj - radius, center_proj + radius)
}

/// Resultado de um raycast.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaycastResult {
    /// ID da entidade atingida
    pub entity_id: u32,
    /// Ponto de impacto
    pub point: Vec2,
    /// Normal da superfície no ponto de impacto
    pub normal: Vec2,
    /// Distância do início do raio até o ponto de impacto (0.0 a 1.0 como fração)
    pub t: f32,
}

// ============================================================================
// INPUT
// ============================================================================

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

// ============================================================================
// JOINTS (CONSTRAINTS)
// ============================================================================

/// Identificador único de um joint.
pub type JointId = u32;

/// Joint (restrição física) entre duas entidades.
/// 
/// Joints mantêm relações espaciais entre entidades, úteis para:
/// - Cordas e correntes (DistanceJoint)
/// - Rodas e dobradiças (RevoluteJoint)  
/// - Soldagem de objetos (WeldJoint)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Joint {
    /// Mantém duas entidades a uma distância fixa (como uma corda rígida).
    Distance {
        id: JointId,
        entity_a: u32,
        entity_b: u32,
        /// Distância alvo entre os centros
        length: f32,
        /// Rigidez da mola (0.0 = mole, 1.0 = rígido)
        stiffness: f32,
    },
    /// "Solda" duas entidades juntas (movem e giram como uma só).
    Weld {
        id: JointId,
        entity_a: u32,
        entity_b: u32,
        /// Offset relativo de B em relação a A (no frame local de A)
        local_offset: Vec2,
        /// Diferença de ângulo entre A e B
        angle_offset: f32,
    },
    /// Prende duas entidades por um pino, permitindo rotação relativa.
    Revolute {
        id: JointId,
        entity_a: u32,
        entity_b: u32,
        /// Ponto de ancoragem no frame local de A
        local_anchor_a: Vec2,
        /// Ponto de ancoragem no frame local de B
        local_anchor_b: Vec2,
    },
}

impl Joint {
    /// Retorna o ID do joint.
    pub fn id(&self) -> JointId {
        match self {
            Joint::Distance { id, .. } => *id,
            Joint::Weld { id, .. } => *id,
            Joint::Revolute { id, .. } => *id,
        }
    }
    
    /// Define o ID do joint.
    pub fn set_id(&mut self, new_id: JointId) {
        match self {
            Joint::Distance { id, .. } => *id = new_id,
            Joint::Weld { id, .. } => *id = new_id,
            Joint::Revolute { id, .. } => *id = new_id,
        }
    }
    
    /// Retorna os IDs das entidades conectadas como tupla (sempre 2 para joints binários).
    pub fn entities(&self) -> (u32, u32) {
        match self {
            Joint::Distance { entity_a, entity_b, .. } => (*entity_a, *entity_b),
            Joint::Weld { entity_a, entity_b, .. } => (*entity_a, *entity_b),
            Joint::Revolute { entity_a, entity_b, .. } => (*entity_a, *entity_b),
        }
    }
    
    /// Retorna os IDs das entidades conectadas (entity_a, Some(entity_b)).
    /// Segunda entidade é Option para suportar futuros joints de parede.
    pub fn entity_ids(&self) -> (u32, Option<u32>) {
        let (a, b) = self.entities();
        (a, Some(b))
    }
    
    /// Cria um DistanceJoint simples.
    pub fn distance(id: JointId, entity_a: u32, entity_b: u32, length: f32) -> Self {
        Joint::Distance {
            id,
            entity_a,
            entity_b,
            length,
            stiffness: 1.0, // Totalmente rígido por padrão
        }
    }
    
    /// Cria um WeldJoint simples (offset zero).
    pub fn weld(id: JointId, entity_a: u32, entity_b: u32) -> Self {
        Joint::Weld {
            id,
            entity_a,
            entity_b,
            local_offset: Vec2::ZERO,
            angle_offset: 0.0,
        }
    }
    
    /// Cria um RevoluteJoint simples (âncoras no centro).
    pub fn revolute(id: JointId, entity_a: u32, entity_b: u32) -> Self {
        Joint::Revolute {
            id,
            entity_a,
            entity_b,
            local_anchor_a: Vec2::ZERO,
            local_anchor_b: Vec2::ZERO,
        }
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
    
    // ========================================================================
    // COLISÕES COM BOX (OBB)
    // ========================================================================
    
    /// Verifica colisão entre um círculo e um OBB (Oriented Bounding Box).
    /// 
    /// Usa a técnica de transformar o problema para o espaço local do box,
    /// onde ele se torna um AABB, e depois encontra o ponto mais próximo.
    /// 
    /// # Retorna
    /// `Some((penetration, normal))` se houver colisão, `None` caso contrário.
    /// A normal aponta do box para o círculo.
    pub fn circle_box(
        circle_pos: Vec2,
        circle_radius: f32,
        box_pos: Vec2,
        box_width: f32,
        box_height: f32,
        box_angle: f32,
    ) -> Option<(f32, Vec2)> {
        // Transforma o centro do círculo para o espaço local do box
        let delta = circle_pos - box_pos;
        let (sin, cos) = (box_angle.sin(), box_angle.cos());
        
        // Rotação inversa (transposta da matriz de rotação)
        let local_circle = Vec2::new(
            delta.x * cos + delta.y * sin,
            -delta.x * sin + delta.y * cos,
        );
        
        // Agora tratamos como AABB: encontra o ponto mais próximo no box
        let half_w = box_width * 0.5;
        let half_h = box_height * 0.5;
        
        let closest_local = Vec2::new(
            local_circle.x.clamp(-half_w, half_w),
            local_circle.y.clamp(-half_h, half_h),
        );
        
        // Distância do círculo ao ponto mais próximo
        let local_delta = local_circle - closest_local;
        let dist_sq = local_delta.length_squared();
        let radius_sq = circle_radius * circle_radius;
        
        if dist_sq >= radius_sq || dist_sq < 0.0001 {
            // Sem colisão, ou círculo está exatamente no centro (edge case)
            // Se o círculo está dentro do box, precisamos tratar diferente
            if dist_sq < 0.0001 && local_circle.x.abs() <= half_w && local_circle.y.abs() <= half_h {
                // Círculo está dentro do box - encontra a face mais próxima
                let dx_left = local_circle.x + half_w;
                let dx_right = half_w - local_circle.x;
                let dy_top = local_circle.y + half_h;
                let dy_bottom = half_h - local_circle.y;
                
                let min_dist = dx_left.min(dx_right).min(dy_top).min(dy_bottom);
                let penetration = min_dist + circle_radius;
                
                let local_normal = if min_dist == dx_left {
                    Vec2::new(-1.0, 0.0)
                } else if min_dist == dx_right {
                    Vec2::new(1.0, 0.0)
                } else if min_dist == dy_top {
                    Vec2::new(0.0, -1.0)
                } else {
                    Vec2::new(0.0, 1.0)
                };
                
                // Transforma normal de volta para o espaço global
                let world_normal = Vec2::new(
                    local_normal.x * cos - local_normal.y * sin,
                    local_normal.x * sin + local_normal.y * cos,
                );
                
                return Some((penetration, world_normal));
            }
            return None;
        }
        
        let dist = dist_sq.sqrt();
        let penetration = circle_radius - dist;
        
        // Normal no espaço local (aponta do box para o círculo)
        let local_normal = local_delta / dist;
        
        // Transforma normal de volta para o espaço global
        let world_normal = Vec2::new(
            local_normal.x * cos - local_normal.y * sin,
            local_normal.x * sin + local_normal.y * cos,
        );
        
        Some((penetration, world_normal))
    }
    
    /// Verifica colisão entre um círculo e um OBB com filtro de bitmask.
    #[inline]
    pub fn circle_box_filtered(
        circle_pos: Vec2,
        circle_radius: f32,
        circle_c_group: u32,
        circle_c_mask: u32,
        box_pos: Vec2,
        box_width: f32,
        box_height: f32,
        box_angle: f32,
        box_c_group: u32,
        box_c_mask: u32,
    ) -> Option<(f32, Vec2)> {
        if !Self::should_collide(circle_c_group, circle_c_mask, box_c_group, box_c_mask) {
            return None;
        }
        Self::circle_box(circle_pos, circle_radius, box_pos, box_width, box_height, box_angle)
    }
    
    /// Verifica colisão entre dois OBBs usando SAT simplificado.
    /// 
    /// **Nota:** Esta é uma implementação de fallback usando AABB quando ambos
    /// os boxes têm rotação zero. Para SAT completo com rotação, será implementado em v2.
    /// 
    /// # Retorna
    /// `Some((penetration, normal))` se houver colisão, `None` caso contrário.
    pub fn box_box(
        pos1: Vec2,
        width1: f32,
        height1: f32,
        angle1: f32,
        pos2: Vec2,
        width2: f32,
        height2: f32,
        angle2: f32,
    ) -> Option<(f32, Vec2)> {
        // Se ambos têm rotação ~0, usa AABB simples (muito mais rápido)
        const ANGLE_THRESHOLD: f32 = 0.01;
        if angle1.abs() < ANGLE_THRESHOLD && angle2.abs() < ANGLE_THRESHOLD {
            return Self::aabb_aabb(pos1, width1, height1, pos2, width2, height2);
        }
        
        // SAT completo para OBBs rotacionados
        let vertices1 = get_box_vertices(pos1, width1, height1, angle1);
        let vertices2 = get_box_vertices(pos2, width2, height2, angle2);
        
        let axes1 = get_box_axes(angle1);
        let axes2 = get_box_axes(angle2);
        
        let mut min_penetration = f32::MAX;
        let mut min_axis = Vec2::ZERO;
        
        // Testa os 4 eixos (2 de cada box)
        for axis in axes1.iter().chain(axes2.iter()) {
            let (min1, max1) = project_vertices(&vertices1, *axis);
            let (min2, max2) = project_vertices(&vertices2, *axis);
            
            // Verifica overlap
            let overlap = (max1.min(max2)) - (min1.max(min2));
            
            if overlap <= 0.0 {
                // Eixo separador encontrado - sem colisão
                return None;
            }
            
            if overlap < min_penetration {
                min_penetration = overlap;
                // Determina direção da normal
                let center1 = (min1 + max1) * 0.5;
                let center2 = (min2 + max2) * 0.5;
                if center2 > center1 {
                    min_axis = *axis;
                } else {
                    min_axis = *axis * -1.0;
                }
            }
        }
        
        Some((min_penetration, min_axis.normalize()))
    }
    
    /// Colisão AABB vs AABB (axis-aligned, sem rotação).
    /// Muito mais rápida que SAT para boxes não rotacionados.
    pub fn aabb_aabb(
        pos1: Vec2,
        width1: f32,
        height1: f32,
        pos2: Vec2,
        width2: f32,
        height2: f32,
    ) -> Option<(f32, Vec2)> {
        let half_w1 = width1 * 0.5;
        let half_h1 = height1 * 0.5;
        let half_w2 = width2 * 0.5;
        let half_h2 = height2 * 0.5;
        
        let dx = pos2.x - pos1.x;
        let dy = pos2.y - pos1.y;
        
        let overlap_x = (half_w1 + half_w2) - dx.abs();
        let overlap_y = (half_h1 + half_h2) - dy.abs();
        
        if overlap_x <= 0.0 || overlap_y <= 0.0 {
            return None;
        }
        
        // Retorna o eixo de menor penetração
        if overlap_x < overlap_y {
            let normal = if dx > 0.0 {
                Vec2::new(1.0, 0.0)
            } else {
                Vec2::new(-1.0, 0.0)
            };
            Some((overlap_x, normal))
        } else {
            let normal = if dy > 0.0 {
                Vec2::new(0.0, 1.0)
            } else {
                Vec2::new(0.0, -1.0)
            };
            Some((overlap_y, normal))
        }
    }
    
    /// Verifica colisão entre dois OBBs com filtro de bitmask.
    #[inline]
    pub fn box_box_filtered(
        pos1: Vec2,
        width1: f32,
        height1: f32,
        angle1: f32,
        c_group1: u32,
        c_mask1: u32,
        pos2: Vec2,
        width2: f32,
        height2: f32,
        angle2: f32,
        c_group2: u32,
        c_mask2: u32,
    ) -> Option<(f32, Vec2)> {
        if !Self::should_collide(c_group1, c_mask1, c_group2, c_mask2) {
            return None;
        }
        Self::box_box(pos1, width1, height1, angle1, pos2, width2, height2, angle2)
    }
    
    // ========================================================================
    // COLISÃO GENÉRICA POR SHAPE
    // ========================================================================
    
    /// Verifica colisão entre duas formas genéricas (Shape).
    /// 
    /// Esta é a função principal para colisão entre entidades.
    /// Despacha para a função de colisão apropriada baseado no tipo de cada shape.
    /// 
    /// # Argumentos
    /// * `pos1`, `shape1`, `angle1` - Posição, forma e rotação da primeira entidade
    /// * `pos2`, `shape2`, `angle2` - Posição, forma e rotação da segunda entidade
    /// 
    /// # Retorna
    /// `Some((penetration, normal))` onde normal aponta de shape1 para shape2.
    pub fn shape_shape(
        pos1: Vec2,
        shape1: &Shape,
        angle1: f32,
        pos2: Vec2,
        shape2: &Shape,
        angle2: f32,
    ) -> Option<(f32, Vec2)> {
        match (shape1, shape2) {
            (Shape::Circle { radius: r1 }, Shape::Circle { radius: r2 }) => {
                Self::circle_circle(pos1, *r1, pos2, *r2)
            }
            (Shape::Circle { radius }, Shape::Box { width, height }) => {
                Self::circle_box(pos1, *radius, pos2, *width, *height, angle2)
            }
            (Shape::Box { width, height }, Shape::Circle { radius }) => {
                // Inverte a normal pois circle_box retorna normal do box para o círculo
                Self::circle_box(pos2, *radius, pos1, *width, *height, angle1)
                    .map(|(p, n)| (p, n * -1.0))
            }
            (Shape::Box { width: w1, height: h1 }, Shape::Box { width: w2, height: h2 }) => {
                Self::box_box(pos1, *w1, *h1, angle1, pos2, *w2, *h2, angle2)
            }
        }
    }
    
    /// Verifica colisão entre duas formas com filtro de bitmask.
    #[inline]
    pub fn shape_shape_filtered(
        pos1: Vec2,
        shape1: &Shape,
        angle1: f32,
        c_group1: u32,
        c_mask1: u32,
        pos2: Vec2,
        shape2: &Shape,
        angle2: f32,
        c_group2: u32,
        c_mask2: u32,
    ) -> Option<(f32, Vec2)> {
        if !Self::should_collide(c_group1, c_mask1, c_group2, c_mask2) {
            return None;
        }
        Self::shape_shape(pos1, shape1, angle1, pos2, shape2, angle2)
    }
    
    // ========================================================================
    // RAYCASTING
    // ========================================================================
    
    /// Calcula interseção de um raio com um círculo.
    /// 
    /// # Retorna
    /// `Some(t)` onde t é a fração ao longo do raio (0.0 = start, 1.0 = end).
    /// Retorna o menor t positivo (primeira interseção).
    pub fn ray_circle(
        ray_start: Vec2,
        ray_end: Vec2,
        circle_pos: Vec2,
        circle_radius: f32,
    ) -> Option<(f32, Vec2)> {
        let d = ray_end - ray_start;
        let f = ray_start - circle_pos;
        
        let a = d.dot(d);
        let b = 2.0 * f.dot(d);
        let c = f.dot(f) - circle_radius * circle_radius;
        
        let discriminant = b * b - 4.0 * a * c;
        
        if discriminant < 0.0 {
            return None;
        }
        
        let sqrt_disc = discriminant.sqrt();
        let t1 = (-b - sqrt_disc) / (2.0 * a);
        let t2 = (-b + sqrt_disc) / (2.0 * a);
        
        // Pega o menor t positivo que está no range [0, 1]
        let t = if t1 >= 0.0 && t1 <= 1.0 {
            t1
        } else if t2 >= 0.0 && t2 <= 1.0 {
            t2
        } else {
            return None;
        };
        
        let hit_point = ray_start + d * t;
        let normal = (hit_point - circle_pos).normalize();
        
        Some((t, normal))
    }
    
    /// Calcula interseção de um raio com um OBB.
    /// 
    /// Usa a técnica de transformar o raio para o espaço local do box
    /// onde ele se torna um AABB.
    pub fn ray_box(
        ray_start: Vec2,
        ray_end: Vec2,
        box_pos: Vec2,
        box_width: f32,
        box_height: f32,
        box_angle: f32,
    ) -> Option<(f32, Vec2)> {
        // Transforma o raio para o espaço local do box
        let (sin, cos) = (box_angle.sin(), box_angle.cos());
        
        let start_local = {
            let d = ray_start - box_pos;
            Vec2::new(d.x * cos + d.y * sin, -d.x * sin + d.y * cos)
        };
        
        let end_local = {
            let d = ray_end - box_pos;
            Vec2::new(d.x * cos + d.y * sin, -d.x * sin + d.y * cos)
        };
        
        let dir = end_local - start_local;
        
        let half_w = box_width * 0.5;
        let half_h = box_height * 0.5;
        
        // Slab method para AABB
        let (mut t_min, mut t_max) = (0.0_f32, 1.0_f32);
        let mut normal_local = Vec2::ZERO;
        
        // Eixo X
        if dir.x.abs() < 0.0001 {
            // Raio paralelo ao eixo X
            if start_local.x < -half_w || start_local.x > half_w {
                return None;
            }
        } else {
            let t1 = (-half_w - start_local.x) / dir.x;
            let t2 = (half_w - start_local.x) / dir.x;
            let (t_near, t_far, n) = if t1 < t2 {
                (t1, t2, Vec2::new(-1.0, 0.0))
            } else {
                (t2, t1, Vec2::new(1.0, 0.0))
            };
            
            if t_near > t_min {
                t_min = t_near;
                normal_local = n;
            }
            t_max = t_max.min(t_far);
            
            if t_min > t_max {
                return None;
            }
        }
        
        // Eixo Y
        if dir.y.abs() < 0.0001 {
            if start_local.y < -half_h || start_local.y > half_h {
                return None;
            }
        } else {
            let t1 = (-half_h - start_local.y) / dir.y;
            let t2 = (half_h - start_local.y) / dir.y;
            let (t_near, t_far, n) = if t1 < t2 {
                (t1, t2, Vec2::new(0.0, -1.0))
            } else {
                (t2, t1, Vec2::new(0.0, 1.0))
            };
            
            if t_near > t_min {
                t_min = t_near;
                normal_local = n;
            }
            t_max = t_max.min(t_far);
            
            if t_min > t_max {
                return None;
            }
        }
        
        if t_min < 0.0 || t_min > 1.0 {
            return None;
        }
        
        // Transforma normal de volta para o espaço global
        let normal_world = Vec2::new(
            normal_local.x * cos - normal_local.y * sin,
            normal_local.x * sin + normal_local.y * cos,
        );
        
        Some((t_min, normal_world))
    }
    
    /// Realiza raycast contra uma forma genérica.
    pub fn ray_shape(
        ray_start: Vec2,
        ray_end: Vec2,
        pos: Vec2,
        shape: &Shape,
        angle: f32,
    ) -> Option<(f32, Vec2)> {
        match shape {
            Shape::Circle { radius } => Self::ray_circle(ray_start, ray_end, pos, *radius),
            Shape::Box { width, height } => Self::ray_box(ray_start, ray_end, pos, *width, *height, angle),
        }
    }
    
    /// Realiza um raycast contra um segmento de parede.
    /// 
    /// # Retorna
    /// `Some((t, normal))` onde t é a fração do raio e normal é perpendicular ao segmento.
    pub fn ray_segment(
        ray_start: Vec2,
        ray_end: Vec2,
        segment: &Segment,
    ) -> Option<(f32, Vec2)> {
        let r = ray_end - ray_start;
        let s = segment.end - segment.start;
        
        let rxs = r.cross(s);
        
        // Raios paralelos
        if rxs.abs() < 0.0001 {
            return None;
        }
        
        let qp = segment.start - ray_start;
        let t = qp.cross(s) / rxs;
        let u = qp.cross(r) / rxs;
        
        // Verifica se a interseção está dentro dos limites
        if t >= 0.0 && t <= 1.0 && u >= 0.0 && u <= 1.0 {
            let normal = segment.normal();
            // Garante que a normal aponta para o lado de onde o raio veio
            let to_ray_start = ray_start - segment.start;
            let adjusted_normal = if normal.dot(to_ray_start) < 0.0 {
                normal * -1.0
            } else {
                normal
            };
            Some((t, adjusted_normal))
        } else {
            None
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
    
    // ========================================================================
    // TESTES DE GEOMETRIA
    // ========================================================================
    
    #[test]
    fn test_rotate_point() {
        use std::f32::consts::PI;
        
        let center = Vec2::new(0.0, 0.0);
        let point = Vec2::new(1.0, 0.0);
        
        // Rotação de 90 graus (PI/2)
        let rotated = rotate_point(point, center, PI / 2.0);
        assert!((rotated.x - 0.0).abs() < 0.001);
        assert!((rotated.y - 1.0).abs() < 0.001);
        
        // Rotação de 180 graus
        let rotated = rotate_point(point, center, PI);
        assert!((rotated.x - (-1.0)).abs() < 0.001);
        assert!((rotated.y - 0.0).abs() < 0.001);
    }
    
    #[test]
    fn test_get_box_vertices() {
        let pos = Vec2::new(0.0, 0.0);
        let vertices = get_box_vertices(pos, 2.0, 2.0, 0.0);
        
        // Box 2x2 centrado em (0,0) sem rotação
        assert!((vertices[0].x - (-1.0)).abs() < 0.001); // Top-left
        assert!((vertices[0].y - (-1.0)).abs() < 0.001);
        assert!((vertices[1].x - 1.0).abs() < 0.001);    // Top-right
        assert!((vertices[1].y - (-1.0)).abs() < 0.001);
        assert!((vertices[2].x - 1.0).abs() < 0.001);    // Bottom-right
        assert!((vertices[2].y - 1.0).abs() < 0.001);
        assert!((vertices[3].x - (-1.0)).abs() < 0.001); // Bottom-left
        assert!((vertices[3].y - 1.0).abs() < 0.001);
    }
    
    #[test]
    fn test_get_box_vertices_rotated() {
        use std::f32::consts::PI;
        
        let pos = Vec2::new(0.0, 0.0);
        let vertices = get_box_vertices(pos, 2.0, 2.0, PI / 4.0); // 45 graus
        
        // Após rotação de 45 graus, os vértices devem estar em ângulos de 45, 135, 225, 315 graus
        // A uma distância de sqrt(2) do centro
        let expected_dist = (2.0_f32).sqrt();
        
        for v in &vertices {
            let dist = v.length();
            assert!((dist - expected_dist).abs() < 0.01);
        }
    }
    
    // ========================================================================
    // TESTES DE COLISÃO CIRCLE-BOX
    // ========================================================================
    
    #[test]
    fn test_circle_box_collision() {
        // Círculo à direita do box, penetrando
        // Box: center (0,0), width 20, height 10 -> vai de x=-10 a x=+10
        // Círculo: center (14,0), radius 5 -> vai de x=9 a x=19
        // Penetração = 10 - 14 + 5 = 1
        let circle_pos = Vec2::new(14.0, 0.0);
        let circle_radius = 5.0;
        let box_pos = Vec2::new(0.0, 0.0);
        let box_width = 20.0;
        let box_height = 10.0;
        let box_angle = 0.0;
        
        let result = CollisionSystem::circle_box(
            circle_pos, circle_radius,
            box_pos, box_width, box_height, box_angle
        );
        
        assert!(result.is_some());
        let (penetration, normal) = result.unwrap();
        assert!(penetration > 0.0);
        assert!((normal.x - 1.0).abs() < 0.01); // Normal apontando para direita
    }
    
    #[test]
    fn test_circle_box_no_collision() {
        let circle_pos = Vec2::new(50.0, 0.0);
        let circle_radius = 5.0;
        let box_pos = Vec2::new(0.0, 0.0);
        
        let result = CollisionSystem::circle_box(
            circle_pos, circle_radius,
            box_pos, 20.0, 10.0, 0.0
        );
        
        assert!(result.is_none());
    }
    
    #[test]
    fn test_circle_box_rotated() {
        use std::f32::consts::PI;
        
        // Box rotacionado 45 graus, centrado em (0,0)
        // Box 20x10, após rotação de 45 graus os cantos ficam mais longe em diagonal
        let box_pos = Vec2::new(0.0, 0.0);
        let box_width = 20.0;
        let box_height = 10.0;
        let box_angle = PI / 4.0;
        
        // Círculo claramente penetrando o box rotacionado
        // O box rotacionado 45 graus tem cantos em ~(10.6, 3.5), etc
        // Colocamos o círculo bem perto do centro para garantir colisão
        let circle_pos = Vec2::new(8.0, 8.0);
        let circle_radius = 8.0;
        
        let result = CollisionSystem::circle_box(
            circle_pos, circle_radius,
            box_pos, box_width, box_height, box_angle
        );
        
        // Deve haver colisão
        assert!(result.is_some());
    }
    
    // ========================================================================
    // TESTES DE COLISÃO BOX-BOX
    // ========================================================================
    
    #[test]
    fn test_aabb_collision() {
        let pos1 = Vec2::new(0.0, 0.0);
        let pos2 = Vec2::new(8.0, 0.0);
        
        let result = CollisionSystem::aabb_aabb(
            pos1, 10.0, 10.0,
            pos2, 10.0, 10.0
        );
        
        assert!(result.is_some());
        let (penetration, normal) = result.unwrap();
        assert!(penetration > 0.0);
        assert!((normal.x - 1.0).abs() < 0.01);
    }
    
    #[test]
    fn test_aabb_no_collision() {
        let pos1 = Vec2::new(0.0, 0.0);
        let pos2 = Vec2::new(50.0, 0.0);
        
        let result = CollisionSystem::aabb_aabb(
            pos1, 10.0, 10.0,
            pos2, 10.0, 10.0
        );
        
        assert!(result.is_none());
    }
    
    #[test]
    fn test_box_box_sat() {
        use std::f32::consts::PI;
        
        // Dois boxes rotacionados
        let pos1 = Vec2::new(0.0, 0.0);
        let pos2 = Vec2::new(8.0, 0.0);
        
        let result = CollisionSystem::box_box(
            pos1, 10.0, 10.0, PI / 6.0,
            pos2, 10.0, 10.0, -PI / 6.0
        );
        
        assert!(result.is_some());
    }
    
    // ========================================================================
    // TESTES DE SHAPE_SHAPE (GENÉRICO)
    // ========================================================================
    
    #[test]
    fn test_shape_shape_circle_circle() {
        let shape1 = Shape::Circle { radius: 10.0 };
        let shape2 = Shape::Circle { radius: 10.0 };
        
        let result = CollisionSystem::shape_shape(
            Vec2::new(0.0, 0.0), &shape1, 0.0,
            Vec2::new(15.0, 0.0), &shape2, 0.0
        );
        
        assert!(result.is_some());
    }
    
    #[test]
    fn test_shape_shape_circle_box() {
        let circle = Shape::Circle { radius: 5.0 };
        let box_shape = Shape::Box { width: 20.0, height: 10.0 };
        
        // Círculo penetrando o box (mesmo ajuste do test_circle_box_collision)
        let result = CollisionSystem::shape_shape(
            Vec2::new(14.0, 0.0), &circle, 0.0,
            Vec2::new(0.0, 0.0), &box_shape, 0.0
        );
        
        assert!(result.is_some());
    }
    
    #[test]
    fn test_shape_shape_box_box() {
        let box1 = Shape::Box { width: 10.0, height: 10.0 };
        let box2 = Shape::Box { width: 10.0, height: 10.0 };
        
        let result = CollisionSystem::shape_shape(
            Vec2::new(0.0, 0.0), &box1, 0.0,
            Vec2::new(8.0, 0.0), &box2, 0.0
        );
        
        assert!(result.is_some());
    }
    
    // ========================================================================
    // TESTES DE RAYCASTING
    // ========================================================================
    
    #[test]
    fn test_ray_circle_hit() {
        let (t, normal) = CollisionSystem::ray_circle(
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(10.0, 0.0),
            5.0
        ).expect("Should hit circle");
        
        assert!(t > 0.0 && t < 1.0);
        assert!((normal.x - (-1.0)).abs() < 0.01); // Normal aponta para trás (de onde o raio veio)
    }
    
    #[test]
    fn test_ray_circle_miss() {
        let result = CollisionSystem::ray_circle(
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(10.0, 50.0), // Círculo muito acima do raio
            5.0
        );
        
        assert!(result.is_none());
    }
    
    #[test]
    fn test_ray_box_hit() {
        let (t, normal) = CollisionSystem::ray_box(
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(15.0, 0.0),
            10.0, 10.0, 0.0
        ).expect("Should hit box");
        
        assert!(t > 0.0 && t < 1.0);
        assert!((normal.x - (-1.0)).abs() < 0.01);
    }
    
    #[test]
    fn test_ray_box_miss() {
        let result = CollisionSystem::ray_box(
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            Vec2::new(15.0, 50.0), // Box muito acima do raio
            10.0, 10.0, 0.0
        );
        
        assert!(result.is_none());
    }
    
    #[test]
    fn test_ray_segment_hit() {
        // Raio horizontal, segmento vertical cruzando
        let segment = Segment::new(
            Vec2::new(10.0, -10.0),
            Vec2::new(10.0, 10.0)
        );
        
        let (t, _normal) = CollisionSystem::ray_segment(
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            &segment
        ).expect("Should hit segment");
        
        assert!((t - 0.5).abs() < 0.01); // Deve atingir no meio do raio
    }
    
    #[test]
    fn test_ray_segment_miss() {
        let segment = Segment::new(
            Vec2::new(10.0, 20.0),
            Vec2::new(10.0, 30.0)
        );
        
        let result = CollisionSystem::ray_segment(
            Vec2::new(0.0, 0.0),
            Vec2::new(20.0, 0.0),
            &segment
        );
        
        assert!(result.is_none());
    }
}
