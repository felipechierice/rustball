# Rust code snapshot

Gerado em: 2026-03-01T17:34:49.449Z

## src/stadium.rs

```rust
use crate::math::Vec2;
use crate::physics::{
    collision_groups::*, CircleCollider, FieldWalls, Segment,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::PI;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stadium {

    pub name: String,

    pub width: f32,

    pub height: f32,

    #[serde(default = "default_bg_color")]
    pub bg_color: String,

    #[serde(default = "default_goal_width")]
    pub goal_width: f32,

    #[serde(default = "default_goal_height")]
    pub goal_height: f32,

    #[serde(default)]
    pub physics_solver: PhysicsSolverConfig,

    #[serde(default)]
    pub ball: BallConfigJson,

    #[serde(default)]
    pub player: PlayerConfigJson,

    #[serde(default)]
    pub traits: HashMap<String, ShapeTrait>,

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsSolverConfig {

    #[serde(default = "default_collision_iterations")]
    pub collision_iterations: u8,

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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ShapeTrait {
    #[serde(default)]
    pub physics: Option<PhysicsProperties>,
    #[serde(default)]
    pub visuals: Option<VisualProperties>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicsProperties {

    #[serde(default = "default_c_group")]
    pub c_group: u32,

    #[serde(default = "default_c_mask")]
    pub c_mask: u32,

    #[serde(default = "default_bounciness")]
    pub bounciness: f32,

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

fn default_c_group() -> u32 { C_GROUP_4 }
fn default_c_mask() -> u32 { C_ALL }
fn default_bounciness() -> f32 { 0.7 }
fn default_collision() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualProperties {

    #[serde(default = "default_visible")]
    pub visible: bool,

    #[serde(default)]
    pub color: Option<String>,

    #[serde(default)]
    pub border_color: Option<String>,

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shape {

    #[serde(default)]
    pub id: String,

    #[serde(rename = "type")]
    pub shape_type: ShapeType,

    #[serde(rename = "trait")]
    #[serde(default)]
    pub trait_name: Option<String>,

    #[serde(default)]
    pub physics: Option<PhysicsProperties>,

    #[serde(default)]
    pub visuals: Option<VisualProperties>,

    #[serde(default)]
    pub pos: Option<[f32; 2]>,

    #[serde(default)]
    pub p0: Option<[f32; 2]>,

    #[serde(default)]
    pub p1: Option<[f32; 2]>,

    #[serde(default)]
    pub radius: Option<Vec<f32>>,

    #[serde(default)]
    pub start_angle: Option<f32>,

    #[serde(default)]
    pub end_angle: Option<f32>,

    #[serde(default)]
    pub segments_count: Option<u32>,

    #[serde(default)]
    pub vertices: Option<Vec<[f32; 2]>>,
}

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

#[derive(Debug, Clone)]
pub struct BakedStadium {

    pub name: String,

    pub width: f32,
    pub height: f32,
    pub goal_width: f32,
    pub goal_height: f32,

    pub bg_color: String,

    pub physics_solver: PhysicsSolverConfig,

    pub physics_colliders: FieldWalls,

    pub render_shapes: Vec<RenderShape>,
}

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

    pub fn from_json(json_str: &str) -> Result<Self, String> {
        serde_json::from_str(json_str).map_err(|e| format!("Failed to parse stadium JSON: {}", e))
    }

    pub fn bake(&self) -> BakedStadium {
        let mut segments = Vec::new();
        let mut circles = Vec::new();
        let mut render_shapes = Vec::new();

        for shape in &self.shapes {

            let physics = self.resolve_physics(shape);
            let visuals = self.resolve_visuals(shape);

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

            if !physics.collision {
                continue;
            }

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

                        const EPSILON: f32 = 0.001;
                        if (rx - ry).abs() < EPSILON {

                            let angle_span = (end - start).abs();
                            if (angle_span - 360.0).abs() < EPSILON || (angle_span - 0.0).abs() < EPSILON {

                                circles.push(CircleCollider::with_collision(
                                    Vec2::new(pos[0], pos[1]),
                                    rx,
                                    physics.c_group,
                                    physics.c_mask,
                                    physics.bounciness,
                                ));
                            } else {

                                self.bake_arc(
                                    pos, rx, ry, start, end, seg_count, &physics, &mut segments,
                                );
                            }
                        } else {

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

                            self.bake_arc(
                                pos, rx, ry, 0.0, 360.0, seg_count, &physics, &mut segments,
                            );
                        }
                    }
                }
            }
        }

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

    fn resolve_physics(&self, shape: &Shape) -> PhysicsProperties {
        let mut result = PhysicsProperties::default();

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

        if let Some(physics) = &shape.physics {
            result.c_group = physics.c_group;
            result.c_mask = physics.c_mask;
            result.bounciness = physics.bounciness;
            result.collision = physics.collision;
        }

        result
    }

    fn resolve_visuals(&self, shape: &Shape) -> VisualProperties {
        let mut result = VisualProperties::default();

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

    fn bake_rect_from_corners(
        &self,
        p0: [f32; 2],
        p1: [f32; 2],
        physics: &PhysicsProperties,
        segments: &mut Vec<Segment>,
    ) {
        let tl = Vec2::new(p0[0], p0[1]);
        let tr = Vec2::new(p1[0], p0[1]);
        let br = Vec2::new(p1[0], p1[1]);
        let bl = Vec2::new(p0[0], p1[1]);

        segments.push(Segment::with_collision(tl, tr, physics.c_group, physics.c_mask, physics.bounciness));
        segments.push(Segment::with_collision(tr, br, physics.c_group, physics.c_mask, physics.bounciness));
        segments.push(Segment::with_collision(br, bl, physics.c_group, physics.c_mask, physics.bounciness));
        segments.push(Segment::with_collision(bl, tl, physics.c_group, physics.c_mask, physics.bounciness));
    }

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

    fn create_default_walls(&self) -> Vec<Segment> {

        Vec::new()
    }
}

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
        [1.0, 1.0, 1.0, 1.0]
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

        assert_eq!(C_GROUP_1, 1);
        assert_eq!(C_GROUP_2, 2);
        assert_eq!(C_GROUP_3, 4);
        assert_eq!(C_GROUP_4, 8);
        assert_eq!(C_ALL, 0xFFFFFFFF);

        assert_eq!(C_GROUP_1 | C_GROUP_2, 3);
        assert_eq!(C_GROUP_4 & C_ALL, C_GROUP_4);
    }
}
```

