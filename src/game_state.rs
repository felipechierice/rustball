//! Estado do jogo e função de avanço determinística.
//! 
//! Este módulo contém o GameState principal e a função `advance_frame`
//! que evolui o jogo de forma 100% determinística para suportar rollback.

use crate::entity::Entity;
use crate::math::Vec2;
use crate::physics::{CollisionSystem, FieldWalls, GameInput};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Número máximo de jogadores por partida
pub const MAX_PLAYERS: usize = 6;

/// Input de todos os jogadores em um frame
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameInput {
    pub inputs: [GameInput; MAX_PLAYERS],
}

impl FrameInput {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_input(&mut self, player_idx: usize, input: GameInput) {
        if player_idx < MAX_PLAYERS {
            self.inputs[player_idx] = input;
        }
    }

    pub fn get_input(&self, player_idx: usize) -> GameInput {
        if player_idx < MAX_PLAYERS {
            self.inputs[player_idx]
        } else {
            GameInput::default()
        }
    }
}

/// Estado completo do jogo (serializável para rollback)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameState {
    /// Frame/tick atual
    pub tick: u32,
    
    /// Entidades do jogo (jogadores, bolas, objetos)
    pub entities: Vec<Entity>,
    
    /// Variáveis globais do jogo (placar, timer, etc.) - Acessíveis via Rhai
    pub global_vars: HashMap<String, f32>,
    
    /// Campo/arena (paredes e geometria estática)
    /// NOTA: Serializado junto com o estado para garantir sincronização em multiplayer
    pub field: FieldWalls,
}

impl Default for GameState {
    fn default() -> Self {
        Self::new()
    }
}

impl GameState {
    /// Cria um novo estado de jogo vazio (genérico)
    /// 
    /// Entidades e variáveis globais devem ser criadas via:
    /// - Mapas JSON (futuro)
    /// - Scripts Rhai
    /// - Métodos add_entity() e set_global()
    pub fn new() -> Self {
        let field = FieldWalls::new(); // Arena retangular 840x400
        
        Self {
            tick: 0,
            entities: Vec::new(),
            global_vars: HashMap::new(),
            field,
        }
    }
    
    /// Adiciona uma entidade ao jogo
    pub fn add_entity(&mut self, entity: Entity) {
        self.entities.push(entity);
    }
    
    /// Define uma variável global
    pub fn set_global_var(&mut self, key: String, value: f32) {
        self.global_vars.insert(key, value);
    }
    
