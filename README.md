# Trailhead

An NPC pathfinding simulation built with Bevy 0.19.1 on grids ranging from 16 × 16 to 256 × 256 tiles.

Open **Play Trailhead.command** on macOS or run `cargo run --locked` in this directory. Rust and Cargo are required; the first launch may take a moment to build.

![Map preview](assets/preview.png)

## Camera and Left Panel

- Drag with the left mouse button to orbit and tilt, or use Q/E and the Up/Down arrow keys.
- Use WASD, Shift + left-drag, or middle-drag to pan the view.
- Scroll the mouse wheel or use two-finger trackpad scroll to zoom, or press + and -.
- Press P to toggle between Orthographic and Perspective projection, and X to reset the camera.
- Click or drag the FOV slider in the left panel to switch to Perspective mode and adjust the field of view between 30° and 110°. The value is preserved when toggling projection modes with P.
- The left panel includes algorithm choices, map tools, FOV, and Code. Press H to hide or show the entire panel.
- `src/view.rs` handles the camera, picking/clicking, and the scene framing behind the panel.

## Hand Gesture Control on macOS

Press `/` to turn on the camera and allow camera access when macOS prompts you. Press it again to turn it off. Status is shown below the Trailhead title.

- Face your palm toward the camera with all five fingers spread, then move your hand to pan the map.
- Pinch your thumb and index finger together while keeping the other three fingers extended; move left/right to orbit, or up/down to adjust pitch.
- Make a fist to pause and return your hand to the starting position. Use one hand and keep your wrist and fingertips fully visible.
- If the camera fails to open, check camera permissions for the app launching the game in System Settings → Privacy & Security → Camera, then try again.

