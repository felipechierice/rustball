/**
 * Rustball - Game Renderer and Input Handler
 * 
 * Este módulo gerencia:
 * - Carregamento do WASM
 * - Carregamento dinâmico do Stadium (JSON)
 * - Loop de renderização (requestAnimationFrame)
 * - Captura de input do teclado
 * - Comunicação com a engine Rust
 */

// Import WASM module (ajuste o path conforme a build)
let wasm;

// Estado global
let game = null;
let canvas = null;
let ctx = null;
let lastTime = 0;
let frameCount = 0;
let lastFpsUpdate = 0;
let currentFps = 0;

// Fixed Timestep para 60Hz (determinismo)
const FIXED_TIMESTEP = 1000 / 60; // 16.666ms
const MAX_DELTA_TIME = 250; // Trava para evitar "espiral da morte"
let accumulator = 0;

// Estado do input (bitmask)
let inputState = 0;

// Constantes de input (serão definidas pelo WASM)
let INPUT_UP = 1;
let INPUT_DOWN = 2;
let INPUT_LEFT = 4;
let INPUT_RIGHT = 8;
let INPUT_KICK = 16;

// Dados visuais do Stadium (carregados dinamicamente)
let stadiumVisuals = null;

// Cores padrão (serão sobrescritas pelo Stadium)
let COLORS = {
    field: '#2d5a27',
    fieldLines: '#4a8b3d',
    playerRed: '#e74c3c',
    playerRedOutline: '#c0392b',
    playerBlue: '#3498db',
    playerBlueOutline: '#2980b9',
    ball: '#ffffff',
    ballOutline: '#bdc3c7',
    goal: '#f1c40f',
    goalNet: 'rgba(255, 255, 255, 0.3)',
    kickCircle: 'rgba(255, 255, 255, 0.7)',
};

/**
 * Inicializa o módulo WASM
 */
async function initWasm() {
    try {
        // Tenta carregar o módulo WASM
        wasm = await import('../pkg/rustball.js');
        await wasm.default();
        
        // Obtém constantes de input
        INPUT_UP = wasm.input_up();
        INPUT_DOWN = wasm.input_down();
        INPUT_LEFT = wasm.input_left();
        INPUT_RIGHT = wasm.input_right();
        INPUT_KICK = wasm.input_kick();
        
        console.log('WASM module loaded successfully!');
        return true;
    } catch (e) {
        console.error('Failed to load WASM module:', e);
        console.log('Running in demo mode without WASM');
        return false;
    }
}

/**
 * Carrega o Stadium JSON e envia para o WASM
 */
async function loadStadium(mapPath = 'default_map.json') {
    try {
        const response = await fetch(mapPath);
        if (!response.ok) {
            throw new Error(`Failed to fetch ${mapPath}: ${response.status}`);
        }
        const jsonStr = await response.text();
        
        if (game && game.load_stadium) {
            game.load_stadium(jsonStr);
            
            // Obtém dados visuais do stadium
            stadiumVisuals = game.get_stadium_visuals();
            
            // Atualiza cores baseadas no stadium
            if (stadiumVisuals) {
                COLORS.field = stadiumVisuals.bg_color || COLORS.field;
                COLORS.ball = stadiumVisuals.ball_color || COLORS.ball;
            }
            
            console.log('Stadium loaded:', stadiumVisuals?.name);
        }
        return true;
    } catch (e) {
        console.error('Failed to load stadium:', e);
        return false;
    }
}

/**
 * Cria uma nova instância do jogo
 */
function createGame() {
    if (wasm && wasm.RustballGame) {
        game = new wasm.RustballGame();
        game.set_offline_mode(true);
        console.log('Game instance created');
    } else {
        // Modo demo sem WASM
        game = createDemoGame();
    }
}

/**
 * Modo demo quando WASM não está disponível
 */
