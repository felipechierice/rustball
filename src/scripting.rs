//! Sistema de scripting em Rhai para definir regras do jogo.
//!
//! Usa Rhai - linguagem de scripting 100% em Rust com sintaxe JavaScript-like.
//! Totalmente compatível com WASM, simples e determinística.

use crate::game_state::{GameState, FrameInput};
use crate::physics::GameInput;
use crate::math::Vec2;
use rhai::{Engine, Scope, Dynamic, Map, ImmutableString, AST};
use std::sync::{Arc, Mutex};
use std::cell::RefCell;

// Cache thread-local para o AST compilado
thread_local! {
    static SCRIPT_CACHE: RefCell<Option<CachedScript>> = RefCell::new(None);
}

/// Script Rhai pré-compilado para reutilização
struct CachedScript {
    source_hash: u64,
    ast: AST,
}

/// Calcula hash simples de uma string
fn hash_string(s: &str) -> u64 {
    let mut hash: u64 = 5381;
    for byte in s.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(byte as u64);
    }
    hash
}

/// Motor de scripting Rhai com API bridge para o jogo
pub struct ScriptEngine {
    engine: Engine,
}

impl ScriptEngine {
    /// Cria um novo motor de scripting configurado para o jogo
    pub fn new() -> Result<Self, String> {
        let mut engine = Engine::new();
        
        // Registra funções utilitárias estáticas uma única vez
        engine.register_fn("distance", |x1: f64, y1: f64, x2: f64, y2: f64| -> f64 {
            let dx = x2 - x1;
            let dy = y2 - y1;
            (dx * dx + dy * dy).sqrt()
        });
        
        engine.register_fn("normalize", |x: f64, y: f64| -> Dynamic {
            let len = (x * x + y * y).sqrt();
            let mut map = Map::new();
            if len > 0.0001 {
                map.insert("x".into(), Dynamic::from(x / len));
                map.insert("y".into(), Dynamic::from(y / len));
            } else {
                map.insert("x".into(), Dynamic::from(0.0));
                map.insert("y".into(), Dynamic::from(0.0));
            }
            Dynamic::from(map)
        });
        
        Ok(Self { engine })
    }

    /// Carrega um script Rhai no motor
    pub fn load_script(&mut self, _script: &str) -> Result<(), String> {
        // Rhai não precisa pre-compilar scripts, vamos executar diretamente no on_tick
        Ok(())
    }
    
    /// Obtém ou compila o AST do script (cacheado)
    fn get_or_compile_ast(&self, script: &str) -> Result<AST, String> {
        let script_hash = hash_string(script);
        
        // Tenta usar o cache
        let cached = SCRIPT_CACHE.with(|cache| {
            let cache = cache.borrow();
            if let Some(cached) = cache.as_ref() {
                if cached.source_hash == script_hash {
                    return Some(cached.ast.clone());
                }
            }
            None
        });
        
        if let Some(ast) = cached {
            return Ok(ast);
        }
        
        // Compila e cacheia
        let ast = self.engine.compile(script)
            .map_err(|e| format!("Rhai compile error: {}", e))?;
        
        SCRIPT_CACHE.with(|cache| {
            *cache.borrow_mut() = Some(CachedScript {
                source_hash: script_hash,
                ast: ast.clone(),
            });
        });
        
        Ok(ast)
    }

    /// Executa o script a cada tick do jogo
    pub fn on_tick(&mut self, state: &mut GameState, inputs: &FrameInput, script: &str) -> Result<(), String> {
        // Obtém AST cacheado
        let ast = self.get_or_compile_ast(script)?;
        
        // Buffer de comandos que o script vai preencher
        let commands = Arc::new(Mutex::new(ScriptCommands::default()));
        
        // Cria cópias/referências para uso nas closures
        let entities_snapshot: Vec<EntitySnapshot> = state.entities.iter()
            .map(|e| EntitySnapshot {
                id: e.id,
                pos: e.pos,
                vel: e.vel,
                radius: e.radius,
                controller_id: e.controller_id,
            })
            .collect();
        
        let global_vars = state.global_vars.clone();
        let field_width = state.field.field_width;
        let field_height = state.field.field_height;
        let inputs_copy = *inputs;
        
        // === REGISTRA A API DO JOGO (dinâmica por frame) ===
        
        // Constantes
        let mut scope = Scope::new();
        scope.push_constant("BTN_UP", GameInput::UP as i64);
        scope.push_constant("BTN_DOWN", GameInput::DOWN as i64);
        scope.push_constant("BTN_LEFT", GameInput::LEFT as i64);
        scope.push_constant("BTN_RIGHT", GameInput::RIGHT as i64);
        scope.push_constant("BTN_1", GameInput::BTN_1 as i64);
        scope.push_constant("BTN_2", GameInput::BTN_2 as i64);
        scope.push_constant("BTN_3", GameInput::BTN_3 as i64);
        scope.push_constant("field_width", field_width as f64);
        scope.push_constant("field_height", field_height as f64);
        
        // entity_exists(id)
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("entity_exists", move |id: i64| -> bool {
                snapshot.iter().any(|e| e.id == id as u32)
            });
        }
        
