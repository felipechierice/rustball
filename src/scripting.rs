//! Sistema de scripting em Rhai para definir regras do jogo.
//!
//! Usa Rhai - linguagem de scripting 100% em Rust com sintaxe JavaScript-like.
//! Totalmente compatível com WASM, simples e determinística.

use crate::game_state::{GameState, FrameInput};
use crate::physics::{GameInput, Joint, JointId, CollisionSystem};
use crate::entity::{Entity, Shape};
use crate::math::Vec2;
use rhai::{Engine, Scope, Dynamic, Map, ImmutableString, AST, Array};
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
    pub fn on_tick(
        &mut self, 
        state: &mut GameState, 
        inputs: &FrameInput, 
        script: &str,
        local_player_index: Option<usize>
    ) -> Result<(), String> {
        // USA CACHE DO AST - não recompila a cada frame!
        let ast = self.get_or_compile_ast(script)?;
        
        // Buffer de comandos que o script vai preencher
        let commands = Arc::new(Mutex::new(ScriptCommands::default()));
        
        // Cria cópias/referências para uso nas closures
        let entities_snapshot: Vec<EntitySnapshot> = state.entities.iter()
            .map(|e| EntitySnapshot {
                id: e.id,
                pos: e.pos,
                vel: e.vel,
                rotation: e.rotation,
                angular_vel: e.angular_vel,
                shape: e.shape.clone(),
                bounding_radius: e.bounding_radius(),
                controller_id: e.controller_id,
                c_group: e.c_group,
            })
            .collect();
        
        // === DESCOBRE IDs REAIS DAS ENTIDADES ===
        // Bola: procura entidade sem controller que tenha c_group com bit de bola (4)
        // Fallback: primeira entidade sem controller
        let ball_id: i64 = entities_snapshot.iter()
            .find(|e| e.controller_id.is_none() && (e.c_group & 4) != 0)
            .or_else(|| entities_snapshot.iter().find(|e| e.controller_id.is_none()))
            .map(|e| e.id as i64)
            .unwrap_or(-1);
        
        // LOCAL_PLAYER_ID: descoberta do jogador controlável deste cliente
        let local_player_id: i64 = if let Some(index) = local_player_index {
            entities_snapshot.iter()
                .find(|e| e.controller_id == Some(index))
                .map(|e| e.id as i64)
                .unwrap_or(-1)
        } else {
            // Fallback: se não especificado, usa controller 0
            entities_snapshot.iter()
                .find(|e| e.controller_id == Some(0))
                .map(|e| e.id as i64)
                .unwrap_or(-1)
        };
        
        let global_vars = state.global_vars.clone();
        let field_width = state.field.field_width;
        let field_height = state.field.field_height;
        let current_tick = state.tick;
        
        // Inputs como i64 para compatibilidade com operações bitwise no Rhai
        // Suporta até 22 jogadores (MAX_PLAYERS expandido)
        // Usamos Vec para evitar problemas de captura em closures
        let all_inputs: Vec<i64> = (0..22).map(|i| inputs.get_input(i).0 as i64).collect();
        
        // Mantemos variáveis individuais para compatibilidade com scripts existentes
        let input_0: i64 = all_inputs[0];
        let input_1: i64 = all_inputs[1];
        let input_2: i64 = all_inputs[2];
        let input_3: i64 = all_inputs[3];
        let input_4: i64 = all_inputs[4];
        let input_5: i64 = all_inputs[5];
        
        // Gerador de IDs thread-safe para spawns durante o script
        let next_entity_id = Arc::new(Mutex::new(state.next_entity_id));
        let next_joint_id = Arc::new(Mutex::new(state.next_joint_id));
        
        // === REGISTRA A API DO JOGO (dinâmica por frame) ===
        
        // IMPORTANTE: Usar push() em vez de push_constant() para que o AST
        // cacheado releia os valores do scope a cada execução!
        let mut scope = Scope::new();
        
        // Constantes de botões (não mudam entre frames)
        scope.push("BTN_UP", GameInput::UP as i64);
        scope.push("BTN_DOWN", GameInput::DOWN as i64);
        scope.push("BTN_LEFT", GameInput::LEFT as i64);
        scope.push("BTN_RIGHT", GameInput::RIGHT as i64);
        scope.push("BTN_1", GameInput::BTN_1 as i64);
        scope.push("BTN_2", GameInput::BTN_2 as i64);
        scope.push("BTN_3", GameInput::BTN_3 as i64);
        
        // IDs das entidades principais (descobertos dinamicamente)
        // NOTA: PLAYER1_ID e PLAYER2_ID foram removidos (legado de 2 jogadores)
        // Use get_players() para obter lista dinâmica de jogadores
        scope.push("BALL_ID", ball_id);
        
        // LOCAL_PLAYER_ID: ID do jogador controlável deste cliente
        // Permite que cada cliente siga seu próprio jogador em multiplayer
        scope.push("LOCAL_PLAYER_ID", local_player_id);
        
        // Inputs - MUDAM A CADA FRAME! (suporta até 6 jogadores)
        scope.push("INPUT_0", input_0);
        scope.push("INPUT_1", input_1);
        scope.push("INPUT_2", input_2);
        scope.push("INPUT_3", input_3);
        scope.push("INPUT_4", input_4);
        scope.push("INPUT_5", input_5);
        
        // Número de jogadores ativos (entidades com controller)
        let num_players = entities_snapshot.iter().filter(|e| e.controller_id.is_some()).count() as i64;
        scope.push("NUM_PLAYERS", num_players);
        
        // Campos e tick
        scope.push("field_width", field_width as f64);
        scope.push("field_height", field_height as f64);
        scope.push("tick", current_tick as i64);
        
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
        
        // get_radius(id) -> float (retorna bounding_radius para compatibilidade)
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_radius", move |id: i64| -> f64 {
                snapshot.iter()
                    .find(|e| e.id == id as u32)
                    .map(|e| e.bounding_radius as f64)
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
        
        // get_rotation(id) -> float
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_rotation", move |id: i64| -> f64 {
                snapshot.iter()
                    .find(|e| e.id == id as u32)
                    .map(|e| e.rotation as f64)
                    .unwrap_or(0.0)
            });
        }
        
        // get_angular_vel(id) -> float
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_angular_vel", move |id: i64| -> f64 {
                snapshot.iter()
                    .find(|e| e.id == id as u32)
                    .map(|e| e.angular_vel as f64)
                    .unwrap_or(0.0)
            });
        }
        
        // exists(id) -> bool (alias para entity_exists)
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("exists", move |id: i64| -> bool {
                snapshot.iter().any(|e| e.id == id as u32)
            });
        }
        
        // get_all_entities() -> Array de IDs
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_all_entities", move || -> Array {
                snapshot.iter().map(|e| Dynamic::from(e.id as i64)).collect()
            });
        }
        
        // get_players() -> Array de IDs de entidades com controller
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("get_players", move || -> Array {
                snapshot.iter()
                    .filter(|e| e.controller_id.is_some())
                    .map(|e| Dynamic::from(e.id as i64))
                    .collect()
            });
        }
        
        // is_button_pressed(controller_id, button)
        // Suporta até 22 jogadores usando Vec de inputs
        {
            let inputs_vec = all_inputs.clone();
            self.engine.register_fn("is_button_pressed", move |controller_id: i64, button: i64| -> bool {
                let input = inputs_vec.get(controller_id as usize).copied().unwrap_or(0);
                (input & button) != 0
            });
        }
        
        // is_button_down - alias para is_button_pressed
        {
            let inputs_vec = all_inputs.clone();
            self.engine.register_fn("is_button_down", move |controller_id: i64, button: i64| -> bool {
                let input = inputs_vec.get(controller_id as usize).copied().unwrap_or(0);
                (input & button) != 0
            });
        }
        
        // get_input(controller_id) -> i64
        // Retorna o bitmask de input de um jogador específico
        {
            let inputs_vec = all_inputs.clone();
            self.engine.register_fn("get_input", move |controller_id: i64| -> i64 {
                inputs_vec.get(controller_id as usize).copied().unwrap_or(0)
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
        
        // set_global(key, value) - f64 version
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_global", move |key: ImmutableString, value: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_global.insert(key.to_string(), value as f32);
                }
            });
        }
        
        // set_global(key, value) - i64 version (for IDs returned from spawn)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_global", move |key: ImmutableString, value: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_global.insert(key.to_string(), value as f32);
                }
            });
        }
        
        // set_rotation(id, angle)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_rotation", move |id: i64, angle: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_rotation.insert(id as u32, angle as f32);
                }
            });
        }
        
        // set_angular_vel(id, w)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_angular_vel", move |id: i64, w: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_angular_vel.insert(id as u32, w as f32);
                }
            });
        }
        
        // set_pos(id, x, y) - alias para teleport
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_pos", move |id: i64, x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.teleport.insert(id as u32, Vec2 { x: x as f32, y: y as f32 });
                }
            });
        }
        
        // set_shape_circle(id, radius)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_shape_circle", move |id: i64, radius: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_shape.insert(id as u32, Shape::Circle { radius: radius as f32 });
                }
            });
        }
        
        // set_shape_rect(id, width, height)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_shape_rect", move |id: i64, width: f64, height: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_shape.insert(id as u32, Shape::Box { width: width as f32, height: height as f32 });
                }
            });
        }
        
        // set_collision_group(id, group_bits)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_collision_group", move |id: i64, group: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_collision_group.insert(id as u32, group as u32);
                }
            });
        }
        
        // set_collision_mask(id, mask_bits)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_collision_mask", move |id: i64, mask: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_collision_mask.insert(id as u32, mask as u32);
                }
            });
        }
        
        // set_mass(id, val)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_mass", move |id: i64, mass: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_mass.insert(id as u32, mass as f32);
                }
            });
        }
        
        // set_restitution(id, val)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_restitution", move |id: i64, restitution: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_restitution.insert(id as u32, restitution as f32);
                }
            });
        }
        
        // set_damping(id, linear) - Angular damping can be added later
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_damping", move |id: i64, damping: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_damping.insert(id as u32, damping as f32);
                }
            });
        }
        
        // set_color(id, hex_color) - Define a cor visual da entidade
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_color", move |id: i64, color: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_color.insert(id as u32, color as u32);
                }
            });
        }
        
        // set_border_color(id, hex_color) - Define a cor da borda da entidade
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("set_border_color", move |id: i64, color: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.set_border_color.insert(id as u32, color as u32);
                }
            });
        }
        
        // === SPAWN/DESTROY (BUFFERIZADO) ===
        
        // spawn_entity(type_id, x, y) -> id
        // type_id: 0 = circle (default), 1 = box
        {
            let cmds = Arc::clone(&commands);
            let next_id = Arc::clone(&next_entity_id);
            self.engine.register_fn("spawn_entity", move |type_id: i64, x: f64, y: f64| -> i64 {
                let mut id_guard = next_id.lock().unwrap();
                let new_id = *id_guard;
                *id_guard += 1;
                
                let shape = match type_id {
                    1 => Shape::Box { width: 20.0, height: 20.0 },
                    _ => Shape::Circle { radius: 10.0 },
                };
                
                let mut entity = Entity::new_with_shape(
                    new_id,
                    Vec2::new(x as f32, y as f32),
                    shape,
                    1.0, // mass
                    1,   // c_group
                    0xFFFFFFFF, // c_mask (collides with all)
                );
                entity.id = new_id;
                
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.spawn_cmds.push(entity);
                }
                
                new_id as i64
            });
        }
        
        // destroy_entity(id)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("destroy_entity", move |id: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.destroy_cmds.push(id as u32);
                }
            });
        }
        
        // === JOINTS ===
        
        // create_distance_joint(id_a, id_b, length) -> joint_id
        {
            let cmds = Arc::clone(&commands);
            let next_jid = Arc::clone(&next_joint_id);
            self.engine.register_fn("create_distance_joint", move |id_a: i64, id_b: i64, length: f64| -> i64 {
                let mut jid_guard = next_jid.lock().unwrap();
                let joint_id = *jid_guard;
                *jid_guard += 1;
                
                let joint = Joint::distance(joint_id, id_a as u32, id_b as u32, length as f32);
                
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_cmds.push(joint);
                }
                
                joint_id as i64
            });
        }
        
        // create_weld_joint(id_a, id_b) -> joint_id
        {
            let cmds = Arc::clone(&commands);
            let next_jid = Arc::clone(&next_joint_id);
            self.engine.register_fn("create_weld_joint", move |id_a: i64, id_b: i64| -> i64 {
                let mut jid_guard = next_jid.lock().unwrap();
                let joint_id = *jid_guard;
                *jid_guard += 1;
                
                let joint = Joint::weld(joint_id, id_a as u32, id_b as u32);
                
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_cmds.push(joint);
                }
                
                joint_id as i64
            });
        }
        
        // create_revolute_joint(id_a, id_b) -> joint_id
        {
            let cmds = Arc::clone(&commands);
            let next_jid = Arc::clone(&next_joint_id);
            self.engine.register_fn("create_revolute_joint", move |id_a: i64, id_b: i64| -> i64 {
                let mut jid_guard = next_jid.lock().unwrap();
                let joint_id = *jid_guard;
                *jid_guard += 1;
                
                let joint = Joint::revolute(joint_id, id_a as u32, id_b as u32);
                
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_cmds.push(joint);
                }
                
                joint_id as i64
            });
        }
        
        // destroy_joint(joint_id)
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("destroy_joint", move |joint_id: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.joint_destroy_cmds.push(joint_id as u32);
                }
            });
        }
        
        // === CÂMERA ===
        
        // camera_track(entity_id) - Faz a câmera seguir uma entidade
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_track", move |entity_id: i64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_track_id = Some(entity_id as i32);
                }
            });
        }
        
        // camera_set_pos(x, y) - Define posição estática da câmera
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_set_pos", move |x: f64, y: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_pos = Some(Vec2::new(x as f32, y as f32));
                    // Desabilita tracking ao definir posição manualmente
                    buffer.camera_track_id = Some(-1);
                }
            });
        }
        
        // camera_set_zoom(scale) - Define o nível de zoom
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_set_zoom", move |scale: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_zoom = Some(scale as f32);
                }
            });
        }
        
        // camera_set_smoothing(smoothness) - Define a suavização do movimento da câmera
        {
            let cmds = Arc::clone(&commands);
            self.engine.register_fn("camera_set_smoothing", move |smoothness: f64| {
                if let Ok(mut buffer) = cmds.lock() {
                    buffer.camera_smoothing = Some(smoothness as f32);
                }
            });
        }
        
        // === RAYCAST ===
        
        // raycast(sx, sy, ex, ey) -> { hit: bool, id: int, x: f64, y: f64, nx: f64, ny: f64 }
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("raycast", move |sx: f64, sy: f64, ex: f64, ey: f64| -> Dynamic {
                let ray_start = Vec2::new(sx as f32, sy as f32);
                let ray_end = Vec2::new(ex as f32, ey as f32);
                
                let mut closest_t = f32::MAX;
                let mut hit_id: Option<u32> = None;
                let mut hit_normal = Vec2::ZERO;
                
                for entity in &snapshot {
                    if let Some((t, normal)) = CollisionSystem::ray_shape(
                        ray_start,
                        ray_end,
                        entity.pos,
                        &entity.shape,
                        entity.rotation,
                    ) {
                        if t < closest_t {
                            closest_t = t;
                            hit_id = Some(entity.id);
                            hit_normal = normal;
                        }
                    }
                }
                
                let mut result = Map::new();
                if let Some(id) = hit_id {
                    let ray_dir = ray_end - ray_start;
                    let hit_point = ray_start + ray_dir * closest_t;
                    
                    result.insert("hit".into(), Dynamic::from(true));
                    result.insert("id".into(), Dynamic::from(id as i64));
                    result.insert("x".into(), Dynamic::from(hit_point.x as f64));
                    result.insert("y".into(), Dynamic::from(hit_point.y as f64));
                    result.insert("nx".into(), Dynamic::from(hit_normal.x as f64));
                    result.insert("ny".into(), Dynamic::from(hit_normal.y as f64));
                } else {
                    result.insert("hit".into(), Dynamic::from(false));
                    result.insert("id".into(), Dynamic::from(-1_i64));
                    result.insert("x".into(), Dynamic::from(0.0_f64));
                    result.insert("y".into(), Dynamic::from(0.0_f64));
                    result.insert("nx".into(), Dynamic::from(0.0_f64));
                    result.insert("ny".into(), Dynamic::from(0.0_f64));
                }
                
                Dynamic::from(result)
            });
        }
        
        // query_circle(x, y, radius, mask) -> Array de IDs
        {
            let snapshot = entities_snapshot.clone();
            self.engine.register_fn("query_circle", move |x: f64, y: f64, radius: f64, mask: i64| -> Array {
                let center = Vec2::new(x as f32, y as f32);
                let r = radius as f32;
                let filter_mask = mask as u32;
                
                snapshot.iter()
                    .filter(|e| {
                        // Verifica se a entidade passa pelo filtro de máscara
                        if (e.c_group & filter_mask) == 0 {
                            return false;
                        }
                        // Verifica se está dentro do círculo
                        let dist = (e.pos - center).length();
                        dist <= r + e.bounding_radius
                    })
                    .map(|e| Dynamic::from(e.id as i64))
                    .collect()
            });
        }
        
        // === EXECUTA O SCRIPT COM AST PRÉ-COMPILADO ===
        self.engine.run_ast_with_scope(&mut scope, &ast)
            .map_err(|e| format!("Rhai execution error: {}", e))?;
        
        // === ATUALIZA CONTADORES DE ID NO STATE ===
        // Sincroniza os IDs gerados durante o script com o state
        state.next_entity_id = *next_entity_id.lock().unwrap();
        state.next_joint_id = *next_joint_id.lock().unwrap();
        
        // === APLICA OS COMANDOS NO GAMESTATE ===
        let final_commands = commands.lock().unwrap();
        
        // --- Comandos imediatos (aplicados direto) ---
        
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
        
        for (id, rotation) in &final_commands.set_rotation {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.rotation = *rotation;
            }
        }
        
        for (id, angular_vel) in &final_commands.set_angular_vel {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.angular_vel = *angular_vel;
            }
        }
        
        for (id, shape) in &final_commands.set_shape {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.shape = shape.clone();
            }
        }
        
        for (id, group) in &final_commands.set_collision_group {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.c_group = *group;
            }
        }
        
        for (id, mask) in &final_commands.set_collision_mask {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.c_mask = *mask;
            }
        }
        
        for (id, mass) in &final_commands.set_mass {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.mass = *mass;
            }
        }
        
        for (id, restitution) in &final_commands.set_restitution {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.restitution = *restitution;
            }
        }
        
        for (id, damping) in &final_commands.set_damping {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.damping = *damping;
            }
        }
        
        for (id, color) in &final_commands.set_color {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.color = *color;
            }
        }
        
        for (id, border_color) in &final_commands.set_border_color {
            if let Some(entity) = state.entities.iter_mut().find(|e| e.id == *id) {
                entity.border_color = Some(*border_color);
            }
        }
        
        // --- Comandos de câmera ---
        
        if let Some(target_id) = final_commands.camera_track_id {
            state.camera.target_id = target_id;
        }
        
        if let Some(pos) = final_commands.camera_pos {
            state.camera.x = pos.x;
            state.camera.y = pos.y;
        }
        
        if let Some(zoom) = final_commands.camera_zoom {
            state.camera.zoom = zoom.max(0.1).min(10.0); // Limita zoom entre 0.1x e 10x
        }
        
        if let Some(smoothing) = final_commands.camera_smoothing {
            state.camera.smoothing = smoothing.max(0.0).min(1.0); // Limita entre 0 (instantâneo) e 1 (muito suave)
        }
        
        // --- Comandos bufferizados (via Command Buffer do GameState) ---
        
        // Spawns de entidades
        for entity in &final_commands.spawn_cmds {
            state.pending_spawns.push(entity.clone());
        }
        
        // Destroys de entidades
        for id in &final_commands.destroy_cmds {
            state.queue_despawn(*id);
        }
        
        // Spawns de joints
        for joint in &final_commands.joint_cmds {
            state.pending_joint_spawns.push(joint.clone());
        }
        
        // Destroys de joints
        for joint_id in &final_commands.joint_destroy_cmds {
            state.queue_joint_despawn(*joint_id);
        }
        
        Ok(())
    }
}