function createDemoGame() {
    return {
        tick: 0,
        players: [
            { x: 210, y: 200, team: 0 },
            { x: 630, y: 200, team: 1 },
        ],
        ball: { x: 420, y: 200 },
        score: { red: 0, blue: 0 },
        
        set_input(input) {
            // Move player 0 based on input
            const speed = 3;
            if (input & INPUT_UP) this.players[0].y -= speed;
            if (input & INPUT_DOWN) this.players[0].y += speed;
            if (input & INPUT_LEFT) this.players[0].x -= speed;
            if (input & INPUT_RIGHT) this.players[0].x += speed;
        },
        
        update(dt) {
            this.tick++;
            // Simple ball physics
            const dx = this.ball.x - this.players[0].x;
            const dy = this.ball.y - this.players[0].y;
            const dist = Math.sqrt(dx * dx + dy * dy);
            if (dist < 25) {
                this.ball.x += dx / dist * 5;
                this.ball.y += dy / dist * 5;
            }
            
            // Bounce off walls
            if (this.ball.x < 10 || this.ball.x > 830) {
                this.ball.x = Math.max(10, Math.min(830, this.ball.x));
            }
            if (this.ball.y < 10 || this.ball.y > 390) {
                this.ball.y = Math.max(10, Math.min(390, this.ball.y));
            }
        },
        
        get_render_state() {
            return {
                player_count: () => 2,
                player_x: (i) => this.players[i].x,
                player_y: (i) => this.players[i].y,
                player_radius: () => 15,
                player_team: (i) => this.players[i].team,
                ball_x: () => this.ball.x,
                ball_y: () => this.ball.y,
                ball_radius: () => 10,
                score_red: () => this.score.red,
                score_blue: () => this.score.blue,
                tick: () => this.tick,
            };
        },
        
        field_width: () => 840,
        field_height: () => 400,
        goal_width: () => 10,
        goal_height: () => 140,
        current_tick: () => this.tick,
        score: () => `${this.score.red}-${this.score.blue}`,
        reset() {
            this.tick = 0;
            this.players[0] = { x: 210, y: 200, team: 0 };
            this.players[1] = { x: 630, y: 200, team: 1 };
            this.ball = { x: 420, y: 200 };
            this.score = { red: 0, blue: 0 };
        },
        set_offline_mode() {},
        connection_state: () => 'Disconnected',
    };
}

/**
 * Configura os event listeners de input
 */
function setupInput() {
    const keyMap = {
        // WASD
        'KeyW': INPUT_UP,
        'KeyS': INPUT_DOWN,
        'KeyA': INPUT_LEFT,
        'KeyD': INPUT_RIGHT,
        // Arrow keys
        'ArrowUp': INPUT_UP,
        'ArrowDown': INPUT_DOWN,
        'ArrowLeft': INPUT_LEFT,
        'ArrowRight': INPUT_RIGHT,
        // Kick
        'Space': INPUT_KICK,
        'KeyX': INPUT_KICK,
    };

    window.addEventListener('keydown', (e) => {
        if (keyMap[e.code]) {
            inputState |= keyMap[e.code];
            e.preventDefault();
        }
    });

    window.addEventListener('keyup', (e) => {
        if (keyMap[e.code]) {
            inputState &= ~keyMap[e.code];
            e.preventDefault();
        }
    });

    // Reset input when window loses focus
    window.addEventListener('blur', () => {
        inputState = 0;
    });
}

/**
 * Configura os botões da UI
 */
function setupUI() {
    document.getElementById('btn-play-offline').addEventListener('click', () => {
        if (game) {
            game.set_offline_mode(true);
            game.reset();
            updateConnectionStatus('Offline Mode', 'disconnected');
        }
    });

    document.getElementById('btn-reset').addEventListener('click', () => {
        if (game) {
            game.reset();
        }
    });

    document.getElementById('btn-connect').addEventListener('click', async () => {
        const roomId = document.getElementById('room-id').value || 'default-room';
        if (game && game.connect) {
            try {
                updateConnectionStatus('Connecting...', 'connecting');
                await game.connect('wss://matchbox.example.com', roomId);
                document.getElementById('btn-disconnect').style.display = 'inline-block';
            } catch (e) {
                console.error('Connection failed:', e);
                updateConnectionStatus('Connection Failed', 'disconnected');
            }
        }
    });

    document.getElementById('btn-disconnect').addEventListener('click', () => {
        if (game && game.disconnect) {
            game.disconnect();
            document.getElementById('btn-disconnect').style.display = 'none';
            updateConnectionStatus('Disconnected', 'disconnected');
        }
    });
}

