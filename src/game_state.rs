//! Estado do jogo e função de avanço determinística.
//! 
//! Este módulo contém o GameState principal e a função `advance_frame`
//! que evolui o jogo de forma 100% determinística para suportar rollback.

use crate::entity::{Entity, Shape};
use crate::math::Vec2;
use crate::physics::{CollisionSystem, FieldWalls, GameInput, Joint, JointId};
use crate::physics::constants::{MIN_PENETRATION_THRESHOLD, SAFE_MOVE_FACTOR, SAFE_MOVE_FACTOR_SQ};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Número máximo de jogadores por partida
pub const MAX_PLAYERS: usize = 6;

/// Estado da câmera para controle de visualização
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Posição X da câmera (centro da visualização)
    pub x: f32,
    /// Posição Y da câmera (centro da visualização)
    pub y: f32,
    /// Nível de zoom (1.0 = padrão, 2.0 = 2x zoom in)
    pub zoom: f32,
    /// ID da entidade sendo seguida (-1 se modo estático)
    pub target_id: i32,
    /// Suavização do tracking (0.0 = instantâneo, maior = mais suave)
    pub smoothing: f32,
    /// Largura da viewport em pixels (definida pelo JS)
    #[serde(default = "default_viewport_width")]
    pub viewport_width: f32,
    /// Altura da viewport em pixels (definida pelo JS)
    #[serde(default = "default_viewport_height")]
    pub viewport_height: f32,
}

fn default_viewport_width() -> f32 { 1280.0 }
fn default_viewport_height() -> f32 { 720.0 }

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 420.0,  // Centro do campo padrão (840/2)
            y: 200.0,  // Centro do campo padrão (400/2)
            zoom: 1.4, // Zoom padrão confortável para visualização
            target_id: -1,
            smoothing: 0.1,
            viewport_width: 1280.0,
            viewport_height: 720.0,
        }
    }
}

impl Camera {
    /// Atualiza a posição da câmera para seguir uma entidade
    /// field_width e field_height são usados para fazer clamping
    /// viewport_width e viewport_height são o tamanho da tela em pixels
    pub fn update_tracking(&mut self, entities: &[Entity], field_width: f32, field_height: f32, viewport_width: f32, viewport_height: f32) {
        if self.target_id < 0 {
            return;
        }
        
        // Encontra a entidade alvo
        if let Some(target) = entities.iter().find(|e| e.id == self.target_id as u32) {
            // Aplica suavização (lerp)
            // smoothing representa a velocidade de follow (0.0 = não segue, 1.0 = instantâneo)
            let factor = self.smoothing.max(0.0).min(1.0);
            let target_x = self.x + (target.pos.x - self.x) * factor;
            let target_y = self.y + (target.pos.y - self.y) * factor;
            
            // Calcula a área visível em coordenadas do mundo (considerando zoom)
            let visible_width = viewport_width / self.zoom;
            let visible_height = viewport_height / self.zoom;
            
            // Se o campo inteiro cabe na tela, centraliza no campo
            if visible_width >= field_width && visible_height >= field_height {
                self.x = field_width / 2.0;
                self.y = field_height / 2.0;
            } else {
                // Aplica clamping para não mostrar área fora do campo
                let half_visible_w = visible_width / 2.0;
                let half_visible_h = visible_height / 2.0;
                
                // Clamp X: câmera não pode ir além das bordas do campo
                let min_x = half_visible_w.min(field_width / 2.0);
                let max_x = (field_width - half_visible_w).max(field_width / 2.0);
                
                // Clamp Y: câmera não pode ir além das bordas do campo
                let min_y = half_visible_h.min(field_height / 2.0);
                let max_y = (field_height - half_visible_h).max(field_height / 2.0);
                
                self.x = target_x.clamp(min_x, max_x);
                self.y = target_y.clamp(min_y, max_y);
            }
        }
    }
}

/// Configuração do solver de física (copiada do Stadium para ser serializável)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsSolverSettings {
    /// Iterações do solver de colisão (padrão: 3)
    pub collision_iterations: u8,
    /// Máximo de sub-steps por frame (padrão: 8)
    pub max_substeps: u8,
}

