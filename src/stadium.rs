//! Sistema de estádios data-driven para o Rustball.
//!
//! Este módulo implementa o parsing e baking de mapas em formato JSON,
//! inspirado no formato .hbs do Haxball original.
//!
//! A arquitetura segue o paradigma Data-Driven onde:
//! - Formas complexas (arcos, elipses, polígonos) são "assadas" em primitivas
//!   simples (segmentos e círculos) no momento do carregamento (Load Time)
//! - A física usa APENAS estas primitivas durante o `advance_frame` (60Hz)
//! - Cálculos de sin/cos acontecem APENAS no Load Time para garantir determinismo

use crate::math::Vec2;
use crate::physics::{
    collision_groups::*, CircleCollider, FieldWalls, Segment,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::PI;

/// Estádio completo carregado do JSON
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stadium {
    /// Nome do estádio
    pub name: String,
    /// Largura do campo
    pub width: f32,
    /// Altura do campo
    pub height: f32,
    /// Cor de fundo (hex string)
    #[serde(default = "default_bg_color")]
    pub bg_color: String,
    /// Largura do gol
    #[serde(default = "default_goal_width")]
    pub goal_width: f32,
    /// Altura do gol
    #[serde(default = "default_goal_height")]
    pub goal_height: f32,
    /// Configuração do solver de física
    #[serde(default)]
    pub physics_solver: PhysicsSolverConfig,
    /// Configuração da bola
    #[serde(default)]
    pub ball: BallConfigJson,
    /// Configuração dos jogadores
    #[serde(default)]
    pub player: PlayerConfigJson,
    /// Traits (templates reutilizáveis)
    #[serde(default)]
    pub traits: HashMap<String, ShapeTrait>,
    /// Formas geométricas do estádio
    #[serde(default)]
    pub shapes: Vec<Shape>,
}

fn default_bg_color() -> String {
    "#2d5a27".to_string()
}

fn default_goal_width() -> f32 {
    10.0
}

fn default_goal_height() -> f32 {
    140.0
}

/// Configuração da bola no JSON
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BallConfigJson {
    #[serde(default = "default_ball_radius")]
    pub radius: f32,
    #[serde(default = "default_ball_mass")]
    pub mass: f32,
    #[serde(default = "default_ball_damping")]
    pub damping: f32,
    #[serde(default = "default_ball_max_speed")]
    pub max_speed: f32,
    #[serde(default = "default_ball_bounciness")]
    pub bounciness: f32,
    #[serde(default = "default_ball_color")]
    pub color: String,
}

impl Default for BallConfigJson {
    fn default() -> Self {
        Self {
            radius: default_ball_radius(),
            mass: default_ball_mass(),
            damping: default_ball_damping(),
            max_speed: default_ball_max_speed(),
            bounciness: default_ball_bounciness(),
            color: default_ball_color(),
        }
    }
}

fn default_ball_radius() -> f32 { 10.0 }
fn default_ball_mass() -> f32 { 0.5 }
fn default_ball_damping() -> f32 { 0.99 }
fn default_ball_max_speed() -> f32 { 15.0 }
fn default_ball_bounciness() -> f32 { 0.5 }
fn default_ball_color() -> String { "#ffffff".to_string() }

/// Configuração do solver de física no JSON
/// 
/// Permite ajustar parâmetros do motor de física para diferentes tipos de jogos.
/// Jogos de sinuca precisam de mais precisão, jogos casuais podem usar menos.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsSolverConfig {
    /// Número de iterações do solver de colisão por frame.
    /// Mais iterações = mais precisão em cantos e múltiplas colisões simultâneas.
    /// Recomendado: 2-3 para jogos casuais, 4-6 para sinuca/bilhar.
    #[serde(default = "default_collision_iterations")]
    pub collision_iterations: u8,
    
    /// Número máximo de sub-steps por frame para evitar tunneling.
    /// Mais sub-steps = entidades mais rápidas podem existir sem atravessar paredes.
    /// Recomendado: 4-8 para a maioria dos jogos, 12-16 para shooters com projéteis.
    #[serde(default = "default_max_substeps")]
    pub max_substeps: u8,
}

impl Default for PhysicsSolverConfig {
    fn default() -> Self {
        Self {
            collision_iterations: default_collision_iterations(),
            max_substeps: default_max_substeps(),
        }
    }
}

