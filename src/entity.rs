//! Sistema de Entidades Genéricas do Vector Flow.
//! 
//! Este módulo define a struct `Entity` que substitui as structs hardcoded
//! do jogo (Player, Ball, etc). Uma entidade é um corpo rígido genérico
//! com propriedades físicas e de colisão configuráveis.
//!
//! ## Formas Suportadas
//! - `Circle`: Círculo com raio definido (compatível com física de futebol)
//! - `Box`: Retângulo centralizado com largura e altura (para espadas, paredes, etc)

use crate::math::Vec2;
use crate::physics::GameInput;
use serde::{Deserialize, Serialize};

/// Forma geométrica usada para colisão.
/// 
/// Define o formato do corpo rígido para detecção de colisão.
/// A forma é sempre centralizada na posição da entidade.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    /// Círculo definido pelo raio. Comportamento clássico (estilo Haxball).
    Circle { radius: f32 },
    /// Retângulo (OBB) centralizado na posição. Respeita rotação da entidade.
    Box { width: f32, height: f32 },
    // Polygon { vertices: Vec<Vec2> } // Reservado para v2.0
}

impl Default for Shape {
    fn default() -> Self {
        Shape::Circle { radius: 15.0 }
    }
}

impl Shape {
    /// Cria uma forma circular com o raio especificado.
    #[inline]
    pub fn circle(radius: f32) -> Self {
        Shape::Circle { radius }
    }
    
    /// Cria uma forma retangular (Box) com largura e altura especificadas.
    #[inline]
    pub fn rect(width: f32, height: f32) -> Self {
        Shape::Box { width, height }
    }
    
    /// Retorna o raio da forma se for um círculo, ou None caso contrário.
    /// Útil para compatibilidade com código legado.
    #[inline]
    pub fn as_circle_radius(&self) -> Option<f32> {
        match self {
            Shape::Circle { radius } => Some(*radius),
            _ => None,
        }
    }
    
    /// Retorna o raio de bounding circle (menor círculo que contém a forma).
    /// Usado para broad-phase collision detection.
    #[inline]
    pub fn bounding_radius(&self) -> f32 {
        match self {
            Shape::Circle { radius } => *radius,
            Shape::Box { width, height } => {
                // Diagonal / 2 = raio do círculo circunscrito
                (width * width + height * height).sqrt() * 0.5
            }
        }
    }
}

/// Entidade genérica do jogo.
/// 
/// Representa qualquer objeto físico no mundo: jogadores, bolas, carros, projéteis, etc.
/// A lógica específica do jogo (regras de gol, dano, etc) é implementada via scripts Rhai.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// Identificador único da entidade
    pub id: u32,
    
    /// Posição atual (centro do objeto)
    pub pos: Vec2,
    
    /// Velocidade linear atual
    pub vel: Vec2,
    
    /// Forma geométrica para colisão (Circle, Box, etc)
    pub shape: Shape,
    
    /// Rotação atual em radianos (0 = sem rotação, sentido horário)
    pub rotation: f32,
    
    /// Velocidade angular em radianos/frame (positivo = horário)
    pub angular_vel: f32,
    
    /// Se true, a entidade não rotaciona devido a colisões (útil para personagens de plataforma)
    pub fixed_rotation: bool,
    
    /// Massa (afeta a física de colisão)
    pub mass: f32,
    
    /// Coeficiente de restituição (0.0 = sem quique, 1.0 = quique perfeito)
    pub restitution: f32,
    
    /// Fator de amortecimento linear por frame (0.0 = para instantaneamente, 1.0 = sem atrito)
    pub damping: f32,
    
    /// Velocidade máxima linear permitida
    pub max_speed: f32,
    
    /// Aceleração aplicada por input (apenas para entidades controláveis)
    pub acceleration: f32,
    
    /// Grupo de colisão (bitmask: "quem eu sou")
    pub c_group: u32,
    
    /// Máscara de colisão (bitmask: "com quem eu colido")
    pub c_mask: u32,
    
    /// ID do controlador que controla esta entidade (None = não controlável)
    pub controller_id: Option<usize>,
    
    /// Cor da entidade (RGBA em hex, ex: 0xFF0000FF = vermelho opaco)
    pub color: u32,
    
    /// Cor da borda da entidade (RGBA em hex, None = usa cor padrão preta)
    pub border_color: Option<u32>,
}

