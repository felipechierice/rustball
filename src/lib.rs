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
        let mut state = GameState::new_test_soccer();
        let mut inputs = FrameInput::new();
        
        // Simula entidade 0 (controlador 0) indo para a direita
        inputs.set_input(0, GameInput::new(GameInput::RIGHT));
        // Simula entidade 1 (controlador 1) indo para a esquerda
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
        let initial_state = GameState::new_test_soccer();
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
        let mut state = GameState::new_test_soccer();
        let mut inputs = FrameInput::new();
        
        // Faz algumas modificações
        inputs.set_input(0, GameInput::new(GameInput::RIGHT | GameInput::BTN_1));
        for _ in 0..50 {
            advance_frame(&mut state, &inputs);
        }
        
        // Serializa e deserializa
        let bytes = state.serialize();
        let mut restored = GameState::deserialize(&bytes);
        // Restaura o field que não é serializado
        restored.field = state.field.clone();
        
        // Deve ser idêntico
        assert_eq!(state.checksum(), restored.checksum());
    }

    #[test]
    fn test_entity_system() {
        let state = GameState::new_test_soccer();
        
        // Deve ter 3 entidades: 2 jogadores + 1 bola
        assert_eq!(state.entities.len(), 3);
        
        // Primeiras duas devem ter controladores
        assert_eq!(state.entities[0].controller_id, Some(0));
        assert_eq!(state.entities[1].controller_id, Some(1));
        
        // Terceira não deve ter (é a bola)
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