fn default_collision_iterations() -> u8 { 3 }
fn default_max_substeps() -> u8 { 8 }

/// Configuração do jogador no JSON
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerConfigJson {
    #[serde(default = "default_player_radius")]
    pub radius: f32,
    #[serde(default = "default_player_mass")]
    pub mass: f32,
    #[serde(default = "default_player_acceleration")]
    pub acceleration: f32,
    #[serde(default = "default_player_max_speed")]
    pub max_speed: f32,
    #[serde(default = "default_player_damping")]
    pub damping: f32,
    #[serde(default = "default_player_kick_strength")]
    pub kick_strength: f32,
    #[serde(default = "default_player_kick_radius")]
    pub kick_radius: f32,
    #[serde(default = "default_player_kick_speed_factor")]
    pub kick_speed_factor: f32,
}

impl Default for PlayerConfigJson {
    fn default() -> Self {
        Self {
            radius: default_player_radius(),
            mass: default_player_mass(),
            acceleration: default_player_acceleration(),
            max_speed: default_player_max_speed(),
            damping: default_player_damping(),
            kick_strength: default_player_kick_strength(),
            kick_radius: default_player_kick_radius(),
            kick_speed_factor: default_player_kick_speed_factor(),
        }
    }
}

fn default_player_radius() -> f32 { 15.0 }
fn default_player_mass() -> f32 { 1.0 }
fn default_player_acceleration() -> f32 { 0.1 }
fn default_player_max_speed() -> f32 { 5.0 }
fn default_player_damping() -> f32 { 0.96 }
fn default_player_kick_strength() -> f32 { 5.0 }
fn default_player_kick_radius() -> f32 { 28.0 }
fn default_player_kick_speed_factor() -> f32 { 0.9 }

/// Trait (template) para propriedades reutilizáveis
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShapeTrait {
    #[serde(default)]
    pub physics: Option<PhysicsProperties>,
    #[serde(default)]
    pub visuals: Option<VisualProperties>,
}

/// Propriedades físicas de uma forma
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsProperties {
    /// Grupo de colisão (bitmask ou valor inteiro)
    #[serde(default = "default_c_group")]
    pub c_group: u32,
    /// Máscara de colisão (bitmask ou valor inteiro)
    #[serde(default = "default_c_mask")]
    pub c_mask: u32,
    /// Coeficiente de restituição
    #[serde(default = "default_bounciness")]
    pub bounciness: f32,
    /// Se a forma participa de colisões
    #[serde(default = "default_collision")]
    pub collision: bool,
}

impl Default for PhysicsProperties {
    fn default() -> Self {
        Self {
            c_group: default_c_group(),
            c_mask: default_c_mask(),
            bounciness: default_bounciness(),
            collision: default_collision(),
        }
    }
}

fn default_c_group() -> u32 { C_GROUP_4 } // Grupo 4 = paredes estáticas
fn default_c_mask() -> u32 { C_ALL }
fn default_bounciness() -> f32 { 0.7 }
fn default_collision() -> bool { true }

/// Propriedades visuais de uma forma
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualProperties {
    /// Se a forma é visível
    #[serde(default = "default_visible")]
    pub visible: bool,
    /// Cor de preenchimento (hex ou rgba)
    #[serde(default)]
    pub color: Option<String>,
    /// Cor da borda
    #[serde(default)]
    pub border_color: Option<String>,
    /// Largura da borda
    #[serde(default)]
    pub border_width: Option<f32>,
}

impl Default for VisualProperties {
    fn default() -> Self {
        Self {
            visible: default_visible(),
            color: None,
            border_color: None,
            border_width: None,
        }
    }
}

fn default_visible() -> bool { true }

