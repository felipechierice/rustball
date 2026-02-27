//! Rustball - Clone do Haxball em Rust com Rollback P2P
//! 
//! Arquitetura:
//! - Motor de física determinístico para garantir sincronização
//! - GGRS para rollback networking
//! - Matchbox para WebRTC P2P
//! - WASM para execução no navegador
//! - Sistema de estádios data-driven (JSON)

pub mod math;
pub mod physics;
pub mod stadium;
pub mod game_state;
pub mod network;
pub mod wasm_api;

// Re-exports públicos
pub use game_state::{GameState, FrameInput, advance_frame, simulate_future};
pub use math::Vec2;
pub use physics::{Player, Ball, PlayerInput, FieldWalls, PlayerConfig, BallConfig, CircleCollider, Segment};
pub use stadium::{Stadium, BakedStadium, RenderShape, ShapeType};
pub use wasm_api::RustballGame;

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn test_full_game_simulation() {
        let walls = FieldWalls::new();
        let player_config = PlayerConfig::default();
        let ball_config = BallConfig::default();
        let mut state = GameState::new(2, &player_config, &ball_config, 840.0, 400.0);
        let mut inputs = FrameInput::new();
        
        // Simula jogador 0 indo para a direita e jogador 1 para a esquerda
        inputs.set_input(0, PlayerInput::new(PlayerInput::RIGHT));
        inputs.set_input(1, PlayerInput::new(PlayerInput::LEFT));
        
        // Simula 5 segundos de jogo
        for _ in 0..300 {
            advance_frame(&mut state, &inputs, &walls, &player_config, &ball_config);
        }
        
        // Verifica que os jogadores se moveram
        assert!(state.players[0].pos.x > 840.0 * 0.25);
        assert!(state.players[1].pos.x < 840.0 * 0.75);
    }

    #[test]
    fn test_future_simulation_consistency() {
        let walls = FieldWalls::new();
        let player_config = PlayerConfig::default();
        let ball_config = BallConfig::default();
        let initial_state = GameState::new(2, &player_config, &ball_config, 840.0, 400.0);
        let inputs = FrameInput::new();
        
        // Simula 10 frames no futuro de duas formas:
        // 1. Usando simulate_future
        let future1 = simulate_future(&initial_state, &inputs, &walls, &player_config, &ball_config, 10);
        
        // 2. Avançando manualmente
        let mut future2 = initial_state.clone();
        for _ in 0..10 {
            advance_frame(&mut future2, &inputs, &walls, &player_config, &ball_config);
        }
        
        // Devem ser idênticos
        assert_eq!(future1.checksum(), future2.checksum());
    }

    #[test]
    fn test_serialization_roundtrip() {
        let walls = FieldWalls::new();
        let player_config = PlayerConfig::default();
        let ball_config = BallConfig::default();
        let mut state = GameState::new(2, &player_config, &ball_config, 840.0, 400.0);
        let mut inputs = FrameInput::new();
        
        // Faz algumas modificações
        inputs.set_input(0, PlayerInput::new(PlayerInput::RIGHT | PlayerInput::KICK));
        for _ in 0..50 {
            advance_frame(&mut state, &inputs, &walls, &player_config, &ball_config);
        }
        
        // Serializa e deserializa
        let bytes = state.serialize();
        let restored = GameState::deserialize(&bytes);
        
        // Deve ser idêntico
        assert_eq!(state.checksum(), restored.checksum());
    }
}
