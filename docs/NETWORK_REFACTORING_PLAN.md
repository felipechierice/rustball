## Plan: Network Refactoring — GGRS to Server-Authoritative CSP (v2)

Replace GGRS P2P rollback with a **Server-Authoritative + Client-Side Prediction** model supporting up to 64 players. The Host runs the authoritative 60Hz simulation but broadcasts **compact delta snapshots at 20Hz** (~900 bytes per packet for 64 entities) to stay within residential upload budgets. Clients predict locally, reconcile on snapshot receipt, and interpolate remote entities over 50ms windows. The existing deterministic `advance_frame()` is reused unchanged.

**Bandwidth budget (64 players, 20Hz snapshots):**

- Per snapshot: ~900B (bit-packed dynamic fields) → 64 clients × 900B × 20Hz ≈ **1.1 MB/s upload** from Host
- Per input: ~30B × 20Hz (client→host) = negligible

---

### Phase 1 — Strip GGRS & Introduce Protocol Types + Compact Codec

**Goal:** Remove all GGRS dependencies, define the new wire protocol including the bit-packed snapshot format. Offline mode remains functional.

1. **Remove `ggrs` from Cargo.toml** and strip `features = ["ggrs"]` from `matchbox_socket`. Keep `matchbox_socket` for WebRTC transport.

2. **Gut GGRS code from network.rs:** delete `MatchboxGgrsConfig`, `P2PSession` field, `start_session_as_host()`, `start_session_as_peer()`, `advance_game()`, `poll_ggrs_session()`, all `ggrs::*` imports. **Keep:** `StarSocket`, relay protocol, lobby system, `ConnectionState`, `NetworkManager` shell.

3. **Increase `MAX_PLAYERS`** in game_state.rs from `6` to `64`. Adapt `FrameInput.inputs` from `[GameInput; 6]` to `[GameInput; 64]` (fixed array — deterministic, no heap allocation).

4. **Define new message types** (in network.rs):

   | Type Byte   | Name                | Direction                                         | Contents                                                                                          |
   | ----------- | ------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
   | `0x10`      | `InputMessage`      | Client→Host                                       | `client_tick(u32)` + last 5 `(tick: u32, input: u8)` pairs. ~30 bytes.                            |
   | `0x11`      | `CompactSnapshot`   | Host→Clients (unreliable, **20Hz**)               | `server_tick(u32)` + `checksum(u64)` + per-entity bit-packed dynamic fields. **14 bytes/entity.** |
   | `0x12`      | `FullSnapshot`      | Host→Clients (reliable, at GameStart + every ~5s) | Full `bincode` `GameState` **excluding `FieldWalls`**. For initial sync & drift recovery.         |
   | `0x13`      | `InputAckBroadcast` | Host→Clients (piggybacked on `0x11`)              | Per-player `(player_index: u8, last_processed_tick: u32)`. Clients trim input history.            |
   | `0x02–0x05` | Lobby messages      | Unchanged                                         | Existing LobbyJoin/Ack/Update/GameStart protocol.                                                 |

5. **Build `CompactSnapshot` codec** — Bit-packed format for dynamic-only entity fields:
   - Per entity: `entity_id(u16)` + `pos_x(i16)` + `pos_y(i16)` + `vel_x(i16)` + `vel_y(i16)` + `rotation(i16)` + `angular_vel(i16)` = **14 bytes**
   - Fixed-point scales: positions ×10 (±3276.7 range), velocities ×1000 (±32.767), rotation ×10430 (maps to ±π). Precision loss < 0.1 units — imperceptible.
   - 64 entities × 14B + ~15B header = **~910 bytes**. Fits one UDP/WebRTC message, zero fragmentation.
   - Implement `encode(state: &GameState) -> Vec<u8>` and `decode(bytes: &[u8], target: &mut GameState)` functions.

6. **Update lib.rs re-exports** — remove GGRS-related symbols.

7. **Verify:** `cargo build --target wasm32-unknown-unknown` compiles; offline solo play works unchanged; codec roundtrip test passes within fixed-point tolerance.

---

### Phase 2 — Host Authoritative Loop (with Input Decay)

**Goal:** Host runs authoritative 60Hz sim, collects inputs with a decay policy, broadcasts compact snapshots at 20Hz.

8. **Implement `InputBuffer`** (per-player circular buffer):
   - Stores `(tick: u32, input: u8)` tuples, handles out-of-order arrival and redundancy deduplication
   - `get_input_for_tick(server_tick) -> u8`:
     - If input exists for this tick → return it
     - If missing but last real input was **≤10 frames** ago → **repeat last input**
     - If missing and last real input was **>10 frames** ago → **decay to `0x00` (neutral)** — prevents ghost runners sliding indefinitely
   - `last_processed_tick() -> u32` — for ACK generation

9. **Implement `host_tick()`:**
   - Runs at 60Hz inside the `update(delta_ms)` accumulator
   - Each tick:
     a. Gather inputs for `server_tick` from all `InputBuffer`s + local host input
     b. Build `FrameInput` (decayed inputs for silent players)
     c. Call `advance_frame_with_script(&mut game_state, &frame_input, script, None)`
     d. **Every `snapshot_send_interval` ticks (default 3 = 20Hz):** encode `CompactSnapshot` + `InputAckBroadcast` → broadcast via unreliable Channel 0
     e. **Every 300 ticks (~5s):** send `FullSnapshot` via reliable Channel 1 (drift recovery)