/// Forma geométrica do estádio
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shape {
    /// Identificador único da forma
    #[serde(default)]
    pub id: String,
    /// Tipo da forma
    #[serde(rename = "type")]
    pub shape_type: ShapeType,
    /// Trait herdado
    #[serde(rename = "trait")]
    #[serde(default)]
    pub trait_name: Option<String>,
    /// Propriedades físicas (sobrescrevem o trait)
    #[serde(default)]
    pub physics: Option<PhysicsProperties>,
    /// Propriedades visuais (sobrescrevem o trait)
    #[serde(default)]
    pub visuals: Option<VisualProperties>,
    /// Posição central (para circle, arc, ellipse)
    #[serde(default)]
    pub pos: Option<[f32; 2]>,
    /// Ponto inicial (para segment)
    #[serde(default)]
    pub p0: Option<[f32; 2]>,
    /// Ponto final (para segment)
    #[serde(default)]
    pub p1: Option<[f32; 2]>,
    /// Raio(s) - [rx] para circle, [rx, ry] para ellipse/arc
    #[serde(default)]
    pub radius: Option<Vec<f32>>,
    /// Ângulo inicial em graus (para arc)
    #[serde(default)]
    pub start_angle: Option<f32>,
    /// Ângulo final em graus (para arc)
    #[serde(default)]
    pub end_angle: Option<f32>,
    /// Número de segmentos para decomposição de curvas
    #[serde(default)]
    pub segments_count: Option<u32>,
    /// Vértices (para poly)
    #[serde(default)]
    pub vertices: Option<Vec<[f32; 2]>>,
}

/// Tipos de formas suportadas
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShapeType {
    Segment,
    Circle,
    Rect,
    Poly,
    Arc,
    Ellipse,
}

/// Resultado do baking: primitivas para física e dados para renderização
#[derive(Debug, Clone)]
pub struct BakedStadium {
    /// Nome do estádio
    pub name: String,
    /// Dimensões
    pub width: f32,
    pub height: f32,
    pub goal_width: f32,
    pub goal_height: f32,
    /// Cor de fundo
    pub bg_color: String,
    /// Configuração do solver de física
    pub physics_solver: PhysicsSolverConfig,
    /// Primitivas de colisão (segmentos + círculos)
    pub physics_colliders: FieldWalls,
    /// Formas originais para renderização (sem decomposição)
    pub render_shapes: Vec<RenderShape>,
}

/// Forma para renderização (mantém dados originais do JSON)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderShape {
    pub id: String,
    pub shape_type: ShapeType,
    pub pos: Option<[f32; 2]>,
    pub p0: Option<[f32; 2]>,
    pub p1: Option<[f32; 2]>,
    pub radius: Option<Vec<f32>>,
    pub start_angle: Option<f32>,
    pub end_angle: Option<f32>,
    pub vertices: Option<Vec<[f32; 2]>>,
    pub visible: bool,
    pub color: Option<String>,
    pub border_color: Option<String>,
    pub border_width: Option<f32>,
}

impl Stadium {
    /// Carrega um estádio a partir de uma string JSON
    pub fn from_json(json_str: &str) -> Result<Self, String> {
        serde_json::from_str(json_str).map_err(|e| format!("Failed to parse stadium JSON: {}", e))
    }

