//! Vector Flow - Generic 2D Physics Engine for Real-Time Multiplayer
//! 
//! A deterministic, script-driven engine for browser-based multiplayer games.
//! 
//! Architecture:
//! - Deterministic 2D physics engine (f32 precision, fixed timestep)
//! - Generic Entity System (no game-specific logic in core)
//! - Rhai scripting for game rules (soccer, hockey, racing, etc.)
//! - GGRS rollback netcode for peer-to-peer multiplayer
//! - Matchbox for WebRTC signaling and P2P connections
//! - WASM compilation for browser execution
//! - Data-driven maps via JSON (shapes, physics, visuals)

pub mod math;
pub mod entity;
pub mod physics;
pub mod stadium;
pub mod game_state;
pub mod network;
pub mod scripting;
pub mod wasm_api;

// Re-exports públicos
pub use entity::Entity;
pub use game_state::{GameState, FrameInput, advance_frame, simulate_future};
pub use math::Vec2;
pub use physics::{GameInput, FieldWalls, CircleCollider, Segment, CollisionSystem};
pub use stadium::{Stadium, BakedStadium, RenderShape, ShapeType};
pub use wasm_api::RustballGame;

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn test_full_game_simulation() {
        let mut state = GameState::new();
        
        // Cria entidades genéricas controláveis
        let mut e1 = Entity::new_dynamic(0, Vec2::new(200.0, 200.0), 15.0, 1.0, 1 << 0, 0xFFFFFFFF);
        e1.set_controller(0).set_physics(0.5, 0.96, 5.0, 0.1);
        state.add_entity(e1);
        
        let mut e2 = Entity::new_dynamic(1, Vec2::new(640.0, 200.0), 15.0, 1.0, 1 << 1, 0xFFFFFFFF);
        e2.set_controller(1).set_physics(0.5, 0.96, 5.0, 0.1);
        state.add_entity(e2);
        
        let mut inputs = FrameInput::new();
        inputs.set_input(0, GameInput::new(GameInput::RIGHT));
        inputs.set_input(1, GameInput::new(GameInput::LEFT));
        
        let initial_pos_0 = state.entities[0].pos.x;
        let initial_pos_1 = state.entities[1].pos.x;
        
        // Simula 5 segundos de jogo (300 frames)
        for _ in 0..300 {
            advance_frame(&mut state, &inputs);
        }
        
        // Verifica que as entidades se moveram
        assert!(state.entities[0].pos.x > initial_pos_0);
        assert!(state.entities[1].pos.x < initial_pos_1);
    }

    #[test]
    fn test_future_simulation_consistency() {
        let mut initial_state = GameState::new();
        
        // Adiciona uma entidade genérica para teste
        let e = Entity::new_dynamic(0, Vec2::new(100.0, 100.0), 10.0, 1.0, 1 << 0, 0xFFFFFFFF);
        initial_state.add_entity(e);
        
        let inputs = FrameInput::new();
        
        // Simula 10 frames no futuro de duas formas:
        // 1. Usando simulate_future
        let future1 = simulate_future(&initial_state, &inputs, 10);
        
        // 2. Avançando manualmente
        let mut future2 = initial_state.clone();
        for _ in 0..10 {
            advance_frame(&mut future2, &inputs);
        }
        
        // Devem ser idênticos
        assert_eq!(future1.checksum(), future2.checksum());
    }

    #[test]
    fn test_serialization_roundtrip() {
        let mut state = GameState::new();
        
        // Adiciona entidades genéricas
        let mut e = Entity::new_dynamic(0, Vec2::new(100.0, 100.0), 10.0, 1.0, 1 << 0, 0xFFFFFFFF);
        e.set_controller(0).set_physics(0.5, 0.96, 5.0, 0.1);
        state.add_entity(e);
        
        let mut inputs = FrameInput::new();
        inputs.set_input(0, GameInput::new(GameInput::RIGHT | GameInput::BTN_1));
        
        for _ in 0..50 {
            advance_frame(&mut state, &inputs);
        }
        
        // Serializa e deserializa
        let bytes = state.serialize();
        let mut restored = GameState::deserialize(&bytes);
        restored.field = state.field.clone();
        
        // Deve ser idêntico
        assert_eq!(state.checksum(), restored.checksum());
    }

    #[test]
    fn test_entity_system() {
        let mut state = GameState::new();
        
        // Adiciona entidades genéricas
        let mut e1 = Entity::new_dynamic(0, Vec2::new(0.0, 0.0), 10.0, 1.0, 1 << 0, 0xFFFFFFFF);
        e1.set_controller(0);
        state.add_entity(e1);
        
        let mut e2 = Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1 << 1, 0xFFFFFFFF);
        e2.set_controller(1);
        state.add_entity(e2);
        
        let e3 = Entity::new_dynamic(2, Vec2::new(0.0, 0.0), 10.0, 1.0, 1 << 2, 0xFFFFFFFF);
        state.add_entity(e3);
        
        // Verifica estrutura
        assert_eq!(state.entities.len(), 3);
        assert_eq!(state.entities[0].controller_id, Some(0));
        assert_eq!(state.entities[1].controller_id, Some(1));
        assert_eq!(state.entities[2].controller_id, None);
    }
    
    #[test]
    fn test_empty_state() {
        let state = GameState::new();
        
        // Estado genérico deve estar vazio
        assert_eq!(state.entities.len(), 0);
        assert_eq!(state.global_vars.len(), 0);
        assert_eq!(state.tick, 0);
    }
}
