//! Exports WASM para JavaScript.
//! 
//! Este módulo expõe a API para o frontend JavaScript renderizar o jogo
//! e gerenciar as conexões de rede.

use crate::game_state::{advance_frame_with_script, simulate_future_with_script, FrameInput, GameState};
use crate::network::{ConnectionState, NetworkManager};
use crate::physics::{FieldWalls, GameInput};
use crate::stadium::{BakedStadium, RenderShape, Stadium};

use wasm_bindgen::prelude::*;
use std::cell::RefCell;

// Thread-local para armazenar o estado global do jogo
thread_local! {
    static GAME: RefCell<Option<RustballGame>> = RefCell::new(None);
}

/// Jogo principal exposto para JavaScript
#[wasm_bindgen]
pub struct RustballGame {
    /// Estado do jogo (autoritativo)
    game_state: GameState,
    
    /// Paredes do campo (colisores físicos)
    walls: FieldWalls,
    
    /// Estádio carregado (para dados visuais)
    stadium: Option<BakedStadium>,
    
    /// Script de lógica do jogo (Rhai)
    game_script: Option<String>,
    
    /// Gerenciador de rede
    network: NetworkManager,
    
    /// Input local atual
    local_input: u8,
    
    /// Configuração de extrapolação visual (ms no futuro)
    extrapolation_ms: f32,
    
    /// Tempo acumulado para física (para timestep fixo)
    accumulated_time: f32,
    
    /// Modo offline (single player ou debug)
    offline_mode: bool,
    
    /// Estado anterior da conexão (para detectar transições)
    previous_connection_state: ConnectionState,
    
    /// Input delay: frames de atraso artificial no input local (handicap)
    input_delay_frames: u8,
    
    /// Buffer circular de inputs para implementar input delay
    input_buffer: Vec<u8>,
    
    /// Índice do próximo input no buffer circular
    input_buffer_index: usize,
    
    /// Contador de frames onde estamos esperando o peer (PredictionThreshold)
    waiting_for_peer_count: u32,
    
    /// Contador de frames com rollback recente
    recent_rollback_count: u32,
    
    /// Ajuste de timing acumulado (positivo = desacelerar, negativo = acelerar)
    timing_adjustment_ms: f32,
}

#[wasm_bindgen]
impl RustballGame {
    /// Cria uma nova instância do jogo
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        // Configura panic hook para melhor debugging
        #[cfg(feature = "console_error_panic_hook")]
        console_error_panic_hook::set_once();
        
        let walls = FieldWalls::new();
        
