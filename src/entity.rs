//! Sistema de Entidades Genéricas do Vector Flow.
//! 
//! Este módulo define a struct `Entity` que substitui as structs hardcoded
//! do jogo (Player, Ball, etc). Uma entidade é um corpo rígido genérico
//! com propriedades físicas e de colisão configuráveis.

use crate::math::Vec2;
use crate::physics::GameInput;
use serde::{Deserialize, Serialize};

/// Entidade genérica do jogo.
/// 
/// Representa qualquer objeto físico no mundo: jogadores, bolas, carros, projéteis, etc.
/// A lógica específica do jogo (regras de gol, dano, etc) é implementada via scripts Lua.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// Identificador único da entidade
    pub id: u32,
    
    /// Posição atual (centro do objeto)
    pub pos: Vec2,
    
    /// Velocidade atual
    pub vel: Vec2,
    
    /// Raio do círculo de colisão
    pub radius: f32,
    
    /// Massa (afeta a física de colisão)
    pub mass: f32,
    
    /// Coeficiente de restituição (0.0 = sem quique, 1.0 = quique perfeito)
    pub restitution: f32,
    
    /// Fator de amortecimento por frame (0.0 = para instantaneamente, 1.0 = sem atrito)
    pub damping: f32,
    
    /// Velocidade máxima permitida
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
}

impl Entity {
    /// Cria uma nova entidade dinâmica com valores padrão razoáveis.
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
            radius,
            mass,
            restitution: 0.5,
            damping: 0.96,
            max_speed: 10.0,
            acceleration: 0.1,
            c_group,
            c_mask,
            controller_id: None,
            color: 0xFFFFFFFF, // Branco por padrão
        }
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
    
    /// Integra física: atualiza posição baseado na velocidade e aplica damping.
    /// 
    /// Esta função deve ser chamada uma vez por frame para cada entidade.
    pub fn integrate(&mut self) {
        // Integração de Euler: pos += vel * dt (dt = 1 frame neste caso)
        self.pos += self.vel;
        
        // Aplica amortecimento (resistência do ar/fricção)
        self.vel *= self.damping;
    }
}

impl Default for Entity {
    fn default() -> Self {
        Self {
            id: 0,
            pos: Vec2::ZERO,
            vel: Vec2::ZERO,
            radius: 15.0,
            mass: 1.0,
            restitution: 0.5,
            damping: 0.96,
            max_speed: 5.0,
            acceleration: 0.1,
            c_group: 1,
            c_mask: 0xFFFFFFFF, // Colide com tudo por padrão
            controller_id: None,
            color: 0xFFFFFFFF,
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
        assert_eq!(entity.radius, 15.0);
        assert_eq!(entity.mass, 1.0);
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
        entity.integrate();
        
        // Posição deve ter mudado
        assert_eq!(entity.pos.x, 110.0);
        assert_eq!(entity.pos.y, 105.0);
        
        // Velocidade deve ter sido amortecida
        assert!(entity.vel.x < 10.0);
        assert!(entity.vel.y < 5.0);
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
}
