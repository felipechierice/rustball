# RFC: Hybrid Network Architecture (Server-Authoritative with Client-Side Prediction)

## 1. Executive Summary

This document proposes replacing the current network model (Deterministic P2P via GGRS) with a **Server-Authoritative architecture featuring Client-Side Prediction (CSP)**.

The goal is to enable massive matches (up to 64 players) in **Vector Flow** while maintaining instantaneous responsiveness for local movement ("zero lag feeling") and leveraging the existing physical determinism of the project. The model utilizes a logical and physical **Star Topology**, where the "Host" holds the absolute truth regarding the game state.

## 2. Problems with the Current Architecture (GGRS/P2P)

The project currently uses GGRS, which implements a *Lockstep with Rollback* model. While excellent for fighting games (1v1) or small groups, it is unfeasible for 64 players for the following reasons:

1. **Exponential Complexity (O(N²)):** In a pure P2P model, every client must receive inputs from all other 63 clients to advance the simulation. The required bandwidth grows exponentially.
2. **Browser CPU Overhead:** GGRS requires every client to simulate the entire world for all players. Simulating physics and collisions for 64 entities, combined with constant rollbacks caused by 64 unstable connections, will overload the browser's main thread (WASM), causing FPS drops.
3. **Network Stability:** In P2P, the simulation speed is limited by the slowest or most unstable connection. A single player with packet loss can cause visual "stuttering" for everyone else.

## 3. Proposed New Architecture

### 3.1. Conceptual Overview

The new architecture divides peers into two distinct categories:

* **The Host (Authority):** Runs the "official" simulation. Receives inputs, processes physics, and broadcasts the true state of the world (**Snapshot**).
* **The Clients (Prediction):** Send inputs to the Host but **do not wait** for a response. They simulate their own movement immediately (**Prediction**). When they receive the official state from the Host, they compare it with their prediction and correct it if necessary (**Reconciliation**).

### 3.2. Data Flow

#### A. Client Input (Client -> Host)

Instead of sending inputs to *all* players (GGRS), the client sends them only to the Host via an unreliable channel (UDP/WebRTC).

* **Content:** Current Input + Recent History (Redundancy).
* **Example:** "At frame 100, I pressed UP."
* **Redundancy:** To combat UDP packet loss, the client sends: "Inputs for frames 98, 99, and 100." If the packet for frame 99 is lost, the Host recovers it upon receiving the packet for frame 100.

#### B. World Snapshot (Host -> Client)

The Host runs the simulation at a fixed 60Hz. Periodically (every frame or every X frames), it serializes the `GameState` and sends it to all clients.

* **Content:** Compressed state of all entities (Position, Velocity, Health).
* **Authority:** Whatever arrives in this packet is the "Law." If the client thinks they are at position X, but the Snapshot says Y, the client is wrong.

### 3.3. Core Mechanics

#### 1. Client-Side Prediction (CSP) - "Time Travel"

For the player, the game must feel offline (zero latency).

* When the player presses `RIGHT`, the client **immediately** calls `advance_frame()` locally for their character only.
* The client stores this input and the resulting state in a **History Buffer**.
* Visually, the player moves instantly.

#### 2. Server Reconciliation - "Correcting the Past"

Due to latency (Ping), the client is always "in the future" relative to the Host. When a Snapshot arrives from the Host, it refers to a moment in the client's past.

* **The Process:**
1. The client receives a Snapshot referring to Frame 100.
2. The client (already at Frame 105) checks its history: "Where did I think I was at Frame 100?"
3. **If there is a divergence:**
* The client "rewinds": Overwrites its current state with the Snapshot state (Frame 100).
* **The Replay:** The client re-executes all recorded inputs in the Buffer from Frame 101 to 105.
* The final result is the new corrected position in the present.




* **Why does this work in Vector Flow?** Because the engine is **Deterministic**. Re-executing inputs mathematically guarantees the same result the server obtained, provided the inputs are identical.

#### 3. Entity Interpolation - "Smoothing the Enemy"

We cannot predict the movement of the *other* 63 players (we don't know what they pressed). If we only draw them when a Snapshot arrives, they will teleport (visual lag).

* **The Solution:** The client renders **other players** with a deliberate delay (e.g., 100ms in the past).
* **How it works:**
* The client has Snapshots for Frame 100 and Frame 110.
* The current render time is in between (e.g., Frame 105).
* The client calculates: `Position = Lerp(Position_Frame_100, Position_Frame_110, 0.5)`.


* **Result:** Enemy movement is perfectly smooth ("buttery"), even if the network is unstable.

## 4. Why this architecture for Vector Flow?

This architecture was specifically chosen to match the current project's strengths and constraints:

1. **Leveraging Deterministic `advance_frame()`:**
Reconciliation logic (Replay) depends entirely on being able to accurately re-simulate the past. Since Vector Flow already isolates physics and uses `libm` for determinism, implementing *Replay* is simply calling the existing function in a loop.
2. **Scalability for 64 Players:**
The client only needs to simulate "heavy" physics for **itself** during prediction. For the other 63 players, the client simply interpolates visual positions (near-zero CPU cost). The heavy lifting is concentrated on the Host (which can be a robust PC).
3. **Network Tolerance:**
By using UDP with input redundancy and visual interpolation, the game becomes resistant to *Jitter* (ping variation). A lagging player does not freeze the game for others; they only experience corrections to their own position (teleporting/rubber banding), while others see them move smoothly (albeit with a slight delay).

## 5. Implementation Guidelines (Technical Planning)

When planning the refactor, consider the following modification points in the current structure:

* **Network Layer:** Remove the strict dependency on GGRS. Use `Matchbox` directly to establish Unreliable WebRTC channels. Create a custom packet protocol (`InputMessage`, `SnapshotMessage`).
* **Game Loop:** Decouple "Update" logic (Network/Physics) from "Render" logic.
* *Update:* Must run at a fixed frequency (e.g., 60Hz) to maintain physics determinism.
* *Render:* Can run at the monitor's refresh rate (e.g., 144Hz) using interpolation between the current and previous state.


* **GameState:** The `GameState` must be cheap to clone. For 64 players, consider sending *Delta Snapshots* (only what changed) in the future, but start by sending the full state for the POC.
* **Visual vs. Physical:** Create a clear distinction in the client code between `PhysicalPosition` (where the logic says the object is) and `RenderPosition` (where the sprite is drawn, resulting from smoothed interpolation).

---

Would you like me to help draft the `InputMessage` and `SnapshotMessage` data structures in Rust or C++ to get the implementation started?