        // get_pos(id) -> {x, y}
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_pos", move |id: i64| -> Dynamic {
                if let Some(entity) = snapshot.iter().find(|e| e.id == id as u32) {
                    let mut map = Map::new();
                    map.insert("x".into(), Dynamic::from(entity.pos.x as f64));
                    map.insert("y".into(), Dynamic::from(entity.pos.y as f64));
                    Dynamic::from(map)
                } else {
                    Dynamic::UNIT
                }
            });
        }
        
        // get_vel(id) -> {x, y}
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_vel", move |id: i64| -> Dynamic {
                if let Some(entity) = snapshot.iter().find(|e| e.id == id as u32) {
                    let mut map = Map::new();
                    map.insert("x".into(), Dynamic::from(entity.vel.x as f64));
                    map.insert("y".into(), Dynamic::from(entity.vel.y as f64));
                    Dynamic::from(map)
                } else {
                    Dynamic::UNIT
                }
            });
        }
        
        // get_radius(id) -> float
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_radius", move |id: i64| -> f64 {
                snapshot.iter()
                    .find(|e| e.id == id as u32)
                    .map(|e| e.radius as f64)
                    .unwrap_or(0.0)
            });
        }
        
        // get_controller(id) -> int or null
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_controller", move |id: i64| -> Dynamic {
                if let Some(entity) = snapshot.iter().find(|e| e.id == id as u32) {
                    if let Some(controller_id) = entity.controller_id {
                        Dynamic::from(controller_id as i64)
                    } else {
                        Dynamic::UNIT
                    }
                } else {
                    Dynamic::UNIT
                }
            });
        }
        
        // is_button_pressed(controller_id, button)
        {
            self.engine.register_fn("is_button_pressed", move |controller_id: i64, button: i64| -> bool {
                let input = inputs_copy.get_input(controller_id as usize);
                (input.0 & (button as u8)) != 0
            });
        }
        
        // get_global(key) -> float
        {
            let vars = global_vars.clone();
            self.engine.register_fn("get_global", move |key: ImmutableString| -> f64 {
                vars.get(key.as_str())
                    .copied()
                    .unwrap_or(0.0) as f64
            });
        }
        
        // === FUNÇÕES DE AÇÃO (escrevem no buffer de comandos) ===
        
        // apply_impulse(id, x, y)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("apply_impulse", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.apply_force.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }
        
        // set_vel(id, x, y)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_vel", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_vel.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }
        
        // teleport(id, x, y)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("teleport", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.teleport.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }
        
        // set_global(key, value)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_global", move |key: ImmutableString, value: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_global.insert(key.to_string(), value as f32);
                }
            });
        }
        
        // === EXECUTA O SCRIPT COM AST PRÉ-COMPILADO ===
        self.engine.run_ast_with_scope(&mut scope, &ast)
            .map_err(|e| format!("Rhai execution error: {}", e))?;
        
        // === APLICA OS COMANDOS NO GAMESTATE ===
        let final_commands = commands.lock().unwrap();
        
        for (id, force) in &final_commands.apply_force {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.vel.x += force.x;
                entity.vel.y += force.y;
            }
        }
        
        for (id, vel) in &final_commands.set_vel {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.vel = *vel;
            }
        }
        
        for (id, pos) in &final_commands.teleport {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.pos = *pos;
            }
        }
        
        for (key, value) in &final_commands.set_global {
            state.global_vars.insert(key.clone(), *value);
        }
        
        Ok(())
    }
}

/// Buffer de comandos que o script preenche
#[derive(Debug, Default)]
struct ScriptCommands {
    apply_force: std::collections::HashMap<u32, Vec2>,
    set_vel: std::collections::HashMap<u32, Vec2>,
    teleport: std::collections::HashMap<u32, Vec2>,
    set_global: std::collections::HashMap<String, f32>,
}

/// Snapshot read-only de uma entidade
#[derive(Debug, Clone)]
struct EntitySnapshot {
    id: u32,
    pos: Vec2,
    vel: Vec2,
    radius: f32,
    controller_id: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_state::GameState;
    
    #[test]
    fn test_engine_creation() {
        let engine = ScriptEngine::new();
        assert!(engine.is_ok());
    }
    
    #[test]
    fn test_simple_script() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        let script = r#"
            set_global("test", 42.0);
        "#;
        
        let result = engine.on_tick(&mut state, &inputs, script);
        assert!(result.is_ok(), "Script failed: {:?}", result);
        
        let test_val = state.global_vars.get("test").copied().unwrap_or(0.0);
        assert_eq!(test_val, 42.0);
    }
    
    #[test]
    fn test_distance_function() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        let script = r#"
            let dist = distance(0.0, 0.0, 3.0, 4.0);
            set_global("distance_result", dist);
        "#;
        
        engine.on_tick(&mut state, &inputs, script).unwrap();
        
        let dist = state.global_vars.get("distance_result").copied().unwrap_or(0.0);
        assert!((dist - 5.0).abs() < 0.01);
    }
}