impl Entity {
    /// Cria uma nova entidade dinâmica circular com valores padrão razoáveis.
    /// 
    /// Esta é a função de criação principal para compatibilidade com código existente.
    /// Cria uma entidade com forma circular (comportamento clássico estilo Haxball).
    /// 
    /// # Argumentos
    /// * `id` - Identificador único
    /// * `pos` - Posição inicial
    /// * `radius` - Raio do círculo de colisão
    /// * `mass` - Massa (afeta colisões)
    /// * `c_group` - Grupo de colisão (bitmask)
    /// * `c_mask` - Máscara de colisão (bitmask)
    pub fn new_dynamic(
        id: u32,
        pos: Vec2,
        radius: f32,
        mass: f32,
        c_group: u32,
        c_mask: u32,
    ) -> Self {
        Self {
            id,
            pos,
            vel: Vec2::ZERO,
            shape: Shape::Circle { radius },
            rotation: 0.0,
            angular_vel: 0.0,
            fixed_rotation: false,
            mass,
            restitution: 0.5,
            damping: 0.96,
            max_speed: 10.0,
            acceleration: 0.1,
            c_group,
            c_mask,
            controller_id: None,
            color: 0xFFFFFFFF, // Branco por padrão
            border_color: None,
        }
    }
    
    /// Cria uma nova entidade dinâmica com forma retangular (Box).
    /// 
    /// Útil para criar espadas, paredes, plataformas e outros objetos não-circulares.
    /// 
    /// # Argumentos
    /// * `id` - Identificador único
    /// * `pos` - Posição inicial (centro do retângulo)
    /// * `width` - Largura do retângulo
    /// * `height` - Altura do retângulo
    /// * `mass` - Massa (afeta colisões)
    /// * `c_group` - Grupo de colisão (bitmask)
    /// * `c_mask` - Máscara de colisão (bitmask)
    pub fn new_box(
        id: u32,
        pos: Vec2,
        width: f32,
        height: f32,
        mass: f32,
        c_group: u32,
        c_mask: u32,
    ) -> Self {
        Self {
            id,
            pos,
            vel: Vec2::ZERO,
            shape: Shape::Box { width, height },
            rotation: 0.0,
            angular_vel: 0.0,
            fixed_rotation: false,
            mass,
            restitution: 0.5,
            damping: 0.96,
            max_speed: 10.0,
            acceleration: 0.1,
            c_group,
            c_mask,
            controller_id: None,
            color: 0xFFFFFFFF,
            border_color: None,
        }
    }
    
    /// Cria uma nova entidade dinâmica com forma genérica.
    /// 
    /// Construtor flexível que aceita qualquer `Shape`.
    /// 
    /// # Argumentos
    /// * `id` - Identificador único
    /// * `pos` - Posição inicial
    /// * `shape` - Forma de colisão (Circle ou Box)
    /// * `mass` - Massa (afeta colisões)
    /// * `c_group` - Grupo de colisão (bitmask)
    /// * `c_mask` - Máscara de colisão (bitmask)
    pub fn new_with_shape(
        id: u32,
        pos: Vec2,
        shape: Shape,
        mass: f32,
        c_group: u32,
        c_mask: u32,
    ) -> Self {
        Self {
            id,
            pos,
            vel: Vec2::ZERO,
            shape,
            rotation: 0.0,
            angular_vel: 0.0,
            fixed_rotation: false,
            mass,
            restitution: 0.5,
            damping: 0.96,
            max_speed: 10.0,
            acceleration: 0.1,
            c_group,
            c_mask,
            controller_id: None,
            color: 0xFFFFFFFF,
            border_color: None,
        }
    }
    
    /// Retorna o raio se a entidade for circular.
    /// Para compatibilidade com código legado que espera campo `radius`.
    #[inline]
    pub fn radius(&self) -> Option<f32> {
        self.shape.as_circle_radius()
    }
    
    /// Retorna o bounding radius da forma (menor círculo que a contém).
    /// Útil para broad-phase collision e cálculos de distância.
    #[inline]
    pub fn bounding_radius(&self) -> f32 {
        self.shape.bounding_radius()
    }
    
    /// Define esta entidade como controlável por um jogador.
    /// 
    /// # Argumentos
    /// * `controller_id` - Índice do controlador (0 = player 1, 1 = player 2, etc)
    pub fn set_controller(&mut self, controller_id: usize) -> &mut Self {
        self.controller_id = Some(controller_id);
        self
    }
    