    /// "Assa" o estádio, convertendo formas complexas em primitivas de física
    /// 
    /// IMPORTANTE: Esta função usa sin/cos APENAS aqui no Load Time.
    /// O `advance_frame` NUNCA deve fazer cálculos trigonométricos.
    pub fn bake(&self) -> BakedStadium {
        let mut segments = Vec::new();
        let mut circles = Vec::new();
        let mut render_shapes = Vec::new();

        for shape in &self.shapes {
            // Resolve propriedades (trait + override)
            let physics = self.resolve_physics(shape);
            let visuals = self.resolve_visuals(shape);

            // Cria shape para renderização
            let render_shape = RenderShape {
                id: shape.id.clone(),
                shape_type: shape.shape_type,
                pos: shape.pos,
                p0: shape.p0,
                p1: shape.p1,
                radius: shape.radius.clone(),
                start_angle: shape.start_angle,
                end_angle: shape.end_angle,
                vertices: shape.vertices.clone(),
                visible: visuals.visible,
                color: visuals.color.clone(),
                border_color: visuals.border_color.clone(),
                border_width: visuals.border_width,
            };
            render_shapes.push(render_shape);

            // Só adiciona à física se collision = true
            if !physics.collision {
                continue;
            }

            // Bake da forma para primitivas
            match shape.shape_type {
                ShapeType::Segment => {
                    if let (Some(p0), Some(p1)) = (shape.p0, shape.p1) {
                        segments.push(Segment::with_collision(
                            Vec2::new(p0[0], p0[1]),
                            Vec2::new(p1[0], p1[1]),
                            physics.c_group,
                            physics.c_mask,
                            physics.bounciness,
                        ));
                    }
                }
                ShapeType::Circle => {
                    if let (Some(pos), Some(radius)) = (shape.pos, &shape.radius) {
                        let r = radius.first().copied().unwrap_or(10.0);
                        circles.push(CircleCollider::with_collision(
                            Vec2::new(pos[0], pos[1]),
                            r,
                            physics.c_group,
                            physics.c_mask,
                            physics.bounciness,
                        ));
                    }
                }
                ShapeType::Rect => {
                    // Rect é definido por pos (centro) e radius [half_width, half_height]
                    // ou por p0 (top-left) e p1 (bottom-right)
                    if let (Some(p0), Some(p1)) = (shape.p0, shape.p1) {
                        self.bake_rect_from_corners(
                            p0, p1, &physics, &mut segments,
                        );
                    } else if let (Some(pos), Some(radius)) = (shape.pos, &shape.radius) {
                        if radius.len() >= 2 {
                            let hw = radius[0];
                            let hh = radius[1];
                            let p0 = [pos[0] - hw, pos[1] - hh];
                            let p1 = [pos[0] + hw, pos[1] + hh];
                            self.bake_rect_from_corners(p0, p1, &physics, &mut segments);
                        }
                    }
                }
                ShapeType::Poly => {
                    if let Some(vertices) = &shape.vertices {
                        self.bake_polygon(vertices, &physics, &mut segments);
                    }
                }
                ShapeType::Arc => {
                    if let (Some(pos), Some(radius), Some(start), Some(end), Some(seg_count)) = (
                        shape.pos,
                        &shape.radius,
                        shape.start_angle,
                        shape.end_angle,
                        shape.segments_count,
                    ) {
                        let rx = radius.first().copied().unwrap_or(50.0);
                        let ry = radius.get(1).copied().unwrap_or(rx);
                        
                        // OTIMIZAÇÃO: Se o arco é perfeitamente circular (rx == ry),
                        // usa CircleCollider ao invés de decompor em segmentos.
                        // Isso é muito mais eficiente e resolve problemas de múltiplas
                        // colisões simultâneas em arcos adjacentes.
                        const EPSILON: f32 = 0.001;
                        if (rx - ry).abs() < EPSILON {
                            // Arco circular perfeito
                            // Verifica se é um arco completo (360 graus) ou parcial
                            let angle_span = (end - start).abs();
                            if (angle_span - 360.0).abs() < EPSILON || (angle_span - 0.0).abs() < EPSILON {
                                // Círculo completo - usa CircleCollider
                                circles.push(CircleCollider::with_collision(
                                    Vec2::new(pos[0], pos[1]),
                                    rx,
                                    physics.c_group,
                                    physics.c_mask,
                                    physics.bounciness,
                                ));
                            } else {
                                // Arco parcial circular - ainda precisa usar segmentos
                                // (pois não temos primitiva de "arco circular estático")
                                self.bake_arc(
                                    pos, rx, ry, start, end, seg_count, &physics, &mut segments,
                                );
                            }
                        } else {
                            // Arco elíptico - decompõe em segmentos
                            self.bake_arc(
                                pos, rx, ry, start, end, seg_count, &physics, &mut segments,
                            );
                        }
                    }
                }
                ShapeType::Ellipse => {
                    if let (Some(pos), Some(radius), Some(seg_count)) =
                        (shape.pos, &shape.radius, shape.segments_count)
                    {
                        let rx = radius.first().copied().unwrap_or(50.0);
                        let ry = radius.get(1).copied().unwrap_or(rx);
                        
                        // OTIMIZAÇÃO: Se é um círculo perfeito (rx == ry),
                        // usa CircleCollider ao invés de segmentos
                        const EPSILON: f32 = 0.001;
                        if (rx - ry).abs() < EPSILON {
                            circles.push(CircleCollider::with_collision(
                                Vec2::new(pos[0], pos[1]),
                                rx,
                                physics.c_group,
                                physics.c_mask,
                                physics.bounciness,
                            ));
                        } else {
                            // Elipse verdadeira - decompõe em segmentos
                            self.bake_arc(
                                pos, rx, ry, 0.0, 360.0, seg_count, &physics, &mut segments,
                            );
                        }
                    }
                }
            }
        }

        // Adiciona paredes padrão do campo (bordas + gols)
        let default_walls = self.create_default_walls();
        segments.extend(default_walls);

        BakedStadium {
            name: self.name.clone(),
            width: self.width,
            height: self.height,
            goal_width: self.goal_width,
            goal_height: self.goal_height,
            bg_color: self.bg_color.clone(),
            physics_solver: self.physics_solver.clone(),
            physics_colliders: FieldWalls {
                segments,
                circles,
                field_width: self.width,
                field_height: self.height,
            },
            render_shapes,
        }
    }