impl Default for PhysicsSolverSettings {
    fn default() -> Self {
        Self {
            collision_iterations: 3,
            max_substeps: 8,
        }
    }
}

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
    
    /// Estado da câmera (posição, zoom, tracking)
    #[serde(default)]
    pub camera: Camera,
    
    /// Configuração do solver de física (carregada do Stadium)
    #[serde(default)]
    pub solver_settings: PhysicsSolverSettings,
    
    /// Próximo ID de entidade a ser gerado (garante IDs únicos e determinísticos)
    #[serde(default = "default_next_entity_id")]
    pub next_entity_id: u32,
    
    /// Próximo ID de joint a ser gerado
    #[serde(default = "default_next_joint_id")]
    pub next_joint_id: JointId,
    
    /// Joints (restrições físicas entre entidades)
    #[serde(default)]
    pub joints: Vec<Joint>,
    
    // ========================================================================
    // COMMAND BUFFERS (não serializados - transientes dentro de um frame)
    // ========================================================================
    
    /// Entidades aguardando spawn (processadas no final do frame)
    #[serde(skip)]
    pub pending_spawns: Vec<Entity>,
    
    /// IDs de entidades aguardando despawn (processadas no final do frame)
    #[serde(skip)]
    pub pending_despawns: Vec<u32>,
    
    /// Joints aguardando criação
    #[serde(skip)]
    pub pending_joint_spawns: Vec<Joint>,
    
    /// IDs de joints aguardando destruição
    #[serde(skip)]
    pub pending_joint_despawns: Vec<JointId>,
}