    /// Define a cor da entidade.
    /// 
    /// # Argumentos
    /// * `color` - Cor em formato RGBA hex (ex: 0xFF0000FF = vermelho)
    pub fn set_color(&mut self, color: u32) -> &mut Self {
        self.color = color;
        self
    }
    
    /// Define propriedades físicas customizadas.
    pub fn set_physics(&mut self, restitution: f32, damping: f32, max_speed: f32, acceleration: f32) -> &mut Self {
        self.restitution = restitution;
        self.damping = damping;
        self.max_speed = max_speed;
        self.acceleration = acceleration;
        self
    }
    
    /// Define se a rotação é fixa (não afetada por colisões).
    /// Útil para personagens de plataforma que não devem girar ao caminhar.
    pub fn set_fixed_rotation(&mut self, fixed: bool) -> &mut Self {
        self.fixed_rotation = fixed;
        self
    }
    
    /// Define a rotação inicial em radianos.
    pub fn set_rotation(&mut self, angle: f32) -> &mut Self {
        self.rotation = angle;
        self
    }
    
    /// Altera a forma da entidade para um círculo.
    pub fn set_shape_circle(&mut self, radius: f32) -> &mut Self {
        self.shape = Shape::Circle { radius };
        self
    }
    
    /// Altera a forma da entidade para um retângulo.
    pub fn set_shape_box(&mut self, width: f32, height: f32) -> &mut Self {
        self.shape = Shape::Box { width, height };
        self
    }
    
    /// Aplica input de controle a esta entidade.
    /// 
    /// Se a entidade não for controlável (controller_id = None), esta função não faz nada.
    /// Aplica força baseada nas direções pressionadas (WASD/setas).
    /// 
    /// # Argumentos
    /// * `input` - Input do frame atual
    pub fn apply_input(&mut self, input: &GameInput) {
        // Obtém direção normalizada do input
        let dir = input.get_direction();
        
        // Aplica aceleração
        self.vel += dir * self.acceleration;
        
        // Limita velocidade máxima
        let speed_sq = self.vel.length_squared();
        let max_sq = self.max_speed * self.max_speed;
        if speed_sq > max_sq {
            self.vel = self.vel.normalize_with_length_sq(speed_sq) * self.max_speed;
        }
    }
    
    /// Integra física: atualiza posição e rotação baseado nas velocidades, e aplica damping.
    /// 
    /// Esta função deve ser chamada uma vez por frame para cada entidade.
    pub fn integrate(&mut self) {
        // Integração linear: pos += vel * dt (dt = 1 frame neste caso)
        self.pos += self.vel;
        
        // Integração angular: rotation += angular_vel * dt
        self.rotation += self.angular_vel;
        
        // Aplica amortecimento linear (resistência do ar/fricção)
        self.vel *= self.damping;
        
        // Aplica amortecimento angular
        self.angular_vel *= self.damping;
    }
}