    /// Cria um estado de jogo padrão para testes (futebol)
    /// NÃO usar em produção - usar mapas JSON + scripts
    #[cfg(test)]
    pub fn new_test_soccer() -> Self {
        let field = FieldWalls::new();
        let mut entities = Vec::new();
        
        // Player 1
        let mut p1 = Entity::new_dynamic(0, Vec2::new(200.0, 200.0), 15.0, 1.0, 1 << 0, 0xFFFFFFFF);
        p1.set_controller(0).set_color(0xFF3333FF).set_physics(0.5, 0.96, 5.0, 0.1);
        entities.push(p1);
        
        // Player 2
        let mut p2 = Entity::new_dynamic(1, Vec2::new(640.0, 200.0), 15.0, 1.0, 1 << 1, 0xFFFFFFFF);
        p2.set_controller(1).set_color(0x3333FFFF).set_physics(0.5, 0.96, 5.0, 0.1);
        entities.push(p2);
        
        // Ball
        let mut ball = Entity::new_dynamic(2, Vec2::new(420.0, 200.0), 10.0, 0.5, 1 << 2, 0xFFFFFFFF);
        ball.set_color(0xFFFFFFFF).set_physics(0.7, 0.99, 15.0, 0.0);
        entities.push(ball);
        
        let mut global_vars = HashMap::new();
        global_vars.insert("score_red".to_string(), 0.0);
        global_vars.insert("score_blue".to_string(), 0.0);
        global_vars.insert("game_time".to_string(), 0.0);
        global_vars.insert("p1_kick_prev".to_string(), 0.0);
        global_vars.insert("p2_kick_prev".to_string(), 0.0);
        
        Self { tick: 0, entities, global_vars, field }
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
        
        for entity in &self.entities {
            // Converte floats para bits para hash determinístico
            entity.id.hash(&mut hasher);
            entity.pos.x.to_bits().hash(&mut hasher);
            entity.pos.y.to_bits().hash(&mut hasher);
            entity.vel.x.to_bits().hash(&mut hasher);
            entity.vel.y.to_bits().hash(&mut hasher);
        }
        
        // Hash das variáveis globais (ordenadas para determinismo)
        let mut keys: Vec<_> = self.global_vars.keys().collect();
        keys.sort();
        for key in keys {
            key.hash(&mut hasher);
            if let Some(val) = self.global_vars.get(key) {
                val.to_bits().hash(&mut hasher);
            }
        }
        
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
/// 
/// # Arguments
/// * `state` - Estado do jogo a ser avançado
/// * `inputs` - Inputs de todos os jogadores neste frame
/// * `script` - Script Rhai opcional para lógica customizada do jogo
pub fn advance_frame(
    state: &mut GameState,
    inputs: &FrameInput,
) {
    advance_frame_with_script(state, inputs, None);
}

/// Versão do advance_frame com script Rhai customizado
pub fn advance_frame_with_script(
    state: &mut GameState,
    inputs: &FrameInput,
    script: Option<&str>,
) {
    state.tick += 1;
    
    // Número de iterações do solver para resolver snagging em cantos
    const COLLISION_ITERATIONS: usize = 3;
    const MIN_PENETRATION_THRESHOLD: f32 = 0.001;
    
    // 1. Aplica inputs às entidades controláveis
    for entity in state.entities.iter_mut() {
        if let Some(controller_id) = entity.controller_id {
            let input = inputs.get_input(controller_id);
            entity.apply_input(&input);
        }
    }
    
    // 2. Integra física de todas as entidades (vel -> pos, damping)
    for entity in state.entities.iter_mut() {
        entity.integrate();
    }
    
    // 3. Resolve colisões entidade-entidade (double loop com filtro de bitmask)
    let num_entities = state.entities.len();
    for i in 0..num_entities {
        for j in (i + 1)..num_entities {
            // Precisamos de acesso mutável a dois elementos diferentes
            let (left, right) = state.entities.split_at_mut(j);
            let e1 = &mut left[i];
            let e2 = &mut right[0];
            
            // Usa versão filtrada com bitmasks
            if let Some((penetration, normal)) = CollisionSystem::circle_circle_filtered(
                e1.pos, e1.radius, e1.c_group, e1.c_mask,
                e2.pos, e2.radius, e2.c_group, e2.c_mask,
            ) {
                // Usa a média das restituições das duas entidades
                let avg_restitution = (e1.restitution + e2.restitution) / 2.0;
                
                CollisionSystem::resolve_collision(
                    &mut e1.pos,
                    &mut e1.vel,
                    e1.mass,
                    &mut e2.pos,
                    &mut e2.vel,
                    e2.mass,
                    penetration,
                    normal,
                    avg_restitution,
                );
            }
        }
    }
    
    // 4. Resolve colisões entidade-parede (múltiplas iterações para convergência)
    for _ in 0..COLLISION_ITERATIONS {
        for entity in state.entities.iter_mut() {
            let mut deepest_penetration = 0.0_f32;
            let mut deepest_normal = Vec2::ZERO;
            let mut deepest_bounciness = 0.5;
            
            // Encontra a colisão mais profunda com segmentos
            for segment in &state.field.segments {
                if let Some((penetration, normal)) = CollisionSystem::circle_segment_filtered(
                    entity.pos, entity.radius, entity.c_group, entity.c_mask,
                    segment,
                ) {
                    if penetration > deepest_penetration {
                        deepest_penetration = penetration;
                        deepest_normal = normal;
                        deepest_bounciness = segment.bounciness;
                    }
                }
            }
            
            // Encontra a colisão mais profunda com círculos estáticos
            for circle in &state.field.circles {
                if let Some((penetration, normal)) = CollisionSystem::circle_collider_filtered(
                    entity.pos, entity.radius, entity.c_group, entity.c_mask,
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
                // Usa a média entre a restituição da entidade e da parede
                let avg_bounciness = (entity.restitution + deepest_bounciness) / 2.0;
                
                CollisionSystem::resolve_wall_collision(
                    &mut entity.pos,
                    &mut entity.vel,
                    deepest_penetration,
                    deepest_normal,
                    avg_bounciness,
                );
            }
        }
    }
    
    // 5. Executa hooks de scripting (regras do jogo customizadas)
    // Script deve ser carregado externamente via load_game_script()
    use crate::scripting::ScriptEngine;
    
    if let Some(script_to_run) = script {
        if let Ok(mut engine) = ScriptEngine::new() {
            if let Err(e) = engine.on_tick(state, inputs, script_to_run) {
                #[cfg(target_arch = "wasm32")]
                web_sys::console::error_1(&format!("Script error: {}", e).into());
                
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!("Script error: {}", e);
            }
        }
    }
}

/// Simula múltiplos frames no futuro (para extrapolação visual)
/// IMPORTANTE: Não modifica o estado original, trabalha em um clone
pub fn simulate_future(
    state: &GameState,
    inputs: &FrameInput,
    frames: u32,
) -> GameState {
    simulate_future_with_script(state, inputs, frames, None)
}

/// Versão do simulate_future com script Rhai customizado
pub fn simulate_future_with_script(
    state: &GameState,
    inputs: &FrameInput,
    frames: u32,
    script: Option<&str>,
) -> GameState {
    let mut future_state = state.clone();
    
    for _ in 0..frames {
        advance_frame_with_script(&mut future_state, inputs, script);
    }
    
    future_state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_game_state_serialization() {
        let state = GameState::new();
        let bytes = state.serialize();
        let restored = GameState::deserialize(&bytes);
        assert_eq!(state.tick, restored.tick);
        assert_eq!(state.entities.len(), restored.entities.len());
    }

    #[test]
    fn test_determinism() {
        let mut inputs = FrameInput::new();
        inputs.set_input(0, GameInput::new(GameInput::RIGHT));
        
        // Simula dois estados idênticos
        let mut state1 = GameState::new_test_soccer();
        let mut state2 = GameState::new_test_soccer();
        
        for _ in 0..100 {
            advance_frame(&mut state1, &inputs);
            advance_frame(&mut state2, &inputs);
        }
        
        // Devem ser idênticos
        assert_eq!(state1.checksum(), state2.checksum());
    }

    #[test]
    fn test_entity_collision() {
        let mut state = GameState::new_test_soccer();
        
        // Posiciona duas entidades muito próximas para forçar colisão
        state.entities[0].pos = Vec2::new(100.0, 100.0);
        state.entities[1].pos = Vec2::new(110.0, 100.0); // Sobrepondo
        state.entities[0].vel = Vec2::new(1.0, 0.0);
        state.entities[1].vel = Vec2::new(-1.0, 0.0);
        
        let inputs = FrameInput::new();
        
        advance_frame(&mut state, &inputs);
        
        // As entidades devem ter colidido e alterado velocidades
        // (teste básico de sanidade)
        let dist = (state.entities[1].pos - state.entities[0].pos).length();
        assert!(dist >= state.entities[0].radius + state.entities[1].radius - 0.1);
    }
}