    /// Resolve propriedades físicas (trait + override do shape)
    fn resolve_physics(&self, shape: &Shape) -> PhysicsProperties {
        let mut result = PhysicsProperties::default();

        // Aplica trait se existir
        if let Some(trait_name) = &shape.trait_name {
            if let Some(trait_def) = self.traits.get(trait_name) {
                if let Some(physics) = &trait_def.physics {
                    result.c_group = physics.c_group;
                    result.c_mask = physics.c_mask;
                    result.bounciness = physics.bounciness;
                    result.collision = physics.collision;
                }
            }
        }

        // Override do shape sobrescreve o trait
        if let Some(physics) = &shape.physics {
            result.c_group = physics.c_group;
            result.c_mask = physics.c_mask;
            result.bounciness = physics.bounciness;
            result.collision = physics.collision;
        }

        result
    }

    /// Resolve propriedades visuais (trait + override do shape)
    fn resolve_visuals(&self, shape: &Shape) -> VisualProperties {
        let mut result = VisualProperties::default();

        // Aplica trait se existir
        if let Some(trait_name) = &shape.trait_name {
            if let Some(trait_def) = self.traits.get(trait_name) {
                if let Some(visuals) = &trait_def.visuals {
                    result.visible = visuals.visible;
                    if visuals.color.is_some() {
                        result.color = visuals.color.clone();
                    }
                    if visuals.border_color.is_some() {
                        result.border_color = visuals.border_color.clone();
                    }
                    if visuals.border_width.is_some() {
                        result.border_width = visuals.border_width;
                    }
                }
            }
        }

        // Override do shape sobrescreve o trait
        if let Some(visuals) = &shape.visuals {
            result.visible = visuals.visible;
            if visuals.color.is_some() {
                result.color = visuals.color.clone();
            }
            if visuals.border_color.is_some() {
                result.border_color = visuals.border_color.clone();
            }
            if visuals.border_width.is_some() {
                result.border_width = visuals.border_width;
            }
        }

        result
    }

    /// Bake de retângulo a partir de cantos
    fn bake_rect_from_corners(
        &self,
        p0: [f32; 2],
        p1: [f32; 2],
        physics: &PhysicsProperties,
        segments: &mut Vec<Segment>,
    ) {
        let tl = Vec2::new(p0[0], p0[1]); // top-left
        let tr = Vec2::new(p1[0], p0[1]); // top-right
        let br = Vec2::new(p1[0], p1[1]); // bottom-right
        let bl = Vec2::new(p0[0], p1[1]); // bottom-left

        segments.push(Segment::with_collision(tl, tr, physics.c_group, physics.c_mask, physics.bounciness));
        segments.push(Segment::with_collision(tr, br, physics.c_group, physics.c_mask, physics.bounciness));
        segments.push(Segment::with_collision(br, bl, physics.c_group, physics.c_mask, physics.bounciness));
        segments.push(Segment::with_collision(bl, tl, physics.c_group, physics.c_mask, physics.bounciness));
    }

    /// Bake de polígono (conecta vértices em ordem)
    fn bake_polygon(
        &self,
        vertices: &[[f32; 2]],
        physics: &PhysicsProperties,
        segments: &mut Vec<Segment>,
    ) {
        if vertices.len() < 2 {
            return;
        }

        for i in 0..vertices.len() {
            let p0 = Vec2::new(vertices[i][0], vertices[i][1]);
            let p1 = Vec2::new(
                vertices[(i + 1) % vertices.len()][0],
                vertices[(i + 1) % vertices.len()][1],
            );
            segments.push(Segment::with_collision(
                p0,
                p1,
                physics.c_group,
                physics.c_mask,
                physics.bounciness,
            ));
        }
    }