10. **Configurable snapshot rate** — `set_snapshot_rate(interval: u32)` WASM API. Default 3 (20Hz). Setting to 1 = 60Hz (testing), 6 = 10Hz (low bandwidth).

11. **Wire into wasm_api.rs** — Route `update()` to `host_tick()` when `is_host && online`. `GameStart` (0x05) sends `FullSnapshot` + `FieldWalls` once on reliable channel.

**Verification:**

- Host ticks at 60Hz; snapshot broadcast at 20Hz; snapshot size ≤ 1000 bytes for 64 entities
- Disconnect a client → input decays to 0 after 10 frames → entity decelerates via damping → stops
- Connect client → host receives `InputMessage`, integrates it, reflects in next snapshot

---

### Phase 3 — Client Prediction & Input Sending (with Player ID Resolution)

**Goal:** Clients predict locally, send inputs, and unambiguously know which entity to predict vs. interpolate.

12. **Local player identification** — No new protocol needed, uses existing lobby flow:
    - `LobbyAck (0x03)` already assigns `player_index` to each peer
    - `GameStart (0x05)` maps `player_index → peer_id` and sends initial state
    - Client stores `local_player_index: usize` from `LobbyAck`
    - After `GameStart` state deserializes, client resolves: entity where `controller_id == local_player_index` → store as `local_entity_id: u32`
    - **This ID determines:** predict this entity (Phase 4) vs. interpolate all others (Phase 5)
    - Expose `local_entity_id() -> u32` via WASM API

13. **Client input sending** — Each tick, build `InputMessage` with last 5 `(tick, input)` pairs from `local_input_history: VecDeque<(u32, u8)>`. Send via unreliable Channel 0 to Host. Trim history when `InputAckBroadcast` confirms host processed the tick.

14. **Client prediction loop (`client_tick()`):**
    - Maintains `predicted_state: GameState` (initialized from first `FullSnapshot`)
    - Each tick: record input → build `FrameInput` (local player input only, others zeroed) → `advance_frame_with_script()` → increment `client_tick`
    - Predicted state is rendered immediately — zero-lag feel

15. **Expose `client_tick()` and `server_tick()`** as separate WASM API methods.

**Verification:**

- Client moves immediately on keypress
- `local_entity_id` correctly resolves after `GameStart`
- Input history trims on ACK receipt
- 5-frame redundancy in `InputMessage`

---

### Phase 4 — Server Reconciliation

**Goal:** Client corrects predictions against authoritative snapshots by replaying buffered inputs.

16. **`CompactSnapshot` reconciliation** — On receiving `CompactSnapshot(server_tick, data)`:
    a. Decode and apply dynamic fields to `authoritative_state` (incremental update)
    b. Collect all inputs from `local_input_history` with `tick > server_tick`
    c. Clone `authoritative_state` → new `predicted_state`
    d. **Replay:** for each buffered input `server_tick+1` to `client_tick`, call `advance_frame_with_script()` on predicted state
    e. Trim history ≤ `server_tick`

17. **`FullSnapshot` reconciliation** — On receiving `FullSnapshot(server_tick, bytes)`:
    - Deserialize → fully replace `authoritative_state`
    - Run same replay as step 16

18. **Visual smoothing:**
    - Small delta (< 2.0 units): `visual_correction_offset = old_pos - new_pos`, decay ×0.85/frame over ~6 frames
    - Large delta (≥ 2.0 units): snap immediately (rubber-band)
    - Offset is render-only, never affects physics

19. **Performance:** At 20Hz snapshots and 100ms ping, replay = ~6 `advance_frame()` calls. For 64 entities, this is <1ms. Profile later.

**Verification:**

- 100ms artificial latency → smooth local movement, no teleport on small corrections
- 200ms latency → visible rubber-band but functional
- Corrupt one input → client snaps back within one snapshot cycle (~50ms)

---

### Phase 5 — Remote Entity Interpolation (50ms Windows)

**Goal:** Remote entities render smoothly between 20Hz snapshots with deliberate render delay.

20. **Snapshot buffer** — Ring buffer of ~10 recent compact snapshots:

    ```
    snapshot_buffer: VecDeque<(u32, Vec<EntitySnapshot>)>
    ```

    `EntitySnapshot` = only dynamic fields (pos, vel, rotation, angular_vel) per entity. Lightweight.

21. **Interpolation tick:** `render_tick = latest_server_tick - INTERP_DELAY_TICKS` (default 3 ticks at 20Hz = **50ms delay**). Remote entities always render 50ms in the past for smooth blending.

22. **Lerp logic** for each non-local entity:
    - Find two straddling snapshots: `snap_a.tick ≤ render_tick < snap_b.tick`
    - `alpha = (render_tick - snap_a.tick) / (snap_b.tick - snap_a.tick)`
    - `pos = lerp(snap_a.pos, snap_b.pos, alpha)`, same for rotation
    - **Edge cases:** one snapshot → extrapolate with velocity; gap > 2× interval → freeze at last known position (no wild extrapolation)