## src/wasm_api.rs

```rust
use crate::game_state::{advance_frame_with_script, simulate_future_with_script, FrameInput, GameState};
use crate::network::{AdvanceResult, ConnectionState, NetworkManager};
use crate::physics::{FieldWalls, GameInput};
use crate::stadium::{BakedStadium, RenderShape, Stadium};

use wasm_bindgen::prelude::*;
use std::cell::RefCell;

thread_local! {
    static GAME: RefCell<Option<RustballGame>> = RefCell::new(None);
}

#[wasm_bindgen]
pub struct RustballGame {

    game_state: GameState,

    walls: FieldWalls,

    stadium: Option<BakedStadium>,

    game_script: Option<String>,

    network: NetworkManager,

    local_input: u8,

    extrapolation_ms: f32,

    accumulated_time: f32,

    offline_mode: bool,

    previous_connection_state: ConnectionState,

    input_delay_frames: u8,

    input_buffer: Vec<u8>,

    input_buffer_index: usize,

    waiting_for_peer_count: u32,

    recent_rollback_count: u32,

    timing_adjustment_ms: f32,
}

#[wasm_bindgen]
impl RustballGame {

    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {

        #[cfg(feature = "console_error_panic_hook")]
        console_error_panic_hook::set_once();

        let walls = FieldWalls::new();

        Self {
            game_state: GameState::new(),
            walls,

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

    #[wasm_bindgen]
    pub fn load_stadium(&mut self, json_str: &str) -> Result<(), JsValue> {
        let stadium = Stadium::from_json(json_str)
            .map_err(|e| JsValue::from_str(&e))?;

        let baked = stadium.bake();

        self.walls = baked.physics_colliders.clone();

        self.game_state = GameState::new();
        self.game_state.field = baked.physics_colliders.clone();

        self.game_state.solver_settings.collision_iterations = baked.physics_solver.collision_iterations;
        self.game_state.solver_settings.max_substeps = baked.physics_solver.max_substeps;

        self.network.update_game_config(baked.physics_colliders.clone());

        self.stadium = Some(baked);

        Ok(())
    }

    #[wasm_bindgen]
    pub fn load_game_script(&mut self, script: &str) -> Result<(), JsValue> {

        let mut engine = crate::scripting::ScriptEngine::new()
            .map_err(|e| JsValue::from_str(&format!("Failed to create script engine: {}", e)))?;

        let inputs = FrameInput::new();
        engine.on_tick(&mut self.game_state, &inputs, script)
            .map_err(|e| JsValue::from_str(&format!("Script error: {}", e)))?;

        self.game_script = Some(script.to_string());

        self.network.set_game_script(script.to_string());

        web_sys::console::log_1(&format!("✅ Game script loaded ({} bytes)", script.len()).into());

        Ok(())
    }

    #[wasm_bindgen]
    pub fn set_peer_spawn_config(&mut self, entity_id: u32, x: f32, y: f32,
                                  radius: f32, mass: f32, color: u32, controller_id: u32,
                                  c_group: u32, c_mask: u32) {
        self.network.set_peer_spawn_config(
            entity_id, x, y, radius, mass, color, controller_id as usize, c_group, c_mask
        );
    }

    #[wasm_bindgen]
    pub fn get_game_script(&self) -> Option<String> {
        self.game_script.clone()
    }

    #[wasm_bindgen]
    pub fn get_global_var(&self, key: &str) -> f32 {
        if self.offline_mode {
            self.game_state.global_vars.get(key).copied().unwrap_or(0.0)
        } else {
            self.network.game_state().global_vars.get(key).copied().unwrap_or(0.0)
        }
    }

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
            entity.set_physics(0.5, 0.96, 5.0, 0.1);
        } else {
            entity.set_physics(0.7, 0.99, 15.0, 0.0);
        }

        self.game_state.add_entity(entity);
    }

    #[wasm_bindgen]
    pub fn set_global_var(&mut self, key: &str, value: f32) {
        self.game_state.set_global_var(key.to_string(), value);
    }

    #[wasm_bindgen]
    pub fn set_entity_physics(&mut self, id: u32, restitution: f32, damping: f32, max_speed: f32, acceleration: f32) {
        if let Some(entity) = self.game_state.entities.iter_mut().find(|e| e.id == id) {
            entity.set_physics(restitution, damping, max_speed, acceleration);
        }
    }

    #[wasm_bindgen]
    pub fn entity_count(&self) -> usize {
        if self.offline_mode {
            self.game_state.entities.len()
        } else {
            self.network.game_state().entities.len()
        }
    }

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

    #[wasm_bindgen]
    pub fn set_offline_mode(&mut self, offline: bool) {
        self.offline_mode = offline;
    }

    #[wasm_bindgen]
    pub async fn create_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {

        self.network.sync_game_state(&self.game_state);

        self.offline_mode = false;
        self.network
            .create_room(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen]
    pub async fn join_room(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {
        self.offline_mode = false;
        self.network
            .join_room(signaling_url, room_id)
            .await
            .map_err(|e| JsValue::from_str(&e))
    }

    #[wasm_bindgen]
    pub async fn connect(&mut self, signaling_url: &str, room_id: &str) -> Result<(), JsValue> {

        self.create_room(signaling_url, room_id).await
    }

    #[wasm_bindgen]
    pub fn disconnect(&mut self) {
        self.network.disconnect();
        self.offline_mode = true;
    }

    #[wasm_bindgen]
    pub fn connection_state(&self) -> String {
        format!("{:?}", self.network.connection_state())
    }

    #[wasm_bindgen]
    pub fn set_input(&mut self, input: u8) {
        self.local_input = input;
    }

    #[wasm_bindgen]
    pub fn set_extrapolation(&mut self, ms: f32) {
        self.extrapolation_ms = ms.max(0.0).min(500.0);
    }

    #[wasm_bindgen]
    pub fn set_input_delay(&mut self, frames: u8) {
        self.input_delay_frames = frames.min(20);

        self.network.set_ggrs_input_delay(frames as usize);
    }

    #[wasm_bindgen]
    pub fn set_username(&mut self, username: String) {
        let username = username.trim();
        let username = if username.is_empty() {
            "Player".to_string()
        } else {
            username.chars().take(20).collect()
        };

        self.network.set_local_username(username);
    }

    #[wasm_bindgen]
    pub fn update(&mut self, delta_ms: f32) {
        const FIXED_DT_MS: f32 = 1000.0 / 60.0;

        self.accumulated_time += delta_ms;

        while self.accumulated_time >= FIXED_DT_MS {
            if self.offline_mode {
                self.tick_offline();
            } else {
                self.tick_online();
            }
            self.accumulated_time -= FIXED_DT_MS;
        }
    }

    fn tick_offline(&mut self) {

        self.input_buffer[self.input_buffer_index] = self.local_input;

        let delay = self.input_delay_frames as usize;
        let buffer_size = self.input_buffer.len();
        let delayed_index = if delay >= buffer_size {
            self.input_buffer_index
        } else {
            (self.input_buffer_index + buffer_size - delay) % buffer_size
        };

        let delayed_input = self.input_buffer[delayed_index];

        self.input_buffer_index = (self.input_buffer_index + 1) % buffer_size;

        let mut frame_input = FrameInput::new();
        frame_input.set_input(0, GameInput::new(delayed_input));
        advance_frame_with_script(
            &mut self.game_state,
            &frame_input,
            self.game_script.as_deref(),
        );
    }

    fn tick_online(&mut self) {
        let state = self.network.connection_state();

        if state == ConnectionState::Connected {

            let _ = self.network.advance_game(self.local_input);
        } else if state == ConnectionState::WaitingForPeer {

            self.tick_host_solo();
        }

    }

    fn tick_host_solo(&mut self) {

        self.input_buffer[self.input_buffer_index] = self.local_input;

        let delay = self.input_delay_frames as usize;
        let buffer_size = self.input_buffer.len();
        let delayed_index = if delay >= buffer_size {
            self.input_buffer_index
        } else {
            (self.input_buffer_index + buffer_size - delay) % buffer_size
        };

        let delayed_input = self.input_buffer[delayed_index];

        self.input_buffer_index = (self.input_buffer_index + 1) % buffer_size;

        let mut frame_input = FrameInput::new();
        frame_input.set_input(0, GameInput::new(delayed_input));

        frame_input.set_input(1, GameInput::default());

        advance_frame_with_script(
            &mut self.game_state,
            &frame_input,
            self.game_script.as_deref(),
        );

        self.network.sync_game_state(&self.game_state);
    }

    #[wasm_bindgen]
    pub fn poll_network(&mut self) -> bool {
        if !self.offline_mode {
            let state = self.network.update();
            let prev_state = self.previous_connection_state;

            let should_reset =

                (prev_state == ConnectionState::WaitingForPeer &&
                 state == ConnectionState::EstablishingP2P) ||

                (state == ConnectionState::Connected &&
                 prev_state != ConnectionState::Connected);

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

    #[wasm_bindgen]
    pub fn get_render_state(&self) -> RenderState {
        let state = if self.offline_mode {
            &self.game_state
        } else {
            self.network.game_state()
        };

        let base_frames_ahead = (self.extrapolation_ms / 16.666).ceil() as u32;

        let frames_ahead = base_frames_ahead;

        let display_state = if frames_ahead > 0 {
            if self.offline_mode {

                let mut future_input = FrameInput::new();
                future_input.set_input(0, GameInput::new(self.local_input));

                simulate_future_with_script(
                    state,
                    &future_input,
                    frames_ahead,
                    self.game_script.as_deref(),
                )
            } else {

                let mut future_input = self.network.last_inputs();

                let local_handle = self.network.local_player_handle().unwrap_or(0);
                future_input.set_input(local_handle, GameInput::new(self.local_input));

                simulate_future_with_script(
                    state,
                    &future_input,
                    frames_ahead,
                    self.game_script.as_deref(),
                )
            }
        } else {
            state.clone()
        };

        RenderState::from_game_state(&display_state)
    }

    #[wasm_bindgen]
    pub fn current_tick(&self) -> u32 {
        if self.offline_mode {
            self.game_state.tick
        } else {
            self.network.game_state().tick
        }
    }

    #[wasm_bindgen]
    pub fn field_width(&self) -> f32 {
        self.walls.field_width
    }

    #[wasm_bindgen]
    pub fn field_height(&self) -> f32 {
        self.walls.field_height
    }

    #[wasm_bindgen]
    pub fn local_player_index(&self) -> usize {
        if self.offline_mode {
            0
        } else {
            self.network.local_player_handle().unwrap_or(0)
        }
    }

    #[wasm_bindgen]
    pub fn get_ping(&self) -> i32 {

        if self.offline_mode {
            return -1;
        }

        match self.network.get_ping() {
            Some(ping) => {
                let ping_i32 = ping as i32;

                ping_i32
            },
            None => {

                -1
            }
        }
    }

    #[wasm_bindgen]
    pub fn get_rollback_count(&self) -> u32 {
        if self.offline_mode {
            return 0;
        }
        self.network.get_net_stats().rollback_count
    }

    #[wasm_bindgen]
    pub fn get_max_rollback_frames(&self) -> u8 {
        if self.offline_mode {
            return 0;
        }
        self.network.get_net_stats().max_rollback_frames
    }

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

#[allow(dead_code)]
fn rgba_to_hex(rgba: &[f32; 4]) -> String {
    let r = (rgba[0] * 255.0) as u8;
    let g = (rgba[1] * 255.0) as u8;
    let b = (rgba[2] * 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

#[wasm_bindgen]
pub struct RenderState {

    ids: Vec<u32>,

    positions: Vec<f32>,

    radii: Vec<f32>,

    colors: Vec<u32>,

    controller_ids: Vec<i32>,

    tick: u32,
}

impl RenderState {

    pub fn from_game_state(state: &GameState) -> Self {
        let count = state.entities.len();
        let mut ids = Vec::with_capacity(count);
        let mut positions = Vec::with_capacity(count * 2);
        let mut radii = Vec::with_capacity(count);
        let mut colors = Vec::with_capacity(count);
        let mut controller_ids = Vec::with_capacity(count);

        for entity in &state.entities {
            ids.push(entity.id);
            positions.push(entity.pos.x);
            positions.push(entity.pos.y);

            radii.push(entity.bounding_radius());
            colors.push(entity.color);
            controller_ids.push(entity.controller_id.map(|c| c as i32).unwrap_or(-1));
        }

        Self {
            ids,
            positions,
            radii,
            colors,
            controller_ids,
            tick: state.tick,
        }
    }
}

#[wasm_bindgen]
impl RenderState {

    #[wasm_bindgen]
    pub fn entity_count(&self) -> usize {
        self.ids.len()
    }

    #[wasm_bindgen]
    pub fn entity_id(&self, i: usize) -> u32 {
        self.ids.get(i).copied().unwrap_or(0)
    }

    #[wasm_bindgen]
    pub fn entity_x(&self, i: usize) -> f32 {
        self.positions.get(i * 2).copied().unwrap_or(0.0)
    }

    #[wasm_bindgen]
    pub fn entity_y(&self, i: usize) -> f32 {
        self.positions.get(i * 2 + 1).copied().unwrap_or(0.0)
    }

    #[wasm_bindgen]
    pub fn entity_radius(&self, i: usize) -> f32 {
        self.radii.get(i).copied().unwrap_or(15.0)
    }

    #[wasm_bindgen]
    pub fn entity_color(&self, i: usize) -> u32 {
        self.colors.get(i).copied().unwrap_or(0xFFFFFFFF)
    }

    #[wasm_bindgen]
    pub fn entity_controller_id(&self, i: usize) -> i32 {
        self.controller_ids.get(i).copied().unwrap_or(-1)
    }

    #[wasm_bindgen]
    pub fn tick(&self) -> u32 {
        self.tick
    }

    #[wasm_bindgen(getter)]
    pub fn ids(&self) -> Vec<u32> {
        self.ids.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.positions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn radii(&self) -> Vec<f32> {
        self.radii.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Vec<u32> {
        self.colors.clone()
    }
}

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

#[wasm_bindgen(start)]
pub fn wasm_main() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}
```