/// Buffer de comandos que o script preenche
#[derive(Debug, Default)]
struct ScriptCommands {
    // === COMANDOS IMEDIATOS (aplicados direto no state para evitar input lag) ===
    apply_force: std::collections::HashMap<u32, Vec2>,
    set_vel: std::collections::HashMap<u32, Vec2>,
    teleport: std::collections::HashMap<u32, Vec2>,
    set_global: std::collections::HashMap<String, f32>,
    set_rotation: std::collections::HashMap<u32, f32>,
    set_angular_vel: std::collections::HashMap<u32, f32>,
    set_shape: std::collections::HashMap<u32, Shape>,
    set_collision_group: std::collections::HashMap<u32, u32>,
    set_collision_mask: std::collections::HashMap<u32, u32>,
    set_mass: std::collections::HashMap<u32, f32>,
    set_restitution: std::collections::HashMap<u32, f32>,
    set_damping: std::collections::HashMap<u32, f32>,
    set_color: std::collections::HashMap<u32, u32>,
    set_border_color: std::collections::HashMap<u32, u32>,
    
    // === COMANDOS DE CÂMERA ===
    camera_track_id: Option<i32>,
    camera_pos: Option<Vec2>,
    camera_zoom: Option<f32>,
    camera_smoothing: Option<f32>,
    