/**
 * Atualiza o status de conexão na UI
 */
function updateConnectionStatus(text, state) {
    const statusEl = document.getElementById('connection-status');
    statusEl.textContent = text;
    statusEl.className = `status-${state}`;
}

/**
 * Desenha o campo
 */
function drawField(fieldWidth, fieldHeight, goalWidth, goalHeight) {
    // Desenha shapes visuais do Stadium
    if (stadiumVisuals && stadiumVisuals.shapes) {
        for (const shape of stadiumVisuals.shapes) {
            if (!shape.visible) continue;
            drawStadiumShape(shape);
        }
    } else {
        // Fallback: linhas padrão do campo
        drawDefaultFieldLines(fieldWidth, fieldHeight);
    }

    // Gols (sempre desenhados)
    drawGoals(fieldWidth, fieldHeight, goalWidth, goalHeight);

    // Bordas do campo
    ctx.strokeStyle = COLORS.fieldLines;
    ctx.lineWidth = 3;
    ctx.strokeRect(0, 0, fieldWidth, fieldHeight);
}

/**
 * Desenha uma shape do Stadium
 */
function drawStadiumShape(shape) {
    ctx.save();
    
    const color = shape.color || null;
    const borderColor = shape.border_color || COLORS.fieldLines;
    const borderWidth = shape.border_width || 2;
    
    ctx.strokeStyle = borderColor;
    ctx.lineWidth = borderWidth;
    
    if (color) {
        ctx.fillStyle = color;
    }
    
    switch (shape.shape_type) {
        case 'segment':
            if (shape.p0 && shape.p1) {
                ctx.beginPath();
                ctx.moveTo(shape.p0[0], shape.p0[1]);
                ctx.lineTo(shape.p1[0], shape.p1[1]);
                ctx.stroke();
            }
            break;
            
        case 'circle':
            if (shape.pos && shape.radius) {
                const r = shape.radius[0];
                ctx.beginPath();
                ctx.arc(shape.pos[0], shape.pos[1], r, 0, Math.PI * 2);
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
            
        case 'arc':
            if (shape.pos && shape.radius && shape.start_angle !== undefined && shape.end_angle !== undefined) {
                const rx = shape.radius[0];
                const ry = shape.radius.length > 1 ? shape.radius[1] : rx;
                const startRad = shape.start_angle * Math.PI / 180;
                const endRad = shape.end_angle * Math.PI / 180;
                
                ctx.beginPath();
                if (rx === ry) {
                    // Arco circular
                    ctx.arc(shape.pos[0], shape.pos[1], rx, startRad, endRad);
                } else {
                    // Arco elíptico
                    ctx.ellipse(shape.pos[0], shape.pos[1], rx, ry, 0, startRad, endRad);
                }
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
            
        case 'ellipse':
            if (shape.pos && shape.radius) {
                const rx = shape.radius[0];
                const ry = shape.radius.length > 1 ? shape.radius[1] : rx;
                ctx.beginPath();
                ctx.ellipse(shape.pos[0], shape.pos[1], rx, ry, 0, 0, Math.PI * 2);
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
            
        case 'rect':
            if (shape.p0 && shape.p1) {
                const x = shape.p0[0];
                const y = shape.p0[1];
                const w = shape.p1[0] - shape.p0[0];
                const h = shape.p1[1] - shape.p0[1];
                if (color) {
                    ctx.fillRect(x, y, w, h);
                }
                ctx.strokeRect(x, y, w, h);
            }
            break;
            
        case 'poly':
            if (shape.vertices && shape.vertices.length >= 2) {
                ctx.beginPath();
                ctx.moveTo(shape.vertices[0][0], shape.vertices[0][1]);
                for (let i = 1; i < shape.vertices.length; i++) {
                    ctx.lineTo(shape.vertices[i][0], shape.vertices[i][1]);
                }
                ctx.closePath();
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
    }
    
    ctx.restore();
}

/**
 * Desenha linhas padrão do campo (fallback)
 */
function drawDefaultFieldLines(fieldWidth, fieldHeight) {
    ctx.strokeStyle = COLORS.fieldLines;
    ctx.lineWidth = 2;

    // Linha central
    ctx.beginPath();
    ctx.moveTo(fieldWidth / 2, 0);
    ctx.lineTo(fieldWidth / 2, fieldHeight);
    ctx.stroke();

    // Círculo central
    ctx.beginPath();
    ctx.arc(fieldWidth / 2, fieldHeight / 2, 70, 0, Math.PI * 2);
    ctx.stroke();

    // Ponto central
    ctx.fillStyle = COLORS.fieldLines;
    ctx.beginPath();
    ctx.arc(fieldWidth / 2, fieldHeight / 2, 5, 0, Math.PI * 2);
    ctx.fill();
}

/**
 * Desenha os gols
 */
function drawGoals(fieldWidth, fieldHeight, goalWidth, goalHeight) {
    const goalYStart = (fieldHeight - goalHeight) / 2;
    
    // Gol esquerdo
    ctx.fillStyle = COLORS.goalNet;
    ctx.fillRect(-goalWidth, goalYStart, goalWidth, goalHeight);
    ctx.strokeStyle = COLORS.goal;
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(0, goalYStart);
    ctx.lineTo(-goalWidth, goalYStart);
    ctx.lineTo(-goalWidth, goalYStart + goalHeight);
    ctx.lineTo(0, goalYStart + goalHeight);
    ctx.stroke();

    // Gol direito
    ctx.fillStyle = COLORS.goalNet;
    ctx.fillRect(fieldWidth, goalYStart, goalWidth, goalHeight);
    ctx.strokeStyle = COLORS.goal;
    ctx.beginPath();
    ctx.moveTo(fieldWidth, goalYStart);
    ctx.lineTo(fieldWidth + goalWidth, goalYStart);
    ctx.lineTo(fieldWidth + goalWidth, goalYStart + goalHeight);
    ctx.lineTo(fieldWidth, goalYStart + goalHeight);
    ctx.stroke();
}

/**
 * Desenha um jogador
 */
function drawPlayer(x, y, radius, team, holdingKick, kickRadius) {
    const color = team === 0 ? COLORS.playerRed : COLORS.playerBlue;
    const outline = team === 0 ? COLORS.playerRedOutline : COLORS.playerBlueOutline;

    // Círculo de chute (quando está segurando a tecla)
    if (holdingKick) {
        ctx.strokeStyle = COLORS.kickCircle;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.arc(x, y, kickRadius, 0, Math.PI * 2);
        ctx.stroke();
    }

    // Sombra
    ctx.fillStyle = 'rgba(0, 0, 0, 0.3)';
    ctx.beginPath();
    ctx.ellipse(x + 2, y + 4, radius, radius * 0.5, 0, 0, Math.PI * 2);
    ctx.fill();

    // Corpo
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();

    // Outline
    ctx.strokeStyle = outline;
    ctx.lineWidth = 2;
    ctx.stroke();

    // Brilho
    ctx.fillStyle = 'rgba(255, 255, 255, 0.3)';
    ctx.beginPath();
    ctx.arc(x - radius * 0.3, y - radius * 0.3, radius * 0.4, 0, Math.PI * 2);
    ctx.fill();
}

/**
 * Desenha a bola
 */
function drawBall(x, y, radius) {
    // Sombra
    ctx.fillStyle = 'rgba(0, 0, 0, 0.3)';
    ctx.beginPath();
    ctx.ellipse(x + 2, y + 3, radius, radius * 0.5, 0, 0, Math.PI * 2);
    ctx.fill();

    // Bola
    ctx.fillStyle = COLORS.ball;
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();

    // Outline
    ctx.strokeStyle = COLORS.ballOutline;
    ctx.lineWidth = 1.5;
    ctx.stroke();

    // Padrão de bola de futebol (simplificado)
    ctx.strokeStyle = '#bdc3c7';
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.arc(x, y, radius * 0.5, 0, Math.PI * 2);
    ctx.stroke();
}

/**
 * Redimensiona o canvas para preencher a janela
 */
function resizeCanvas() {
    canvas.width = window.innerWidth;
    canvas.height = window.innerHeight;
}

/**
 * Loop principal de renderização
 * 
 * Implementa Fixed Timestep Accumulator para garantir determinismo:
 * - Física roda em passos fixos de 60Hz (16.666ms)
 * - Renderização roda livremente (taxa do monitor)
 * - Evita desync entre clientes com diferentes refresh rates
 */
function gameLoop(timestamp) {
    let deltaTime = timestamp - lastTime;
    lastTime = timestamp;

    // Trava deltaTime para evitar "espiral da morte" se a aba perder foco
    if (deltaTime > MAX_DELTA_TIME) {
        deltaTime = MAX_DELTA_TIME;
    }

    // Calcula FPS
    frameCount++;
    if (timestamp - lastFpsUpdate >= 1000) {
        currentFps = frameCount;
        frameCount = 0;
        lastFpsUpdate = timestamp;
    }

    if (game) {
        // Acumula tempo real passado
        accumulator += deltaTime;

        // Processa física em passos fixos de 60Hz
        while (accumulator >= FIXED_TIMESTEP) {
            game.set_input(inputState);
            game.update(FIXED_TIMESTEP);
            accumulator -= FIXED_TIMESTEP;
        }

        // Renderização visual (roda livremente)
        const state = game.get_render_state();
        
        // Obtém dimensões do campo
        const fieldWidth = game.field_width();
        const fieldHeight = game.field_height();
        const goalWidth = game.goal_width();
        const goalHeight = game.goal_height();
        const kickRadius = state.kick_radius();

        // Limpa tela inteira
        ctx.clearRect(0, 0, canvas.width, canvas.height);

        // Preenche tela inteira com a cor da grama
        ctx.fillStyle = COLORS.field;
        ctx.fillRect(0, 0, canvas.width, canvas.height);

        // Calcula offset para centralizar o campo (incluindo espaço dos gols)
        const totalWidth = fieldWidth + goalWidth * 2;
        const totalHeight = fieldHeight;
        const offsetX = (canvas.width - totalWidth) / 2 + goalWidth;
        const offsetY = (canvas.height - totalHeight) / 2;

        // Desloca para centralizar o campo
        ctx.save();
        ctx.translate(offsetX, offsetY);

        // Desenha campo
        drawField(fieldWidth, fieldHeight, goalWidth, goalHeight);

        // Desenha jogadores
        const playerCount = state.player_count();
        for (let i = 0; i < playerCount; i++) {
            drawPlayer(
                state.player_x(i),
                state.player_y(i),
                state.player_radius(i),
                state.player_team(i),
                state.player_holding_kick(i),
                kickRadius
            );
        }

        // Desenha bola
        drawBall(state.ball_x(), state.ball_y(), state.ball_radius());

        ctx.restore();

        // Atualiza placar na UI
        document.getElementById('score-red').textContent = state.score_red();
        document.getElementById('score-blue').textContent = state.score_blue();

        // Atualiza debug info
        document.getElementById('debug-tick').textContent = state.tick();
        document.getElementById('debug-fps').textContent = currentFps;
        document.getElementById('debug-input').textContent = inputState.toString(2).padStart(5, '0');

        // Libera recursos do RenderState (se for WASM)
        if (state.free) {
            state.free();
        }
    }

    requestAnimationFrame(gameLoop);
}

/**
 * Inicialização principal
 */
async function main() {
    // Obtém referências do DOM
    canvas = document.getElementById('game-canvas');
    ctx = canvas.getContext('2d');
    
    // Configura canvas fullscreen
    resizeCanvas();
    window.addEventListener('resize', resizeCanvas);

    // Inicializa WASM
    const wasmLoaded = await initWasm();
    
    // Cria jogo
    createGame();

    // Carrega o stadium padrão
    await loadStadium('default_map.json');

    // Configura input e UI
    setupInput();
    setupUI();

    // Inicia loop de renderização
    requestAnimationFrame(gameLoop);

    console.log('Game initialized!', wasmLoaded ? '(WASM)' : '(Demo mode)');
}

// Inicia quando o DOM estiver pronto
if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', main);
} else {
    main();
}