fn default_next_entity_id() -> u32 { 1 }
fn default_next_joint_id() -> JointId { 1 }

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
            camera: Camera::default(),
            solver_settings: PhysicsSolverSettings::default(),
            next_entity_id: 1,
            next_joint_id: 1,
            joints: Vec::new(),
            pending_spawns: Vec::new(),
            pending_despawns: Vec::new(),
            pending_joint_spawns: Vec::new(),
            pending_joint_despawns: Vec::new(),
        }
    }
    
    /// Adiciona uma entidade ao jogo (diretamente, sem buffer)
    pub fn add_entity(&mut self, entity: Entity) {
        self.entities.push(entity);
    }
    
    // ========================================================================
    // COMMAND BUFFER API
    // Métodos para spawn/despawn seguro durante simulação
    // ========================================================================
    
    /// Gera um ID único para nova entidade (determinístico)
    pub fn generate_entity_id(&mut self) -> u32 {
        let id = self.next_entity_id;
        self.next_entity_id += 1;
        id
    }
    
    /// Gera um ID único para novo joint (determinístico)
    pub fn generate_joint_id(&mut self) -> JointId {
        let id = self.next_joint_id;
        self.next_joint_id += 1;
        id
    }
    
    /// Enfileira uma entidade para spawn no final do frame
    /// Retorna o ID que será atribuído à entidade
    pub fn queue_spawn(&mut self, mut entity: Entity) -> u32 {
        let id = self.generate_entity_id();
        entity.id = id;
        self.pending_spawns.push(entity);
        id
    }
    
    /// Enfileira uma entidade para despawn no final do frame
    pub fn queue_despawn(&mut self, entity_id: u32) {
        if !self.pending_despawns.contains(&entity_id) {
            self.pending_despawns.push(entity_id);
        }
    }
    
    /// Enfileira um joint para criação no final do frame
    /// Retorna o ID que será atribuído ao joint
    pub fn queue_joint_spawn(&mut self, mut joint: Joint) -> JointId {
        let id = self.generate_joint_id();
        joint.set_id(id);
        self.pending_joint_spawns.push(joint);
        id
    }
    
    /// Enfileira um joint para destruição no final do frame
    pub fn queue_joint_despawn(&mut self, joint_id: JointId) {
        if !self.pending_joint_despawns.contains(&joint_id) {
            self.pending_joint_despawns.push(joint_id);
        }
    }
    
    /// Processa todos os comandos pendentes (chamado no final do frame)
    /// Ordem: despawns primeiro, depois spawns (evita colisões de ID)
    pub fn process_commands(&mut self) {
        // 1. Processa despawns de joints
        for joint_id in self.pending_joint_despawns.drain(..) {
            self.joints.retain(|j| j.id() != joint_id);
        }
        
        // 2. Processa despawns de entidades
        for entity_id in self.pending_despawns.drain(..) {
            self.entities.retain(|e| e.id != entity_id);
            // Remove joints conectados à entidade removida
            self.joints.retain(|j| {
                let (a, b) = j.entity_ids();
                a != entity_id && b.map_or(true, |b_id| b_id != entity_id)
            });
        }
        
        // 3. Processa spawns de joints
        for joint in self.pending_joint_spawns.drain(..) {
            self.joints.push(joint);
        }
        
        // 4. Processa spawns de entidades
        for entity in self.pending_spawns.drain(..) {
            self.entities.push(entity);
        }
    }
    
    /// Busca entidade por ID
    pub fn get_entity(&self, id: u32) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id == id)
    }
    
    /// Busca entidade mutável por ID
    pub fn get_entity_mut(&mut self, id: u32) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.id == id)
    }
    
    /// Busca joint por ID
    pub fn get_joint(&self, id: JointId) -> Option<&Joint> {
        self.joints.iter().find(|j| j.id() == id)
    }
    
    /// Busca joint mutável por ID
    pub fn get_joint_mut(&mut self, id: JointId) -> Option<&mut Joint> {
        self.joints.iter_mut().find(|j| j.id() == id)
    }
    
    /// Define uma variável global
    pub fn set_global_var(&mut self, key: String, value: f32) {
        self.global_vars.insert(key, value);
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

// ============================================================================
// JOINT RESOLUTION
// ============================================================================

/// Resolve todas as restrições de joints no estado atual.
/// Chamada a cada sub-step para garantir estabilidade.
fn resolve_joints(state: &mut GameState) {
    // Itera sobre joints e aplica correções
    for joint in state.joints.iter() {
        let (entity_a_id, entity_b_id) = joint.entities();
        
        // Encontra índices das entidades
        let idx_a = state.entities.iter().position(|e| e.id == entity_a_id);
        let idx_b = state.entities.iter().position(|e| e.id == entity_b_id);
        
        // Se alguma entidade não existir, pula este joint
        let (idx_a, idx_b) = match (idx_a, idx_b) {
            (Some(a), Some(b)) => (a, b),
            _ => continue,
        };
        
        // Garante que idx_a < idx_b para split_at_mut funcionar
        let (idx_a, idx_b, swapped) = if idx_a < idx_b {
            (idx_a, idx_b, false)
        } else {
            (idx_b, idx_a, true)
        };
        
        // Split para acesso mutável simultâneo
        let (left, right) = state.entities.split_at_mut(idx_b);
        let (e_a, e_b) = if swapped {
            (&mut right[0], &mut left[idx_a])
        } else {
            (&mut left[idx_a], &mut right[0])
        };
        
        match joint {
            Joint::Distance { length, stiffness, .. } => {
                resolve_distance_joint(e_a, e_b, *length, *stiffness);
            }
            Joint::Weld { local_offset, angle_offset, .. } => {
                resolve_weld_joint(e_a, e_b, *local_offset, *angle_offset);
            }
            Joint::Revolute { local_anchor_a, local_anchor_b, .. } => {
                resolve_revolute_joint(e_a, e_b, *local_anchor_a, *local_anchor_b);
            }
        }
    }
}

/// Resolve um DistanceJoint (mola/corda rígida).
fn resolve_distance_joint(e_a: &mut Entity, e_b: &mut Entity, target_length: f32, stiffness: f32) {
    let delta = e_b.pos - e_a.pos;
    let current_length = delta.length();
    
    // Evita divisão por zero
    if current_length < 0.0001 {
        return;
    }
    
    let error = current_length - target_length;
    let normal = delta / current_length;
    
    // Calcula correção ponderada pela massa inversa
    let inv_mass_a = if e_a.mass > 0.0 { 1.0 / e_a.mass } else { 0.0 };
    let inv_mass_b = if e_b.mass > 0.0 { 1.0 / e_b.mass } else { 0.0 };
    let total_inv_mass = inv_mass_a + inv_mass_b;
    
    if total_inv_mass < 0.0001 {
        return; // Ambas entidades são estáticas
    }
    
    let correction = normal * error * stiffness;
    
    // Aplica correção proporcional à massa inversa
    e_a.pos += correction * (inv_mass_a / total_inv_mass);
    e_b.pos -= correction * (inv_mass_b / total_inv_mass);
}

/// Resolve um WeldJoint (soldagem - mantém offset relativo fixo).
fn resolve_weld_joint(e_a: &mut Entity, e_b: &mut Entity, local_offset: Vec2, angle_offset: f32) {
    // Transforma o offset local de A para world space
    let cos_a = e_a.rotation.cos();
    let sin_a = e_a.rotation.sin();
    let world_offset = Vec2::new(
        local_offset.x * cos_a - local_offset.y * sin_a,
        local_offset.x * sin_a + local_offset.y * cos_a,
    );
    
    let target_pos = e_a.pos + world_offset;
    let target_rot = e_a.rotation + angle_offset;
    
    // Calcula correção de posição
    let pos_error = target_pos - e_b.pos;
    let rot_error = normalize_angle(target_rot - e_b.rotation);
    
    // Correção proporcional à massa inversa
    let inv_mass_a = if e_a.mass > 0.0 { 1.0 / e_a.mass } else { 0.0 };
    let inv_mass_b = if e_b.mass > 0.0 { 1.0 / e_b.mass } else { 0.0 };
    let total_inv_mass = inv_mass_a + inv_mass_b;
    
    if total_inv_mass > 0.0001 {
        // Move B para posição alvo (ponderado por massa)
        e_b.pos += pos_error * (inv_mass_b / total_inv_mass);
        e_a.pos -= pos_error * (inv_mass_a / total_inv_mass);
    }
    
    // Corrige rotação se não for fixa
    if !e_b.fixed_rotation {
        e_b.rotation += rot_error * 0.5; // Correção suave
    }
}

/// Resolve um RevoluteJoint (dobradiça - âncoras devem coincidir).
fn resolve_revolute_joint(
    e_a: &mut Entity, 
    e_b: &mut Entity, 
    local_anchor_a: Vec2, 
    local_anchor_b: Vec2
) {
    // Converte âncoras locais para world space
    let cos_a = e_a.rotation.cos();
    let sin_a = e_a.rotation.sin();
    let world_anchor_a = e_a.pos + Vec2::new(
        local_anchor_a.x * cos_a - local_anchor_a.y * sin_a,
        local_anchor_a.x * sin_a + local_anchor_a.y * cos_a,
    );
    
    let cos_b = e_b.rotation.cos();
    let sin_b = e_b.rotation.sin();
    let world_anchor_b = e_b.pos + Vec2::new(
        local_anchor_b.x * cos_b - local_anchor_b.y * sin_b,
        local_anchor_b.x * sin_b + local_anchor_b.y * cos_b,
    );
    
    // Erro entre âncoras
    let error = world_anchor_a - world_anchor_b;
    
    // Correção proporcional à massa inversa
    let inv_mass_a = if e_a.mass > 0.0 { 1.0 / e_a.mass } else { 0.0 };
    let inv_mass_b = if e_b.mass > 0.0 { 1.0 / e_b.mass } else { 0.0 };
    let total_inv_mass = inv_mass_a + inv_mass_b;
    
    if total_inv_mass > 0.0001 {
        // Move entidades para alinhar âncoras
        e_a.pos -= error * (inv_mass_a / total_inv_mass);
        e_b.pos += error * (inv_mass_b / total_inv_mass);
    }
}

/// Normaliza um ângulo para o range [-π, π].
#[inline]
fn normalize_angle(mut angle: f32) -> f32 {
    use std::f32::consts::PI;
    while angle > PI { angle -= 2.0 * PI; }
    while angle < -PI { angle += 2.0 * PI; }
    angle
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
    advance_frame_with_script(state, inputs, None, None);
}

/// Versão do advance_frame com script Rhai customizado
/// 
/// * `local_player_index` - Índice do jogador local (para câmera client-side). None para modo offline/testes.
pub fn advance_frame_with_script(
    state: &mut GameState,
    inputs: &FrameInput,
    script: Option<&str>,
    local_player_index: Option<usize>,
) {
    state.tick += 1;
    
    // Lê configurações do solver do state (carregadas do Stadium JSON)
    let collision_iterations = state.solver_settings.collision_iterations as usize;
    let max_substeps = state.solver_settings.max_substeps as usize;
    
    // 1. Aplica inputs às entidades controláveis
    for entity in state.entities.iter_mut() {
        if let Some(controller_id) = entity.controller_id {
            let input = inputs.get_input(controller_id);
            entity.apply_input(&input);
        }
    }
    
    // 2. Executa hooks de scripting (regras do jogo customizadas)
    // Executar antes da física reduz o input lag de comandos do script
    // (ex: apply_impulse/set_vel) para o mesmo frame.
    if let Some(script_to_run) = script {
        use crate::scripting::ScriptEngine;
        if let Ok(mut engine) = ScriptEngine::new() {
            if let Err(e) = engine.on_tick(state, inputs, script_to_run, local_player_index) {
                #[cfg(target_arch = "wasm32")]
                web_sys::console::error_1(&format!("Script error: {}", e).into());
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!("Script error: {}", e);
            }
        }
    }
    
    // 3. Calcula sub-steps necessários por entidade (evita sqrt usando length_squared)
    // Armazena em array fixo para evitar alocação
    let mut entity_substeps: [u8; 64] = [1; 64]; // Suporta até 64 entidades
    let mut global_max_substeps: usize = 1;
    
    for (i, entity) in state.entities.iter().enumerate() {
        if i >= 64 { break; }
        
        let vel_sq = entity.vel.length_squared();
        // Usa bounding_radius para cálculo seguro de sub-steps (funciona para qualquer Shape)
        let bounding_r = entity.bounding_radius();
        let safe_dist_sq = bounding_r * bounding_r * SAFE_MOVE_FACTOR_SQ;
        
        if vel_sq > safe_dist_sq {
            // Só calcula sqrt quando necessário
            let vel = vel_sq.sqrt();
            let safe_dist = bounding_r * SAFE_MOVE_FACTOR;
            let substeps = ((vel / safe_dist).ceil() as usize).min(max_substeps);
            entity_substeps[i] = substeps as u8;
            if substeps > global_max_substeps {
                global_max_substeps = substeps;
            }
        }
    }
    
    // 4. Integra física com sub-stepping adaptativo
    for substep in 0..global_max_substeps {
        // Integra posição de cada entidade (dividido pelos seus sub-steps individuais)
        for (i, entity) in state.entities.iter_mut().enumerate() {
            if i >= 64 { break; }
            let entity_subs = entity_substeps[i] as usize;
            
            // Só move esta entidade se ainda estiver dentro do seu range de sub-steps
            if substep < entity_subs {
                entity.pos += entity.vel / (entity_subs as f32);
            }
        }
        
        // Resolve colisões entidade-parede (todas as entidades a cada sub-step)
        for _ in 0..collision_iterations {
            for entity in state.entities.iter_mut() {
                let mut deepest_penetration = 0.0_f32;
                let mut deepest_normal = Vec2::ZERO;
                let mut deepest_bounciness = 0.5;
                
                // Extrai o raio para colisões com paredes (Shape::Circle) ou usa bounding para Box
                // NOTA: Colisão shape-segment para Box será implementada em v2
                // Por enquanto, usa bounding_radius como aproximação para boxes
                let collision_radius = match &entity.shape {
                    Shape::Circle { radius } => *radius,
                    Shape::Box { .. } => entity.bounding_radius(),
                };
                
                // Colisões com segmentos
                for segment in &state.field.segments {
                    if let Some((penetration, normal)) = CollisionSystem::circle_segment_filtered(
                        entity.pos, collision_radius, entity.c_group, entity.c_mask,
                        segment,
                    ) {
                        if penetration > deepest_penetration {
                            deepest_penetration = penetration;
                            deepest_normal = normal;
                            deepest_bounciness = segment.bounciness;
                        }
                    }
                }
                
                // Colisões com círculos estáticos
                for circle in &state.field.circles {
                    if let Some((penetration, normal)) = CollisionSystem::circle_collider_filtered(
                        entity.pos, collision_radius, entity.c_group, entity.c_mask,
                        circle,
                    ) {
                        if penetration > deepest_penetration {
                            deepest_penetration = penetration;
                            deepest_normal = normal;
                            deepest_bounciness = circle.bounciness;
                        }
                    }
                }
                
                if deepest_penetration > MIN_PENETRATION_THRESHOLD {
                    let avg_bounciness = (entity.restitution + deepest_bounciness) * 0.5;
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
        
        // Resolve colisões entidade-entidade a cada sub-step (evita tunneling entre entidades)
        let num_entities = state.entities.len();
        for i in 0..num_entities {
            for j in (i + 1)..num_entities {
                let (left, right) = state.entities.split_at_mut(j);
                let e1 = &mut left[i];
                let e2 = &mut right[0];
                
                // Usa shape_shape_filtered para colisão genérica (Circle-Circle, Circle-Box, Box-Box)
                if let Some((penetration, normal)) = CollisionSystem::shape_shape_filtered(
                    e1.pos, &e1.shape, e1.rotation, e1.c_group, e1.c_mask,
                    e2.pos, &e2.shape, e2.rotation, e2.c_group, e2.c_mask,
                ) {
                    let avg_restitution = (e1.restitution + e2.restitution) * 0.5;
                    CollisionSystem::resolve_collision(
                        &mut e1.pos, &mut e1.vel, e1.mass,
                        &mut e2.pos, &mut e2.vel, e2.mass,
                        penetration, normal, avg_restitution,
                    );
                }
            }
        }
        
        // Resolve joints (constraints) a cada sub-step
        resolve_joints(state);
    }
    
    // 5. Aplica damping (uma vez por frame, após toda integração)
    for entity in state.entities.iter_mut() {
        entity.vel *= entity.damping;
    }
    
    // 6. Atualiza câmera (tracking se configurado)
    let field_width = state.field.field_width;
    let field_height = state.field.field_height;
    let viewport_width = state.camera.viewport_width;
    let viewport_height = state.camera.viewport_height;
    state.camera.update_tracking(&state.entities, field_width, field_height, viewport_width, viewport_height);
    
    // 7. Processa command buffer (spawns/despawns pendentes)
    state.process_commands();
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
/// Agora usa AST pré-compilado para performance aceitável na extrapolação.
pub fn simulate_future_with_script(
    state: &GameState,
    inputs: &FrameInput,
    frames: u32,
    script: Option<&str>,
) -> GameState {
    let mut future_state = state.clone();
    
    for _ in 0..frames {
        advance_frame_with_script(&mut future_state, inputs, script, None);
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
        
        // Cria dois estados idênticos manualmente
        let mut state1 = GameState::new();
        let mut state2 = GameState::new();
        
        // Adiciona entidades genéricas para teste
        let mut e1 = Entity::new_dynamic(0, Vec2::new(100.0, 100.0), 10.0, 1.0, 1 << 0, 0xFFFFFFFF);
        e1.set_controller(0).set_physics(0.5, 0.96, 5.0, 0.1);
        state1.add_entity(e1.clone());
        state2.add_entity(e1);
        
        for _ in 0..100 {
            advance_frame(&mut state1, &inputs);
            advance_frame(&mut state2, &inputs);
        }
        
        // Devem ser idênticos
        assert_eq!(state1.checksum(), state2.checksum());
    }

    #[test]
    fn test_entity_collision() {
        let mut state = GameState::new();
        
        // Cria duas entidades genéricas sobrepostas
        let mut e1 = Entity::new_dynamic(0, Vec2::new(100.0, 100.0), 15.0, 1.0, 1 << 0, 0xFFFFFFFF);
        e1.vel = Vec2::new(1.0, 0.0);
        state.add_entity(e1);
        
        let mut e2 = Entity::new_dynamic(1, Vec2::new(110.0, 100.0), 15.0, 1.0, 1 << 1, 0xFFFFFFFF);
        e2.vel = Vec2::new(-1.0, 0.0);
        state.add_entity(e2);
        
        let inputs = FrameInput::new();
        advance_frame(&mut state, &inputs);
        
        // As entidades devem ter colidido e se afastado
        // Usa bounding_radius() para verificação genérica
        let dist = (state.entities[1].pos - state.entities[0].pos).length();
        let min_dist = state.entities[0].bounding_radius() + state.entities[1].bounding_radius();
        assert!(dist >= min_dist - 0.1);
    }
    
    #[test]
    fn test_command_buffer_spawn() {
        let mut state = GameState::new();
        
        // Enfileira spawn
        let entity = Entity::new_dynamic(0, Vec2::new(100.0, 100.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        let id = state.queue_spawn(entity);
        
        // Entidade ainda não existe nas entities
        assert_eq!(state.entities.len(), 0);
        assert_eq!(state.pending_spawns.len(), 1);
        
        // Processa comandos
        state.process_commands();
        
        // Agora existe
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities[0].id, id);
        assert_eq!(state.pending_spawns.len(), 0);
    }
    
    #[test]
    fn test_command_buffer_despawn() {
        let mut state = GameState::new();
        
        // Adiciona entidade diretamente
        let mut entity = Entity::new_dynamic(0, Vec2::new(100.0, 100.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        entity.id = 42;
        state.add_entity(entity);
        
        assert_eq!(state.entities.len(), 1);
        
        // Enfileira despawn
        state.queue_despawn(42);
        
        // Ainda existe
        assert_eq!(state.entities.len(), 1);
        
        // Processa comandos
        state.process_commands();
        
        // Agora removida
        assert_eq!(state.entities.len(), 0);
    }
    
    #[test]
    fn test_entity_id_generation() {
        let mut state = GameState::new();
        
        let id1 = state.generate_entity_id();
        let id2 = state.generate_entity_id();
        let id3 = state.generate_entity_id();
        
        // IDs devem ser únicos e sequenciais
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(id3, 3);
    }
    
    #[test]
    fn test_distance_joint() {
        let mut state = GameState::new();
        
        // Cria duas entidades
        let mut e1 = Entity::new_dynamic(1, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        let mut e2 = Entity::new_dynamic(2, Vec2::new(100.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        
        state.add_entity(e1);
        state.add_entity(e2);
        
        // Cria joint de distância (alvo: 50 unidades)
        let joint = Joint::distance(1, 1, 2, 50.0);
        state.joints.push(joint);
        
        let inputs = FrameInput::new();
        
        // Roda alguns frames para o joint resolver
        for _ in 0..100 {
            advance_frame(&mut state, &inputs);
        }
        
        // As entidades devem estar a ~50 unidades de distância
        let dist = (state.entities[1].pos - state.entities[0].pos).length();
        assert!((dist - 50.0).abs() < 5.0, "Distance was {} expected ~50", dist);
    }
    
    #[test]
    fn test_joint_despawn_with_entity() {
        let mut state = GameState::new();
        
        // Cria duas entidades
        let mut e1 = Entity::new_dynamic(0, Vec2::new(0.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        let mut e2 = Entity::new_dynamic(0, Vec2::new(50.0, 0.0), 10.0, 1.0, 1, 0xFFFFFFFF);
        e1.id = 1;
        e2.id = 2;
        state.add_entity(e1);
        state.add_entity(e2);
        
        // Cria joint entre elas
        let joint = Joint::distance(1, 1, 2, 50.0);
        state.joints.push(joint);
        
        assert_eq!(state.joints.len(), 1);
        
        // Remove entidade 1
        state.queue_despawn(1);
        state.process_commands();
        
        // Joint também deve ter sido removido
        assert_eq!(state.joints.len(), 0);
        assert_eq!(state.entities.len(), 1);
    }
}
