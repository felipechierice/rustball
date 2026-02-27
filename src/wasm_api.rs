//! Exports WASM para JavaScript.
//! 
//! Este módulo expõe a API para o frontend JavaScript renderizar o jogo
//! e gerenciar as conexões de rede.

use crate::game_state::{advance_frame, simulate_future, FrameInput, GameState};
use crate::network::{ConnectionState, NetworkManager};
use crate::physics::{constants::*, FieldWalls, PlayerInput};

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
    
    /// Paredes do campo
    walls: FieldWalls,
    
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
}

#[wasm_bindgen]
impl RustballGame {
    /// Cria uma nova instância do jogo
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        // Configura panic hook para melhor debugging
        #[cfg(feature = "console_error_panic_hook")]
        console_error_panic_hook::set_once();
        
        // Configura logging
        let _ = console_log::init_with_level(log::Level::Debug);
        
        log::info!("RustballGame initialized!");
        
        Self {
            game_state: GameState::new(1), // 1 jogador no modo offline
            walls: FieldWalls::new(),
            network: NetworkManager::new(),
            local_input: 0,
            extrapolation_ms: 50.0, // 50ms de extrapolação padrão
            accumulated_time: 0.0,
            offline_mode: true,
        }
    }

    /// Define o modo offline (para teste local sem rede)
    #[wasm_bindgen]
    pub fn set_offline_mode(&mut self, offline: bool) {
        self.offline_mode = offline;
    }

    /// Conecta ao servidor de sinalização
    #[wasm_bindgen]
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {
        self.offline_mode = false;
        self.network
            .connect(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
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

    /// Define o input local (bitmask de teclas)
    #[wasm_bindgen]
    pub fn set_input(&mut self, input: u8) {
        self.local_input = input;
    }

    /// Define a extrapolação visual em ms
    #[wasm_bindgen]
    pub fn set_extrapolation(&mut self, ms: f32) {
        self.extrapolation_ms = ms.max(0.0).min(200.0);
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
        let mut frame_input = FrameInput::new();
        frame_input.set_input(0, PlayerInput::new(self.local_input));
        advance_frame(&mut self.game_state, &frame_input, &self.walls);
    }

    /// Tick online: avança um frame via GGRS (rollback netcode)
    fn tick_online(&mut self) {
        // Atualiza estado da rede
        let state = self.network.update();
        
        if state == ConnectionState::Connected {
            // Avança o jogo com GGRS
            if let Err(e) = self.network.advance_game(self.local_input) {
                log::error!("Game advance error: {}", e);
            }
        }
    }

    /// Retorna o estado atual para renderização (com extrapolação futura)
    /// 
    /// Retorna um objeto JS com todas as informações para desenhar
    #[wasm_bindgen]
    pub fn get_render_state(&self) -> RenderState {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };
        
        // Calcula estado extrapolado para renderização suave
        let frames_ahead = (self.extrapolation_ms / 16.666).ceil() as u32;
        
        let display_state = if frames_ahead > 0 && !self.offline_mode {
            // Pega o último input de todos os jogadores para manter a inércia na predição
            let mut future_input = self.network.last_inputs();
            
            // Sobrescreve apenas o input do jogador local (que é tempo-real)
            if let Some(local_handle) = self.network.local_player_handle() {
                future_input.set_input(local_handle, PlayerInput::new(self.local_input));
            } else {
                // Fallback caso não tenha handle ainda (ex: Player 0)
                future_input.set_input(0, PlayerInput::new(self.local_input));
            }
            
            simulate_future(state, &future_input, &self.walls, frames_ahead)
        } else {
            state.clone()
        };
        
        RenderState::from_game_state(&display_state)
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

    /// Retorna o placar como string "red-blue"
    #[wasm_bindgen]
    pub fn score(&self) -> String {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };
        format!("{}-{}", state.score.red, state.score.blue)
    }

    /// Constantes do campo para o renderer
    #[wasm_bindgen]
    pub fn field_width(&self) -> f32 {
        FIELD_WIDTH
    }

    #[wasm_bindgen]
    pub fn field_height(&self) -> f32 {
        FIELD_HEIGHT
    }

    #[wasm_bindgen]
    pub fn goal_width(&self) -> f32 {
        GOAL_WIDTH
    }

    #[wasm_bindgen]
    pub fn goal_height(&self) -> f32 {
        GOAL_HEIGHT
    }

    /// Reseta o jogo
    #[wasm_bindgen]
    pub fn reset(&mut self) {
        if self.offline_mode {
            self.game_state = GameState::new(1); // 1 jogador no offline
        }
    }
}

impl Default for RustballGame {
    fn default() -> Self {
        Self::new()
    }
}