    /// Bake de arco (usa sin/cos APENAS aqui no Load Time)
    /// 
    /// CRÍTICO PARA DETERMINISMO:
    /// - segments_count deve ser definido explicitamente no JSON
    /// - A mesma contagem de segmentos garante a mesma gaiola de colisão em todos os clientes
    fn bake_arc(
        &self,
        pos: [f32; 2],
        rx: f32,
        ry: f32,
        start_deg: f32,
        end_deg: f32,
        segments_count: u32,
        physics: &PhysicsProperties,
        segments: &mut Vec<Segment>,
    ) {
        if segments_count == 0 {
            return;
        }

        let center = Vec2::new(pos[0], pos[1]);
        let start_rad = start_deg * PI / 180.0;
        let end_rad = end_deg * PI / 180.0;
        let angle_range = end_rad - start_rad;
        let angle_step = angle_range / segments_count as f32;

        let mut prev_point: Option<Vec2> = None;

        for i in 0..=segments_count {
            let angle = start_rad + angle_step * i as f32;
            // sin/cos calculados APENAS no Load Time usando libm (determinístico em WASM)
            let x = center.x + rx * libm::cosf(angle);
            let y = center.y + ry * libm::sinf(angle);
            let point = Vec2::new(x, y);

            if let Some(prev) = prev_point {
                segments.push(Segment::with_collision(
                    prev,
                    point,
                    physics.c_group,
                    physics.c_mask,
                    physics.bounciness,
                ));
            }

            prev_point = Some(point);
        }
    }

    /// Cria paredes padrão do campo (bordas + estrutura de gols)
    fn create_default_walls(&self) -> Vec<Segment> {
        // Paredes agora são declaradas explicitamente no JSON do mapa
        Vec::new()
    }
}

/// Converte cor hex para RGBA normalizado
#[allow(dead_code)]
fn hex_to_rgba(hex: &str) -> [f32; 4] {
    let hex = hex.trim_start_matches('#');

    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(255) as f32 / 255.0;
        let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(255) as f32 / 255.0;
        [r, g, b, 1.0]
    } else if hex.len() == 8 {
        let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(255) as f32 / 255.0;
        let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(255) as f32 / 255.0;
        let a = u8::from_str_radix(&hex[6..8], 16).unwrap_or(255) as f32 / 255.0;
        [r, g, b, a]
    } else {
        [1.0, 1.0, 1.0, 1.0] // Branco padrão
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stadium_from_json() {
        let json = r##"{
            "name": "Test Arena",
            "width": 840.0,
            "height": 400.0,
            "bg_color": "#2d5a27",
            "ball": { "radius": 10.0 },
            "player": { "radius": 15.0 },
            "shapes": []
        }"##;

        let stadium = Stadium::from_json(json).unwrap();
        assert_eq!(stadium.name, "Test Arena");
        assert_eq!(stadium.width, 840.0);
        assert_eq!(stadium.ball.radius, 10.0);
    }

    #[test]
    fn test_bake_arc() {
        let json = r#"{
            "name": "Arc Test",
            "width": 840.0,
            "height": 400.0,
            "shapes": [
                {
                    "id": "corner",
                    "type": "arc",
                    "pos": [0.0, 0.0],
                    "radius": [50.0, 50.0],
                    "start_angle": 0.0,
                    "end_angle": 90.0,
                    "segments_count": 4,
                    "physics": { "c_group": 8, "c_mask": 255, "bounciness": 0.7 }
                }
            ]
        }"#;

        let stadium = Stadium::from_json(json).unwrap();
        let baked = stadium.bake();

        // Deve ter 4 segmentos do arco + paredes padrão (12)
        assert!(baked.physics_colliders.segments.len() >= 4);
    }

    #[test]
    fn test_hex_to_rgba() {
        let white = hex_to_rgba("#ffffff");
        assert!((white[0] - 1.0).abs() < 0.01);
        assert!((white[1] - 1.0).abs() < 0.01);
        assert!((white[2] - 1.0).abs() < 0.01);

        let red = hex_to_rgba("#ff0000");
        assert!((red[0] - 1.0).abs() < 0.01);
        assert!(red[1] < 0.01);
        assert!(red[2] < 0.01);
    }

    #[test]
    fn test_collision_bitmask() {
        // Testa que os bits estão corretos (grupos genéricos)
        assert_eq!(C_GROUP_1, 1);
        assert_eq!(C_GROUP_2, 2);
        assert_eq!(C_GROUP_3, 4);
        assert_eq!(C_GROUP_4, 8);
        assert_eq!(C_ALL, 0xFFFFFFFF);

        // Testa combinações
        assert_eq!(C_GROUP_1 | C_GROUP_2, 3);
        assert_eq!(C_GROUP_4 & C_ALL, C_GROUP_4);
    }
}