        Self {
            game_state: GameState::new(),
            walls,
            // player_config,
            // ball_config,
            stadium: None,
            game_script: None,
            network: NetworkManager::new(),
            local_input: 0,
            extrapolation_ms: 50.0,
            accumulated_time: 0.0,
            offline_mode: true,
            previous_connection_state: ConnectionState::Disconnected,
            input_delay_frames: 0,
            input_buffer: vec![0; 20],
            input_buffer_index: 0,
            waiting_for_peer_count: 0,
            recent_rollback_count: 0,
            timing_adjustment_ms: 0.0,
        }
    }
    
    /// Carrega um estádio a partir de JSON
    /// 
    /// Esta função faz o "baking" das formas complexas em primitivas de física
    /// (segmentos e círculos) no momento do carregamento.
    #[wasm_bindgen]
    pub fn load_stadium(&mut self, json_str: &str) -> Result<(), JsValue> {
        let stadium = Stadium::from_json(json_str)
            .map_err(|e| JsValue::from_str(&e))?;
        
        let baked = stadium.bake();
        
        // Atualiza paredes físicas
        self.walls = baked.physics_colliders.clone();
        
        // Recria estado do jogo com as paredes do stadium
        self.game_state = GameState::new();
        self.game_state.field = baked.physics_colliders.clone();
        
        // Aplica configuração do solver de física do Stadium
        self.game_state.solver_settings.collision_iterations = baked.physics_solver.collision_iterations;
        self.game_state.solver_settings.max_substeps = baked.physics_solver.max_substeps;
        
        // IMPORTANTE: Atualiza também o NetworkManager para que o modo online
        // use as mesmas paredes do stadium carregado
        self.network.update_game_config(baked.physics_colliders.clone());
        
        self.stadium = Some(baked);
        
        Ok(())
    }
    
    /// Carrega um script de lógica do jogo (Rhai)
    /// 
    /// O script será executado a cada frame dentro do `advance_frame`.
    /// Permite implementar regras customizadas para qualquer tipo de jogo.
    #[wasm_bindgen]
    pub fn load_game_script(&mut self, script: &str) -> Result<(), JsValue> {
        // Valida o script tentando criar um engine e executar uma vez
        let mut engine = crate::scripting::ScriptEngine::new()
            .map_err(|e| JsValue::from_str(&format!("Failed to create script engine: {}", e)))?;
        
        // Teste de sintaxe/compilação (executa com estado atual)
        let inputs = FrameInput::new();
        let local_player = self.network.local_player_handle().map(|h| h as usize);
        engine.on_tick(&mut self.game_state, &inputs, script, local_player)
            .map_err(|e| JsValue::from_str(&format!("Script error: {}", e)))?;
        
        self.game_script = Some(script.to_string());
        
        // Também passa para o NetworkManager para modo online
        self.network.set_game_script(script.to_string());
        
        web_sys::console::log_1(&format!("✅ Game script loaded ({} bytes)", script.len()).into());
        
        Ok(())
    }
    
    /// Configura o spawn de peer para late join (multiplayer)
    /// O mapa deve definir onde e como spawnar novos jogadores
    #[wasm_bindgen]
    pub fn set_peer_spawn_config(&mut self, entity_id: u32, x: f32, y: f32,
                                  radius: f32, mass: f32, color: u32, controller_id: u32,
                                  c_group: u32, c_mask: u32, acceleration: f32,
                                  max_speed: f32, damping: f32) {
        self.network.set_peer_spawn_config(
            entity_id, x, y, radius, mass, color, controller_id as usize, c_group, c_mask,
            acceleration, max_speed, damping
        );
    }
    
    /// Retorna o script de jogo atual (se houver)
    #[wasm_bindgen]
    pub fn get_game_script(&self) -> Option<String> {
        self.game_script.clone()
    }
    
    /// Retorna uma variável global do jogo (ex: placar, tempo, etc.)
    /// Usado para UI renderizar informações gerenciadas pelo script
    #[wasm_bindgen]
    pub fn get_global_var(&self, key: &str) -> f32 {
        if self.offline_mode {
            self.game_state.global_vars.get(key).copied().unwrap_or(0.0)
        } else {
            self.network.game_state().global_vars.get(key).copied().unwrap_or(0.0)
        }
    }
    
    /// Cria e adiciona uma entidade ao jogo
    /// 
    /// # Parâmetros
    /// * `id` - ID único da entidade
    /// * `x, y` - Posição inicial
    /// * `radius` - Raio do círculo de colisão
    /// * `mass` - Massa
    /// * `color` - Cor em hex RGBA (ex: 0xFF0000FF para vermelho)
    /// * `controller_id` - ID do controlador (0-5) ou -1 para não controlável
    #[wasm_bindgen]
    pub fn add_entity(
        &mut self,
        id: u32,
        x: f32,
        y: f32,
        radius: f32,
        mass: f32,
        color: u32,
        controller_id: i32,
        c_group: u32,
        c_mask: u32,
    ) {
        use crate::entity::Entity;
        use crate::math::Vec2;
        
        let mut entity = Entity::new_dynamic(
            id,
            Vec2::new(x, y),
            radius,
            mass,
            c_group,
            c_mask,
        );
        
        entity.set_color(color);
        
        if controller_id >= 0 {
            entity.set_controller(controller_id as usize);
            entity.set_physics(0.5, 0.96, 5.0, 0.1); // Valores padrão para entidades controláveis
        } else {
            entity.set_physics(0.7, 0.99, 15.0, 0.0); // Valores padrão para entidades não controláveis
        }
        
        self.game_state.add_entity(entity);
    }
    
    /// Define uma variável global do jogo
    #[wasm_bindgen]
    pub fn set_global_var(&mut self, key: &str, value: f32) {
        self.game_state.set_global_var(key.to_string(), value);
    }
    
    /// Define propriedades físicas de uma entidade específica
    #[wasm_bindgen]
    pub fn set_entity_physics(&mut self, id: u32, restitution: f32, damping: f32, max_speed: f32, acceleration: f32) {
        if let Some(entity) = self.game_state.entities.iter_mut().find(|e| e.id == id) {
            entity.set_physics(restitution, damping, max_speed, acceleration);
        }
    }
    
    /// Define a cor da borda de uma entidade específica
    #[wasm_bindgen]
    pub fn set_entity_border_color(&mut self, id: u32, border_color: u32) {
        if let Some(entity) = self.game_state.entities.iter_mut().find(|e| e.id == id) {
            entity.border_color = Some(border_color);
        }
    }
    
    /// Retorna o número de entidades no jogo
    #[wasm_bindgen]
    pub fn entity_count(&self) -> usize {
        if self.offline_mode {
            self.game_state.entities.len()
        } else {
            self.network.game_state().entities.len()
        }
    }
    
    /// Retorna as formas visuais do estádio como JSON
    /// (para o JavaScript renderizar usando a API nativa do Canvas)
    #[wasm_bindgen]
    pub fn get_stadium_visuals(&self) -> JsValue {
        if let Some(stadium) = &self.stadium {
            serde_wasm_bindgen::to_value(&StadiumVisuals {
                name: stadium.name.clone(),
                width: stadium.width,
                height: stadium.height,
                goal_width: stadium.goal_width,
                goal_height: stadium.goal_height,
                bg_color: stadium.bg_color.clone(),
                ball_color: "#ffffff".to_string(),
                shapes: stadium.render_shapes.clone(),
            }).unwrap_or(JsValue::NULL)
        } else {
            // Retorna valores padrão
            serde_wasm_bindgen::to_value(&StadiumVisuals {
                name: "Default".to_string(),
                width: 840.0,
                height: 400.0,
                goal_width: 10.0,
                goal_height: 140.0,
                bg_color: "#2d5a27".to_string(),
                ball_color: "#ffffff".to_string(),
                shapes: Vec::new(),
            }).unwrap_or(JsValue::NULL)
        }
    }

    /// Define o modo offline (para teste local sem rede)
    #[wasm_bindgen]
    pub fn set_offline_mode(&mut self, offline: bool) {
        self.offline_mode = offline;
    }

    /// Cria uma nova sala (somos o host/player 0)
    #[wasm_bindgen]
    pub async fn create_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {
        // IMPORTANTE: Sincroniza o estado do jogo offline com o NetworkManager
        // antes de conectar, para garantir que as entidades existam
        self.network.sync_game_state(&self.game_state);
        
        self.offline_mode = false;
        self.network
            .create_room(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
    }
    
    /// Entra em uma sala existente (somos o peer/player 1)
    #[wasm_bindgen]
    pub async fn join_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {
        self.offline_mode = false;
        self.network
            .join_room(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Conecta ao servidor de sinalização (legado - usa create_room)
    /// @deprecated Use create_room ou join_room
    #[wasm_bindgen]
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {
        // Por compatibilidade, assume que quem chama connect é o criador
        self.create_room(signaling_url, room_id).await
    }

    /// Desconecta da sessão
    #[wasm_bindgen]
    pub fn disconnect(&mut self) {
        self.network.disconnect();
        self.offline_mode = true;
    }

    /// Retorna o estado da conexão como string
    #[wasm_bindgen]
    pub fn connection_state(&self) -> String {
        format!("{:?}", self.network.connection_state())
    }
    
    /// Retorna o número de jogadores no lobby
    #[wasm_bindgen]
    pub fn lobby_player_count(&self) -> usize {
        self.network.lobby_player_count()
    }
    
    /// Retorna informações dos jogadores no lobby como JSON
    /// Formato: [{ index: number, name: string, team: number, is_host: bool, is_local: bool }, ...]
    #[wasm_bindgen]
    pub fn get_lobby_players_json(&self) -> String {
        let players = self.network.get_lobby_players();
        let local_handle = self.network.local_player_handle().unwrap_or(0);
        
        let json: Vec<serde_json::Value> = players.iter().map(|p| {
            serde_json::json!({
                "index": p.player_index,
                "name": p.username,
                "team": p.team,
                "is_host": p.player_index == 0,
                "is_local": p.player_index == local_handle
            })
        }).collect();
        serde_json::to_string(&json).unwrap_or_else(|_| "[]".to_string())
    }
    
    /// Host: inicia o jogo com todos os jogadores no lobby
    #[wasm_bindgen]
    pub fn start_game(&mut self) -> Result<(), JsValue> {
        self.network.start_game()
            .map_err(|e| JsValue::from_str(&e))
    }
    
    /// Retorna se somos o host da sala
    #[wasm_bindgen]
    pub fn is_host(&self) -> bool {
        self.network.is_host()
    }

    /// Define o input local (bitmask de teclas)
    #[wasm_bindgen]
    pub fn set_input(&mut self, input: u8) {
        self.local_input = input;
    }

    /// Define a extrapolação visual em ms
    #[wasm_bindgen]
    pub fn set_extrapolation(&mut self, ms: f32) {
        self.extrapolation_ms = ms.max(0.0).min(500.0);
    }

    /// Define o handicap (frames de atraso no envio do input para a rede)
    /// 
    /// Este delay AFETA A REDE - o input é enviado atrasado para os outros peers.
    /// O propósito é permitir que um jogador com ping muito baixo (ex: host)
    /// adicione delay artificial para suavizar a experiência dos outros jogadores,
    /// reduzindo rollbacks e correções no lado deles.
    #[wasm_bindgen]
    pub fn set_input_delay(&mut self, frames: u8) {
        self.input_delay_frames = frames.min(20);
        // Configura também no GGRS para que seja aplicado na sessão online
        self.network.set_ggrs_input_delay(frames as usize);
    }
    
    /// Define o username do jogador local
    #[wasm_bindgen]
    pub fn set_username(&mut self, username: String) {
        let username = username.trim();
        let username = if username.is_empty() {
            "Player".to_string()
        } else {
            username.chars().take(20).collect()
        };
        
        // Atualiza no network manager para multiplayer
        self.network.set_local_username(username);
    }
    
    /// Define o zoom da câmera manualmente (para controles do usuário como teclas 1-7)
    /// NOTA: O zoom é local por cliente, não precisa ser sincronizado em multiplayer
    #[wasm_bindgen]
    pub fn set_camera_zoom(&mut self, zoom: f32) {
        let clamped_zoom = zoom.max(0.1).min(10.0);
        
        if self.offline_mode {
            self.game_state.camera.zoom = clamped_zoom;
        } else {
            // No modo online, modifica diretamente o estado de renderização
            // A câmera é local por cliente, não precisa sincronização
            // Mas o script pode sobrescrever no próximo frame
            self.game_state.camera.zoom = clamped_zoom;
        }
    }
    
    /// Define o tamanho da viewport para cálculo de limites da câmera
    /// Deve ser chamado quando o canvas redimensionar
    #[wasm_bindgen]
    pub fn set_camera_viewport(&mut self, width: f32, height: f32) {
        self.game_state.camera.viewport_width = width;
        self.game_state.camera.viewport_height = height;
    }

    /// Atualiza o jogo (chamado a cada frame do requestAnimationFrame)
    /// 
    /// Usa timestep fixo de 60Hz independente da taxa de refresh do monitor.
    /// Isso garante que tanto o modo offline quanto o GGRS online avancem
    /// na mesma frequência determinística.
    /// 
    /// # Arguments
    /// * `delta_ms` - Tempo desde o último frame em milissegundos
    #[wasm_bindgen]
    pub fn update(&mut self, delta_ms: f32) {
        const FIXED_DT_MS: f32 = 1000.0 / 60.0; // 16.666ms = 60Hz
        
        self.accumulated_time += delta_ms;
        
        // Avança a simulação em passos fixos de 60Hz
        while self.accumulated_time >= FIXED_DT_MS {
            if self.offline_mode {
                self.tick_offline();
            } else {
                self.tick_online();
            }
            self.accumulated_time -= FIXED_DT_MS;
        }
    }

    /// Tick offline: avança um frame da simulação local
    fn tick_offline(&mut self) {
        // Adiciona input atual no buffer circular
        self.input_buffer[self.input_buffer_index] = self.local_input;
        
        // Calcula índice do input atrasado
        let delay = self.input_delay_frames as usize;
        let buffer_size = self.input_buffer.len();
        let delayed_index = if delay >= buffer_size {
            self.input_buffer_index
        } else {
            (self.input_buffer_index + buffer_size - delay) % buffer_size
        };
        
        // Usa o input atrasado
        let delayed_input = self.input_buffer[delayed_index];
        
        // Avança o índice do buffer circular
        self.input_buffer_index = (self.input_buffer_index + 1) % buffer_size;
        
        let mut frame_input = FrameInput::new();
        frame_input.set_input(0, GameInput::new(delayed_input));
        advance_frame_with_script(
            &mut self.game_state,
            &frame_input,
            self.game_script.as_deref(),
            None, // Offline mode - no network local player
        );
    }

    /// Tick online: avança um frame via GGRS (rollback netcode)
    fn tick_online(&mut self) {
        let state = self.network.connection_state();
        
        if state == ConnectionState::Connected {
            // MODO CONECTADO: usa GGRS para sincronização
            let _ = self.network.advance_game(self.local_input);
        }
        // No lobby (InLobby) ou sincronizando: não avança física
        // A partida só começa quando o host chama start_game()
    }

    /// Atualiza o estado da rede (polling de socket WebRTC)
    /// 
    /// IMPORTANTE: Esta função DEVE ser chamada a cada frame de renderização,
    /// independentemente do timestep de física. O WebRTC precisa processar
    /// mensagens de sinalização (ofertas ICE, candidatos, etc.) continuamente
    /// para estabelecer e manter conexões P2P.
    /// 
    /// Retorna `true` se precisa resetar o accumulator do JS (transição crítica de estado)
    #[wasm_bindgen]
    pub fn poll_network(&mut self) -> bool {
        if !self.offline_mode {
            let state = self.network.update();
            let prev_state = self.previous_connection_state;
            
            // Detecta transições que requerem reset do accumulator para sincronização
            let should_reset = 
                // Quando GGRS fica pronto para rodar
                state == ConnectionState::Connected && 
                 prev_state != ConnectionState::Connected;
            
            if should_reset {
                let old_acc = self.accumulated_time;
                self.accumulated_time = 0.0;
                self.waiting_for_peer_count = 0;
                self.recent_rollback_count = 0;
                self.timing_adjustment_ms = 0.0;
                
                web_sys::console::log_1(&format!(
                    "[TIMING] ACCUMULATOR_RESET old={:.2}ms {:?}->{:?}", 
                    old_acc, prev_state, state
                ).into());
                self.previous_connection_state = state;
                return true;
            }
            
            self.previous_connection_state = state;
        }
        false
    }

    /// Retorna o estado atual para renderização (com extrapolação futura)
    /// 
    /// Retorna um objeto JS com todas as informações para desenhar
    /// 
    /// O RenderState contém:
    /// - Entidades extrapoladas (para renderização suave)
    /// - Comandos de câmera do script (target_id, smoothing, zoom)
    /// 
    /// A câmera em si é controlada pelo JavaScript para:
    /// - Não ser afetada por rollbacks
    /// - Ter smoothing suave no render loop
    #[wasm_bindgen]
    pub fn get_render_state(&self) -> RenderState {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };
        
        // Calcula estado extrapolado para renderização suave de entidades
        let base_frames_ahead = (self.extrapolation_ms / 16.666).ceil() as u32;
        let frames_ahead = base_frames_ahead;
        
        let display_state = if frames_ahead > 0 {
            if self.offline_mode {
                let mut future_input = FrameInput::new();
                future_input.set_input(0, GameInput::new(self.local_input));
                simulate_future_with_script(state, &future_input, frames_ahead, self.game_script.as_deref())
            } else {
                let mut future_input = self.network.last_inputs();
                let local_handle = self.network.local_player_handle().unwrap_or(0);
                future_input.set_input(local_handle, GameInput::new(self.local_input));
                simulate_future_with_script(state, &future_input, frames_ahead, self.game_script.as_deref())
            }
        } else {
            state.clone()
        };
        
        // Cria RenderState com entidades extrapoladas
        // mas comandos de câmera do estado REAL (não extrapolado)
        RenderState::from_game_state_with_camera(&display_state, &state.camera, self.game_state.camera.zoom)
    }
    
    /// Retorna posição REAL (não extrapolada) de uma entidade pelo ID
    /// Útil para a câmera seguir a posição física real sem jitter
    #[wasm_bindgen]
    pub fn get_entity_real_position(&self, entity_id: u32) -> Option<Vec<f32>> {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };
        
        state.entities.iter()
            .find(|e| e.id == entity_id)
            .map(|e| vec![e.pos.x, e.pos.y])
    }
    
    /// Retorna o ID da entidade controlada pelo jogador LOCAL
    /// Cada cliente tem seu próprio local_player, então isso retorna valores diferentes
    /// para cada cliente conectado.
    #[wasm_bindgen]
    pub fn get_local_player_entity_id(&self) -> i32 {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };
        
        let local_index = if self.offline_mode {
            Some(0) // Offline sempre é player 0
        } else {
            self.network.local_player_handle().map(|h| h as usize)
        };
        
        if let Some(index) = local_index {
            state.entities.iter()
                .find(|e| e.controller_id == Some(index))
                .map(|e| e.id as i32)
                .unwrap_or(-1)
        } else {
            -1
        }
    }

    /// Retorna o tick atual
    #[wasm_bindgen]
    pub fn current_tick(&self) -> u32 {
        if self.offline_mode {
            self.game_state.tick
        } else {
            self.network.game_state().tick
        }
    }

    /// Constantes do campo para o renderer (dinâmicas via stadium)
    #[wasm_bindgen]
    pub fn field_width(&self) -> f32 {
        self.walls.field_width
    }

    #[wasm_bindgen]
    pub fn field_height(&self) -> f32 {
        self.walls.field_height
    }

    /// Retorna o índice do jogador local
    /// No modo offline, sempre retorna 0
    /// No modo online, retorna o handle do jogador local (0 para host, 1 para peer)
    #[wasm_bindgen]
    pub fn local_player_index(&self) -> usize {
        if self.offline_mode {
            0
        } else {
            self.network.local_player_handle().unwrap_or(0)
        }
    }
    
    /// Retorna o ping (latência) em milissegundos
    /// Retorna -1 se não estiver conectado ou em modo offline
    #[wasm_bindgen]
    pub fn get_ping(&self) -> i32 {
        // web_sys::console::log_1(&format!("get_ping: offline_mode = {}", self.offline_mode).into());
        
        if self.offline_mode {
            return -1;
        }
        
        match self.network.get_ping() {
            Some(ping) => {
                let ping_i32 = ping as i32;
                // web_sys::console::log_1(&format!("get_ping: retornando {}ms", ping_i32).into());
                ping_i32
            },
            None => {
                // web_sys::console::log_1(&"get_ping: network.get_ping() retornou None".into());
                -1
            }
        }
    }
    
    /// Retorna contagem de rollbacks desde a conexão
    #[wasm_bindgen]
    pub fn get_rollback_count(&self) -> u32 {
        if self.offline_mode {
            return 0;
        }
        self.network.get_net_stats().rollback_count
    }
    
    /// Retorna o máximo de frames de rollback observado
    #[wasm_bindgen]
    pub fn get_max_rollback_frames(&self) -> u8 {
        if self.offline_mode {
            return 0;
        }
        self.network.get_net_stats().max_rollback_frames
    }

    /// Reseta o jogo
    #[wasm_bindgen]
    pub fn reset(&mut self) {
        if self.offline_mode {
            self.game_state = GameState::new();
        }
    }
}