impl Default for Entity {
    fn default() -> Self {
        Self {
            id: 0,
            pos: Vec2::ZERO,
            vel: Vec2::ZERO,
            shape: Shape::default(), // Circle { radius: 15.0 }
            rotation: 0.0,
            angular_vel: 0.0,
            fixed_rotation: false,
            mass: 1.0,
            restitution: 0.5,
            damping: 0.96,
            max_speed: 5.0,
            acceleration: 0.1,
            c_group: 1,
            c_mask: 0xFFFFFFFF, // Colide com tudo por padrão
            controller_id: None,
            color: 0xFFFFFFFF,
            border_color: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_entity_creation() {
        let entity = Entity::new_dynamic(1, Vec2::new(100.0, 100.0), 15.0, 1.0, 1, 0xFF);
        assert_eq!(entity.id, 1);
        assert_eq!(entity.pos, Vec2::new(100.0, 100.0));
        assert_eq!(entity.shape, Shape::Circle { radius: 15.0 });
        assert_eq!(entity.radius(), Some(15.0));
        assert_eq!(entity.mass, 1.0);
        assert_eq!(entity.rotation, 0.0);
        assert_eq!(entity.angular_vel, 0.0);
    }
    
    #[test]
    fn test_entity_box_creation() {
        let entity = Entity::new_box(1, Vec2::new(50.0, 50.0), 100.0, 20.0, 2.0, 1, 0xFF);
        assert_eq!(entity.id, 1);
        assert_eq!(entity.shape, Shape::Box { width: 100.0, height: 20.0 });
        assert_eq!(entity.radius(), None); // Box não tem radius diretamente
        // Bounding radius da box 100x20 = sqrt(100^2 + 20^2) / 2 ≈ 50.99
        assert!((entity.bounding_radius() - 50.99).abs() < 0.1);
    }

    #[test]
    fn test_entity_controller() {
        let mut entity = Entity::new_dynamic(1, Vec2::ZERO, 15.0, 1.0, 1, 0xFF);
        entity.set_controller(0);
        assert_eq!(entity.controller_id, Some(0));
    }

    #[test]
    fn test_entity_integrate() {
        let mut entity = Entity::new_dynamic(1, Vec2::new(100.0, 100.0), 15.0, 1.0, 1, 0xFF);
        entity.vel = Vec2::new(10.0, 5.0);
        entity.angular_vel = 0.1;
        entity.integrate();
        
        // Posição deve ter mudado
        assert_eq!(entity.pos.x, 110.0);
        assert_eq!(entity.pos.y, 105.0);
        
        // Rotação deve ter mudado
        assert!((entity.rotation - 0.1).abs() < 0.001);
        
        // Velocidades devem ter sido amortecidas
        assert!(entity.vel.x < 10.0);
        assert!(entity.vel.y < 5.0);
        assert!(entity.angular_vel < 0.1);
    }
    
    #[test]
    fn test_entity_angular_integration() {
        let mut entity = Entity::new_dynamic(1, Vec2::ZERO, 15.0, 1.0, 1, 0xFF);
        entity.angular_vel = 1.0; // 1 radiano por frame
        entity.damping = 1.0; // Sem damping para este teste
        
        // Simula 5 frames
        for _ in 0..5 {
            entity.integrate();
        }
        
        // Rotação deve ser ~5 radianos
        assert!((entity.rotation - 5.0).abs() < 0.001);
    }

    #[test]
    fn test_entity_apply_input() {
        let mut entity = Entity::new_dynamic(1, Vec2::ZERO, 15.0, 1.0, 1, 0xFF);
        entity.set_controller(0);
        entity.acceleration = 1.0;
        
        let input = GameInput::new(GameInput::RIGHT);
        entity.apply_input(&input);
        
        // Velocidade deve ter aumentado para a direita
        assert!(entity.vel.x > 0.0);
        assert_eq!(entity.vel.y, 0.0);
    }

    #[test]
    fn test_entity_max_speed() {
        let mut entity = Entity::new_dynamic(1, Vec2::ZERO, 15.0, 1.0, 1, 0xFF);
        entity.max_speed = 5.0;
        entity.acceleration = 2.0;
        
        let input = GameInput::new(GameInput::RIGHT);
        
        // Aplica input várias vezes
        for _ in 0..10 {
            entity.apply_input(&input);
        }
        
        // Velocidade não deve exceder max_speed
        let speed = entity.vel.length();
        assert!(speed <= entity.max_speed + 0.001); // Margem para erros de ponto flutuante
    }
    
    #[test]
    fn test_shape_helpers() {
        let circle = Shape::circle(10.0);
        assert_eq!(circle, Shape::Circle { radius: 10.0 });
        assert_eq!(circle.bounding_radius(), 10.0);
        
        let rect = Shape::rect(30.0, 40.0);
        assert_eq!(rect, Shape::Box { width: 30.0, height: 40.0 });
        // Diagonal de 30x40 = 50, bounding radius = 25
        assert!((rect.bounding_radius() - 25.0).abs() < 0.001);
    }
    
    #[test]
    fn test_entity_shape_mutation() {
        let mut entity = Entity::new_dynamic(1, Vec2::ZERO, 15.0, 1.0, 1, 0xFF);
        assert_eq!(entity.shape, Shape::Circle { radius: 15.0 });
        
        entity.set_shape_box(100.0, 10.0);
        assert_eq!(entity.shape, Shape::Box { width: 100.0, height: 10.0 });
        
        entity.set_shape_circle(20.0);
        assert_eq!(entity.shape, Shape::Circle { radius: 20.0 });
    }
    
    #[test]
    fn test_fixed_rotation() {
        let mut entity = Entity::new_dynamic(1, Vec2::ZERO, 15.0, 1.0, 1, 0xFF);
        assert!(!entity.fixed_rotation);
        
        entity.set_fixed_rotation(true);
        assert!(entity.fixed_rotation);
    }
}
