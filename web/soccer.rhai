// ============================================
// SOCCER MODE v2.0 - Vector Flow Engine
// ============================================

// IDs e Constantes
let PLAYER1_ID = 0;
let PLAYER2_ID = 1;
let BALL_ID = 2;

let KICK_DISTANCE = 35.0; // Um pouco maior pois agora usamos bounding_radius
let KICK_FORCE = 12.0;

// Cores Originais (para resetar o feedback)
let COLOR_RED = 0xE56E56;
let COLOR_BLUE = 0x5689E5;
let COLOR_WHITE = 0xFFFFFF;

// --- FUNÇÕES AUXILIARES ---

// Faz o jogador piscar branco ao chutar
// Nota: Rhai não captura variáveis do escopo externo em funções, então passamos a cor
fn flash_player(id, color) {
    set_color(id, color); 
    // Precisaria de um timer para voltar a cor, ou resetamos no próximo frame
    // Simplificação: Deixa branco por 1 frame (o loop do jogo redesenha depois)
}

// Cria uma explosão de confetes (NOVA API: Spawn)
fn spawn_confetti(x, y, color) {
    // Cria 5 partículas
    for i in 0..5 {
        // ID 0 deixa o sistema gerar o ID. Tipo 1 = Box (exemplo)
        // Nota: Assumindo que no JSON o tipo 1 está configurado ou usamos default
        let p_id = spawn_entity(1, x, y); 
        
        // Espalha em direções aleatórias (simuladas aqui simples)
        let vx = (i * 2.0) - 5.0; 
        let vy = -5.0 - (i * 1.0);
        
        set_vel(p_id, vx, vy);
        set_color(p_id, color);
        set_shape_rect(p_id, 4.0, 4.0); // Partícula quadrada!
        set_damping(p_id, 0.95);  // Freia rápido (linear damping)
        
        // O ideal seria destruir depois de um tempo, 
        // mas por enquanto ficam no campo como "sujeira" de batalha
    }
}

// --- LOOP PRINCIPAL ---

let p1_pos = get_pos(PLAYER1_ID);
let p2_pos = get_pos(PLAYER2_ID);
let ball_pos = get_pos(BALL_ID);

if !exists(BALL_ID) { return; }

// Reset de cores (caso tenham piscado no frame anterior)
set_color(PLAYER1_ID, COLOR_RED);
set_color(PLAYER2_ID, COLOR_BLUE);

// Controle de Input (Mesma lógica de cooldown)
let p1_btn = is_button_pressed(0, BTN_1);
let p2_btn = is_button_pressed(1, BTN_1);

let p1_held = get_global("p1_held");
let p2_held = get_global("p2_held");

if !p1_btn { set_global("p1_held", 0.0); p1_held = 0.0; }
if !p2_btn { set_global("p2_held", 0.0); p2_held = 0.0; }

// --- LÓGICA DE CHUTE PLAYER 1 ---
if p1_btn && p1_held == 0.0 {
    let dist = distance(p1_pos.x, p1_pos.y, ball_pos.x, ball_pos.y);
    
    // Check de distância
    if dist < KICK_DISTANCE {
        let dx = ball_pos.x - p1_pos.x;
        let dy = ball_pos.y - p1_pos.y;
        let dir = normalize(dx, dy);
        
        // 1. Aplica Força Linear (NOVA API)
        apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
        
        // 2. Aplica Rotação (A bola gira conforme a direção do chute)
        // Um chute forte faz a bola girar visualmente
        set_angular_vel(BALL_ID, 15.0); 
        
        // 3. Feedback Visual (Piscar)
        flash_player(PLAYER1_ID, COLOR_WHITE);
        
        set_global("p1_held", 1.0);
    }
}

// --- LÓGICA DE CHUTE PLAYER 2 ---
if p2_btn && p2_held == 0.0 {
    let dist = distance(p2_pos.x, p2_pos.y, ball_pos.x, ball_pos.y);
    
    if dist < KICK_DISTANCE {
        let dx = ball_pos.x - p2_pos.x;
        let dy = ball_pos.y - p2_pos.y;
        let dir = normalize(dx, dy);
        
        apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
        
        // Gira pro outro lado só pra variar
        set_angular_vel(BALL_ID, -15.0);
        
        flash_player(PLAYER2_ID, COLOR_WHITE);
        
        set_global("p2_held", 1.0);
    }
}

// --- GOL E PARTICULAS ---
let ball_r = get_radius(BALL_ID); // Usa o helper de compatibilidade

if ball_pos.x + ball_r < 0.0 {
    // GOL AZUL
    let s = get_global("score_blue") + 1.0;
    set_global("score_blue", s);
    
    // Solta confetes na posição do gol
    spawn_confetti(0.0, field_height/2.0, COLOR_BLUE);
    
    // Reset (Teleport)
    teleport(BALL_ID, field_width/2.0, field_height/2.0);
    set_vel(BALL_ID, 0.0, 0.0);
    set_angular_vel(BALL_ID, 0.0); // Para a bola de girar
    
    teleport(PLAYER1_ID, 200.0, 200.0);
    teleport(PLAYER2_ID, 640.0, 200.0);
    set_vel(PLAYER1_ID, 0.0, 0.0);
    set_vel(PLAYER2_ID, 0.0, 0.0);
}

if ball_pos.x - ball_r > field_width {
    // GOL VERMELHO
    let s = get_global("score_red") + 1.0;
    set_global("score_red", s);
    
    spawn_confetti(field_width, field_height/2.0, COLOR_RED);
    
    teleport(BALL_ID, field_width/2.0, field_height/2.0);
    set_vel(BALL_ID, 0.0, 0.0);
    set_angular_vel(BALL_ID, 0.0);
    
    teleport(PLAYER1_ID, 200.0, 200.0);
    teleport(PLAYER2_ID, 640.0, 200.0);
    set_vel(PLAYER1_ID, 0.0, 0.0);
    set_vel(PLAYER2_ID, 0.0, 0.0);
}

// Timer
let t = get_global("game_time");
set_global("game_time", t + (1.0/60.0));