impl Default for RustballGame {
    fn default() -> Self {
        Self::new()
    }
}

/// Dados visuais do estádio para o JavaScript
#[derive(serde::Serialize)]
struct StadiumVisuals {
    name: String,
    width: f32,
    height: f32,
    goal_width: f32,
    goal_height: f32,
    bg_color: String,
    ball_color: String,
    shapes: Vec<RenderShape>,
}

/// Converte RGBA normalizado para hex string
#[allow(dead_code)]
fn rgba_to_hex(rgba: &[f32; 4]) -> String {
    let r = (rgba[0] * 255.0) as u8;
    let g = (rgba[1] * 255.0) as u8;
    let b = (rgba[2] * 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

/// Estado para renderização (exportado para JS)
/// Usa Struct of Arrays (SOA) para performance
#[wasm_bindgen]
pub struct RenderState {
    /// IDs das entidades
    ids: Vec<u32>,
    
    /// Posições (flat array: [x0, y0, x1, y1, ...])
    positions: Vec<f32>,
    
    /// Raios (para círculos, bounding_radius para boxes)
    radii: Vec<f32>,
    
    /// Larguras das entidades (diameter para círculos, width para boxes)
    widths: Vec<f32>,
    
    /// Alturas das entidades (diameter para círculos, height para boxes)
    heights: Vec<f32>,
    
    /// Rotações em radianos
    rotations: Vec<f32>,
    
    /// Tipo de forma: 0 = Circle, 1 = Box
    shape_types: Vec<u8>,
    
    /// Cores (formato u32 ARGB: 0xAARRGGBB)
    colors: Vec<u32>,
    
    /// Cores da borda (formato u32 ARGB: 0xAARRGGBB, 0 = sem cor de borda customizada)
    border_colors: Vec<u32>,
    
    /// Controller IDs (-1 se não controlável)
    controller_ids: Vec<i32>,
    
    /// Tick atual
    tick: u32,
    
    /// Comandos de câmera do script (para o JS implementar)
    camera_target_id: i32,      // ID da entidade para seguir (-1 = modo estático)
    camera_smoothing: f32,      // Velocidade de interpolação (0.0-1.0)
    camera_zoom: f32,           // Nível de zoom
}

impl RenderState {
    /// Cria um RenderState a partir do GameState com câmera customizada
    pub fn from_game_state_with_camera(state: &GameState, camera: &crate::game_state::Camera, local_zoom: f32) -> Self {
        use crate::entity::Shape;
        
        let count = state.entities.len();
        let mut ids = Vec::with_capacity(count);
        let mut positions = Vec::with_capacity(count * 2);
        let mut radii = Vec::with_capacity(count);
        let mut widths = Vec::with_capacity(count);
        let mut heights = Vec::with_capacity(count);
        let mut rotations = Vec::with_capacity(count);
        let mut shape_types = Vec::with_capacity(count);
        let mut colors = Vec::with_capacity(count);
        let mut border_colors = Vec::with_capacity(count);
        let mut controller_ids = Vec::with_capacity(count);
        
        for entity in &state.entities {
            ids.push(entity.id);
            positions.push(entity.pos.x);
            positions.push(entity.pos.y);
            rotations.push(entity.rotation);
            
            match &entity.shape {
                Shape::Circle { radius } => {
                    radii.push(*radius);
                    widths.push(radius * 2.0);
                    heights.push(radius * 2.0);
                    shape_types.push(0);
                }
                Shape::Box { width, height } => {
                    radii.push(entity.bounding_radius());
                    widths.push(*width);
                    heights.push(*height);
                    shape_types.push(1);
                }
            }
            
            colors.push(entity.color);
            border_colors.push(entity.border_color.unwrap_or(0));
            controller_ids.push(entity.controller_id.map(|c| c as i32).unwrap_or(-1));
        }
        
        Self {
            ids,
            positions,
            radii,
            widths,
            heights,
            rotations,
            shape_types,
            colors,
            border_colors,
            controller_ids,
            tick: state.tick,
            camera_target_id: camera.target_id,
            camera_smoothing: camera.smoothing,
            camera_zoom: local_zoom,
        }
    }
    
    /// Cria um RenderState a partir do GameState (usa câmera do próprio state)
    pub fn from_game_state(state: &GameState) -> Self {
        Self::from_game_state_with_camera(state, &state.camera, state.camera.zoom)
    }
}

#[wasm_bindgen]
impl RenderState {
    /// Número de entidades
    #[wasm_bindgen]
    pub fn entity_count(&self) -> usize {
        self.ids.len()
    }

    /// ID da entidade i
    #[wasm_bindgen]
    pub fn entity_id(&self, i: usize) -> u32 {
        self.ids.get(i).copied().unwrap_or(0)
    }

    /// Posição X da entidade i
    #[wasm_bindgen]
    pub fn entity_x(&self, i: usize) -> f32 {
        self.positions.get(i * 2).copied().unwrap_or(0.0)
    }

    /// Posição Y da entidade i
    #[wasm_bindgen]
    pub fn entity_y(&self, i: usize) -> f32 {
        self.positions.get(i * 2 + 1).copied().unwrap_or(0.0)
    }

    /// Raio da entidade i (para círculos, ou bounding_radius para boxes)
    #[wasm_bindgen]
    pub fn entity_radius(&self, i: usize) -> f32 {
        self.radii.get(i).copied().unwrap_or(15.0)
    }
    
    /// Largura da entidade i (diameter para círculos)
    #[wasm_bindgen]
    pub fn entity_width(&self, i: usize) -> f32 {
        self.widths.get(i).copied().unwrap_or(30.0)
    }
    
    /// Altura da entidade i (diameter para círculos)
    #[wasm_bindgen]
    pub fn entity_height(&self, i: usize) -> f32 {
        self.heights.get(i).copied().unwrap_or(30.0)
    }
    
    /// Rotação da entidade i em radianos
    #[wasm_bindgen]
    pub fn entity_rotation(&self, i: usize) -> f32 {
        self.rotations.get(i).copied().unwrap_or(0.0)
    }
    
    /// Tipo de forma da entidade i (0 = Circle, 1 = Box)
    #[wasm_bindgen]
    pub fn entity_shape_type(&self, i: usize) -> u8 {
        self.shape_types.get(i).copied().unwrap_or(0)
    }

    /// Cor da entidade i (formato u32 ARGB)
    #[wasm_bindgen]
    pub fn entity_color(&self, i: usize) -> u32 {
        self.colors.get(i).copied().unwrap_or(0xFFFFFFFF)
    }
    
    /// Cor da borda da entidade i (formato u32 ARGB, 0 = sem borda customizada)
    #[wasm_bindgen]
    pub fn entity_border_color(&self, i: usize) -> u32 {
        self.border_colors.get(i).copied().unwrap_or(0)
    }
    
    /// Controller ID da entidade i (-1 se não controlável)
    #[wasm_bindgen]
    pub fn entity_controller_id(&self, i: usize) -> i32 {
        self.controller_ids.get(i).copied().unwrap_or(-1)
    }

    /// Tick atual
    #[wasm_bindgen]
    pub fn tick(&self) -> u32 {
        self.tick
    }

    // Getters para acesso direto aos arrays (mais eficiente para JS)
    
    /// Array de IDs (somente leitura)
    #[wasm_bindgen(getter)]
    pub fn ids(&self) -> Vec<u32> {
        self.ids.clone()
    }

    /// Array de posições [x, y, x, y, ...]
    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.positions.clone()
    }

    /// Array de raios
    #[wasm_bindgen(getter)]
    pub fn radii(&self) -> Vec<f32> {
        self.radii.clone()
    }
    
    /// Array de larguras
    #[wasm_bindgen(getter)]
    pub fn widths(&self) -> Vec<f32> {
        self.widths.clone()
    }
    
    /// Array de alturas
    #[wasm_bindgen(getter)]
    pub fn heights(&self) -> Vec<f32> {
        self.heights.clone()
    }
    
    /// Array de rotações em radianos
    #[wasm_bindgen(getter)]
    pub fn rotations(&self) -> Vec<f32> {
        self.rotations.clone()
    }
    
    /// Array de tipos de forma (0 = Circle, 1 = Box)
    #[wasm_bindgen(getter)]
    pub fn shape_types(&self) -> Vec<u8> {
        self.shape_types.clone()
    }

    /// Array de cores
    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Vec<u32> {
        self.colors.clone()
    }
    
    /// Array de cores de borda
    #[wasm_bindgen(getter)]
    pub fn border_colors(&self) -> Vec<u32> {
        self.border_colors.clone()
    }
    
    /// Array de controller IDs
    #[wasm_bindgen(getter)]
    pub fn controller_ids(&self) -> Vec<i32> {
        self.controller_ids.clone()
    }
    
    /// ID da entidade que a câmera deve seguir (-1 = modo estático)
    #[wasm_bindgen]
    pub fn camera_target_id(&self) -> i32 {
        self.camera_target_id
    }
    
    /// Velocidade de interpolação da câmera (0.0-1.0)
    #[wasm_bindgen]
    pub fn camera_smoothing(&self) -> f32 {
        self.camera_smoothing
    }
    
    /// Zoom da câmera (1.0 = padrão)
    #[wasm_bindgen]
    pub fn camera_zoom(&self) -> f32 {
        self.camera_zoom
    }
}

/// Constantes de input exportadas para JS
#[wasm_bindgen]
pub fn input_up() -> u8 {
    GameInput::UP
}

#[wasm_bindgen]
pub fn input_down() -> u8 {
    GameInput::DOWN
}

#[wasm_bindgen]
pub fn input_left() -> u8 {
    GameInput::LEFT
}

#[wasm_bindgen]
pub fn input_right() -> u8 {
    GameInput::RIGHT
}

#[wasm_bindgen]
pub fn input_btn1() -> u8 {
    GameInput::BTN_1
}

#[wasm_bindgen]
pub fn input_btn2() -> u8 {
    GameInput::BTN_2
}

#[wasm_bindgen]
pub fn input_btn3() -> u8 {
    GameInput::BTN_3
}

/// Inicializa o módulo WASM
#[wasm_bindgen(start)]
pub fn wasm_main() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}