23. **Dual render path in `get_render_state()`:**
    - **Local player:** `predicted_state` entity + `visual_correction_offset`
    - **All other entities:** interpolated from snapshot buffer
    - **Camera:** tracks local player's predicted position

**Verification:**

- Remote players smooth at 100ms+ latency
- Drop 1 snapshot → interpolation spans wider gap, still smooth
- Drop 3+ snapshots → entities freeze gracefully

---

### Phase 6 — Transport & Relay Simplification

24. **Simplify `StarSocket`** — Game traffic is now exclusively client↔host. Remove GGRS `Message` deserialization. The `0xFF` relay marker is no longer needed for game messages (keep for lobby if needed).

25. **Channel assignments:** Ch0 (unreliable) = `0x10`, `0x11`, `0x13`. Ch1 (reliable) = `0x02–0x05`, `0x12`.

26. **Exclude `FieldWalls` from snapshots** — Currently GameState.field is serialized (no `#[serde(skip)]`). Add `serialize_without_field()` method for snapshot path. Send `FieldWalls` once in `GameStart`.

**Verification:** Lobby flow works; `FieldWalls` sent exactly once.

---

### Phase 7 — JavaScript Client Adaptation

27. **Update client.js debug HUD:** replace `get_rollback_count()` → `get_prediction_frames()`. Add `server_tick`/`client_tick` display. Keep `get_ping()`.

28. **Remove old extrapolation config** — `set_extrapolation(ms)` replaced by built-in interpolation delay (default 50ms = 3 frames at 20Hz).

29. **tick-worker.js** — No changes.

**Verification:** End-to-end: host creates → join → lobby → start → play with smooth visuals. Background tab still works.

---

### Phase 8 — Testing, Tuning & Edge Cases

30. **Prediction Error vs. Determinism Drift (critical distinction):**
    - **Prediction Error (normal):** Client predicted X, snapshot says Y. Reconciliation fixes it. Expected every snapshot cycle — not a bug, no warning.
    - **Determinism Drift (bug):** After reconciliation replay from authoritative state with identical inputs, the client's re-simulated position _still_ doesn't match the host's next snapshot. This means `advance_frame()` is non-deterministic.
    - **Detection:** After reconciliation replay reaches tick T, compare local entity pos against the _next_ snapshot's value for that entity at tick T. If delta > 0.01 units across 3+ consecutive snapshots → log `DETERMINISM DRIFT` warning with tick/pos deltas.
    - **Response:** Expose `get_desync_count()` WASM API. The periodic `FullSnapshot` (every 5s) handles recovery. Alert developer.

31. **Disconnection handling:** Client silent >10 frames → input decays to 0 (Phase 2). Silent >300 frames (5s) → Host removes entity. Host disconnect → clients detect via WebRTC close → `Disconnected`.

32. **Integration tests:**
    - `test_compact_snapshot_roundtrip` — encode → decode → positions match within ±0.1 units
    - `test_reconciliation_correctness` — host advances 10 frames → compact snapshot → client replays 5 → checksums match
    - `test_input_buffer_decay` — input at tick 10, query at tick 25 → `0x00`
    - `test_input_buffer_dedup` — redundant inputs deduplicated correctly

33. **Performance targets:**
    - Compact snapshot encode: < 0.5ms for 64 entities
    - Reconciliation replay: < 1ms for 6 frames × 64 entities
    - Host upload at 64 clients, 20Hz: ≤ 1.5 MB/s
    - Client tick + reconciliation: ≤ 2ms total

---

### Dependency Order

```
Phase 1 (strip GGRS + protocol + compact codec)
    ↓
Phase 2 (host loop + input decay) ─────────┐
    ↓                                        │ parallel
Phase 3 (client prediction + player ID) ────┘
    ↓
Phase 4 (reconciliation) — depends on 2 + 3
    ↓
Phase 5 (interpolation) — depends on 4
    ↓
Phase 6 (transport cleanup) — parallel with 5
    ↓
Phase 7 (JS client) — depends on 5 + 6
    ↓
Phase 8 (testing) — depends on all
```

### Decisions

- **20Hz compact snapshots** — 910B × 64 clients × 20Hz ≈ 1.1 MB/s. Viable on residential. Configurable.
- **i16 fixed-point packing** — ±0.1 unit precision loss, imperceptible. Keeps packets under MTU.
- **10-frame input decay** — Balances tolerance for jitter vs. ghost prevention.
- **Repeat-last-input for ≤10 frame gaps** — Simple, deterministic.
- **Local player ID via existing LobbyAck + GameStart** — No new protocol messages needed.
- **Prediction Error ≠ Determinism Drift** — Only persistent post-reconciliation mismatches are bugs.
- **FullSnapshot every 5s** — Hard-reset for drift recovery. Sent on reliable channel.
- **FieldWalls excluded from all snapshots** — Sent once at GameStart.
- **Host is still a browser client** — No dedicated server binary (out of scope).