/// Estado para renderização (exportado para JS)
#[wasm_bindgen]
pub struct RenderState {
    /// Posições dos jogadores (flat array: [x0, y0, x1, y1, ...])
    player_positions: Vec<f32>,
    
    /// Raios dos jogadores
    player_radii: Vec<f32>,
    
    /// Times dos jogadores (0 = red, 1 = blue)
    player_teams: Vec<u8>,
    
    /// Estados de chute dos jogadores (se está segurando tecla de chute)
    player_holding_kick: Vec<bool>,
    
    /// Posição da bola
    ball_x: f32,
    ball_y: f32,
    ball_radius: f32,
    
    /// Placar
    score_red: u8,
    score_blue: u8,
    
    /// Tick atual
    tick: u32,
}

impl RenderState {
    /// Cria um RenderState a partir do GameState (uso interno)
    pub fn from_game_state(state: &GameState) -> Self {
        let mut player_positions = Vec::with_capacity(state.players.len() * 2);
        let mut player_radii = Vec::with_capacity(state.players.len());
        let mut player_teams = Vec::with_capacity(state.players.len());
        let mut player_holding_kick = Vec::with_capacity(state.players.len());
        
        for player in &state.players {
            player_positions.push(player.pos.x);
            player_positions.push(player.pos.y);
            player_radii.push(player.radius);
            player_teams.push(player.team);
            player_holding_kick.push(player.is_holding_kick);
        }
        
        Self {
            player_positions,
            player_radii,
            player_teams,
            player_holding_kick,
            ball_x: state.ball.pos.x,
            ball_y: state.ball.pos.y,
            ball_radius: state.ball.radius,
            score_red: state.score.red,
            score_blue: state.score.blue,
            tick: state.tick,
        }
    }
}

#[wasm_bindgen]
impl RenderState {
    /// Número de jogadores
    #[wasm_bindgen]
    pub fn player_count(&self) -> usize {
        self.player_teams.len()
    }

    /// Posição X do jogador i
    #[wasm_bindgen]
    pub fn player_x(&self, i: usize) -> f32 {
        self.player_positions.get(i * 2).copied().unwrap_or(0.0)
    }

    /// Posição Y do jogador i
    #[wasm_bindgen]
    pub fn player_y(&self, i: usize) -> f32 {
        self.player_positions.get(i * 2 + 1).copied().unwrap_or(0.0)
    }

    /// Raio do jogador i
    #[wasm_bindgen]
    pub fn player_radius(&self, i: usize) -> f32 {
        self.player_radii.get(i).copied().unwrap_or(PLAYER_RADIUS)
    }

    /// Time do jogador i (0 = red, 1 = blue)
    #[wasm_bindgen]
    pub fn player_team(&self, i: usize) -> u8 {
        self.player_teams.get(i).copied().unwrap_or(0)
    }

    /// Verifica se o jogador i está segurando tecla de chute
    #[wasm_bindgen]
    pub fn player_holding_kick(&self, i: usize) -> bool {
        self.player_holding_kick.get(i).copied().unwrap_or(false)
    }

    /// Posição X da bola
    #[wasm_bindgen]
    pub fn ball_x(&self) -> f32 {
        self.ball_x
    }

    /// Posição Y da bola
    #[wasm_bindgen]
    pub fn ball_y(&self) -> f32 {
        self.ball_y
    }

    /// Raio da bola
    #[wasm_bindgen]
    pub fn ball_radius(&self) -> f32 {
        self.ball_radius
    }

    /// Placar time vermelho
    #[wasm_bindgen]
    pub fn score_red(&self) -> u8 {
        self.score_red
    }

    /// Placar time azul
    #[wasm_bindgen]
    pub fn score_blue(&self) -> u8 {
        self.score_blue
    }

    /// Tick atual
    #[wasm_bindgen]
    pub fn tick(&self) -> u32 {
        self.tick
    }
}

/// Constantes de input exportadas para JS
#[wasm_bindgen]
pub fn input_up() -> u8 {
    PlayerInput::UP
}

#[wasm_bindgen]
pub fn input_down() -> u8 {
    PlayerInput::DOWN
}

#[wasm_bindgen]
pub fn input_left() -> u8 {
    PlayerInput::LEFT
}

#[wasm_bindgen]
pub fn input_right() -> u8 {
    PlayerInput::RIGHT
}

#[wasm_bindgen]
pub fn input_kick() -> u8 {
    PlayerInput::KICK
}

/// Raio de chute (para renderização do círculo visual)
#[wasm_bindgen]
pub fn kick_radius() -> f32 {
    PLAYER_KICK_RADIUS
}

/// Inicializa o módulo WASM
#[wasm_bindgen(start)]
pub fn wasm_main() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
    
    let _ = console_log::init_with_level(log::Level::Debug);
    
    log::info!("Rustball WASM module initialized!");
}