    // === COMANDOS BUFFERIZADOS (processados no final do frame via Command Buffer) ===
    /// Entidades para spawn (já com ID reservado)
    spawn_cmds: Vec<Entity>,
    /// IDs de entidades para destruir
    destroy_cmds: Vec<u32>,
    /// Joints para criar (já com ID reservado)
    joint_cmds: Vec<Joint>,
    /// IDs de joints para destruir
    joint_destroy_cmds: Vec<JointId>,
}

/// Snapshot read-only de uma entidade (para closures do Rhai)
#[derive(Debug, Clone)]
struct EntitySnapshot {
    id: u32,
    pos: Vec2,
    vel: Vec2,
    rotation: f32,
    angular_vel: f32,
    /// Shape da entidade (clonado para raycast)
    shape: Shape,
    /// Bounding radius (funciona para qualquer Shape)
    bounding_radius: f32,
    controller_id: Option<usize>,
    c_group: u32,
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
        
        let result = engine.on_tick(&mut state, &inputs, script, None);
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
        
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        let dist = state.global_vars.get("distance_result").copied().unwrap_or(0.0);
        assert!((dist - 5.0).abs() < 0.01);
    }
    
    #[test]
    fn test_spawn_entity() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        let script = r#"
            let id = spawn_entity(0, 100.0, 200.0);
            set_global("spawned_id", id);
        "#;
        
        // Executa o script
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        // Entidade ainda não está no state (buffered)
        assert_eq!(state.entities.len(), 0);
        assert_eq!(state.pending_spawns.len(), 1);
        
        // Processa comandos (normalmente feito no final de advance_frame)
        state.process_commands();
        
        // Agora a entidade existe
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities[0].pos.x, 100.0);
        assert_eq!(state.entities[0].pos.y, 200.0);
        
        // Verifica que o ID foi retornado corretamente
        let spawned_id = state.global_vars.get("spawned_id").copied().unwrap_or(0.0) as u32;
        assert_eq!(state.entities[0].id, spawned_id);
    }
    
    #[test]
    fn test_destroy_entity() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        // Adiciona uma entidade
        let mut entity = Entity::new_dynamic(42, Vec2::new(100.0, 100.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        entity.id = 42;
        state.add_entity(entity);
        
        assert_eq!(state.entities.len(), 1);
        
        let script = r#"
            destroy_entity(42);
        "#;
        
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        // Ainda existe (buffered)
        assert_eq!(state.entities.len(), 1);
        
        // Processa comandos
        state.process_commands();
        
        // Agora removida
        assert_eq!(state.entities.len(), 0);
    }
    
    #[test]
    fn test_set_rotation() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        // Adiciona uma entidade
        let entity = Entity::new_dynamic(1, Vec2::new(100.0, 100.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        state.add_entity(entity);
        
        let script = r#"
            set_rotation(1, 1.57);  // ~90 graus
        "#;
        
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        // Rotação aplicada imediatamente
        assert!((state.entities[0].rotation - 1.57).abs() < 0.01);
    }
    
    #[test]
    fn test_raycast() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        // Adiciona uma entidade no caminho do raio
        let entity = Entity::new_dynamic(42, Vec2::new(100.0, 0.0), 20.0, 1.0, 1, 0xFFFFFFFF);
        state.add_entity(entity);
        
        let script = r#"
            let result = raycast(0.0, 0.0, 200.0, 0.0);
            if result.hit {
                set_global("hit", 1.0);
                set_global("hit_id", result.id);
                set_global("hit_x", result.x);
            } else {
                set_global("hit", 0.0);
            }
        "#;
        
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        let hit = state.global_vars.get("hit").copied().unwrap_or(0.0);
        assert_eq!(hit, 1.0);
        
        let hit_id = state.global_vars.get("hit_id").copied().unwrap_or(0.0) as u32;
        assert_eq!(hit_id, 42);
        
        // Hit point deve estar na borda do círculo
        let hit_x = state.global_vars.get("hit_x").copied().unwrap_or(0.0);
        assert!((hit_x - 80.0).abs() < 1.0, "hit_x was {} expected ~80", hit_x);
    }
    
    #[test]
    fn test_create_distance_joint() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        // Adiciona duas entidades
        let e1 = Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        let e2 = Entity::new_dynamic(2, Vec2::new(100.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        state.add_entity(e1);
        state.add_entity(e2);
        
        let script = r#"
            let joint_id = create_distance_joint(1, 2, 50.0);
            set_global("joint_id", joint_id);
        "#;
        
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        // Joint buffered
        assert_eq!(state.joints.len(), 0);
        assert_eq!(state.pending_joint_spawns.len(), 1);
        
        // Processa comandos
        state.process_commands();
        
        // Joint criado
        assert_eq!(state.joints.len(), 1);
        
        let joint_id = state.global_vars.get("joint_id").copied().unwrap_or(0.0) as u32;
        assert_eq!(state.joints[0].id(), joint_id);
    }
    
    #[test]
    fn test_get_all_entities() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        // Adiciona entidades
        state.add_entity(Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(2, Vec2::new(50.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(3, Vec2::new(100.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        
        let script = r#"
            let entities = get_all_entities();
            set_global("count", entities.len());
        "#;
        
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        let count = state.global_vars.get("count").copied().unwrap_or(0.0);
        assert_eq!(count, 3.0);
    }
    
    #[test]
    fn test_query_circle() {
        let mut engine = ScriptEngine::new().unwrap();
        let mut state = GameState::new();
        let inputs = FrameInput::new();
        
        // Adiciona entidades em posições diferentes
        state.add_entity(Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(2, Vec2::new(30.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        state.add_entity(Entity::new_dynamic(3, Vec2::new(200.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF));
        
        let script = r#"
            // Busca em círculo de raio 50 centrado em (0,0)
            // Máscara 0xFFFFFFFF para pegar todas
            let found = query_circle(0.0, 0.0, 50.0, 0xFFFFFFFF);
            set_global("found_count", found.len());
        "#;
        
        engine.on_tick(&mut state, &inputs, script, None).unwrap();
        
        // Deve encontrar entidades 1 e 2, mas não 3 (muito longe)
        let found_count = state.global_vars.get("found_count").copied().unwrap_or(0.0);
        assert_eq!(found_count, 2.0);
    }
}