The code in `src/gestures` is adapted from Computer_Vision. Frames are processed locally without recording or sending images anywhere. It uses [MediaPipe ONNX models](https://huggingface.co/michele-xilo/blazepose-onnx/tree/6815f34b37c88b353f94384596d2545a4db2b4df) (Apache 2.0) in `models/` and a Blocks ABI workaround in `vendor/block`.

## Inspecting Rust Source Live

Press `J` or click **[J] Code** next to the Trailhead title to open the code view in the left panel and restart the search. The gold line marks the current statement, the number after `#` is the event sequence index, **Line hits** counts how many times trace points on that line were hit in the current run, and **Last value** displays the most recently recorded value along with the line that produced it.

| Key | Action |
|---|---|
| `Space` | Play or pause |
| `.` | Pause and step to the next statement |
| `Enter` | Run until the next tile or region is added to `p.seen`, then pause |
| `O` | Skip the remaining search and jump to movement |
| `F` | Change playback speed (defaults to 6 events per second) |
| `R` | Restart the run and clear counters |
| `J` | Close the panel and return to normal game speed |

Try pressing `4` to select Dijkstra, enabling `L` and `J`, then pressing `Enter` to stop at the first tile. Use `.` to step through each neighbor `j`, inspect `step_cost` for the terrain, and trace `d = cost[i] + step_cost`. When a cheaper path is found, watch `cost[j]` and `prev[j]` update before pushing to the heap. Try switching to `5` to see A* add the heuristic `h`.

The panel reads `src/search.rs` and `src/sim.rs` embedded at build time via `include_str!`; rebuild after editing source code. Tracing uses statement locations from a Rust macro—multi-line statements may share a single trace point, and multiple statements may appear on the same line. Searches re-run the same function on a copy of the map to emit events in actual execution order while keeping the visuals in sync. Movement steps through one 1/120 s simulation tick statement by statement and updates positions at the end of the tick. For groups, it traces movement calculations for the first active agent. Press `J` to close the panel when you want to watch the characters move at normal speed.

## Map Editor

Choose a tool in the left panel and click tiles on the ground. A red outline means placement is blocked. Coordinates start at A1, with columns continuing past Z as AA, AB, up to IV on the largest map. Coordinates remain fixed even when the camera rotates.

| Tool | Key | Usage |
|---|---|---|
| Map + | `]` | Doubles each side length, adding grass to the right and bottom |
| Map - | `[` | Halves the map by trimming the right and bottom edges (undoable with Z) |
| Start | B | Moves the lead fox spawn point; groups pick open tiles nearest the leader by straight-line distance |
| Flag | G or Esc | Moves the destination flag |
| Tree | T | Paints impassable trees |
| Water | U | Paints water (cost 6) |
| Mud | M | Paints mud (cost 3) |
| Grass | I | Clears obstacles and restores grass (cost 1) |
| Undo / Redo | Z / Y | Undoes or redoes one drag stroke at a time (up to 128 entries) |
| Random | N | Generates random trees, water, mud, and grass at the current size, placing Start and Flag in opposite corners with a guaranteed path. Press again to regenerate, or Z to undo |
| Clear | | Clears all terrain to grass while keeping Start and Flag |
| Save / Load | | Overwrites a single slot in `trailhead.map`, or loads the saved map and both positions |

Supported sizes are 16, 32, 64, 128, and 256 tiles per side. The current size is shown below the toolbar, and the camera adjusts automatically to frame the new map. When shrinking, only a Start or Flag that falls out of bounds is automatically relocated to a mutually reachable tile; if no open spot exists, minimal grass tiles are cleared. Press Z to restore the previous map and positions. Save and Load store the size based on the tile count in the file, keeping the existing file format. Press C to return to the default 16 × 16 map.

Above 32 tiles per side, ground tiles are batched into 16 × 16 chunks with reduced decorative detail. At 128 and 256 tiles per side, pyramid trees are merged into each chunk to reduce model draw calls. Search animation playback takes at most about 4 seconds at 1× speed; if more than 2,048 points are explored, a sampled subset is drawn on the map while the **Explored** counter and pathfinding itself still use the full dataset.

Left-drag to paint multiple tiles. While using a brush, hold Option (Alt) and drag to orbit the camera, or press Esc to return to flag placement mode. Trees cannot be placed on Start or Flag, and the two markers must occupy distinct walkable tiles.

Try clicking **Clear**, placing Start at A1 and Flag at E1, painting water from B1 to D1, and comparing BFS with A*. BFS goes straight across in 4 steps for a cost of 19, while A* detours over grass in 6 steps for a cost of 6.

## Running Experiments

Select an algorithm from the left panel or press the top number row on the keyboard. White dots show the search order, the gold path shows the lead fox's route, the green ring is the start point, and the red flag is the goal. Pathfinding runs to completion before playing back visually, so do not use animation duration to measure CPU performance.

- Select Flag and left-click on the ground to move the flag. Right-click cycles terrain through grass → tree → water → grass. Every edit restarts the simulation.
- R restarts on the same map, C resets to the default map, and Space pauses or resumes.
- F cycles playback speed from 0.5× to 4×, V toggles path visibility, and Q/E orbits the camera.

| Key | Algorithm | What to Observe |
|---|---|---|
| 1 | Direct | Heads straight toward the flag and stops if blocked by trees |
| 2 | DFS | Explores deep branches first; the found path can be very long |
| 3 | BFS | Finds the fewest steps by treating all tiles as equal cost during search |
| 4 | Dijkstra | Finds the lowest cost where grass is 1, mud is 3, and water is 6 |
| 5 | A* | Uses Manhattan distance as a heuristic to guide search order |
| 6 | NavMesh | Merges matching terrain into rectangles and runs A* across shared edge midpoints |
| 7 | Boids | Up to 12 foxes follow A* with separation, alignment, and cohesion |
| 8 | RVO | Up to 12 foxes sample angular velocities over fixed intervals to avoid each other, assuming others make the opposite adjustment |
| 9 | Flow Field | Runs Dijkstra backward from the flag once and guides up to 32 foxes along the vector field |
| 0 | Sparse Voxel Octree | Recursively subdivides cubes near trees into 8 octants, keeps empty space, and runs A* across shared faces. Try building a tree wall across the map and watch the fox fly over it |

**Explored** counts popped nodes for the leader or shared field; in NavMesh and Octree modes the unit is regions, which vary in size. **Lead cost** accumulates distance traveled weighted by terrain cost (or 3D distance while flying). **At flag** counts how many agents have reached the goal.

Try pressing 3, 4, and 5 on the default map and waiting for the fox to reach the flag. BFS has a cost of 35, while both Dijkstra and A* achieve 29, exploring 214 and 162 tiles respectively.

The simulation models agents as points, NavMesh uses flat ground rectangles, and Boids/RVO avoidance are approximations—so agents may overlap or get stuck in narrow passages. Flow Field demonstrates shared pathing without per-agent collision avoidance.

## Costs (Per-Tile Traversal)

Press **K** or click **Costs** to display tile entry costs on the map. Press again to restore the previous numbers. It can be combined with Details. Try hovering over a water tile in Dijkstra: if the previous tile cost 4, you will see `g = 10 (4 + 6)`. The start tile always costs 0, even if placed on water.

| Terrain | Entry Cost | Base Speed at 1× |
|---|---|---|
| Grass | +1 | 3 tiles/s |
| Mud | +3 | 1 tile/s |
| Water | +6 | 0.5 tiles/s |
| Tree | Impassable | — |

DFS and BFS still choose routes by their own search order, though actual movement speed follows terrain cost. Octree flies over terrain and ignores ground cost.

## Details (Search Values)

Press **L** or click **Details** in the left panel. Hover over a tile to inspect its coordinates, entry cost, exploration order, and algorithm-specific values. Press **R** to replay and **Space** to pause at each stage. When no tile is hovered, the panel shows the most recently explored node.

| Algorithm | Map Numbers and Panel Data |
|---|---|
| Direct | Tile index along the straight line and distance from Start to tile center |
| DFS | Exploration order, depth, and parent tile |
| BFS | Step count from Start and parent tile |
| Dijkstra | Minimum cumulative cost `g` from Start, starting at 0 and adding each entered tile's cost |
| A* | `f = g + h` where `g` is cumulative cost and `h` is Manhattan distance to the flag |
| NavMesh / Octree | Region ID, size, and cost `g` on the region graph (hover ground to inspect ground-level regions) |
| Boids / RVO | Leader's A* values, velocity, and neighbor count within the algorithm's radius (RVO uses a 0.55 s lookahead) |
| Flow Field | Remaining cost to the flag and next tile along the direction field |

Gold numbers indicate the focused node; green marks explored nodes. For Dijkstra, after the search finishes, remaining reachable tiles are computed and shown in white without incrementing **Explored**. Unreachable tiles display `Unreachable` or `Tree / blocked` in the panel.

When zoomed out, overlapping numbers are hidden. Grid modes display up to a 17 × 17 area around the cursor or last explored tile—move the mouse and zoom in to inspect other tiles. NavMesh and Octree display labels for the 289 most recent regions.

## Code and Credits

- `src/details.rs` — map overlay values and search details
- `src/editor.rs` — brush tools, undo/redo history, and map file I/O
- `src/search.rs` — map generation and pathfinding algorithms
- `src/sim.rs` — agent steering, avoidance, and tests (run with `cargo test`)
- `src/main.rs` — 3D scene, controls, and search visualization
- [Fox](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/Fox) — PixelMannen (CC0), rig and animation © 2014 tomkranis, glTF conversion © 2017 @AsoboStudio and @scurest ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). Original GLB unchanged. See `assets/Fox-license.md`.
- [KayKit Medieval Hexagon Pack](https://github.com/KayKit-Game-Assets/KayKit-Medieval-Hexagon-Pack-1.0) — Kay Lousberg, CC0. Tree, rock, flag and palette. See `assets/LICENSE.txt`.
